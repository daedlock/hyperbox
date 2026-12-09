//! A fake Google Calendar API (v3) for the calendar adapter of `hyperbox-gmail`: one local
//! wiremock server with a small state machine, and [`FakeGoogle`], the calendar suite's fixture
//! on it (`calendar_suite!`).
//!
//! - `GET /calendar/v3/users/me/calendarList`: the calendars, with an `ETag`; a matching
//!   `If-None-Match` gets a 304.
//! - `GET /calendar/v3/calendars/{id}/events`: without `syncToken`, a snapshot of the events
//!   that overlap `timeMin`..`timeMax`; with it, every event that changed since the token, live
//!   or `cancelled`, whatever its dates (Google's delta has no bounds). A page set is fixed when
//!   its first page is asked for: a change during the set is in the next delta. Pages hold
//!   [`GoogleState::page_size`] events; the last page gives `nextSyncToken`. A sync token from
//!   before [`FakeGoogle::expire_cursors`] is a 410 `fullSyncRequired`; an unknown page token
//!   is a 400 "Invalid page token".
//! - `GET /calendar/v3/calendars/{id}/events/{event}`: the event (a deleted one as
//!   `cancelled`, as Google gives it), or a 404 when the fake never had it.
//! - Faults: [`GoogleState::cut`] holds the answer to a later read for an hour, as a network
//!   that stops answering; [`GoogleState::loop_pages`] gives every page set of a calendar the
//!   same next page token forever; [`GoogleState::failing`] answers a calendar's reads with
//!   503; [`GoogleState::fail`] answers some reads of [`HOME`] with 503. Writes (any other
//!   method) answer 503, so a write never changes an event; a read of one event (the adapter
//!   reads it before an edit) gives the server's current copy.
//! - `PATCH /calendar/v3/calendars/{id}/events/{event}` with [`GoogleState::takes_edits`]: the
//!   fields of the body replace the event's, as a new version; an `If-Match` that is not the
//!   current etag is a 412. [`GoogleState::edit_gate`] holds the answer to the next edit.
//! - Series ([`FakeGoogle::put_series`]): the master is an event with `recurrence[]`; Google
//!   does not expand reads with `singleEvents=false`. An occurrence without an exception is
//!   virtual: a read of `<master>_<RECURRENCE-ID>` gives it with the master's values and etag
//!   (with [`GoogleState::instance_etags`], an etag of its own), and an edit of it makes it an
//!   exception, which the next delta gives. [`FakeGoogle::cancel_occurrence`] deletes one.
//! - With `showDeleted=true` a snapshot also gives the cancelled events of its window, as
//!   Google does.
//! - Whole-object writes (contract v16), with [`GoogleState::takes_edits`]: a PATCH field set
//!   to null is removed (Google's patch rule); `POST .../events` inserts the event with the id
//!   of its body, and an id the fake has (also a deleted one) is a 409 `duplicate`; `DELETE`
//!   cancels the event (an occurrence becomes a cancelled instance), with the same `If-Match`
//!   rule; a PATCH with `status: confirmed` brings a cancelled event back. Each write is in [`GoogleState::writes`]. `GET .../events?iCalUID=` gives the event
//!   with that `iCalUID` and its exceptions on one page; each event's `iCalUID` is
//!   `<id>@google.com`, and an occurrence has its master's.
//! - `GET .../events/{series}/instances?originalStart=`: the occurrence of the series with that
//!   original start, an exception (whatever its own id) or a virtual one.
//!
//! Every address is example.com and the token is a test value.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::time::Duration;

use hyperbox_core::contract::calendar::CalendarSource;
use hyperbox_core::contract::model::Account;
use hyperbox_gmail::calendar::{GoogleCalendar, GoogleCalendarSource};
use jiff::Timestamp;
use serde_json::{Value, json};
use tokio::sync::Notify;
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use crate::calendar_suite::{CalendarFixture, Read};
use crate::gmail::{FakeToken, TOKEN};

/// The primary calendar, where the suite works.
pub const HOME: &str = "home";
/// A second calendar of the account.
pub const TEAM: &str = "team";
const LIST_ETAG: &str = "\"list-1\"";

/// One event the fake holds, with the version that last changed it.
#[derive(Debug, Clone)]
pub struct FakeEvent {
    pub calendar: String,
    /// The event resource as Google sends it.
    pub json: Value,
    /// Half-open, in milliseconds.
    pub span: (i64, i64),
    pub version: u64,
    pub cancelled: bool,
}

/// One write request.
#[derive(Debug, Clone)]
pub struct FakeWrite {
    pub method: String,
    pub id: String,
    /// The `sendUpdates` parameter.
    pub send_updates: Option<String>,
    pub body: Value,
}

/// A page set: the events still to give, and the sync token of its last page.
#[derive(Debug, Clone)]
struct Round {
    entries: Vec<Value>,
    token: String,
}

#[derive(Debug, Default)]
pub struct GoogleState {
    /// `(id, name, primary)`.
    pub calendars: Vec<(String, String, bool)>,
    /// Events by `(calendar, id)`.
    pub events: BTreeMap<(String, String), FakeEvent>,
    pub version: u64,
    /// Events a page.
    pub page_size: usize,
    /// Sync tokens of an older epoch are expired.
    pub epoch: u64,
    /// The read of [`HOME`] after this many more of its reads waits an hour, and the notify fires
    /// when it comes.
    pub cut: Option<(usize, Arc<Notify>)>,
    /// The calendar whose page sets give the same next page token forever.
    pub loop_pages: Option<String>,
    /// The calendar whose reads answer 503 `backendError`.
    pub failing: Option<String>,
    /// After this many more reads of [`HOME`], this many of its reads answer 503.
    pub fail: Option<(usize, usize)>,
    /// Every events read, in order.
    pub reads: Vec<(String, Read)>,
    /// Edits change events; off, every write answers 503.
    pub takes_edits: bool,
    /// The occurrence starts of each series by `(calendar, master id)`, with its length.
    pub series: BTreeMap<(String, String), (Vec<i64>, i64)>,
    /// A virtual occurrence has an etag of its own, not its master's.
    pub instance_etags: bool,
    /// The edit id (`hyperboxEditId`) of each edit the fake took, in order.
    pub edits: Vec<String>,
    /// The id of each read of one event, in order. The adapter reads the event before each
    /// edit, so this counts the sends of edits.
    pub event_reads: Vec<String>,
    /// The next edit the fake takes signals the sender, then waits for the receiver before it
    /// answers: the case acts at the moment the client gets the answer.
    pub edit_gate: Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>,
    /// Every write the fake took or refused, in order.
    pub writes: Vec<FakeWrite>,
    /// Another device saves these fields of the event `id` right after the next read of it
    /// answers: the write that follows the read meets a 412.
    pub race: Option<(String, Value)>,
    rounds: HashMap<String, Round>,
    next_round: u64,
}

pub struct FakeGoogle {
    server: MockServer,
    state: Arc<Mutex<GoogleState>>,
}

impl FakeGoogle {
    /// An account with the primary calendar [`HOME`] and a second one, [`TEAM`].
    pub async fn start() -> Self {
        let state = GoogleState {
            calendars: vec![
                (HOME.into(), "Home".into(), true),
                (TEAM.into(), "Team".into(), false),
            ],
            page_size: 250,
            ..GoogleState::default()
        };
        let server = MockServer::start().await;
        let state = Arc::new(Mutex::new(state));
        Mock::given(wiremock::matchers::any())
            .respond_with(Responder(Arc::clone(&state)))
            .mount(&server)
            .await;
        Self { server, state }
    }

    /// Where a client sends its requests (the base URL of `GoogleCalendar`).
    pub fn uri(&self) -> String {
        self.server.uri()
    }

    pub fn state(&self) -> MutexGuard<'_, GoogleState> {
        self.state.lock().unwrap()
    }

    /// Saves `json` (a Google event resource with its `id`) in `calendar`, as a new version.
    /// `span` decides the snapshots it is in.
    pub fn put_json(&self, calendar: &str, span: (i64, i64), mut json: Value) {
        let mut state = self.state();
        state.version += 1;
        let version = state.version;
        json["etag"] = format!("\"v{version}\"").into();
        let id = json["id"].as_str().unwrap_or_default().to_owned();
        if json["iCalUID"].is_null() {
            let series = json["recurringEventId"].as_str().unwrap_or(&id).to_owned();
            json["iCalUID"] = format!("{series}@google.com").into();
        }
        state.events.insert(
            (calendar.into(), id),
            FakeEvent {
                calendar: calendar.into(),
                json,
                span,
                version,
                cancelled: false,
            },
        );
    }

    /// Saves the timed event `id` in `calendar` from `start_ms` for an hour.
    pub fn put_in(&self, calendar: &str, id: &str, title: &str, start_ms: i64) {
        let end_ms = start_ms + 3_600_000;
        self.put_json(
            calendar,
            (start_ms, end_ms),
            json!({
                "id": id,
                "status": "confirmed",
                "summary": title,
                "start": { "dateTime": rfc3339(start_ms) },
                "end": { "dateTime": rfc3339(end_ms) },
                "organizer": { "email": "me@example.com", "self": true },
            }),
        );
    }

    /// Saves the series `id` in `calendar`: a master from `starts[0]` with the RRULE `rule`,
    /// an hour long, organized by the account. `starts` are its occurrences (Google's
    /// expansion of `rule`), which the fake gives as virtual instances.
    pub fn put_series(&self, calendar: &str, id: &str, title: &str, rule: &str, starts: &[i64]) {
        let length = 3_600_000;
        self.put_json(
            calendar,
            (starts[0], starts[starts.len() - 1] + length),
            json!({
                "id": id,
                "status": "confirmed",
                "summary": title,
                "start": { "dateTime": rfc3339(starts[0]), "timeZone": "UTC" },
                "end": { "dateTime": rfc3339(starts[0] + length), "timeZone": "UTC" },
                "recurrence": [format!("RRULE:{rule}")],
                "organizer": { "email": "me@example.com", "self": true },
            }),
        );
        self.state()
            .series
            .insert((calendar.into(), id.into()), (starts.to_vec(), length));
    }

    /// Cancels the event `id` of `calendar`: deltas give it as `cancelled`. A cancelled
    /// occurrence keeps its series and original start.
    pub fn delete_in(&self, calendar: &str, id: &str) {
        self.state().cancel_event(calendar, id);
    }

    /// Deletes the occurrence at `start` of the series `master` (put with
    /// [`FakeGoogle::put_series`]): a cancelled instance, in deltas and in snapshots.
    pub fn cancel_occurrence(&self, calendar: &str, master: &str, start: i64) {
        self.state().cancel_instance(calendar, master, start);
    }
}

impl GoogleState {
    fn cancel_event(&mut self, calendar: &str, id: &str) {
        self.version += 1;
        let version = self.version;
        if let Some(event) = self.events.get_mut(&(calendar.into(), id.into())) {
            event.version = version;
            event.cancelled = true;
            let mut json = json!({ "id": id, "status": "cancelled" });
            for kept in ["recurringEventId", "originalStartTime", "iCalUID"] {
                if !event.json[kept].is_null() {
                    json[kept] = event.json[kept].clone();
                }
            }
            event.json = json;
        }
    }

    fn cancel_instance(&mut self, calendar: &str, master: &str, start: i64) {
        let length = self.series[&(calendar.to_owned(), master.to_owned())].1;
        self.version += 1;
        let version = self.version;
        let id = format!("{master}_{}", basic(start));
        let ical = format!("{master}@google.com");
        self.events.insert(
            (calendar.into(), id.clone()),
            FakeEvent {
                calendar: calendar.into(),
                json: json!({
                    "id": id, "status": "cancelled", "recurringEventId": master, "iCalUID": ical,
                    "originalStartTime": { "dateTime": rfc3339(start), "timeZone": "UTC" },
                }),
                span: (start, start + length),
                version,
                cancelled: true,
            },
        );
    }
}

impl CalendarFixture for FakeGoogle {
    fn account(&self) -> Account {
        crate::engine::gmail_account()
    }

    fn source(&self) -> Arc<dyn CalendarSource> {
        let client =
            Arc::new(GoogleCalendar::new(FakeToken::new(TOKEN), &self.server.uri()).unwrap());
        Arc::new(GoogleCalendarSource::new(
            client.clone(),
            client,
            "me@example.com",
        ))
    }

    fn calendar(&self) -> String {
        HOME.into()
    }

    fn windowed(&self) -> bool {
        true
    }

    fn put(&self, uid: &str, title: &str, start_ms: i64) {
        self.put_in(HOME, uid, title, start_ms);
    }

    fn delete(&self, uid: &str) {
        self.delete_in(HOME, uid);
    }

    fn page_size(&self, n: usize) {
        self.state().page_size = n;
    }

    fn fail_after(&self, reads: usize, times: usize) {
        self.state().fail = Some((reads, times));
    }

    fn cut_after(&self, reads: usize) -> Arc<Notify> {
        let notify = Arc::new(Notify::new());
        self.state().cut = Some((reads, Arc::clone(&notify)));
        notify
    }

    fn expire_cursors(&self) {
        self.state().epoch += 1;
    }

    fn reads(&self) -> Vec<Read> {
        let state = self.state();
        state
            .reads
            .iter()
            .filter(|(calendar, _)| calendar == HOME)
            .map(|(_, read)| *read)
            .collect()
    }
}

/// `2026-11-20T09:00:00Z`.
pub fn rfc3339(ms: i64) -> String {
    Timestamp::from_millisecond(ms).unwrap().to_string()
}

struct Responder(Arc<Mutex<GoogleState>>);

impl Respond for Responder {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let mut state = self.0.lock().unwrap();
        let authorized = request
            .headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            == Some(&format!("Bearer {TOKEN}"));
        if !authorized {
            return error(401, "authError", "Invalid Credentials");
        }
        let segments: Vec<&str> = request
            .url
            .path()
            .trim_start_matches('/')
            .split('/')
            .collect();
        let method = request.method.as_str();
        if state.takes_edits
            && let ["calendar", "v3", "calendars", calendar, "events", rest @ ..] =
                segments.as_slice()
            && matches!((method, rest), ("POST", []) | ("PATCH" | "DELETE", [_]))
        {
            let query: HashMap<String, String> = request.url.query_pairs().into_owned().collect();
            let body = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
            let id = match rest {
                [id] => (*id).to_owned(),
                _ => body["id"].as_str().unwrap_or_default().to_owned(),
            };
            state.writes.push(FakeWrite {
                method: method.into(),
                id: id.clone(),
                send_updates: query.get("sendUpdates").cloned(),
                body,
            });
            let answer = match method {
                "POST" => insert(&mut state, request, calendar),
                "DELETE" => remove(&mut state, request, calendar, &id),
                _ => edit(&mut state, request, calendar, &id),
            };
            let gate = state.edit_gate.take();
            drop(state);
            if let Some((arrived, go)) = gate {
                arrived.send(()).unwrap();
                go.recv().unwrap();
            }
            return answer;
        }
        if request.method.as_str() != "GET" {
            return error(503, "backendError", "The fake takes no changes.");
        }
        match segments.as_slice() {
            ["calendar", "v3", "users", "me", "calendarList"] => calendar_list(&state, request),
            ["calendar", "v3", "calendars", calendar, "events"] => {
                let calendar = (*calendar).to_owned();
                events(&mut state, request, calendar)
            }
            ["calendar", "v3", "calendars", calendar, "events", id] => {
                state.event_reads.push((*id).to_owned());
                let key = ((*calendar).to_owned(), (*id).to_owned());
                let stored = state.events.get(&key).map(|e| e.json.clone());
                if let Some(fields) = state.race.take_if(|(raced, _)| raced == id).map(|r| r.1) {
                    state.version += 1;
                    let version = state.version;
                    if let Some(event) = state.events.get_mut(&key) {
                        for (field, value) in fields.as_object().into_iter().flatten() {
                            event.json[field] = value.clone();
                        }
                        event.json["etag"] = format!("\"v{version}\"").into();
                        event.version = version;
                    }
                }
                match stored.or_else(|| virtual_instance(&state, calendar, id)) {
                    Some(json) => ResponseTemplate::new(200).set_body_json(json),
                    None => error(404, "notFound", "Not Found"),
                }
            }
            [
                "calendar",
                "v3",
                "calendars",
                calendar,
                "events",
                series,
                "instances",
            ] => instances(&state, request, calendar, series),
            _ => error(404, "notFound", "Not Found"),
        }
    }
}

/// The occurrences of the series `series` whose original start is the `originalStart`
/// parameter: an exception the fake holds (whatever its own id), or a virtual occurrence.
fn instances(
    state: &GoogleState,
    request: &Request,
    calendar: &str,
    series: &str,
) -> ResponseTemplate {
    let original = request
        .url
        .query_pairs()
        .find(|(name, _)| name == "originalStart")
        .and_then(|(_, value)| value.parse::<Timestamp>().ok());
    let Some(original) = original else {
        return error(400, "badRequest", "Bad Request");
    };
    let at = |event: &Value| {
        event["originalStartTime"]["dateTime"]
            .as_str()
            .and_then(|t| t.parse::<Timestamp>().ok())
            == Some(original)
    };
    let stored = (state.events.values())
        .filter(|e| e.calendar == calendar && !e.cancelled)
        .map(|e| &e.json)
        .find(|e| e["recurringEventId"] == series && at(e))
        .cloned();
    let id = format!("{series}_{}", basic(original.as_millisecond()));
    let items: Vec<Value> = stored
        .or_else(|| virtual_instance(state, calendar, &id))
        .into_iter()
        .collect();
    ResponseTemplate::new(200).set_body_json(json!({ "kind": "calendar#events", "items": items }))
}

/// One edit of the event `id`, against the version in `If-Match`.
fn edit(state: &mut GoogleState, request: &Request, calendar: &str, id: &str) -> ResponseTemplate {
    let Ok(body) = serde_json::from_slice::<Value>(&request.body) else {
        return error(400, "badRequest", "Bad Request");
    };
    let key = (calendar.to_owned(), id.to_owned());
    // An edit of a virtual occurrence makes it an exception.
    if !state.events.contains_key(&key)
        && let Some(json) = virtual_instance(state, calendar, id)
    {
        let start = json["originalStartTime"]["dateTime"]
            .as_str()
            .and_then(|t| t.parse::<Timestamp>().ok())
            .map_or(0, |t| t.as_millisecond());
        let length = state
            .series
            .get(&(
                calendar.to_owned(),
                json["recurringEventId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
            ))
            .map_or(0, |(_, length)| *length);
        state.events.insert(
            key.clone(),
            FakeEvent {
                calendar: calendar.into(),
                json,
                span: (start, start + length),
                version: 0,
                cancelled: false,
            },
        );
    }
    // A deleted event comes back when its status is set to `confirmed` (Google keeps its id).
    if body["status"] == "confirmed"
        && let Some(event) = state.events.get_mut(&key).filter(|e| e.cancelled)
    {
        state.version += 1;
        let version = state.version;
        let mut json = body.clone();
        json["id"] = id.into();
        json["etag"] = format!("\"v{version}\"").into();
        json["iCalUID"] = format!("{id}@google.com").into();
        json["organizer"] = json!({ "email": "me@example.com", "self": true });
        event.json = json;
        event.cancelled = false;
        event.version = version;
        return ResponseTemplate::new(200).set_body_json(&event.json);
    }
    let Some(current) = state.events.get(&key).filter(|e| !e.cancelled) else {
        return error(404, "notFound", "Not Found");
    };
    let if_match = request
        .headers
        .get("if-match")
        .and_then(|v| v.to_str().ok());
    if if_match.is_none() || if_match != current.json["etag"].as_str() {
        return error(412, "conditionNotMet", "Precondition Failed");
    }
    state.version += 1;
    let version = state.version;
    let edit_id = body
        .pointer("/extendedProperties/private/hyperboxEditId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    state.edits.push(edit_id);
    let event = state.events.get_mut(&key).expect("the event is there");
    // With `attendeesOmitted`, the listed attendees change and the others stay (an answer).
    let partial = body["attendeesOmitted"] == true;
    if let (Some(event), Some(fields)) = (event.json.as_object_mut(), body.as_object()) {
        for (field, value) in fields {
            match (field.as_str(), value) {
                ("attendeesOmitted", _) => None,
                ("attendees", Value::Array(changed)) if partial => {
                    let mut list = event[field].as_array().cloned().unwrap_or_default();
                    for entry in changed {
                        match list.iter_mut().find(|a| a["email"] == entry["email"]) {
                            Some(known) => {
                                for (key, value) in entry.as_object().into_iter().flatten() {
                                    known[key] = value.clone();
                                }
                            }
                            None => list.push(entry.clone()),
                        }
                    }
                    event.insert(field.clone(), Value::Array(list))
                }
                (_, Value::Null) => event.remove(field),
                (_, value) => event.insert(field.clone(), value.clone()),
            };
        }
    }
    event.json["etag"] = format!("\"v{version}\"").into();
    event.version = version;
    ResponseTemplate::new(200).set_body_json(&event.json)
}

/// A new event from the body of an insert.
fn insert(state: &mut GoogleState, request: &Request, calendar: &str) -> ResponseTemplate {
    let Ok(mut json) = serde_json::from_slice::<Value>(&request.body) else {
        return error(400, "badRequest", "Bad Request");
    };
    let id = json["id"].as_str().unwrap_or_default().to_owned();
    if id.is_empty() {
        return error(400, "badRequest", "Missing id.");
    }
    if state
        .events
        .contains_key(&(calendar.to_owned(), id.clone()))
    {
        return error(409, "duplicate", "The requested identifier already exists.");
    }
    let at = |side: &str| {
        let boundary = &json[side];
        boundary["dateTime"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| boundary["date"].as_str().map(|d| format!("{d}T00:00:00Z")))
            .and_then(|t| t.parse::<Timestamp>().ok())
            .map_or(0, |t| t.as_millisecond())
    };
    let span = (at("start"), at("end"));
    state.version += 1;
    let version = state.version;
    json["etag"] = format!("\"v{version}\"").into();
    json["status"] = "confirmed".into();
    json["iCalUID"] = format!("{id}@google.com").into();
    json["organizer"] = json!({ "email": "me@example.com", "self": true });
    state.events.insert(
        (calendar.into(), id),
        FakeEvent {
            calendar: calendar.into(),
            json: json.clone(),
            span,
            version,
            cancelled: false,
        },
    );
    ResponseTemplate::new(200).set_body_json(json)
}

/// A delete of the event `id` against the version in `If-Match`. A deleted occurrence stays as
/// a cancelled instance.
fn remove(
    state: &mut GoogleState,
    request: &Request,
    calendar: &str,
    id: &str,
) -> ResponseTemplate {
    let key = (calendar.to_owned(), id.to_owned());
    let current = match state.events.get(&key) {
        Some(event) => (!event.cancelled).then(|| event.json.clone()),
        None => virtual_instance(state, calendar, id),
    };
    let Some(current) = current else {
        return error(410, "deleted", "Resource has been deleted");
    };
    let if_match = request
        .headers
        .get("if-match")
        .and_then(|v| v.to_str().ok());
    if if_match.is_none() || if_match != current["etag"].as_str() {
        return error(412, "conditionNotMet", "Precondition Failed");
    }
    match current["recurringEventId"].as_str() {
        Some(master) if !state.events.contains_key(&key) => {
            let start = current["originalStartTime"]["dateTime"]
                .as_str()
                .and_then(|t| t.parse::<Timestamp>().ok())
                .map_or(0, |t| t.as_millisecond());
            let master = master.to_owned();
            state.cancel_instance(calendar, &master, start);
        }
        _ => state.cancel_event(calendar, id),
    }
    ResponseTemplate::new(204)
}

/// The occurrence `id` (`<master>_<UTC basic date-time>`) of a series without an exception: the
/// master's values at the occurrence's time, with the master's etag.
fn virtual_instance(state: &GoogleState, calendar: &str, id: &str) -> Option<Value> {
    let (master, rid) = id.rsplit_once('_')?;
    let (starts, length) = state
        .series
        .get(&(calendar.to_owned(), master.to_owned()))?;
    let master = state
        .events
        .get(&(calendar.to_owned(), master.to_owned()))
        .filter(|e| !e.cancelled)?;
    let start = *starts.iter().find(|start| basic(**start) == rid)?;
    let mut json = master.json.clone();
    if state.instance_etags {
        let own = format!("\"{rid}-{}\"", json["etag"].as_str()?.trim_matches('"'));
        json["etag"] = own.into();
    }
    let object = json.as_object_mut()?;
    object.remove("recurrence");
    object.insert("id".into(), id.into());
    object.insert("recurringEventId".into(), master.json["id"].clone());
    object.insert(
        "originalStartTime".into(),
        json!({ "dateTime": rfc3339(start), "timeZone": "UTC" }),
    );
    object.insert(
        "start".into(),
        json!({ "dateTime": rfc3339(start), "timeZone": "UTC" }),
    );
    object.insert(
        "end".into(),
        json!({ "dateTime": rfc3339(start + length), "timeZone": "UTC" }),
    );
    Some(json)
}

/// `20261120T090000Z`.
pub fn basic(ms: i64) -> String {
    Timestamp::from_millisecond(ms)
        .unwrap()
        .strftime("%Y%m%dT%H%M%SZ")
        .to_string()
}

fn error(status: u16, reason: &str, message: &str) -> ResponseTemplate {
    ResponseTemplate::new(status).set_body_json(json!({
        "error": { "code": status, "message": message, "errors": [{ "reason": reason }] }
    }))
}

fn calendar_list(state: &GoogleState, request: &Request) -> ResponseTemplate {
    let unchanged = request
        .headers
        .get("if-none-match")
        .and_then(|v| v.to_str().ok())
        == Some(LIST_ETAG);
    if unchanged {
        return ResponseTemplate::new(304);
    }
    let items: Vec<Value> = state
        .calendars
        .iter()
        .map(|(id, name, primary)| {
            json!({
                "id": id, "summary": name, "primary": primary,
                "accessRole": "owner", "timeZone": "UTC",
            })
        })
        .collect();
    ResponseTemplate::new(200)
        .insert_header("ETag", LIST_ETAG)
        .set_body_json(json!({ "kind": "calendar#calendarList", "items": items }))
}

fn events(state: &mut GoogleState, request: &Request, calendar: String) -> ResponseTemplate {
    let query: HashMap<String, String> = request.url.query_pairs().into_owned().collect();
    if let Some(ical) = query.get("iCalUID") {
        let deleted = query.get("showDeleted").is_some_and(|v| v == "true");
        let items: Vec<Value> = (state.events.values())
            .filter(|e| e.calendar == calendar && e.json["iCalUID"] == ical.as_str())
            .filter(|e| deleted || !e.cancelled)
            .map(|e| e.json.clone())
            .collect();
        let token = format!("s{}-{calendar}-{}", state.epoch, state.version);
        return ResponseTemplate::new(200).set_body_json(json!({
            "kind": "calendar#events", "items": items, "nextSyncToken": token,
        }));
    }
    let sync_token = query.get("syncToken");
    let page_token = query.get("pageToken");
    let read = match (sync_token, page_token) {
        (_, Some(_)) => Read::Next,
        (Some(_), None) => Read::Delta,
        (None, None) => Read::Snapshot,
    };
    state.reads.push((calendar.clone(), read));
    // The cut counts the suite calendar's reads only: the order the engine reads calendars in
    // does not matter.
    let cut = if calendar == HOME {
        state.cut.take()
    } else {
        None
    };
    if calendar == HOME {
        match state.fail {
            Some((0, times)) => {
                state.fail = (times > 1).then_some((0, times - 1));
                return error(503, "backendError", "Backend Error");
            }
            Some((reads, times)) => state.fail = Some((reads - 1, times)),
            None => {}
        }
    }
    let hold = match cut {
        Some((0, notify)) => Some(notify),
        Some((n, notify)) => {
            state.cut = Some((n - 1, notify));
            None
        }
        None => None,
    };
    if state.failing.as_ref() == Some(&calendar) {
        return error(503, "backendError", "Backend Error");
    }
    let looping = state.loop_pages.as_ref() == Some(&calendar);
    let answer = match page_token {
        Some(token) if looping => ResponseTemplate::new(200).set_body_json(json!({
            "kind": "calendar#events", "items": [], "nextPageToken": token,
        })),
        Some(token) => next_page(state, token),
        None => first_page(state, &query, calendar, looping),
    };
    match hold {
        Some(notify) => {
            notify.notify_one();
            answer.set_delay(Duration::from_secs(3600))
        }
        None => answer,
    }
}

/// The first page of a new page set.
fn first_page(
    state: &mut GoogleState,
    query: &HashMap<String, String>,
    calendar: String,
    looping: bool,
) -> ResponseTemplate {
    if query.contains_key("syncToken")
        && ["timeMin", "timeMax", "updatedMin"]
            .iter()
            .any(|k| query.contains_key(*k))
    {
        return error(
            400,
            "invalid",
            "Sync token cannot be used with other parameters.",
        );
    }
    let since = match query.get("syncToken") {
        Some(token) => match parse_token(token) {
            Some((epoch, of, version)) if of == calendar && epoch == state.epoch => Some(version),
            Some((_, of, _)) if of == calendar => {
                return error(
                    410,
                    "fullSyncRequired",
                    "Sync token is no longer valid, a full sync is required.",
                );
            }
            _ => return error(400, "invalid", "Invalid sync token value."),
        },
        None => None,
    };
    let bound = |key: &str| {
        query
            .get(key)
            .and_then(|t| t.parse::<Timestamp>().ok())
            .map(|t| t.as_millisecond())
    };
    let window = match since {
        Some(_) => None,
        None => match (bound("timeMin"), bound("timeMax")) {
            (Some(min), Some(max)) => Some((min, max)),
            _ => return error(400, "badRequest", "Missing time range."),
        },
    };
    let deleted = query.get("showDeleted").is_some_and(|v| v == "true");
    let entries = state
        .events
        .values()
        .filter(|e| e.calendar == calendar)
        .filter(|e| match (since, window) {
            (Some(version), _) => e.version > version,
            (None, Some((min, max))) => {
                (deleted || !e.cancelled) && e.span.1 > min && e.span.0 < max
            }
            (None, None) => false,
        })
        .map(|e| e.json.clone())
        .collect();
    let token = format!("s{}-{calendar}-{}", state.epoch, state.version);
    state.next_round += 1;
    let id = format!("r{}", state.next_round);
    state.rounds.insert(id.clone(), Round { entries, token });
    page(state, &id, 0, looping)
}

fn next_page(state: &mut GoogleState, token: &str) -> ResponseTemplate {
    let parsed = token
        .split_once('@')
        .and_then(|(id, offset)| Some((id.to_owned(), offset.parse().ok()?)));
    match parsed {
        Some((id, offset)) if state.rounds.contains_key(&id) => page(state, &id, offset, false),
        _ => error(400, "invalid", "Invalid page token value."),
    }
}

/// The page of round `id` that starts at `offset`. `looping`: it has a next page.
fn page(state: &mut GoogleState, id: &str, offset: usize, looping: bool) -> ResponseTemplate {
    let round = &state.rounds[id];
    let end = (offset + state.page_size.max(1)).min(round.entries.len());
    let items = round.entries.get(offset..end).unwrap_or_default().to_vec();
    let mut body = json!({ "kind": "calendar#events", "items": items });
    if end < round.entries.len() || looping {
        body["nextPageToken"] = format!("{id}@{end}").into();
    } else {
        body["nextSyncToken"] = round.token.clone().into();
    }
    ResponseTemplate::new(200).set_body_json(body)
}

/// `s{epoch}-{calendar}-{version}`.
fn parse_token(token: &str) -> Option<(u64, String, u64)> {
    let rest = token.strip_prefix('s')?;
    let (epoch, rest) = rest.split_once('-')?;
    let (calendar, version) = rest.rsplit_once('-')?;
    Some((epoch.parse().ok()?, calendar.into(), version.parse().ok()?))
}
