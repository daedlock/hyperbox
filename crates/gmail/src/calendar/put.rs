//! Whole-object writes (contract v16, docs/adr/0016 D6). `put` diffs the object against the
//! stored copy and patches the master and each changed occurrence; `delete` deletes by
//! revision. Every write names the version it is based on (`If-Match`) and carries the
//! request id, so a replay after a lost answer finds its own result and sends nothing again.
//!
//! An occurrence is Google's instance `<series>_<RECURRENCE-ID>`. Hyperbox shows an occurrence
//! without an exception with its master's etag. When the instance has another etag, the
//! write goes only while the master is still at that etag and the instance still has the
//! master's start, length, title, place, notes and guests (`series_at`, HB-192); else the
//! result is a conflict with the server copy. Occurrences are written before the master, whose
//! etag they are checked against.
use super::actions::{absent, etag, good_id, strong_tag};
use super::wire::{Event, Read, SavedEvent};
use super::{GoogleCalendar, RemoteCalendar, invalid_response, item, json, manages_event};
use hyperbox_core::contract::calendar::{
    CalendarItem, CalendarObject, ConferenceKind, GuestStatus, ItemKey, ItemKind, Recurrence, When,
    WriteResult, Written,
};
use hyperbox_core::contract::{Error, Result};
use jiff::{Timestamp, ToSpan, civil::Date, civil::DateTime, tz::TimeZone};
use reqwest::{Method, StatusCode, header};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// A request id: 32 hex digits, or a UUID with its dashes.
fn valid_request_id(uid: &str) -> bool {
    let compact = uid.replace('-', "");
    compact.len() == 32
        && compact
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && (uid == compact
            || (uid.len() == 36 && [8, 13, 18, 23].iter().all(|&i| uid.as_bytes()[i] == b'-')))
}

/// Google's `start` and `end` of `when`.
fn bounds(when: &When) -> Result<(Value, Value)> {
    let invalid = || Error::Invalid("Choose a valid start and end for this event.".into());
    match when {
        When::Timed {
            start,
            end,
            timezone,
        } if start < end => {
            let time = |ms| -> Result<Value> {
                let instant = Timestamp::from_millisecond(ms).map_err(|_| invalid())?;
                let mut value = json!({"dateTime":instant.to_string()});
                if !timezone.is_empty() {
                    value["timeZone"] = json!(timezone);
                }
                Ok(value)
            };
            Ok((time(*start)?, time(*end)?))
        }
        When::AllDay { start, end } => {
            let first: Date = start.parse().map_err(|_| invalid())?;
            let until: Date = end.parse().map_err(|_| invalid())?;
            if first >= until {
                return Err(invalid());
            }
            Ok((
                json!({"date":first.to_string()}),
                json!({"date":until.to_string()}),
            ))
        }
        _ => Err(invalid()),
    }
}

// Keep RSVP, resource flags and guest metadata on every retained attendee. Organizer
// entries and entries without a usable address are never removed from the attendee array.
// `None`: the list does not change.
fn merged_guests(current: &Value, guests: &[String], removed: &[String]) -> Result<Option<Value>> {
    let mut desired = BTreeMap::new();
    for address in guests {
        let address = address.trim();
        if address.is_empty() {
            return Err(Error::Invalid("Enter a guest email address.".into()));
        }
        desired.insert(address.to_ascii_lowercase(), address);
    }
    if let Some(organizer) = current.pointer("/organizer/email").and_then(Value::as_str) {
        desired.remove(&organizer.to_ascii_lowercase());
    }
    let removals: BTreeSet<_> = removed
        .iter()
        .map(|email| email.to_ascii_lowercase())
        .collect();
    let mut kept = Vec::new();
    let mut changed = false;
    for attendee in current["attendees"].as_array().into_iter().flatten() {
        let address = attendee["email"].as_str().unwrap_or_default();
        let key = address.to_ascii_lowercase();
        let retained = desired.remove(&key).is_some();
        let organizer = attendee["organizer"] == true
            || current
                .pointer("/organizer/email")
                .and_then(Value::as_str)
                .is_some_and(|s| s.eq_ignore_ascii_case(address));
        if retained || organizer || address.is_empty() || !removals.contains(&key) {
            kept.push(attendee.clone());
        } else {
            changed = true;
        }
    }
    if !changed && desired.is_empty() {
        return Ok(None);
    }
    // A partial list would replace the full one and drop the guests Google left out.
    if current["attendeesOmitted"] == true {
        return Err(Error::Rejected(
                "Google sent only part of the guest list, so Hyperbox cannot change the guests of this event. Change them in Google Calendar."
                    .into(),
            ));
    }
    kept.extend(desired.into_values().map(|email| json!({"email":email})));
    Ok(Some(Value::Array(kept)))
}

/// The values of an event that a write changes.
#[derive(PartialEq)]
struct Values<'a> {
    title: &'a str,
    when: When,
    location: &'a str,
    notes: &'a str,
    /// Lowercase, without the organizer.
    guests: BTreeSet<String>,
    room: bool,
}

fn values(item: &CalendarItem) -> Values<'_> {
    let details = &item.event.details;
    Values {
        title: &item.event.title,
        when: item.event.when.clone(),
        location: &details.location,
        notes: &details.notes,
        guests: guests(item),
        room: details.conference.is_some(),
    }
}

fn guests(item: &CalendarItem) -> BTreeSet<String> {
    (item.event.details.guests.iter())
        .filter(|g| g.status != GuestStatus::Organizer)
        .map(|g| g.email.trim().to_ascii_lowercase())
        .filter(|g| !g.is_empty())
        .collect()
}

/// The master's values at the occurrence `rid`, as Hyperbox showed it before it had a row.
fn occurrence<'a>(master: &'a CalendarItem, rid: &str) -> Result<Values<'a>> {
    let mut shown = values(master);
    shown.when = occurrence_when(&master.event.when, rid)?;
    Ok(shown)
}

/// The occurrence `rid` (a `YYYYMMDD` date for an all-day series, else UTC
/// `YYYYMMDDTHHMMSSZ`) with the master's length.
fn occurrence_when(master: &When, rid: &str) -> Result<When> {
    let invalid = || Error::Invalid("Refresh this event before you change it.".into());
    match master {
        When::Timed {
            start,
            end,
            timezone,
        } if rid.len() == 16 => {
            let at = DateTime::strptime("%Y%m%dT%H%M%SZ", rid)
                .ok()
                .and_then(|t| t.to_zoned(TimeZone::UTC).ok())
                .ok_or_else(invalid)?
                .timestamp()
                .as_millisecond();
            Ok(When::Timed {
                start: at,
                end: (end.checked_sub(*start))
                    .and_then(|length| at.checked_add(length))
                    .ok_or_else(invalid)?,
                timezone: timezone.clone(),
            })
        }
        When::AllDay { start, end } if rid.len() == 8 => {
            let parse = |s: &str| s.parse::<Date>().map_err(|_| invalid());
            let days = (parse(end)? - parse(start)?).get_days();
            let first = Date::strptime("%Y%m%d", rid).map_err(|_| invalid())?;
            let last = first.checked_add(days.days()).map_err(|_| invalid())?;
            Ok(When::AllDay {
                start: first.to_string(),
                end: last.to_string(),
            })
        }
        _ => Err(invalid()),
    }
}

/// Google's `recurrence[]` lines of a series.
fn lines(rules: &Recurrence, all_day: bool) -> Vec<String> {
    let Recurrence::Rule {
        rrule,
        rdate,
        exdate,
    } = rules;
    let dates = |name: &str, keys: &[String]| -> Vec<String> {
        keys.iter()
            .map(|key| match all_day {
                true => format!("{name};VALUE=DATE:{key}"),
                false => format!("{name}:{key}"),
            })
            .collect()
    };
    (rrule.iter().map(|r| format!("RRULE:{r}")))
        .chain(dates("RDATE", rdate))
        .chain(dates("EXDATE", exdate))
        .collect()
}

fn rules(item: &CalendarItem) -> Option<&Recurrence> {
    match &item.kind {
        ItemKind::Master { recurrence } => Some(recurrence),
        _ => None,
    }
}

/// A Google event id: base32hex (`0-9`, `a-v`), 5 to 1024 characters.
fn google_id(id: &str) -> bool {
    (5..=1024).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'v').contains(&b))
}

fn text_or_null(text: &str) -> Value {
    match text.trim() {
        "" => Value::Null,
        text => json!(text),
    }
}

/// The private property that names the request of an edit, so a retry finds its own earlier
/// send. It is written as `hyperboxEditId`; an event edited before the rename from Hushbox
/// (2026-11-28) has `hushboxEditId`, which a retry of an action queued then must find too.
const EDIT_ID: [&str; 2] = ["hyperboxEditId", "hushboxEditId"];
/// The same for a create: `hyperboxCreateId`, or `hushboxCreateId` before the rename.
const CREATE_ID: [&str; 2] = ["hyperboxCreateId", "hushboxCreateId"];

/// Whether one of the private properties `names` of `event` is `request`.
fn sent_by(event: &Value, names: [&str; 2], request: &str) -> bool {
    let private = event.pointer("/extendedProperties/private");
    names
        .iter()
        .any(|name| private.and_then(|p| p.get(name)).and_then(Value::as_str) == Some(request))
}

fn has_meet(event: &Value) -> bool {
    event["hangoutLink"].as_str().is_some_and(|s| !s.is_empty())
        || event
            .pointer("/conferenceData/conferenceSolution/key/type")
            .and_then(Value::as_str)
            == Some("hangoutsMeet")
}

fn gone() -> Error {
    Error::NotFound("This event was deleted on another device.".into())
}

/// One resource change, and whether the provider had a newer version.
enum Sent {
    /// Done; the resource's new etag when it still exists.
    Done(Option<String>),
    Stale,
}

/// What a put changes on one occurrence.
enum Change<'a> {
    Patch {
        after: &'a CalendarItem,
        before: Values<'a>,
    },
    Delete,
}

/// The fields of a PATCH from `before` to `after` over the server's `current`: `None` when
/// nothing changes. A cleared place or note is sent as null.
struct Patch {
    body: Value,
    notify: bool,
    meet: bool,
}

struct Writer<'a> {
    client: &'a GoogleCalendar,
    calendar: &'a RemoteCalendar,
    account: &'a str,
    request: &'a str,
}

impl Writer<'_> {
    fn organizer(&self, event: &Value) -> bool {
        let text = |path| event.pointer(path).and_then(Value::as_str).unwrap_or("");
        manages_event(
            self.account,
            self.calendar.owned,
            event.pointer("/organizer/self") == Some(&Value::Bool(true)),
            text("/organizer/email"),
            text("/creator/email"),
        )
    }

    fn patch(
        &self,
        after: &CalendarItem,
        before: &Values<'_>,
        current: &Value,
        recurrence: Option<Vec<String>>,
    ) -> Result<Option<Patch>> {
        let now = values(after);
        let mut body = Map::new();
        if now.title != before.title {
            let title = now.title.trim();
            if title.is_empty() {
                return Err(Error::Invalid("Enter an event title.".into()));
            }
            body.insert("summary".into(), json!(title));
        }
        if now.when != before.when {
            let (start, end) = bounds(&now.when)?;
            body.insert("start".into(), start);
            body.insert("end".into(), end);
        }
        if now.location != before.location {
            body.insert("location".into(), text_or_null(now.location));
        }
        if now.notes != before.notes {
            body.insert("description".into(), text_or_null(now.notes));
        }
        if let Some(lines) = recurrence {
            body.insert("recurrence".into(), json!(lines));
        }
        let changed_guests = now.guests != before.guests;
        if changed_guests {
            let list: Vec<String> = now.guests.iter().cloned().collect();
            let removed: Vec<String> = before.guests.difference(&now.guests).cloned().collect();
            if let Some(attendees) = merged_guests(current, &list, &removed)? {
                body.insert("attendees".into(), attendees);
            }
        }
        let meet = now.room && !before.room && !has_meet(current);
        if meet {
            let conference = &current["conferenceData"];
            let status = conference
                .pointer("/createRequest/status/statusCode")
                .and_then(Value::as_str);
            if !conference.is_null() && status != Some("failure") {
                return Err(Error::Rejected(
                    "This event already has a different conference.".into(),
                ));
            }
            body.insert(
                "conferenceData".into(),
                json!({"createRequest":{"requestId":self.request,"conferenceSolutionKey":{"type":"hangoutsMeet"}}}),
            );
        }
        if body.is_empty() {
            return Ok(None);
        }
        body.insert(
            "extendedProperties".into(),
            json!({"private":{"hyperboxEditId":self.request}}),
        );
        let notify = changed_guests
            || current["attendees"]
                .as_array()
                .is_some_and(|a| !a.is_empty());
        Ok(Some(Patch {
            body: Value::Object(body),
            notify,
            meet,
        }))
    }

    /// A PATCH (`Some`) or a DELETE of the event `id` at `tag`. A 412 is `Stale`; a DELETE of
    /// an event already gone is done.
    async fn send(&self, id: &str, tag: &str, patch: Option<Patch>, notify: bool) -> Result<Sent> {
        let notify = patch.as_ref().map_or(notify, |p| p.notify);
        let mut query = vec![("sendUpdates", if notify { "all" } else { "none" })];
        if patch.as_ref().is_some_and(|p| p.meet) {
            query.push(("conferenceDataVersion", "1"));
        }
        let url = self
            .client
            .url(&["calendars", &self.calendar.id, "events", id], &query)?;
        let reply = self
            .client
            .request(
                || {
                    let request = match &patch {
                        None => self.client.http.request(Method::DELETE, url.clone()),
                        Some(p) => self
                            .client
                            .http
                            .request(Method::PATCH, url.clone())
                            .json(&p.body),
                    };
                    request.header(header::IF_MATCH, tag)
                },
                |s| s == StatusCode::PRECONDITION_FAILED || patch.is_none() && absent(s),
            )
            .await?;
        if reply.status == StatusCode::PRECONDITION_FAILED {
            return Ok(Sent::Stale);
        }
        if patch.is_none() {
            return Ok(Sent::Done(None));
        }
        let saved: Value = json(&reply)?;
        if saved["id"].as_str() != Some(id) {
            return Err(invalid_response());
        }
        Ok(Sent::Done(Some(etag(&saved)?.to_owned())))
    }

    /// One occurrence `id` of the series `series` (when Hyperbox has its master), shown at
    /// `expected`.
    async fn occurrence(
        &self,
        series: Option<&str>,
        id: &str,
        expected: &str,
        change: Change<'_>,
    ) -> Result<Sent> {
        let Some(current) = self.client.action_event(&self.calendar.id, id).await? else {
            return match change {
                // Gone already: the delete of an earlier send, whose answer was lost.
                Change::Delete => Ok(Sent::Done(None)),
                Change::Patch { .. } => Err(gone()),
            };
        };
        if series.is_some_and(|s| current["recurringEventId"].as_str() != Some(s)) {
            return Err(invalid_response());
        }
        if !self.organizer(&current) {
            return Err(Error::Rejected(
                "Only the organizer can change this event.".into(),
            ));
        }
        let tag = etag(&current)?.to_owned();
        let patch = match &change {
            Change::Patch { after, before } => self.patch(after, before, &current, None)?,
            Change::Delete => None,
        };
        if matches!(change, Change::Patch { .. }) && patch.is_none() {
            return Ok(Sent::Done(Some(tag)));
        }
        if tag != expected {
            if sent_by(&current, EDIT_ID, self.request) {
                return Ok(Sent::Done(Some(tag)));
            }
            if !(self.client)
                .series_at(&self.calendar.id, &current, expected, None)
                .await?
            {
                return Ok(Sent::Stale);
            }
        }
        self.send(id, &tag, patch, true).await
    }

    /// The master `after` over the stored `before`. `occurrences`: this put changed
    /// occurrences first, which can give the master a new etag of Google's own.
    async fn master(
        &self,
        handle: &str,
        before: &CalendarItem,
        revision: &str,
        after: &CalendarItem,
        recurrence: Option<Vec<String>>,
        occurrences: bool,
    ) -> Result<Option<Sent>> {
        let Some(current) = self.client.action_event(&self.calendar.id, handle).await? else {
            return Err(gone());
        };
        if !self.organizer(&current) {
            return Err(Error::Rejected(
                "Only the organizer can edit this event.".into(),
            ));
        }
        let tag = etag(&current)?.to_owned();
        let Some(patch) = self.patch(after, &values(before), &current, recurrence)? else {
            return Ok(None);
        };
        if tag != revision {
            if sent_by(&current, EDIT_ID, self.request) {
                return Ok(Some(Sent::Done(Some(tag))));
            }
            if !(occurrences && self.same_master(&current, before)) {
                return Ok(Some(Sent::Stale));
            }
        }
        self.send(handle, &tag, Some(patch), true).await.map(Some)
    }

    /// Whether the server's master still has the stored master's values.
    fn same_master(&self, current: &Value, stored: &CalendarItem) -> bool {
        let Ok(event) = Event::deserialize(current) else {
            return false;
        };
        let Ok(Read::Live(event, recurrence)) = event.read(self.calendar) else {
            return false;
        };
        item(*event, &recurrence)
            .is_some_and(|read| values(&read) == values(stored) && rules(&read) == rules(stored))
    }

    async fn create(&self, object: &CalendarObject) -> Result<WriteResult> {
        let master = object
            .master
            .as_ref()
            .filter(|m| matches!(m.kind, ItemKind::Single | ItemKind::Master { .. }))
            .filter(|m| !m.event.details.cancelled)
            .ok_or_else(|| Error::Invalid("Choose a time for this event.".into()))?;
        let id = object.uid.replace('-', "");
        if !google_id(&id) {
            return Err(Error::Invalid("Invalid event identifier.".into()));
        }
        let title = master.event.title.trim();
        if title.is_empty() {
            return Err(Error::Invalid("Enter an event title.".into()));
        }
        let (start, end) = bounds(&master.event.when)?;
        let mut body = json!({"id":id,"summary":title,"start":start,"end":end,
            "extendedProperties":{"private":{"hyperboxCreateId":self.request}}});
        let shown = values(master);
        for (field, text) in [("location", shown.location), ("description", shown.notes)] {
            if !text.trim().is_empty() {
                body[field] = json!(text.trim());
            }
        }
        if let Some(rules) = rules(master) {
            let all_day = matches!(master.event.when, When::AllDay { .. });
            body["recurrence"] = json!(lines(rules, all_day));
        }
        let invited = !shown.guests.is_empty();
        if invited {
            body["attendees"] = shown.guests.iter().map(|g| json!({"email":g})).collect();
        }
        let meet = (master.event.details.conference.as_ref())
            .is_some_and(|c| c.kind == ConferenceKind::Meet);
        if meet {
            body["conferenceData"] = json!({"createRequest":{"requestId":self.request,"conferenceSolutionKey":{"type":"hangoutsMeet"}}});
        }
        let mut query = vec![("sendUpdates", if invited { "all" } else { "none" })];
        if meet {
            query.push(("conferenceDataVersion", "1"));
        }
        let url = (self.client).url(&["calendars", &self.calendar.id, "events"], &query)?;
        let reply = self
            .client
            .request(
                || {
                    self.client
                        .http
                        .request(Method::POST, url.clone())
                        .json(&body)
                },
                |s| s == StatusCode::CONFLICT,
            )
            .await?;
        let saved: Value = if reply.status == StatusCode::CONFLICT {
            // The id is taken: by this create's earlier send whose answer was lost, or not.
            let own = |e: &Value| sent_by(e, CREATE_ID, self.request);
            match self.client.any_event(&self.calendar.id, &id).await? {
                Some(event) if event["status"] == "cancelled" => {
                    self.restore(&id, &event, body, &query).await?
                }
                Some(event) if own(&event) => event,
                _ => {
                    return Err(Error::Rejected("This event identifier is already in use. Check Google Calendar before making another event.".into()));
                }
            }
        } else {
            json(&reply)?
        };
        if saved["id"].as_str() != Some(&id) {
            return Err(invalid_response());
        }
        let made = SavedEvent::from_response(&saved)?;
        let mut stored = CalendarObject {
            uid: object.uid.clone(),
            revision: Some(made.etag.clone()),
            handle: id.clone(),
            raw: None,
            master: object.master.clone(),
            overrides: Vec::new(),
        };
        if let Some(master) = &mut stored.master {
            master.instance = Some(id.clone());
        }
        if object.overrides.is_empty() {
            return Ok(WriteResult::Applied(Written {
                revision: Some(made.etag.clone()),
                handle: id,
                conference: made.conference,
                items: vec![(master.key.clone(), made.etag)],
                raw: None,
            }));
        }
        // The exceptions a split moves to the new series.
        let object = CalendarObject {
            handle: id,
            master: stored.master.clone(),
            ..object.clone()
        };
        self.update(&object, &stored).await
    }

    /// "Keep mine" over a delete on another device (contract v16c): Google keeps the id of a
    /// deleted event, so the event comes back as `confirmed` with the person's values.
    async fn restore(
        &self,
        id: &str,
        deleted: &Value,
        mut body: Value,
        query: &[(&str, &str)],
    ) -> Result<Value> {
        if let Some(fields) = body.as_object_mut() {
            fields.remove("id");
        }
        body["status"] = json!("confirmed");
        let tag = deleted["etag"].as_str().filter(|t| strong_tag(t));
        let url = (self.client).url(&["calendars", &self.calendar.id, "events", id], query)?;
        let reply = self
            .client
            .request(
                || {
                    let request =
                        (self.client.http.request(Method::PATCH, url.clone())).json(&body);
                    match tag {
                        Some(tag) => request.header(header::IF_MATCH, tag),
                        None => request,
                    }
                },
                |s| s == StatusCode::PRECONDITION_FAILED || absent(s),
            )
            .await?;
        if reply.status == StatusCode::PRECONDITION_FAILED || absent(reply.status) {
            return Err(Error::Rejected(
                "Google Calendar could not add this event again. Make a new event.".into(),
            ));
        }
        json(&reply)
    }

    async fn update(
        &self,
        object: &CalendarObject,
        previous: &CalendarObject,
    ) -> Result<WriteResult> {
        if object.uid != previous.uid || object.handle != previous.handle {
            return Err(Error::Invalid(
                "Refresh this event before you change it.".into(),
            ));
        }
        let series = previous.handle.as_str();
        if !good_id(series) {
            return Err(Error::Invalid(
                "Refresh this event before you change it.".into(),
            ));
        }
        // A series master or a single event: written at the object's revision. A master that
        // is a server instance (a series known by its occurrences) is one occurrence.
        let whole =
            |m: &&CalendarItem| matches!(m.kind, ItemKind::Single | ItemKind::Master { .. });
        let master_before = previous.master.as_ref().filter(whole);
        let master_after = object.master.as_ref().filter(whole);
        let revision = match master_before {
            Some(_) => Some(
                previous
                    .revision
                    .as_deref()
                    .filter(|r| strong_tag(r))
                    .ok_or_else(|| {
                        Error::Invalid("Refresh this event before editing it.".into())
                    })?,
            ),
            None => None,
        };
        if master_before.is_some() != master_after.is_some()
            || master_after.is_some_and(|m| m.event.details.cancelled)
        {
            return Err(Error::Invalid(
                "Delete the whole event, or change one of its occurrences.".into(),
            ));
        }
        // An EXDATE added to rules that are otherwise the same deletes that occurrence; other
        // rule changes (an UNTIL) are a master write, and Google drops the occurrences the new
        // rules no longer have.
        let (recurrence, excluded) = match (master_before, master_after) {
            (Some(before), Some(after)) => match (rules(before), rules(after)) {
                (
                    Some(Recurrence::Rule {
                        rrule: r0,
                        rdate: d0,
                        exdate: x0,
                    }),
                    Some(Recurrence::Rule {
                        rrule: r1,
                        rdate: d1,
                        exdate: x1,
                    }),
                ) if r0 == r1 && d0 == d1 && x0.iter().all(|x| x1.contains(x)) => {
                    let added: BTreeSet<&str> = (x1.iter())
                        .filter(|x| !x0.contains(x))
                        .map(String::as_str)
                        .collect();
                    (None, added)
                }
                (b, a) if b == a => (None, BTreeSet::new()),
                (_, a) => {
                    let all_day = matches!(after.event.when, When::AllDay { .. });
                    let lines = a.map(|a| lines(a, all_day)).unwrap_or_default();
                    (Some(lines), BTreeSet::new())
                }
            },
            _ => (None, BTreeSet::new()),
        };
        let key = |i: &CalendarItem| i.key.recurrence_id.clone().unwrap_or_default();
        let others = |o: &CalendarObject| -> BTreeMap<String, CalendarItem> {
            (o.master.iter().filter(|m| !whole(m)))
                .chain(&o.overrides)
                .map(|i| (key(i), i.clone()))
                .collect()
        };
        let (before, after) = (others(previous), others(object));
        let mut changes: BTreeMap<String, (String, String, Option<&CalendarItem>)> =
            BTreeMap::new();
        // The occurrence `rid`: its instance id and the etag Hyperbox showed it with.
        let target = |rid: &str, row: Option<&CalendarItem>| -> Result<(String, String)> {
            let own = row.and_then(|r| r.instance.clone());
            let id = match (own, master_before) {
                (Some(id), _) => id,
                (None, Some(master)) => {
                    occurrence_when(&master.event.when, rid)?;
                    format!("{series}_{rid}")
                }
                (None, None) => {
                    return Err(Error::Invalid(
                        "Refresh this event before you change it.".into(),
                    ));
                }
            };
            let shown = match row {
                Some(row) if !row.event.details.etag.is_empty() => row.event.details.etag.clone(),
                _ => revision.unwrap_or_default().to_owned(),
            };
            Ok((id, shown))
        };
        for (rid, now) in &after {
            let was = before.get(rid);
            if was == Some(now) {
                continue;
            }
            let row = was.or(Some(now).filter(|n| n.instance.is_some()));
            let (id, shown) = target(rid, row)?;
            changes.insert(rid.clone(), (id, shown, Some(now)));
        }
        for (rid, was) in &before {
            if !after.contains_key(rid) && recurrence.is_none() {
                let (id, shown) = target(rid, Some(was))?;
                changes.insert(rid.clone(), (id, shown, None));
            }
        }
        for rid in excluded {
            if !changes.contains_key(rid) {
                let (id, shown) = target(rid, before.get(rid))?;
                changes.insert(rid.to_owned(), (id, shown, None));
            }
        }
        let mut items = Vec::new();
        for (rid, (id, shown, now)) in &changes {
            let change = match now {
                Some(now) if !now.event.details.cancelled => Change::Patch {
                    after: now,
                    before: match (before.get(rid), master_before) {
                        (Some(was), _) => values(was),
                        (None, Some(master)) => occurrence(master, rid)?,
                        (None, None) => return Err(invalid_response()),
                    },
                },
                _ => Change::Delete,
            };
            let of = master_before.map(|_| series);
            match self.occurrence(of, id, shown, change).await? {
                Sent::Stale => return self.conflict(series).await,
                Sent::Done(Some(tag)) => {
                    if let Some(now) = now {
                        items.push((now.key.clone(), tag));
                    }
                }
                Sent::Done(None) => {}
            }
        }
        let mut written = false;
        if let (Some(before), Some(after), Some(revision)) = (master_before, master_after, revision)
            && (before != after || recurrence.is_some())
        {
            let occurrences = !changes.is_empty();
            match (self.master(series, before, revision, after, recurrence, occurrences)).await? {
                Some(Sent::Stale) => return self.conflict(series).await,
                Some(Sent::Done(tag)) => {
                    let tag = tag.ok_or_else(invalid_response)?;
                    items.push((after.key.clone(), tag));
                    written = true;
                }
                None => {}
            }
        }
        let (revision, conference) = match master_after {
            // The master's version and room after the write, also when only occurrences changed.
            Some(_) if written || !changes.is_empty() => {
                let read = (self.client.action_event(&self.calendar.id, series).await?)
                    .ok_or_else(gone)?;
                let saved = SavedEvent::from_response(&read)?;
                (Some(saved.etag), saved.conference)
            }
            Some(after) => (
                previous.revision.clone(),
                after.event.details.conference.clone(),
            ),
            None => (previous.revision.clone(), None),
        };
        Ok(WriteResult::Applied(Written {
            revision,
            handle: series.to_owned(),
            conference,
            items,
            raw: None,
        }))
    }

    async fn conflict(&self, handle: &str) -> Result<WriteResult> {
        match self.client.server_object(self.calendar, handle).await? {
            Some(copy) => Ok(WriteResult::Conflict(Box::new(copy))),
            None => Err(gone()),
        }
    }
}

impl GoogleCalendar {
    /// `CalendarSource::put` on `calendar` for the account `account`.
    pub(super) async fn put_object(
        &self,
        calendar: &RemoteCalendar,
        account: &str,
        object: &CalendarObject,
        previous: Option<&CalendarObject>,
        request: &str,
    ) -> Result<WriteResult> {
        if !valid_request_id(request) {
            return Err(Error::Invalid("Invalid edit identifier.".into()));
        }
        let writer = Writer {
            client: self,
            calendar,
            account,
            request,
        };
        match previous {
            None => writer.create(object).await,
            Some(previous) => writer.update(object, previous).await,
        }
    }

    /// `CalendarSource::delete`: the organizer deletes the event for every guest; a guest
    /// removes it from their own calendar and tells nobody.
    pub(super) async fn delete_object(
        &self,
        calendar: &RemoteCalendar,
        account: &str,
        uid: &str,
        revision: &str,
    ) -> Result<WriteResult> {
        if !good_id(uid) || !strong_tag(revision) {
            return Err(Error::Invalid(
                "Refresh this event before you delete it.".into(),
            ));
        }
        let writer = Writer {
            client: self,
            calendar,
            account,
            request: "",
        };
        let Some(current) = self.action_event(&calendar.id, uid).await? else {
            return Err(gone());
        };
        let notify = if writer.organizer(&current) {
            true
        } else if (current["attendees"].as_array().into_iter().flatten())
            .any(|a| calendar.owned && a["self"] == true)
        {
            false
        } else {
            return Err(Error::Rejected(
                "Only the organizer can delete this event.".into(),
            ));
        };
        if etag(&current)? != revision {
            return writer.conflict(uid).await;
        }
        match writer.send(uid, revision, None, notify).await? {
            Sent::Stale => writer.conflict(uid).await,
            Sent::Done(_) => Ok(WriteResult::Applied(Written {
                revision: None,
                handle: uid.to_owned(),
                conference: None,
                items: Vec::new(),
                raw: None,
            })),
        }
    }

    /// The server's copy of the object `handle`: the event, and for a series its exceptions,
    /// with its cancelled occurrences as EXDATE. `None` when it is gone.
    async fn server_object(
        &self,
        calendar: &RemoteCalendar,
        handle: &str,
    ) -> Result<Option<CalendarObject>> {
        let Some(read) = self.action_event(&calendar.id, handle).await? else {
            return Ok(None);
        };
        let revision = etag(&read)?.to_owned();
        let event = Event::deserialize(&read).map_err(|_| invalid_response())?;
        let Read::Live(event, recurrence) = event.read(calendar)? else {
            return Ok(None);
        };
        let mut master = item(*event, &recurrence).ok_or_else(invalid_response)?;
        let mut overrides = Vec::new();
        if !recurrence.is_empty() {
            let ical = read["iCalUID"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or_else(invalid_response)?;
            let url = self.url(
                &["calendars", &calendar.id, "events"],
                &[
                    ("iCalUID", ical),
                    ("singleEvents", "false"),
                    ("showDeleted", "true"),
                    ("maxResults", "250"),
                ],
            )?;
            let first = self.page::<Event>(url.clone()).await?;
            let mut removed = Vec::new();
            self.collect_pages("calendar#events", &url, first, |event| {
                match event.read(calendar)? {
                    Read::Cancelled(ItemKey {
                        uid,
                        recurrence_id: Some(rid),
                    }) if uid == handle => removed.push(rid),
                    Read::Live(event, lines) if event.details.series_id == handle => {
                        overrides.extend(item(*event, &lines));
                    }
                    _ => {}
                }
                Ok(())
            })
            .await?;
            if let ItemKind::Master {
                recurrence: Recurrence::Rule { exdate, .. },
            } = &mut master.kind
            {
                for rid in removed {
                    if !exdate.contains(&rid) {
                        exdate.push(rid);
                    }
                }
                exdate.sort();
            }
            overrides.sort_by(|a, b| a.key.recurrence_id.cmp(&b.key.recurrence_id));
        }
        Ok(Some(CalendarObject {
            uid: master.key.uid.clone(),
            revision: Some(revision),
            handle: handle.to_owned(),
            raw: None,
            master: Some(master),
            overrides,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An event that Hushbox changed or made before the rename carries the old key: the retry
    /// of that request finds it under either key, and only its own request.
    #[test]
    fn a_request_is_found_under_the_old_key_too() {
        let event = |key: &str| -> Value {
            serde_json::from_str(&format!(
                r#"{{"extendedProperties":{{"private":{{"{key}":"r1"}}}}}}"#
            ))
            .unwrap()
        };
        assert!(sent_by(&event("hyperboxEditId"), EDIT_ID, "r1"));
        assert!(sent_by(&event("hushboxEditId"), EDIT_ID, "r1"));
        assert!(sent_by(&event("hushboxCreateId"), CREATE_ID, "r1"));
        assert!(!sent_by(&event("hushboxEditId"), EDIT_ID, "r2"));
        assert!(!sent_by(&event("hushboxCreateId"), EDIT_ID, "r1"));
        assert!(!sent_by(&Value::Null, CREATE_ID, "r1"));
    }

    #[test]
    fn an_occurrence_keeps_its_master_length_in_both_time_domains() {
        let timed = When::Timed {
            start: 0,
            end: 900_000,
            timezone: "Europe/Berlin".into(),
        };
        assert_eq!(
            occurrence_when(&timed, "20261123T080000Z").unwrap(),
            When::Timed {
                start: 1_795_420_800_000,
                end: 1_795_421_700_000,
                timezone: "Europe/Berlin".into(),
            }
        );
        let days = When::AllDay {
            start: "2026-01-01".into(),
            end: "2026-01-03".into(),
        };
        assert_eq!(
            occurrence_when(&days, "20261130").unwrap(),
            When::AllDay {
                start: "2026-11-30".into(),
                end: "2026-12-02".into(),
            }
        );
        // A key of the other time domain, or no key at all.
        for rid in ["20261130", "2026", "20261123T080000", "2026112xT080000Z"] {
            assert!(occurrence_when(&timed, rid).is_err(), "{rid}");
        }
        assert!(occurrence_when(&days, "20261123T080000Z").is_err());
    }

    /// Stored rows are not trusted: no value of them makes a write panic.
    #[test]
    fn hostile_rows_never_panic() {
        let edges = [i64::MIN, i64::MIN + 1, -1, 0, 1, i64::MAX - 1, i64::MAX];
        let keys = [
            "20261123T080000Z",
            "99991231T235959Z",
            "00000101T000000Z",
            "20261130",
        ];
        for start in edges {
            for end in edges {
                let when = When::Timed {
                    start,
                    end,
                    timezone: "Nowhere/Zone".into(),
                };
                for rid in keys {
                    let _ = occurrence_when(&when, rid);
                }
                let _ = bounds(&when);
            }
        }
        for (start, end) in [
            ("2026-01-01", "9999-12-31"),
            ("-009999-01-01", "9999-12-31"),
            ("x", ""),
        ] {
            let when = When::AllDay {
                start: start.into(),
                end: end.into(),
            };
            for rid in ["99991231", "00010101", "2026113", "20261130"] {
                let _ = occurrence_when(&when, rid);
            }
            let _ = bounds(&when);
        }
        let rules = Recurrence::Rule {
            rrule: vec!["FREQ=DAILY\r\nX:".into()],
            rdate: vec![String::new()],
            exdate: vec!["x".repeat(10_000)],
        };
        assert_eq!(lines(&rules, true).len(), 3);
        assert!(
            !google_id("ab-cd")
                && !google_id("wxyz0")
                && google_id("0123456789abcdefghijklmnopqrstuv")
        );
    }
}
