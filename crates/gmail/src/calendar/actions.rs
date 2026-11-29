//! The event reads that every Google write shares, and a guest's answer (contract v16c). Every
//! write names the provider version it read. An answer sends the account's own attendee entry
//! only, so the organizer's and the other guests' values stay.
use super::wire::SavedEvent;
use super::{GoogleCalendar, RemoteCalendar, invalid_response, manages_event, valid_etag};
use hyperbox_core::contract::calendar::{ItemKey, Rsvp, WriteResult, Written};
use hyperbox_core::contract::{Error, Result};
use jiff::{Timestamp, civil::DateTime, tz::TimeZone};
use reqwest::{Method, StatusCode, header};
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub(super) fn strong_tag(s: &str) -> bool {
    !s.starts_with("W/") && header::HeaderValue::from_str(s).is_ok_and(|h| valid_etag(&h))
}
pub(super) fn etag(event: &Value) -> Result<&str> {
    event["etag"]
        .as_str()
        .filter(|s| strong_tag(s))
        .ok_or_else(invalid_response)
}
fn event_id(event: &Value) -> Result<&str> {
    event["id"]
        .as_str()
        .filter(|s| good_id(s))
        .ok_or_else(invalid_response)
}
pub(super) fn good_id(id: &str) -> bool {
    !id.trim().is_empty() && !matches!(id, "." | "..")
}

/// A start or end of a Google event, as one point in time or one date.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Position {
    Date(jiff::civil::Date),
    Timed(Timestamp),
}

impl Position {
    fn parse(boundary: &Value) -> Result<Self> {
        if let Some(s) = boundary["date"].as_str() {
            return s.parse().map(Self::Date).map_err(|_| invalid_response());
        }
        let s = boundary["dateTime"].as_str().ok_or_else(invalid_response)?;
        if let Ok(t) = s.parse::<Timestamp>() {
            return Ok(Self::Timed(t));
        }
        let zone = boundary["timeZone"].as_str().ok_or_else(invalid_response)?;
        let local = s.parse::<DateTime>().map_err(|_| invalid_response())?;
        TimeZone::get(zone)
            .and_then(|tz| tz.to_timestamp(local))
            .map(Self::Timed)
            .map_err(|_| invalid_response())
    }
}

/// The start of an event and its length: days for an all-day event, else milliseconds.
fn span(event: &Value) -> Option<(Position, i64)> {
    let start = Position::parse(&event["start"]).ok()?;
    let length = match (start, Position::parse(&event["end"]).ok()?) {
        (Position::Date(s), Position::Date(e)) => i64::from((e - s).get_days()),
        (Position::Timed(s), Position::Timed(e)) => e.as_millisecond() - s.as_millisecond(),
        _ => return None,
    };
    Some((start, length))
}

/// The guest addresses of an event, lowercase. A guest's answer is not part of it: a guest can
/// answer one occurrence on its own.
fn guests(event: &Value) -> BTreeSet<String> {
    event["attendees"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a["email"].as_str())
        .filter(|email| !email.is_empty())
        .map(str::to_ascii_lowercase)
        .collect()
}

/// Whether `instance` still has the values of `master` that a write of it could overwrite: its
/// original start, the series length, title, place, notes and guests. A change from another
/// device makes it differ.
fn unchanged(instance: &Value, master: &Value) -> bool {
    let (Some((start, length)), Some((_, series_length))) = (span(instance), span(master)) else {
        return false;
    };
    Position::parse(&instance["originalStartTime"]).is_ok_and(|original| original == start)
        && length == series_length
        && ["summary", "location", "description"]
            .iter()
            .all(|field| instance[field] == master[field])
        && guests(instance) == guests(master)
}

pub(super) fn absent(s: StatusCode) -> bool {
    matches!(s, StatusCode::GONE | StatusCode::NOT_FOUND)
}

impl GoogleCalendar {
    /// Whether `instance` is an occurrence whose series is still at `etag` (its master read
    /// again, unless `master` is that read) and that no device changed on its own. Hyperbox shows
    /// an occurrence without an exception with its master's etag; Google may give the instance
    /// an etag of its own, and may keep the master's etag when one instance changes. One read,
    /// never a loop.
    pub(super) async fn series_at(
        &self,
        calendar: &str,
        instance: &Value,
        etag: &str,
        master: Option<&Value>,
    ) -> Result<bool> {
        let Some(series) = instance["recurringEventId"].as_str().filter(|s| good_id(s)) else {
            return Ok(false);
        };
        if instance["etag"].as_str().is_none_or(|tag| !strong_tag(tag)) {
            return Ok(false);
        }
        let read;
        let master = match master {
            Some(master) => Some(master),
            None => {
                read = self.action_event(calendar, series).await?;
                read.as_ref()
            }
        };
        Ok(master.is_some_and(|m| {
            m["id"] == series && m["etag"].as_str() == Some(etag) && unchanged(instance, m)
        }))
    }

    pub(super) async fn action_event(&self, calendar: &str, uid: &str) -> Result<Option<Value>> {
        let event = self.any_event(calendar, uid).await?;
        Ok(event.filter(|e| e["status"] != "cancelled"))
    }

    /// The event `uid` as Google keeps it, also a deleted (`cancelled`) one.
    pub(super) async fn any_event(&self, calendar: &str, uid: &str) -> Result<Option<Value>> {
        let url = self.url(&["calendars", calendar, "events", uid], &[])?;
        let reply = self
            .request(|| self.http.request(Method::GET, url.clone()), absent)
            .await?;
        if absent(reply.status) {
            return Ok(None);
        }
        let event: Value = super::json(&reply)?;
        if event_id(&event)? != uid {
            return Err(invalid_response());
        }
        Ok(Some(event))
    }

    /// `CalendarSource::respond`: the account's own answer on the event or occurrence `key`
    /// (its Google id is the uid, or `<uid>_<RECURRENCE-ID>`), on the copy Google has now. The
    /// PATCH sends the account's entry only (`attendeesOmitted`); a newer copy between the read
    /// and the PATCH is read again once.
    pub(super) async fn respond_to(
        &self,
        calendar: &RemoteCalendar,
        account: &str,
        key: &ItemKey,
        answer: Rsvp,
        notify: bool,
    ) -> Result<WriteResult> {
        let status = match answer {
            Rsvp::Yes => "accepted",
            Rsvp::Maybe => "tentative",
            Rsvp::No => "declined",
            Rsvp::Unanswered => return Err(Error::Invalid("Choose yes, maybe or no.".into())),
        };
        let id = match &key.recurrence_id {
            None => key.uid.clone(),
            Some(rid) => format!("{}_{rid}", key.uid),
        };
        if !good_id(&key.uid) {
            return Err(Error::Invalid(
                "Refresh this event before you answer.".into(),
            ));
        }
        for _ in 0..2 {
            let Some(current) = self.action_event(&calendar.id, &id).await? else {
                return Err(Error::NotFound(
                    "This event was deleted on another device.".into(),
                ));
            };
            let text = |path| current.pointer(path).and_then(Value::as_str).unwrap_or("");
            if manages_event(
                account,
                calendar.owned,
                current.pointer("/organizer/self") == Some(&Value::Bool(true)),
                text("/organizer/email"),
                text("/creator/email"),
            ) {
                return Err(Error::Rejected(
                    "This action is only available on your own invitation.".into(),
                ));
            }
            let me = (current["attendees"].as_array().into_iter().flatten())
                .find(|a| {
                    calendar.owned
                        && a["self"] == true
                        && a["email"].as_str().is_some_and(|email| !email.is_empty())
                })
                .ok_or_else(|| {
                    Error::Rejected("This account is not invited to this event.".into())
                })?;
            let tag = etag(&current)?.to_owned();
            let saved = if me["responseStatus"] == status {
                current.clone()
            } else {
                let body = json!({"attendeesOmitted":true,
                    "attendees":[{"email":me["email"],"responseStatus":status}]});
                let url = self.url(
                    &["calendars", &calendar.id, "events", &id],
                    &[("sendUpdates", if notify { "all" } else { "none" })],
                )?;
                let reply = self
                    .request(
                        || {
                            (self.http.request(Method::PATCH, url.clone()))
                                .header(header::IF_MATCH, tag.as_str())
                                .json(&body)
                        },
                        |s| s == StatusCode::PRECONDITION_FAILED,
                    )
                    .await?;
                if reply.status == StatusCode::PRECONDITION_FAILED {
                    continue;
                }
                let saved: Value = super::json(&reply)?;
                if event_id(&saved)? != id {
                    return Err(invalid_response());
                }
                saved
            };
            let saved = SavedEvent::from_response(&saved)?;
            let whole = key.recurrence_id.is_none();
            return Ok(WriteResult::Applied(Written {
                revision: whole.then(|| saved.etag.clone()),
                handle: key.uid.clone(),
                conference: saved.conference.filter(|_| whole),
                items: vec![(key.clone(), saved.etag)],
                raw: None,
            }));
        }
        Err(Error::Server {
            message:
                "Google Calendar changed this event while Hyperbox answered. Hyperbox tries again."
                    .into(),
            retry_after: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::unchanged;
    use serde_json::{Value, json};

    fn with_guests(id: &str, guests: Value) -> Value {
        let mut event = json!({"id":id,"summary":"Standup",
            "start":{"dateTime":"2026-11-02T09:00:00Z"},"end":{"dateTime":"2026-11-02T10:00:00Z"},
            "attendees":guests});
        if id == "slot" {
            event["originalStartTime"] = event["start"].clone();
        }
        event
    }

    #[test]
    fn guests_compare_by_address_set() {
        let master = with_guests(
            "master",
            json!([{"email":"a@example.com","responseStatus":"accepted"},
                   {"email":"z@example.com","responseStatus":"needsAction"}]),
        );
        let same = [
            // Another case, another order, a guest's own answer.
            json!([{"email":"Z@Example.com","responseStatus":"declined"},
                   {"email":"A@EXAMPLE.COM"}]),
            // A duplicate entry.
            json!([{"email":"a@example.com"},{"email":"z@example.com"},{"email":"a@example.com"}]),
        ];
        for guests in same {
            assert!(
                unchanged(&with_guests("slot", guests.clone()), &master),
                "{guests}"
            );
        }
        let other = [
            json!([{"email":"a@example.com"}]),
            json!([{"email":"a@example.com"},{"email":"z@example.com"},{"email":"b@example.com"}]),
            json!([{"email":"a@example.com"},{"email":"y@example.com"}]),
            Value::Null,
        ];
        for guests in other {
            assert!(
                !unchanged(&with_guests("slot", guests.clone()), &master),
                "{guests}"
            );
        }
    }
}
