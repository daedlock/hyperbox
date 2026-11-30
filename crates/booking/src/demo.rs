//! An in-memory booking service behind the same [`Wire`] as the real one: the demo profile, the
//! captures and the app's tests use it. It answers the Desktop API with the shapes of
//! `services/booking/API.md` and keeps every change in memory. It is not the service's logic:
//! free times come from the schedule and the bookings only (no calendars), and nothing is sent.

use std::collections::BTreeMap;
use std::sync::Mutex;

use hyperbox_core::contract::BoxFuture;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::error::{Failure, Result};
use crate::model::*;
use crate::wire::{Reply, Request, Wire};

/// The demo's links: `book.<domain>/<slug>` ([`hyperbox_core::DOMAIN`]).
pub const DEMO_BASE: &str = BASE;
/// The key the demo service gives at sign-up.
pub const DEMO_KEY: &str = "demo-key";
const BASE: &str = concat!("https://book.", env!("HYPERBOX_DOMAIN"));
/// Links nobody can have in the demo.
const RESERVED: [&str; 7] = ["admin", "api", "book", "lina", "meet", "support", "team"];

pub struct DemoService {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    now: i64,
    reachable: bool,
    /// Calls to this path and the paths under it fail as offline (`fail_calls`).
    failing: Option<String>,
    /// Calls to this path and the paths under it never answer (`hold_calls`).
    holding: Option<String>,
    host: Option<Host>,
    connections: BTreeMap<String, Connection>,
    calendars: Vec<CalendarChoice>,
    schedules: Vec<Schedule>,
    event_types: Vec<EventType>,
    bookings: Vec<Booking>,
    changes: Vec<Change>,
    webhooks: Vec<Webhook>,
    next: u64,
    /// Every request, for tests: method and path.
    log: Vec<String>,
}

impl DemoService {
    /// Booking is off. `now_ms`: the demo's fixed "now".
    pub fn new(now_ms: i64) -> Self {
        Self {
            state: Mutex::new(State {
                now: now_ms,
                reachable: true,
                ..Default::default()
            }),
        }
    }

    /// Booking is on for Hossam, with three event types, two schedules, a Google calendar and
    /// bookings in each view: the screens of the demo and the captures.
    pub fn signed_up(now_ms: i64) -> Self {
        let demo = Self::new(now_ms);
        demo.with(|s| s.seed());
        demo
    }

    /// The service cannot be reached: every call fails as offline.
    pub fn set_reachable(&self, reachable: bool) {
        self.with(|s| s.reachable = reachable);
    }

    /// Booking is on with what a new setup makes: the link, the calendars, "Working hours" and
    /// "30 min meeting", and no bookings yet (the screens just after setup).
    pub fn fresh(now_ms: i64) -> Self {
        let demo = Self::signed_up(now_ms);
        demo.with(|s| {
            s.event_types.truncate(1);
            s.schedules.truncate(1);
            if let Some(hours) = s.schedules.first_mut() {
                hours.overrides.clear();
            }
            s.bookings.clear();
            s.changes.clear();
        });
        demo
    }

    /// Calls to `path` and the paths under it never answer (a slow network): the screens while
    /// "Turn on" runs. `None` ends it.
    pub fn hold_calls(&self, path: Option<&str>) {
        self.with(|s| s.holding = path.map(Into::into));
    }

    /// Calls to `path` and the paths under it (`/api/v1/connections`) fail as offline: a step
    /// of "Turn on" that the network cuts. `None` ends it.
    pub fn fail_calls(&self, path: Option<&str>) {
        self.with(|s| s.failing = path.map(Into::into));
    }

    /// The calendar access of connection `id` stops working (a revoked token): the service
    /// says so in the connection's status.
    pub fn break_connection(&self, id: &str) {
        self.with(|s| {
            if let Some(c) = s.connections.get_mut(id) {
                c.status = ConnectionStatus::Error;
                c.error = Some("The calendar sign-in expired.".into());
            }
        });
    }

    /// An invitee books `event_type` (its link) at `start` (ISO): a new booking and a
    /// "created" change, as the public page would make them. The booking's id.
    pub fn book(&self, event_type: &str, start: &str, name: &str, email: &str) -> Option<String> {
        self.with(|s| {
            let et = s.event_types.iter().find(|e| e.slug == event_type)?.clone();
            let start: Timestamp = start.parse().ok()?;
            let id = s.id("b");
            let status = if et.config.requires_approval {
                BookingStatus::Pending
            } else {
                BookingStatus::Confirmed
            };
            let booking = s.booking(&id, &et, start, name, email, status);
            s.bookings.push(booking);
            let kind = if status == BookingStatus::Pending {
                ChangeKind::Pending
            } else {
                ChangeKind::Created
            };
            s.change(kind, &id);
            Some(id)
        })
    }

    /// The requests so far ("GET /api/v1/host"), for tests.
    pub fn log(&self) -> Vec<String> {
        self.with(|s| s.log.clone())
    }

    fn with<T>(&self, f: impl FnOnce(&mut State) -> T) -> T {
        f(&mut self.state.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

impl Wire for DemoService {
    fn send(&self, request: Request) -> BoxFuture<'_, Result<Reply>> {
        let held = self.with(|s| {
            s.holding.as_deref().is_some_and(|path| {
                request.path == path || request.path.starts_with(&format!("{path}/"))
            })
        });
        if held {
            return Box::pin(std::future::pending());
        }
        let answer = self.with(|s| s.answer(request));
        Box::pin(std::future::ready(answer))
    }
}

fn ok(value: Value) -> Result<Reply> {
    Ok(Reply::json(StatusCode::OK, &value))
}

fn status(code: StatusCode, error: &str, message: &str, field: Option<&str>) -> Result<Reply> {
    Ok(Reply::json(
        code,
        &json!({ "error": error, "message": message, "field": field }),
    ))
}

fn no_content() -> Result<Reply> {
    Ok(Reply {
        status: StatusCode::NO_CONTENT,
        body: Vec::new(),
        retry_after: None,
    })
}

fn not_found() -> Result<Reply> {
    status(
        StatusCode::NOT_FOUND,
        "not_found",
        "This booking item is gone.",
        None,
    )
}

fn to_value(v: &impl serde::Serialize) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

impl State {
    fn id(&mut self, prefix: &str) -> String {
        self.next += 1;
        format!("{prefix}{}", self.next)
    }

    fn change(&mut self, kind: ChangeKind, booking: &str) {
        let seq = self.changes.last().map_or(0, |c| c.seq) + 1;
        let at = Timestamp::from_millisecond(self.now)
            .map(|t| t.to_string())
            .unwrap_or_default();
        self.changes.push(Change {
            seq,
            kind,
            booking_id: booking.into(),
            at,
        });
    }

    fn answer(&mut self, r: Request) -> Result<Reply> {
        self.log.push(format!("{} {}", r.method, r.path));
        if !self.reachable
            || self
                .failing
                .as_deref()
                .is_some_and(|path| r.path == path || r.path.starts_with(&format!("{path}/")))
        {
            return Err(Failure::unreachable());
        }
        let body: Value = r
            .body
            .as_deref()
            .and_then(|b| serde_json::from_slice(b).ok())
            .unwrap_or(Value::Null);
        let query: BTreeMap<&str, &str> = r
            .query
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let path = r.path.trim_start_matches("/api/v1/");
        let parts: Vec<&str> = path.split('/').collect();
        let m = &r.method;
        // No auth.
        match (m, parts.as_slice()) {
            (&Method::POST, ["hosts"]) => return self.sign_up(&body),
            (&Method::GET, ["slug-check"]) => {
                return ok(to_value(
                    &self.slug_check(query.get("slug").copied().unwrap_or(""), ""),
                ));
            }
            (&Method::POST, ["recover"]) => {
                return Ok(Reply::json(StatusCode::ACCEPTED, &json!({})));
            }
            (&Method::POST, ["recover", "confirm"]) => {
                return ok(json!({ "apiKey": DEMO_KEY }));
            }
            _ => {}
        }
        if self.host.is_none() || r.key.as_deref() != Some(DEMO_KEY) {
            return status(
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "Sign in again.",
                None,
            );
        }
        match (m, parts.as_slice()) {
            (&Method::GET, ["host"]) => ok(to_value(&self.host)),
            (&Method::PATCH, ["host"]) => self.patch_host(&body),
            (&Method::DELETE, ["host"]) => {
                let log = std::mem::take(&mut self.log);
                *self = State {
                    now: self.now,
                    reachable: true,
                    log,
                    ..Default::default()
                };
                no_content()
            }
            (&Method::GET, ["connections"]) => {
                ok(json!({ "connections": self.connections.values().collect::<Vec<_>>() }))
            }
            (&Method::PUT, ["connections", id]) => self.put_connection(id, &body),
            (&Method::DELETE, ["connections", id]) => {
                self.connections.remove(*id);
                self.calendars.retain(|c| c.connection_id != *id);
                no_content()
            }
            (&Method::GET, ["connections", id, "calendars"]) => match self.connections.get(*id) {
                Some(c) => ok(json!({ "calendars": demo_calendars(&c.account) })),
                None => not_found(),
            },
            (&Method::GET, ["calendars"]) => ok(json!({ "calendars": self.calendars })),
            (&Method::PUT, ["calendars"]) => {
                let calendars: Vec<CalendarChoice> =
                    serde_json::from_value(body["calendars"].clone()).unwrap_or_default();
                if calendars.iter().filter(|c| c.target).count() != 1 {
                    return status(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "invalid",
                        "Pick one calendar to add bookings to.",
                        Some("target"),
                    );
                }
                self.calendars = calendars;
                ok(json!({ "calendars": self.calendars }))
            }
            (&Method::GET, ["schedules"]) => ok(json!({ "schedules": self.schedules })),
            (&Method::PUT, ["schedules", id]) => {
                let Ok(mut schedule) = serde_json::from_value::<Schedule>(body) else {
                    return status(
                        StatusCode::BAD_REQUEST,
                        "bad_request",
                        "Not a schedule.",
                        None,
                    );
                };
                schedule.id = (*id).into();
                match self.schedules.iter_mut().find(|s| s.id == *id) {
                    Some(old) => *old = schedule.clone(),
                    None => self.schedules.push(schedule.clone()),
                }
                ok(to_value(&schedule))
            }
            (&Method::DELETE, ["schedules", id]) => {
                if self.event_types.iter().any(|e| e.config.schedule_id == *id) {
                    return status(
                        StatusCode::CONFLICT,
                        "in_use",
                        "An event type uses this schedule.",
                        None,
                    );
                }
                self.schedules.retain(|s| s.id != *id);
                no_content()
            }
            (&Method::GET, ["event-types"]) => ok(json!({ "eventTypes": self.event_types })),
            (&Method::PUT, ["event-types", id]) => self.put_event_type(id, body),
            (&Method::DELETE, ["event-types", id]) => {
                let before = self.event_types.len();
                self.event_types.retain(|e| e.id != *id);
                if before == self.event_types.len() {
                    return not_found();
                }
                no_content()
            }
            (&Method::POST, ["event-types", id, "single-use"]) => {
                if !self.event_types.iter().any(|e| e.id == *id) {
                    return not_found();
                }
                let token = self.id("s");
                ok(json!({ "url": format!("{BASE}/s/{token}") }))
            }
            (&Method::GET, ["event-types", id, "slots"]) => {
                let Some(et) = self.event_types.iter().find(|e| e.id == *id).cloned() else {
                    return not_found();
                };
                let duration = query
                    .get("duration")
                    .and_then(|d| d.parse().ok())
                    .unwrap_or(et.config.default_duration);
                ok(to_value(&self.slots(
                    &et,
                    query.get("from").copied().unwrap_or(""),
                    query.get("to").copied().unwrap_or(""),
                    query.get("tz").copied().unwrap_or("UTC"),
                    duration,
                )))
            }
            (&Method::POST, ["one-off"]) => self.one_off(&body),
            (&Method::GET, ["bookings"]) => {
                let view = query
                    .get("view")
                    .and_then(|v| View::parse(v))
                    .unwrap_or_default();
                let q = query.get("q").copied().unwrap_or("").to_lowercase();
                let et = query.get("eventType").copied().unwrap_or("");
                let now = Timestamp::from_millisecond(self.now).unwrap_or(Timestamp::UNIX_EPOCH);
                let mut rows: Vec<&Booking> = self
                    .bookings
                    .iter()
                    .filter(|b| crate::local::view_of(b, now) == view)
                    .filter(|b| et.is_empty() || b.event_type_id == et)
                    .filter(|b| {
                        q.is_empty()
                            || b.name.to_lowercase().contains(&q)
                            || b.email.to_lowercase().contains(&q)
                            || b.event_type.title.to_lowercase().contains(&q)
                    })
                    .collect();
                rows.sort_by(|a, b| match view {
                    View::Past | View::Canceled => b.start.cmp(&a.start),
                    _ => a.start.cmp(&b.start),
                });
                ok(json!({ "bookings": rows, "cursor": null }))
            }
            (&Method::GET, ["bookings.csv"]) => {
                let mut csv = String::from("start,end,status,event type,name,email\n");
                for b in &self.bookings {
                    csv.push_str(&format!(
                        "{},{},{},{},{},{}\n",
                        b.start,
                        b.end,
                        to_value(&b.status).as_str().unwrap_or(""),
                        b.event_type.title,
                        b.name,
                        b.email
                    ));
                }
                Ok(Reply {
                    status: StatusCode::OK,
                    body: csv.into_bytes(),
                    retry_after: None,
                })
            }
            (&Method::GET, ["bookings", id]) => match self.bookings.iter().find(|b| b.id == *id) {
                Some(b) => ok(to_value(b)),
                None => not_found(),
            },
            (&Method::PATCH, ["bookings", id]) => {
                let Some(b) = self.bookings.iter_mut().find(|b| b.id == *id) else {
                    return not_found();
                };
                if let Some(no_show) = body["noShow"].as_bool() {
                    b.no_show = no_show;
                }
                if let Some(note) = body["hostNote"].as_str() {
                    b.host_note = note.into();
                }
                ok(json!({ "booking": b }))
            }
            (&Method::POST, ["bookings", id, action]) => self.booking_action(id, action, &body),
            (&Method::GET, ["changes"]) => {
                let since: u64 = query.get("since").and_then(|s| s.parse().ok()).unwrap_or(0);
                let seq = self.changes.last().map_or(0, |c| c.seq);
                let changes: Vec<&Change> = self.changes.iter().filter(|c| c.seq > since).collect();
                ok(json!({ "changes": changes, "seq": seq }))
            }
            (&Method::GET, ["webhooks"]) => ok(json!({ "webhooks": self.webhooks })),
            (&Method::PUT, ["webhooks", id]) => {
                let mut hook: Webhook = serde_json::from_value(body).unwrap_or_default();
                hook.id = (*id).into();
                if hook.secret.is_empty() {
                    hook.secret = format!("whsec_{}", self.id(""));
                }
                self.webhooks.retain(|w| w.id != *id);
                self.webhooks.push(hook.clone());
                ok(to_value(&hook))
            }
            (&Method::DELETE, ["webhooks", id]) => {
                self.webhooks.retain(|w| w.id != *id);
                no_content()
            }
            (&Method::GET, ["insights"]) => {
                let mut by_type: BTreeMap<String, (u32, u32)> = BTreeMap::new();
                let mut weekday = vec![0u32; 7];
                let mut hour = vec![0u32; 24];
                for b in &self.bookings {
                    let entry = by_type.entry(b.event_type_id.clone()).or_default();
                    if b.status == BookingStatus::Canceled {
                        entry.1 += 1;
                    } else {
                        entry.0 += 1;
                    }
                    if let Ok(t) = b.start.parse::<Timestamp>() {
                        let zoned = t.to_zoned(TimeZone::UTC);
                        weekday[zoned.weekday().to_sunday_zero_offset() as usize] += 1;
                        hour[zoned.hour() as usize] += 1;
                    }
                }
                ok(json!({
                    "byEventType": by_type.into_iter().map(|(id, (booked, canceled))|
                        json!({ "eventTypeId": id, "booked": booked, "canceled": canceled })).collect::<Vec<_>>(),
                    "byWeekday": weekday, "byHour": hour
                }))
            }
            _ => status(StatusCode::NOT_FOUND, "not_found", "No such call.", None),
        }
    }

    fn slug_check(&self, slug: &str, own: &str) -> SlugCheck {
        let taken = |s: &str| {
            RESERVED.contains(&s) || self.host.as_ref().is_some_and(|h| h.slug == s && s != own)
        };
        let valid = !slug.is_empty()
            && slug.len() <= 40
            && slug
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if valid && !taken(slug) {
            return SlugCheck {
                free: true,
                suggestions: Vec::new(),
            };
        }
        let base: String = slug
            .to_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let base = if base.trim_matches('-').is_empty() {
            "me".to_owned()
        } else {
            base.trim_matches('-').to_owned()
        };
        let suggestions = [
            format!("{base}-meet"),
            format!("{base}-2"),
            format!("{base}-3"),
        ]
        .into_iter()
        .filter(|s| !taken(s))
        .take(2)
        .collect();
        SlugCheck {
            free: false,
            suggestions,
        }
    }

    fn sign_up(&mut self, body: &Value) -> Result<Reply> {
        let slug = body["slug"].as_str().unwrap_or("");
        if !self.slug_check(slug, "").free {
            return status(
                StatusCode::CONFLICT,
                "slug_taken",
                &format!("{}/{slug} is taken", crate::wire::link_base(BASE)),
                Some("slug"),
            );
        }
        let id = self.id("h");
        self.host = Some(Host {
            id: id.clone(),
            slug: slug.into(),
            name: body["name"].as_str().unwrap_or("").into(),
            email: body["email"].as_str().unwrap_or("").into(),
            timezone: body["timezone"].as_str().unwrap_or("UTC").into(),
            welcome: String::new(),
            avatar_url: None,
            brand_color: None,
            notify_email: true,
            url: format!("{BASE}/{slug}"),
            locale: body["locale"].as_str().map(Into::into),
        });
        Ok(Reply::json(
            StatusCode::CREATED,
            &json!({ "hostId": id, "apiKey": DEMO_KEY, "url": format!("{BASE}/{slug}") }),
        ))
    }

    fn patch_host(&mut self, body: &Value) -> Result<Reply> {
        if let Some(slug) = body["slug"].as_str() {
            let own = self
                .host
                .as_ref()
                .map(|h| h.slug.clone())
                .unwrap_or_default();
            if slug != own && !self.slug_check(slug, &own).free {
                return status(
                    StatusCode::CONFLICT,
                    "slug_taken",
                    &format!("{}/{slug} is taken", crate::wire::link_base(BASE)),
                    Some("slug"),
                );
            }
        }
        let Some(host) = &mut self.host else {
            return not_found();
        };
        if let Some(slug) = body["slug"].as_str() {
            host.slug = slug.into();
            host.url = format!("{BASE}/{slug}");
        }
        for (key, field) in [
            ("name", &mut host.name),
            ("welcome", &mut host.welcome),
            ("timezone", &mut host.timezone),
            ("email", &mut host.email),
        ] {
            if let Some(v) = body[key].as_str() {
                *field = v.into();
            }
        }
        if let Some(v) = body["notifyEmail"].as_bool() {
            host.notify_email = v;
        }
        if body.get("avatarUrl").is_some() {
            host.avatar_url = body["avatarUrl"].as_str().map(Into::into);
        }
        if body.get("brandColor").is_some() {
            host.brand_color = body["brandColor"].as_str().map(Into::into);
        }
        ok(to_value(&host))
    }

    fn put_connection(&mut self, id: &str, body: &Value) -> Result<Reply> {
        let kind = match body["kind"].as_str() {
            Some("google") => ConnectionKind::Google,
            Some("caldav") => ConnectionKind::CalDav,
            _ => {
                return status(
                    StatusCode::BAD_REQUEST,
                    "bad_request",
                    "Unknown access.",
                    None,
                );
            }
        };
        let secret = match kind {
            ConnectionKind::Google => body["refreshToken"].as_str(),
            ConnectionKind::CalDav => body["password"].as_str(),
        };
        if secret.is_none_or(str::is_empty) {
            return status(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid",
                "The calendar did not accept this access.",
                Some(if kind == ConnectionKind::Google {
                    "refreshToken"
                } else {
                    "password"
                }),
            );
        }
        let connection = Connection {
            id: id.into(),
            kind,
            account: body["account"].as_str().unwrap_or("").into(),
            status: ConnectionStatus::Ok,
            error: None,
        };
        self.connections.insert(id.into(), connection.clone());
        ok(json!({ "connection": connection }))
    }

    fn put_event_type(&mut self, id: &str, body: Value) -> Result<Reply> {
        let Ok(mut et) = serde_json::from_value::<EventType>(body) else {
            return status(
                StatusCode::BAD_REQUEST,
                "bad_request",
                "Not an event type.",
                None,
            );
        };
        et.id = id.into();
        if et.title.trim().is_empty() {
            return status(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid",
                "Give the event type a name.",
                Some("title"),
            );
        }
        if et.slug.is_empty()
            || !self.slug_check(&et.slug, "").free && RESERVED.contains(&et.slug.as_str())
        {
            return status(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid",
                "Use letters, numbers and dashes in the link.",
                Some("slug"),
            );
        }
        if self
            .event_types
            .iter()
            .any(|e| e.id != id && e.slug == et.slug)
        {
            return status(
                StatusCode::CONFLICT,
                "slug_taken",
                &format!("The link {} is taken", et.slug),
                Some("slug"),
            );
        }
        if !self.schedules.iter().any(|s| s.id == et.config.schedule_id) {
            return status(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid",
                "Pick a schedule.",
                Some("scheduleId"),
            );
        }
        let host = self
            .host
            .as_ref()
            .map(|h| h.slug.clone())
            .unwrap_or_default();
        et.url = match et.kind {
            EventKind::Standard => format!("{BASE}/{host}/{}", et.slug),
            EventKind::OneOff => format!("{BASE}/s/{}", et.id),
        };
        match self.event_types.iter_mut().find(|e| e.id == id) {
            Some(old) => *old = et.clone(),
            None => self.event_types.push(et.clone()),
        }
        ok(to_value(&et))
    }

    fn one_off(&mut self, body: &Value) -> Result<Reply> {
        let id = self.id("oo");
        let slots: Vec<i64> = body["slots"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| s.as_str()?.parse::<Timestamp>().ok())
            .map(|t| t.as_millisecond())
            .collect();
        if slots.is_empty() {
            return status(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid",
                "Pick at least one time.",
                Some("slots"),
            );
        }
        let duration = body["duration"].as_u64().unwrap_or(30) as u32;
        let schedule = self
            .schedules
            .first()
            .map(|s| s.id.clone())
            .unwrap_or_default();
        let et = EventType {
            url: format!("{BASE}/s/{id}"),
            id: id.clone(),
            slug: id.clone(),
            title: body["title"].as_str().unwrap_or("Meeting").into(),
            description: body["description"].as_str().unwrap_or("").into(),
            secret: true,
            active: true,
            kind: EventKind::OneOff,
            config: EventTypeConfig {
                durations: vec![duration],
                default_duration: duration,
                locations: serde_json::from_value(body["location"].clone())
                    .map(|l| vec![l])
                    .unwrap_or_default(),
                schedule_id: schedule,
                fixed_slots: Some(slots),
                ..Default::default()
            },
            position: self.event_types.len() as u32,
        };
        self.event_types.push(et.clone());
        ok(json!({ "eventType": et, "url": et.url }))
    }

    fn booking_action(&mut self, id: &str, action: &str, body: &Value) -> Result<Reply> {
        let now = self.now;
        let Some(index) = self.bookings.iter().position(|b| b.id == id) else {
            return not_found();
        };
        let message = body["message"].as_str().unwrap_or("");
        let change = {
            let b = &mut self.bookings[index];
            match action {
                "cancel" => {
                    b.status = BookingStatus::Canceled;
                    b.canceled_by = Some(CanceledBy::Host);
                    b.cancel_reason = message.into();
                    Some(ChangeKind::Canceled)
                }
                "reschedule" => {
                    let Some(start) = body["start"]
                        .as_str()
                        .and_then(|s| s.parse::<Timestamp>().ok())
                    else {
                        return status(
                            StatusCode::UNPROCESSABLE_ENTITY,
                            "invalid",
                            "Pick a new time.",
                            Some("start"),
                        );
                    };
                    let length = span_minutes(b);
                    b.rescheduled_from = Some(b.start.clone());
                    b.start = start.to_string();
                    b.end = (start + (length as i64).minutes()).to_string();
                    Some(ChangeKind::Rescheduled)
                }
                "ask-reschedule" => None,
                "approve" => {
                    b.status = BookingStatus::Confirmed;
                    Some(ChangeKind::Approved)
                }
                "decline" => {
                    b.status = BookingStatus::Declined;
                    b.cancel_reason = message.into();
                    Some(ChangeKind::Declined)
                }
                _ => return not_found(),
            }
        };
        let _ = now;
        if let Some(kind) = change {
            self.change(kind, id);
        }
        ok(json!({ "booking": self.bookings[index] }))
    }

    /// Free times of `et` from the schedule and the bookings, `from` to `to` in `tz`.
    fn slots(&self, et: &EventType, from: &str, to: &str, tz: &str, duration: u32) -> Slots {
        let zone = TimeZone::get(tz).unwrap_or(TimeZone::UTC);
        let (Ok(from), Ok(to)) = (from.parse::<Date>(), to.parse::<Date>()) else {
            return Slots::default();
        };
        let now = Timestamp::from_millisecond(self.now).unwrap_or(Timestamp::UNIX_EPOCH);
        let earliest = now + (et.config.min_notice as i64).minutes();
        let latest = match &et.config.horizon {
            Horizon::Rolling { days } => Some(now + (*days as i64 * 24).hours()),
            _ => None,
        };
        let busy: Vec<(Timestamp, Timestamp)> = self
            .bookings
            .iter()
            .filter(|b| matches!(b.status, BookingStatus::Confirmed | BookingStatus::Pending))
            .filter_map(|b| Some((b.start.parse().ok()?, b.end.parse().ok()?)))
            .collect();
        let free = |start: Timestamp| {
            let end = start + (duration as i64).minutes();
            start >= earliest
                && latest.is_none_or(|l| start <= l)
                && !busy.iter().any(|(s, e)| start < *e && end > *s)
        };
        let mut found: Vec<Timestamp> = match &et.config.fixed_slots {
            Some(fixed) => fixed
                .iter()
                .filter_map(|ms| Timestamp::from_millisecond(*ms).ok())
                .filter(|t| free(*t))
                .collect(),
            None => {
                let Some(schedule) = self
                    .schedules
                    .iter()
                    .find(|s| s.id == et.config.schedule_id)
                else {
                    return Slots::default();
                };
                let home = TimeZone::get(&schedule.timezone).unwrap_or(TimeZone::UTC);
                let mut times = Vec::new();
                // One day more on each side: the zones can differ by a day.
                let mut day = from.checked_sub(1.day()).unwrap_or(from);
                let last = to.checked_add(1.day()).unwrap_or(to);
                let step = et.config.increment.max(5);
                while day <= last {
                    let key = day.to_string();
                    let ranges = schedule.overrides.get(&key).cloned().unwrap_or_else(|| {
                        let weekday = day.weekday().to_sunday_zero_offset() as usize;
                        schedule.weekly.get(weekday).cloned().unwrap_or_default()
                    });
                    for (start, end) in ranges {
                        let mut minute = start;
                        while minute + duration <= end {
                            let at = day.at((minute / 60) as i8, (minute % 60) as i8, 0, 0);
                            if let Ok(t) = home.to_timestamp(at)
                                && free(t)
                            {
                                times.push(t);
                            }
                            minute += step;
                        }
                    }
                    day = match day.checked_add(1.day()) {
                        Ok(d) => d,
                        Err(_) => break,
                    };
                }
                times
            }
        };
        found.sort();
        let mut days: Vec<SlotDay> = Vec::new();
        let mut day = from;
        while day <= to {
            days.push(SlotDay {
                date: day.to_string(),
                slots: Vec::new(),
            });
            day = match day.checked_add(1.day()) {
                Ok(d) => d,
                Err(_) => break,
            };
        }
        let mut next = None;
        for t in found {
            let date = t.to_zoned(zone.clone()).date();
            if let Some(slot_day) = days.iter_mut().find(|d| d.date == date.to_string()) {
                slot_day.slots.push(Slot {
                    start: t.to_string(),
                    seats_left: (et.config.seats > 1).then_some(et.config.seats),
                });
            } else if date > to && next.is_none() {
                next = Some(date.to_string());
            }
        }
        Slots {
            timezone: tz.into(),
            days,
            next,
        }
    }

    fn booking(
        &self,
        id: &str,
        et: &EventType,
        start: Timestamp,
        name: &str,
        email: &str,
        status: BookingStatus,
    ) -> Booking {
        let host = self.host.clone().unwrap_or_default();
        let end = start + (et.config.default_duration as i64).minutes();
        let location = et.config.locations.first().map(|l| LocationLabel {
            kind: l.kind,
            label: match l.kind {
                LocationKind::Meet => "Google Meet".into(),
                LocationKind::Jitsi => "Jitsi".into(),
                LocationKind::PhoneHost | LocationKind::PhoneInvitee => "Phone call".into(),
                _ => l.value.clone().unwrap_or_default(),
            },
        });
        let place = match location.as_ref().map(|l| l.kind) {
            Some(LocationKind::Meet) if status == BookingStatus::Confirmed => {
                format!("https://meet.example.com/{id}")
            }
            Some(LocationKind::Address | LocationKind::Text | LocationKind::Link) => {
                et.config.locations[0].value.clone().unwrap_or_default()
            }
            _ => String::new(),
        };
        Booking {
            id: id.into(),
            token: format!("t-{id}"),
            status,
            start: start.to_string(),
            end: end.to_string(),
            timezone: "Europe/Berlin".into(),
            host: HostRef {
                name: host.name.clone(),
                slug: host.slug.clone(),
                email: host.email.clone(),
            },
            event_type: EventTypeRef {
                title: et.title.clone(),
                slug: et.slug.clone(),
            },
            event_type_id: et.id.clone(),
            name: name.into(),
            email: email.into(),
            location,
            place,
            can_cancel: true,
            can_reschedule: true,
            created_at: Timestamp::from_millisecond(self.now)
                .map(|t| t.to_string())
                .unwrap_or_default(),
            ..Default::default()
        }
    }

    fn seed(&mut self) {
        self.host = Some(Host {
            id: "h1".into(),
            slug: "hossam".into(),
            name: "Hossam Saraya".into(),
            email: "hossam@example.com".into(),
            timezone: "Europe/Berlin".into(),
            welcome: "Pick a time that works for you.".into(),
            avatar_url: None,
            brand_color: None,
            notify_email: true,
            url: format!("{BASE}/hossam"),
            locale: Some("en".into()),
        });
        // The demo accounts (`demo.json`): Gmail is Google, Fastmail and Work are CalDAV.
        for (id, kind, account) in [
            ("1", ConnectionKind::Google, "hossam@example.com"),
            ("2", ConnectionKind::CalDav, "me@fastmail.com"),
            ("3", ConnectionKind::CalDav, "hossam@hyperbox.email"),
        ] {
            self.connections.insert(
                id.into(),
                Connection {
                    id: id.into(),
                    kind,
                    account: account.into(),
                    status: ConnectionStatus::Ok,
                    error: None,
                },
            );
        }
        let choice = |connection: &str, name: &str, target: bool| CalendarChoice {
            connection_id: connection.into(),
            remote_id: name.into(),
            name: name.into(),
            check_busy: true,
            target,
        };
        self.calendars = vec![
            choice("1", "Personal", true),
            choice("1", "Family", false),
            choice("2", "Team", false),
            choice("2", "Interviews", false),
            choice("3", "Projects", false),
            choice("3", "On call", false),
        ];
        let mut working = Schedule::working_hours("s1", "Working hours", "Europe/Berlin");
        working.overrides =
            BTreeMap::from([("2026-12-24".into(), vec![]), ("2026-12-31".into(), vec![])]);
        self.schedules = vec![
            working,
            Schedule {
                id: "s2".into(),
                name: "Evenings".into(),
                timezone: "Europe/Berlin".into(),
                weekly: vec![
                    vec![],
                    vec![],
                    vec![(1080, 1260)],
                    vec![],
                    vec![(1080, 1260)],
                    vec![],
                    vec![],
                ],
                overrides: BTreeMap::new(),
            },
        ];
        let topic = Question {
            id: "q1".into(),
            label: "What would you like to talk about?".into(),
            kind: QuestionKind::Text,
            required: false,
            options: None,
        };
        self.event_types = vec![
            EventType {
                id: "et1".into(),
                slug: "30-min-meeting".into(),
                title: "30 min meeting".into(),
                description: "A short call to meet and see how I can help.".into(),
                active: true,
                url: format!("{BASE}/hossam/30-min-meeting"),
                config: EventTypeConfig {
                    schedule_id: "s1".into(),
                    questions: vec![topic.clone()],
                    ..Default::default()
                },
                position: 0,
                ..Default::default()
            },
            EventType {
                id: "et2".into(),
                slug: "intro-call".into(),
                title: "Intro call".into(),
                description: "Twenty minutes to get to know each other.".into(),
                secret: true,
                active: true,
                url: format!("{BASE}/hossam/intro-call"),
                config: EventTypeConfig {
                    durations: vec![20],
                    default_duration: 20,
                    schedule_id: "s1".into(),
                    questions: vec![topic.clone()],
                    color: 2,
                    ..Default::default()
                },
                position: 1,
                ..Default::default()
            },
            EventType {
                id: "et3".into(),
                slug: "consulting".into(),
                title: "Consulting session".into(),
                description: "A working session on your project.".into(),
                active: true,
                url: format!("{BASE}/hossam/consulting"),
                config: EventTypeConfig {
                    durations: vec![60, 90],
                    default_duration: 60,
                    locations: vec![Location {
                        kind: LocationKind::Address,
                        value: Some("Example Street 1, Berlin".into()),
                    }],
                    schedule_id: "s2".into(),
                    requires_approval: true,
                    buffer_after: 15,
                    max_per_day: Some(2),
                    questions: vec![topic],
                    color: 3,
                    ..Default::default()
                },
                position: 2,
                ..Default::default()
            },
        ];
        // The artboards' bookings (Berlin times): Omar today at 11:30 (past at the demo's
        // 14:20), Lena tomorrow at 15:00, Daniel on Monday, Karim waiting for the host's OK.
        let at = |text: &str| text.parse::<Timestamp>().unwrap_or(Timestamp::UNIX_EPOCH);
        let et = self.event_types.clone();
        let answer = |b: &mut Booking, text: &str| {
            b.answers.insert("q1".into(), Answer::One(text.into()));
        };
        let mut lena = self.booking(
            "b1",
            &et[1],
            at("2026-11-13T14:00:00Z"),
            "Lena Fischer",
            "lena@example.com",
            BookingStatus::Confirmed,
        );
        lena.timezone = "Europe/London".into();
        lena.created_at = "2026-11-11T08:14:00Z".into();
        answer(
            &mut lena,
            "A new website for our studio, and how long it would take.",
        );
        let mut daniel = self.booking(
            "b2",
            &et[0],
            at("2026-11-16T09:00:00Z"),
            "Daniel Weber",
            "daniel@example.net",
            BookingStatus::Confirmed,
        );
        daniel.guests = vec!["mia@example.net".into()];
        daniel.created_at = "2026-11-12T07:02:00Z".into();
        daniel.rescheduled_from = Some("2026-11-13T09:00:00Z".into());
        answer(&mut daniel, "Your rates for a two-week project.");
        let mut karim = self.booking(
            "b3",
            &et[2],
            at("2026-11-17T13:00:00Z"),
            "Karim Mansour",
            "karim@example.com",
            BookingStatus::Pending,
        );
        karim.timezone = "Africa/Cairo".into();
        karim.created_at = "2026-11-12T12:40:00Z".into();
        answer(&mut karim, "Review of the contract terms in section 4.");
        let mut omar = self.booking(
            "b4",
            &et[0],
            at("2026-11-12T10:30:00Z"),
            "Omar Ali",
            "omar@example.com",
            BookingStatus::Confirmed,
        );
        omar.timezone = "Africa/Cairo".into();
        omar.created_at = "2026-11-09T16:05:00Z".into();
        answer(
            &mut omar,
            "Feedback on the onboarding flow before our launch.",
        );
        let mut jonas = self.booking(
            "b5",
            &et[1],
            at("2026-11-13T09:00:00Z"),
            "Jonas Weber",
            "jonas@example.com",
            BookingStatus::Canceled,
        );
        jonas.canceled_by = Some(CanceledBy::Invitee);
        jonas.cancel_reason = "My travel plans changed.".into();
        self.bookings = vec![lena, daniel, karim, omar, jonas];
        for id in ["b1", "b2", "b3", "b4", "b5"] {
            self.change(ChangeKind::Created, id);
        }
        self.next = 100;
    }
}

fn span_minutes(b: &Booking) -> u32 {
    match (b.start.parse::<Timestamp>(), b.end.parse::<Timestamp>()) {
        (Ok(s), Ok(e)) => ((e.as_second() - s.as_second()) / 60).max(0) as u32,
        _ => 30,
    }
}

/// The calendars of a demo account, as the provider lists them now (`demo.json`'s addresses):
/// the demo calendar's names, with the read-only ones of the artboards. Only Google names a main
/// calendar; CalDAV has none.
fn demo_calendars(account: &str) -> Vec<RemoteCalendar> {
    let google = account.contains("gmail");
    let list: &[(&str, bool)] = if account.contains("fastmail") {
        &[("Team", true), ("Interviews", true), ("Releases", false)]
    } else if account.contains("hyperbox") {
        &[("Projects", true), ("On call", true)]
    } else {
        &[("Personal", true), ("Family", true), ("Birthdays", false)]
    };
    list.iter()
        .enumerate()
        .map(|(i, &(name, writable))| RemoteCalendar {
            remote_id: name.into(),
            name: name.into(),
            primary: google && i == 0,
            writable,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::Client;

    /// 2026-11-10 10:00 UTC, as `hyperbox_demo::DEMO_NOW`.
    const NOW: i64 = 1_794_304_800_000;

    #[tokio::test]
    async fn sign_up_then_event_types_and_free_times() {
        let demo = Arc::new(DemoService::new(NOW));
        let client = Client::new(demo.clone());
        assert!(!client.slug_check("lina").await.unwrap().free);
        assert_eq!(
            client.slug_check("lina").await.unwrap().suggestions,
            ["lina-meet", "lina-2"]
        );
        let done = client
            .sign_up(&SignUp {
                slug: "hossam".into(),
                name: "Hossam".into(),
                email: "hossam@example.com".into(),
                timezone: "Europe/Berlin".into(),
                locale: None,
            })
            .await
            .unwrap();
        let client = client.with_key(&done.api_key);
        let schedule = Schedule::working_hours("s1", "Working hours", "Europe/Berlin");
        client.put_schedule(&schedule).await.unwrap();
        let et = client
            .put_event_type(&EventType {
                id: "et1".into(),
                slug: "30min".into(),
                title: "30 min meeting".into(),
                active: true,
                config: EventTypeConfig {
                    schedule_id: "s1".into(),
                    ..Default::default()
                },
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(et.url, format!("{BASE}/hossam/30min"));
        // Wednesday 2026-11-11 in Berlin: 09:00 to 16:30, every 30 minutes.
        let slots = client
            .slots(
                "et1",
                &SlotQuery {
                    from: "2026-11-11".into(),
                    to: "2026-11-11".into(),
                    timezone: "Europe/Berlin".into(),
                    duration: None,
                },
            )
            .await
            .unwrap();
        let day = &slots.days[0];
        assert_eq!(day.slots.len(), 16);
        assert_eq!(day.slots[0].start, "2026-11-11T08:00:00Z");
        // Tuesday the 10th: 4 hours of notice from 10:00 UTC leaves 15:00 and later (Berlin).
        let today = client
            .slots(
                "et1",
                &SlotQuery {
                    from: "2026-11-10".into(),
                    to: "2026-11-10".into(),
                    timezone: "Europe/Berlin".into(),
                    duration: None,
                },
            )
            .await
            .unwrap();
        assert_eq!(today.days[0].slots[0].start, "2026-11-10T14:00:00Z");
        assert_eq!(today.next.as_deref(), Some("2026-11-11"));
    }

    #[tokio::test]
    async fn a_booking_shows_in_changes_and_blocks_its_time() {
        let demo = Arc::new(DemoService::signed_up(NOW));
        let client = Client::new(demo.clone()).with_key(DEMO_KEY);
        let seq = client.changes(0).await.unwrap().seq;
        let id = demo
            .book(
                "intro-call",
                "2026-11-11T08:00:00Z",
                "Dalia Mansour",
                "dalia@example.com",
            )
            .unwrap();
        let changes = client.changes(seq).await.unwrap();
        assert_eq!(changes.changes.len(), 1);
        assert_eq!(changes.changes[0].booking_id, id);
        let slots = client
            .slots(
                "et2",
                &SlotQuery {
                    from: "2026-11-11".into(),
                    to: "2026-11-11".into(),
                    timezone: "UTC".into(),
                    duration: None,
                },
            )
            .await
            .unwrap();
        assert!(
            !slots.days[0]
                .slots
                .iter()
                .any(|s| s.start == "2026-11-11T08:00:00Z")
        );
        client.cancel(&id, "Sorry").await.unwrap();
        let after = client.changes(seq + 1).await.unwrap();
        assert_eq!(after.changes[0].kind, ChangeKind::Canceled);
    }

    #[tokio::test]
    async fn a_taken_link_and_an_unreachable_service() {
        let demo = Arc::new(DemoService::signed_up(NOW));
        let client = Client::new(demo.clone()).with_key(DEMO_KEY);
        let mut et = client.event_types().await.unwrap()[1].clone();
        et.slug = "30-min-meeting".into();
        let failure = client.put_event_type(&et).await.unwrap_err();
        assert!(failure.is("slug_taken"));
        demo.set_reachable(false);
        let failure = client.host().await.unwrap_err();
        assert_eq!(failure.text(), crate::UNREACHABLE);
    }
}
