//! The subset of the Google Calendar wire format needed for the week and event details.
use super::{RemoteCalendar, invalid_response};
use hyperbox_core::{
    contract::Result,
    contract::calendar::{
        ConferenceKind, ConferenceState, Details, Guest, GuestStatus, ItemKey, Occurrence,
        RemoteEvent, Role, RoomState, Rsvp, When,
    },
};
use jiff::{
    Timestamp,
    civil::{Date, DateTime},
    tz::TimeZone,
};
use reqwest::Url;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(
    rename_all = "camelCase",
    bound(deserialize = "T: serde::Deserialize<'de>")
)]
pub(super) struct Page<T> {
    pub kind: String,
    pub etag: Option<String>,
    #[serde(default)]
    pub items: Vec<T>,
    #[serde(default)]
    pub next_page_token: String,
    pub next_sync_token: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct CalendarEntry {
    pub id: String,
    pub summary: String,
    pub summary_override: String,
    pub primary: bool,
    pub time_zone: String,
    pub access_role: String,
    pub background_color: String,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Event {
    etag: String,
    recurring_event_id: String,
    original_start_time: Boundary,
    html_link: String,
    id: String,
    status: String,
    visibility: String,
    summary: String,
    start: Boundary,
    end: Boundary,
    creator: Person,
    organizer: Person,
    attendees: Vec<Person>,
    location: String,
    description: String,
    hangout_link: String,
    conference_data: Conference,
    /// A series master's RRULE, RDATE and EXDATE lines.
    recurrence: Vec<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Boundary {
    date: String,
    date_time: String,
    time_zone: String,
}

impl Boundary {
    fn instant(&self, calendar_timezone: &str) -> Result<i64> {
        // Google can omit the offset when a timeZone is present.
        let instant = match self.date_time.parse::<Timestamp>() {
            Ok(instant) => instant,
            Err(_) => {
                let local: DateTime = self.date_time.parse().map_err(|_| invalid_response())?;
                TimeZone::get(self.zone(calendar_timezone))
                    .and_then(|zone| zone.to_timestamp(local))
                    .map_err(|_| invalid_response())?
            }
        };
        Ok(instant.as_millisecond())
    }

    /// An occurrence's original start: its instant (UTC midnight for a date) and its
    /// RECURRENCE-ID, a date when the original start is all-day, else a UTC date-time.
    fn original(&self, calendar_timezone: &str) -> Result<Option<(i64, String)>> {
        if !self.date.is_empty() {
            let date: Date = self.date.parse().map_err(|_| invalid_response())?;
            let start = TimeZone::UTC
                .to_timestamp(date.at(0, 0, 0, 0))
                .map_err(|_| invalid_response())?;
            Ok(Some((
                start.as_millisecond(),
                date.strftime("%Y%m%d").to_string(),
            )))
        } else if !self.date_time.is_empty() {
            let start = self.instant(calendar_timezone)?;
            let id = Timestamp::from_millisecond(start)
                .map_err(|_| invalid_response())?
                .strftime("%Y%m%dT%H%M%SZ")
                .to_string();
            Ok(Some((start, id)))
        } else {
            Ok(None)
        }
    }

    fn zone<'a>(&'a self, calendar_timezone: &'a str) -> &'a str {
        if self.time_zone.is_empty() {
            calendar_timezone
        } else {
            &self.time_zone
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Person {
    email: String,
    display_name: String,
    response_status: String,
    organizer: bool,
    #[serde(rename = "self")]
    calendar_self: bool,
}

impl Person {
    fn is_user(&self, calendar: &RemoteCalendar) -> bool {
        (calendar.owned && self.calendar_self)
            || (!self.email.is_empty()
                && self.email.eq_ignore_ascii_case(&calendar.account_address))
    }

    fn response(&self) -> Rsvp {
        match self.response_status.as_str() {
            "accepted" => Rsvp::Yes,
            "tentative" => Rsvp::Maybe,
            "declined" => Rsvp::No,
            _ => Rsvp::Unanswered,
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Conference {
    create_request: Option<ConferenceRequest>,
    entry_points: Vec<EntryPoint>,
    conference_solution: Option<Solution>,
}

#[derive(Deserialize)]
struct Solution {
    key: Option<SolutionKey>,
}

#[derive(Deserialize)]
struct SolutionKey {
    #[serde(rename = "type")]
    kind: String,
}

impl Conference {
    /// The event's video room: the first safe video link, else the state of the Meet room
    /// Google is making. A room Google makes on request is Meet; an add-on's room (Zoom) or a
    /// link of an older event without a solution key is another service's.
    pub(super) fn state(self, hangout_link: String) -> Option<ConferenceState> {
        let status = self
            .create_request
            .and_then(|r| r.status)
            .map(|s| s.status_code);
        let meet = status.is_some()
            || self
                .conference_solution
                .and_then(|s| s.key)
                .is_some_and(|k| k.kind == "hangoutsMeet")
            || !hangout_link.is_empty();
        let url = self
            .entry_points
            .into_iter()
            .filter(|point| point.entry_point_type == "video")
            .map(|point| point.uri)
            .chain(std::iter::once(hangout_link))
            .find(|url| safe_video_url(url));
        let state = match (url, status.as_deref()) {
            (Some(url), _) => RoomState::Ready(url),
            (None, Some("pending")) => RoomState::Pending,
            (None, Some("failure")) => RoomState::Failed,
            (None, _) => return None,
        };
        Some(ConferenceState {
            kind: if meet {
                ConferenceKind::Meet
            } else {
                ConferenceKind::Other
            },
            state,
        })
    }
}

#[derive(Deserialize)]
struct ConferenceRequest {
    status: Option<ConferenceStatus>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConferenceStatus {
    status_code: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EntryPoint {
    entry_point_type: String,
    uri: String,
}

fn safe_video_url(text: &str) -> bool {
    Url::parse(text).is_ok_and(|url| {
        url.scheme() == "https"
            && url.host_str().is_some()
            && url.username().is_empty()
            && url.password().is_none()
    })
}

/// Provider state required to edit the just-saved event again before the next sync.
#[derive(Debug)]
pub struct SavedEvent {
    pub etag: String,
    pub conference: Option<ConferenceState>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    #[serde(default)]
    etag: String,
    #[serde(default)]
    hangout_link: String,
    #[serde(default)]
    conference_data: Conference,
}

impl SavedEvent {
    pub(super) fn from_response(value: &serde_json::Value) -> Result<Self> {
        let saved = Saved::deserialize(value).map_err(|_| invalid_response())?;
        if saved.etag.is_empty() {
            return Err(invalid_response());
        }
        Ok(Self {
            etag: saved.etag,
            conference: saved.conference_data.state(saved.hangout_link),
        })
    }
}

/// One event of a page as Google sent it.
pub(super) enum Read {
    /// Deleted, or no longer visible to the account: its key.
    Cancelled(ItemKey),
    /// A live event, and a master's `recurrence[]` lines (empty for any other event).
    Live(Box<RemoteEvent>, Vec<String>),
}

impl Event {
    pub(super) fn read(self, calendar: &RemoteCalendar) -> Result<Read> {
        if self.id.is_empty() {
            return Err(invalid_response());
        }
        let original = self.original_start_time.original(&calendar.timezone);
        if self.status == "cancelled" {
            // A cancelled occurrence keeps its series and original start; a cancelled single
            // event, or one whose original start does not parse, only its own id.
            let key = match original.ok().flatten() {
                Some((_, rid)) if !self.recurring_event_id.is_empty() => ItemKey {
                    uid: self.recurring_event_id,
                    recurrence_id: Some(rid),
                },
                _ => ItemKey {
                    uid: self.id,
                    recurrence_id: None,
                },
            };
            return Ok(Read::Cancelled(key));
        }
        let original = original?;
        let when = if !self.start.date.is_empty() {
            let start: Date = self.start.date.parse().map_err(|_| invalid_response())?;
            let end: Date = self.end.date.parse().map_err(|_| invalid_response())?;
            if end <= start {
                return Err(invalid_response());
            }
            When::AllDay {
                start: start.to_string(),
                end: end.to_string(),
            }
        } else {
            let start = self.start.instant(&calendar.timezone)?;
            let end = self.end.instant(&calendar.timezone)?;
            if end < start {
                return Err(invalid_response());
            }
            // Instantaneous events need a nonempty display interval in the overlap index.
            let end = end.max(start + 1);
            When::Timed {
                start,
                end,
                timezone: self.start.zone(&calendar.timezone).to_owned(),
            }
        };
        let attendee = self.attendees.iter().find(|a| a.is_user(calendar));
        let (role, response) = if super::manages_event(
            &calendar.account_address,
            calendar.owned,
            self.organizer.calendar_self,
            &self.organizer.email,
            &self.creator.email,
        ) {
            (Role::Organizer, None)
        } else if let Some(attendee) = attendee {
            (Role::Guest, Some(attendee.response()))
        } else {
            (Role::Viewer, None)
        };
        let own_guest_copy = role == Role::Guest
            && attendee.is_some_and(|person| person.calendar_self && calendar.owned);
        let guests = self
            .attendees
            .into_iter()
            .map(|person| {
                let is_self = person.is_user(calendar);
                let status = if person.organizer {
                    GuestStatus::Organizer
                } else {
                    person.response().into()
                };
                let name = if person.display_name.trim().is_empty() {
                    person.email.clone()
                } else {
                    person.display_name
                };
                Guest {
                    email: person.email,
                    name,
                    status,
                    is_self,
                }
            })
            .collect();
        let title = if !self.summary.trim().is_empty() {
            self.summary
        } else if self.visibility == "private" {
            "Busy".into()
        } else {
            "(No title)".into()
        };
        let recurrence = if self.recurring_event_id.is_empty() {
            self.recurrence
        } else {
            Vec::new()
        };
        Ok(Read::Live(
            Box::new(RemoteEvent {
                uid: self.id,
                recurrence_id: original
                    .as_ref()
                    .filter(|_| !self.recurring_event_id.is_empty())
                    .map(|(_, id)| id.clone()),
                title,
                when,
                details: Details {
                    web_url: reqwest::Url::parse(&self.html_link)
                        .ok()
                        .filter(|url| {
                            url.scheme() == "https"
                                && matches!(
                                    url.host_str(),
                                    Some("calendar.google.com" | "www.google.com")
                                )
                                && url.username().is_empty()
                                && url.password().is_none()
                                && url.port().is_none()
                                && (url.path() == "/calendar/event"
                                    || url.path() == "/calendar/render"
                                    || url.path().starts_with("/calendar/u/"))
                        })
                        .map(String::from)
                        .unwrap_or_default(),
                    own_guest_copy,
                    etag: self.etag,
                    occurrence: if self.recurring_event_id.is_empty() {
                        Occurrence::Single
                    } else {
                        Occurrence::Instance
                    },
                    series_id: self.recurring_event_id,
                    original_start_ms: original.as_ref().map(|(start, _)| *start),
                    conference: self.conference_data.state(self.hangout_link),
                    location: self.location,
                    notes: self.description,
                    guests,
                    role,
                    response,
                    ..Default::default()
                },
            }),
            recurrence,
        ))
    }
}
