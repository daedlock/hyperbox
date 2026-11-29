//! Google Calendar window sync and event mutations. Reads are not expanded (P-15): a series
//! comes as its master with `recurrence[]`, which `hyperbox-ical` expands locally, and its
//! changed or deleted occurrences come as exceptions keyed by the series and their original
//! start. Google is a windowed backend (docs/adr/0016 D5): a sync token keeps the bounds of the
//! request that made it, so the cursor carries that window, and a window it does not cover is
//! read as a new snapshot.
mod actions;
mod cursor;
mod put;
mod source;
mod wire;
#[cfg(test)]
mod wire_fuzz;
pub use source::{GoogleCalendarSource, capabilities};
pub use wire::SavedEvent;

use std::{collections::HashSet, sync::Arc, time::Duration};

use hyperbox_core::{
    contract::calendar::{
        CalendarCursor, CalendarItem, CalendarPage, CalendarRange, Coverage, Event as Values,
        ItemKey, ItemKind, ObjectInfo, Occurrence, Recurrence as Rules, RemoteEvent, When,
    },
    contract::{Error, Result, source::TokenSource},
};
use hyperbox_net::http::retry_after;
use hyperbox_net::{Answer, Budget, Gate, Http, Lane, Limiter, Transport};
use jiff::Timestamp;
use reqwest::{
    Method, StatusCode, Url,
    header::{self, HeaderMap, HeaderValue},
};
use serde::de::DeserializeOwned;
use tokio::{sync::Mutex, time::Instant};
use wire::{CalendarEntry, Event, Page, Read};

use crate::http::{builder, loopback};

pub const BASE_URL: &str = "https://www.googleapis.com";
/// The body limit of a Google Calendar API answer (matches CalDAV and Graph).
const RESPONSE_LIMIT: usize = 32 << 20;
const CALENDAR_FIELDS: &str = "kind,etag,nextPageToken,items(id,summary,summaryOverride,primary,timeZone,accessRole,backgroundColor)";
const EVENT_FIELDS: &str = "kind,nextPageToken,nextSyncToken,items(id,etag,htmlLink,recurringEventId,originalStartTime,recurrence,status,summary,visibility,start,end,location,description,hangoutLink,conferenceData(entryPoints(entryPointType,uri),createRequest(status(statusCode)),conferenceSolution(key(type))),creator(email),organizer(email,self),attendees(displayName,email,responseStatus,organizer,self))";

// Google can keep an etag when read-only calendar properties or ACLs change.
const FULL_LIST_INTERVAL: Duration = Duration::from_secs(5 * 60);

struct CachedList {
    etag: HeaderValue,
    fetched: Instant,
    calendars: Vec<RemoteCalendar>,
}

pub struct GoogleCalendar {
    http: Http,
    base: Url,
    token: Arc<dyn TokenSource>,
    limiter: Arc<RequestLimiter>,
    gate: Gate,
    list: Mutex<Option<CachedList>>,
    response_limit: usize,
}

/// Paces the Calendar API requests of one Google account. Google's quota is per user (600
/// requests a minute, developers.google.com/workspace/calendar/api/guides/quota, read
/// 2026-11-14), so the reader and the writer client of an account share one limiter. Each grant has its own refresh gate.
pub struct RequestLimiter {
    limiter: Arc<Limiter>,
}

impl RequestLimiter {
    // 400 a minute, one every 150 ms: headroom for other Hyperbox clients on this account. Every
    // page and token retry spends a request. Halves down to 60/min on 429/rate-limit answers.
    const BUDGET: Budget = Budget {
        rate: 400.0 / 60.0,
        // 60 a minute.
        min_rate: 1.0,
        burst: 1.0,
    };

    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            limiter: Arc::new(Limiter::new(Self::BUDGET)),
        })
    }

    async fn wait(&self) {
        self.limiter.take(1, Lane::Sync).await;
    }

    async fn slow_down(&self) {
        self.limiter.slow_down().await;
    }
}

#[derive(Clone, Debug)]
pub struct RemoteCalendar {
    pub id: String,
    pub name: String,
    pub primary: bool,
    pub writable: bool,
    /// Google's `backgroundColor` (`#rrggbb`); `None` for any other value.
    pub color: Option<String>,
    timezone: String,
    account_address: String,
    pub owned: bool,
}

// On a shared calendar the main copy's organizer can be the calendar itself.
fn manages_event(
    account: &str,
    owns_calendar: bool,
    organizer_copy: bool,
    organizer: &str,
    creator: &str,
) -> bool {
    let matches_account = |email: &str| !account.is_empty() && account.eq_ignore_ascii_case(email);
    matches_account(organizer) || organizer_copy && (owns_calendar || matches_account(creator))
}

impl GoogleCalendar {
    pub fn new(token: Arc<dyn TokenSource>, base_url: &str) -> Result<Self> {
        Self::with_limiter(token, base_url, RequestLimiter::new())
    }

    /// A client that shares `limiter` with the account's other Calendar clients.
    pub fn with_limiter(
        token: Arc<dyn TokenSource>,
        base_url: &str,
        limiter: Arc<RequestLimiter>,
    ) -> Result<Self> {
        let base =
            Url::parse(base_url).map_err(|_| Error::Invalid("Invalid calendar URL".into()))?;
        let local_test = loopback(&base);
        if base.host_str().is_none()
            || !(base.scheme() == "https" || local_test && base.scheme() == "http")
        {
            return Err(Error::Invalid("Calendar requires HTTPS".into()));
        }
        let http = builder()
            .https_only(!local_test)
            .build(
                Arc::clone(&limiter.limiter),
                hyperbox_net::ErrorStatusHook(busy),
            )
            .map_err(|_| Error::Invalid("Could not start the calendar client".into()))?;
        Ok(Self {
            http,
            base,
            token,
            limiter,
            gate: Gate::default(),
            list: Mutex::new(None),
            response_limit: RESPONSE_LIMIT,
        })
    }

    #[cfg(test)]
    pub(crate) fn with_response_limit(mut self, bytes: usize) -> Self {
        self.response_limit = bytes;
        self
    }

    /// The person's visible calendars, including shared calendars with event read access.
    pub async fn calendars(&self) -> Result<Vec<RemoteCalendar>> {
        let mut cache = self.list.lock().await;
        let validator = cache
            .as_ref()
            .filter(|c| c.fetched.elapsed() < FULL_LIST_INTERVAL);
        let url = self.url(
            &["users", "me", "calendarList"],
            &[
                ("minAccessRole", "reader"),
                ("maxResults", "250"),
                ("fields", CALENDAR_FIELDS),
            ],
        )?;
        let response = self.get(url.clone(), validator.map(|c| &c.etag)).await?;
        if response.status == StatusCode::NOT_MODIFIED {
            return validator
                .map(|c| c.calendars.clone())
                .ok_or_else(invalid_response);
        }
        let http_etag = response.headers.get(header::ETAG).cloned();
        let first: Page<CalendarEntry> = json(&response)?;
        // A page-level etag cannot validate the collection when there are subsequent pages.
        let etag = if first.next_page_token.is_empty() {
            http_etag
                .or_else(|| {
                    first
                        .etag
                        .as_deref()
                        .and_then(|e| HeaderValue::from_str(e).ok())
                })
                .filter(valid_etag)
        } else {
            None
        };
        let mut entries = Vec::new();
        self.collect_pages("calendar#calendarList", &url, first, |entry| {
            entries.push(entry);
            Ok(())
        })
        .await?;
        let address = entries
            .iter()
            .find(|c| c.primary)
            .map(|c| c.id.clone())
            .unwrap_or_default();
        let mut calendars = Vec::with_capacity(entries.len());
        for entry in entries {
            if entry.id.is_empty() || matches!(entry.id.as_str(), "." | "..") {
                return Err(invalid_response());
            }
            let name = if entry.summary_override.is_empty() {
                entry.summary
            } else {
                entry.summary_override
            };
            calendars.push(RemoteCalendar {
                name: if name.is_empty() {
                    entry.id.clone()
                } else {
                    name
                },
                id: entry.id,
                primary: entry.primary,
                color: Some(entry.background_color).filter(|c| hex_color(c)),
                timezone: entry.time_zone,
                writable: matches!(entry.access_role.as_str(), "owner" | "writer"),
                owned: entry.access_role == "owner",
                account_address: address.clone(),
            });
        }
        calendars.sort_by_key(|c| !c.primary);
        *cache = etag.map(|etag| CachedList {
            etag,
            fetched: Instant::now(),
            calendars: calendars.clone(),
        });
        Ok(calendars)
    }

    /// One page of `calendar`'s changes since `cursor` (contract v15). A snapshot's items are
    /// the events that overlap the cursor's window. A delta has no bounds: each live event in it
    /// is an item, also one outside the window, as a week read may have saved it there; only a
    /// cancelled event is removed. Civil dates of all-day events are independent of the
    /// difference between the viewer's zone and the calendar's zone. Google refuses the date
    /// filters next to a sync token, so a snapshot's window is also applied locally.
    pub async fn changes(
        &self,
        calendar: &RemoteCalendar,
        window: &CalendarRange,
        cursor: Option<&CalendarCursor>,
    ) -> Result<CalendarPage> {
        let position = cursor::Position::resume(cursor, window)?;
        let range = &position.window;
        let invalid_range = || Error::Invalid("Invalid calendar date range".into());
        let (start_day, end_day) = cursor::days(range).ok_or_else(invalid_range)?;
        // UTC midnight +/- 24h covers local midnight in every Google Calendar time zone.
        const DAY_MS: i64 = 86_400_000;
        let timestamp = |ms| {
            Timestamp::from_millisecond(ms)
                .map(|t| t.to_string())
                .map_err(|_| invalid_range())
        };
        let min = timestamp(range.start_ms.min(start_day - DAY_MS))?;
        let max = timestamp(range.end_ms.max(end_day + DAY_MS))?;
        let mut query = vec![
            ("singleEvents", "false"),
            ("showDeleted", "true"),
            ("maxResults", "250"),
            ("fields", EVENT_FIELDS),
        ];
        match position.token.as_deref() {
            Some("") => return Err(Error::CursorExpired("Empty calendar sync token".into())),
            Some(token) => query.push(("syncToken", token)),
            None => {
                query.push(("timeMin", &min));
                query.push(("timeMax", &max));
            }
        }
        if let Some(page) = &position.page {
            query.push(("pageToken", page));
        }
        let url = self.url(&["calendars", &calendar.id, "events"], &query)?;
        let delta = position.token.is_some();
        // Next to a stored token, another 4xx refusal can only be about the token (Google
        // documents 410; it also sends 400 "invalid sync token"): it expires once, and the
        // snapshot that follows has no token to refuse.
        let refused_token = |s: StatusCode| {
            delta
                && s.is_client_error()
                && !matches!(
                    s,
                    StatusCode::UNAUTHORIZED
                        | StatusCode::FORBIDDEN
                        | StatusCode::TOO_MANY_REQUESTS
                )
        };
        let answer = self
            .request(
                || self.http.request(Method::GET, url.clone()),
                refused_token,
            )
            .await?;
        if refused_token(answer.status) {
            return Err(Error::CursorExpired(
                "Google Calendar refused the sync token".into(),
            ));
        }
        events_page(&answer.body, calendar, position)
    }

    fn url(&self, path: &[&str], query: &[(&str, &str)]) -> Result<Url> {
        let mut url = self.base.clone();
        url.path_segments_mut()
            .map_err(|_| Error::Invalid("Invalid calendar URL".into()))?
            .pop_if_empty()
            .extend(["calendar", "v3"])
            .extend(path);
        url.query_pairs_mut().extend_pairs(query);
        Ok(url)
    }

    async fn page<T: DeserializeOwned>(&self, url: Url) -> Result<Page<T>> {
        json(&self.get(url, None).await?)
    }

    async fn collect_pages<T: DeserializeOwned>(
        &self,
        kind: &str,
        url: &Url,
        mut page: Page<T>,
        mut item: impl FnMut(T) -> Result<()>,
    ) -> Result<Option<String>> {
        let mut seen = HashSet::new();
        loop {
            if page.kind != kind {
                return Err(invalid_response());
            }
            for value in page.items {
                item(value)?;
            }
            let next_page = page.next_page_token;
            if next_page.is_empty() {
                return Ok(page.next_sync_token.filter(|t| !t.is_empty()));
            }
            let mut page_url = url.clone();
            page_url
                .query_pairs_mut()
                .append_pair("pageToken", &next_page);
            if page.next_sync_token.is_some() || !seen.insert(next_page) {
                return Err(invalid_response());
            }
            page = self.page(page_url).await?;
        }
    }

    async fn get(&self, url: Url, etag: Option<&HeaderValue>) -> Result<Answer> {
        self.request(
            || {
                let request = self.http.request(Method::GET, url.clone());
                match etag {
                    Some(tag) => request.header(header::IF_NONE_MATCH, tag),
                    None => request,
                }
            },
            |s| etag.is_some() && s == StatusCode::NOT_MODIFIED,
        )
        .await
    }

    /// One request with the account's token, and once more with a new token after a 401: one
    /// client of the account refreshes it while the others wait at the gate. A second 401 is
    /// `Auth`. `accept`: statuses that are an answer, not an error.
    async fn request(
        &self,
        build: impl Fn() -> reqwest::RequestBuilder,
        accept: impl Fn(StatusCode) -> bool,
    ) -> Result<Answer> {
        let pass = self.gate.pass().await;
        let mut token = self.token.access_token().await?;
        for attempt in 0..2 {
            self.limiter.wait().await;
            let answer = self
                .http
                .send_limited(build().bearer_auth(&token), None, self.response_limit)
                .await
                .map_err(|e| match e {
                    Transport::Invalid(_) => Error::Invalid("Invalid calendar request".into()),
                    Transport::Offline(_) | Transport::Cut { .. } => {
                        Error::Offline("Could not reach Google Calendar".into())
                    }
                })?;
            if answer.refresh {
                if attempt == 0 {
                    token = self
                        .gate
                        .refresh(
                            pass,
                            || self.token.invalidate(&token),
                            || self.token.access_token(),
                        )
                        .await?;
                    continue;
                }
                self.token.invalidate(&token);
                return Err(Error::Auth("Sign in to Google Calendar again".into()));
            }
            if answer.status == StatusCode::TOO_MANY_REQUESTS
                || (answer.status == StatusCode::FORBIDDEN && answer.busy.is_some())
            {
                self.limiter.slow_down().await;
                return Err(response_error(answer));
            }
            if answer.too_large {
                return Err(Error::Server {
                    message: "Google Calendar sent an answer that is too large".into(),
                    retry_after: None,
                });
            }
            if answer.is_success() || accept(answer.status) {
                return Ok(answer);
            }
            return Err(response_error(answer));
        }
        unreachable!("one refresh attempt")
    }
}

/// One events page (contract v15) after `position`. `skipped` counts the events that could
/// not be read (a bad date, an end before the start, an unknown time zone): left out, not
/// fatal. A page that is not the documented JSON is `Server`.
fn events_page(
    body: &[u8],
    calendar: &RemoteCalendar,
    position: cursor::Position,
) -> Result<CalendarPage> {
    let page: Page<Event> = serde_json::from_slice(body).map_err(|_| invalid_response())?;
    if page.kind != "calendar#events" {
        return Err(invalid_response());
    }
    let delta = position.token.is_some();
    let range = &position.window;
    let mut out = CalendarPage {
        objects: Vec::new(),
        items: Vec::new(),
        removed: Vec::new(),
        cursor: CalendarCursor(String::new()),
        more: false,
        coverage: if delta {
            Coverage::Delta
        } else {
            Coverage::Window
        },
        skipped: 0,
    };
    for event in page.items {
        match event.read(calendar) {
            Err(_) => out.skipped += 1,
            // A deleted occurrence is in a snapshot too: the master still names it, so its key
            // is how the occurrence stays hidden.
            Ok(Read::Cancelled(key)) => {
                if delta || key.recurrence_id.is_some() {
                    out.removed.push(key);
                }
            }
            Ok(Read::Live(event, recurrence)) => {
                // Google's bounds decide which series a snapshot holds: a master's own times are
                // its first occurrence only.
                if !(delta || !recurrence.is_empty() || overlaps(&event.when, range)) {
                    continue;
                }
                match item(*event, &recurrence) {
                    Some(item) => add(&mut out, item),
                    None => out.skipped += 1,
                }
            }
        }
    }
    let next = if page.next_page_token.is_empty() {
        let token = page.next_sync_token.filter(|s| !s.is_empty());
        if delta && token.is_none() {
            return Err(invalid_response());
        }
        position.done(token)
    } else {
        if page.next_sync_token.is_some() {
            return Err(invalid_response());
        }
        out.more = true;
        position.next(page.next_page_token)
    };
    out.cursor = next.encode()?;
    Ok(out)
}

/// Whether an event overlaps the half-open window, in its own time domain.
fn overlaps(when: &When, window: &CalendarRange) -> bool {
    match when {
        When::AllDay { start, end } => *end > window.start_date && *start < window.end_date,
        When::Timed { start, end, .. } => *end > window.start_ms && *start < window.end_ms,
    }
}

/// The item a Google event is (contract v15): a master with its rules (`recurrence[]`); an
/// occurrence that differs from its series is an exception keyed by the series and its
/// RECURRENCE-ID; an occurrence without an original start stays a server instance keyed by
/// its own id; anything else is a single event. `None`: the rules do not read.
fn item(event: RemoteEvent, recurrence: &[String]) -> Option<CalendarItem> {
    let series = event.details.series_id.clone();
    let (key, kind) = match event.recurrence_id {
        Some(rid) if event.details.occurrence == Occurrence::Instance && !series.is_empty() => (
            ItemKey {
                uid: series,
                recurrence_id: Some(rid),
            },
            ItemKind::Exception,
        ),
        _ if !recurrence.is_empty() => {
            let rules = hyperbox_ical::recurrence_from_lines(&event.when, recurrence)?;
            (
                ItemKey {
                    uid: event.uid.clone(),
                    recurrence_id: None,
                },
                ItemKind::Master {
                    recurrence: Rules::Rule {
                        rrule: rules.rrule,
                        rdate: rules.rdate,
                        exdate: rules.exdate,
                    },
                },
            )
        }
        _ => (
            ItemKey {
                uid: event.uid.clone(),
                recurrence_id: None,
            },
            if event.details.occurrence == Occurrence::Single {
                ItemKind::Single
            } else {
                ItemKind::ServerInstance
            },
        ),
    };
    Some(CalendarItem {
        key,
        kind,
        instance: Some(event.uid),
        event: Values {
            title: event.title,
            when: event.when,
            details: event.details,
        },
    })
}

/// Adds an item and the object of a single event or a master: its revision is that event's
/// etag. An exception names no object: its master's revision is not in the page.
fn add(page: &mut CalendarPage, item: CalendarItem) {
    let etag = &item.event.details.etag;
    if matches!(item.kind, ItemKind::Single | ItemKind::Master { .. })
        && !page.objects.iter().any(|o| o.uid == item.key.uid)
    {
        page.objects.push(ObjectInfo {
            uid: item.key.uid.clone(),
            revision: Some(etag.clone()).filter(|e| !e.is_empty()),
            handle: item.key.uid.clone(),
            raw: None,
        });
    }
    page.items.push(item);
}

/// The `ResponseHook`: the seconds to wait after a "too much, slow down" answer (a 429, a 403
/// with a rate reason, a 5xx with `Retry-After`).
fn busy(status: StatusCode, headers: &HeaderMap, body: &[u8]) -> Option<u64> {
    let rate_limited = || {
        let body: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
        [
            "rateLimitExceeded",
            "userRateLimitExceeded",
            "dailyLimitExceeded",
        ]
        .into_iter()
        .any(|reason| has_reason(&body, reason))
    };
    match status {
        StatusCode::TOO_MANY_REQUESTS => retry_after(headers).or(Some(60)),
        StatusCode::FORBIDDEN if rate_limited() => retry_after(headers).or(Some(60)),
        s if s.is_server_error() => retry_after(headers),
        _ => None,
    }
}

/// Google's error body names a reason in `error.errors` or `error.details`.
fn has_reason(body: &serde_json::Value, reason: &str) -> bool {
    ["/error/errors", "/error/details"].iter().any(|path| {
        body.pointer(path)
            .and_then(|v| v.as_array())
            .is_some_and(|items| {
                items
                    .iter()
                    .any(|v| v.get("reason").and_then(|r| r.as_str()) == Some(reason))
            })
    })
}

/// The JSON of an answer, or `Server` when it is not the JSON the API documents.
pub(crate) fn json<T: DeserializeOwned>(answer: &Answer) -> Result<T> {
    serde_json::from_slice(&answer.body).map_err(|_| invalid_response())
}

/// Whether `color` is `#RRGGBB`: the only form the app reads, never a name or other text.
fn hex_color(color: &str) -> bool {
    color.len() == 7 && color.starts_with('#') && color[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

// Only a single entity-tag can identify this exact response. In particular, never send "*".
fn valid_etag(value: &HeaderValue) -> bool {
    let bytes = value.as_bytes();
    let tag = bytes.strip_prefix(b"W/").unwrap_or(bytes);
    tag.len() >= 2
        && tag[0] == b'"'
        && tag[tag.len() - 1] == b'"'
        && tag[1..tag.len() - 1]
            .iter()
            .all(|b| *b != b'"' && *b > 0x20 && *b != 0x7f)
}

fn invalid_response() -> Error {
    Error::Server {
        message: "Google Calendar returned an unreadable response".into(),
        retry_after: None,
    }
}

fn response_error(answer: Answer) -> Error {
    let status = answer.status;
    let body: serde_json::Value = serde_json::from_slice(&answer.body).unwrap_or_default();
    let has_reason = |reason: &str| has_reason(&body, reason);
    let message = body
        .pointer("/error/message")
        .and_then(|m| m.as_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match status {
        // Calendar use limits (external invitations, events) last hours or longer, so a retry
        // cannot help; the person decides. "Avoid Calendar use limits", Google Workspace Help.
        StatusCode::FORBIDDEN if has_reason("quotaExceeded") => Error::Rejected(
            "Google Calendar usage limits were reached, for example the number of guests you can invite. Invite fewer guests, or try again later"
                .into(),
        ),
        // Google sends this for a change to any shared property (title, time, guests).
        StatusCode::FORBIDDEN if has_reason("forbiddenForNonOrganizer") => {
            Error::Rejected("Only the organizer can change this event".into())
        }
        StatusCode::BAD_REQUEST if has_reason("invalidPageToken") || message.contains("page token") || message.contains("pagetoken") => Error::CursorExpired("Google Calendar page token expired".into()),
        StatusCode::BAD_REQUEST if message.contains("attendee") => Error::Rejected(
            "Google did not accept a guest. Check each guest's email address".into(),
        ),
        StatusCode::FORBIDDEN
            if has_reason("accessNotConfigured") || has_reason("SERVICE_DISABLED") =>
        {
            Error::Rejected(
                "Enable Google Calendar API in the Google Cloud project for Hyperbox, then retry"
                    .into(),
            )
        }
        // A busy answer: the hook held every lane of the account already.
        StatusCode::TOO_MANY_REQUESTS | StatusCode::FORBIDDEN if answer.busy.is_some() => {
            Error::Server {
                message: "Google Calendar has reached its request limit. Try again later".into(),
                retry_after: answer.busy,
            }
        }
        StatusCode::FORBIDDEN
            if has_reason("insufficientPermissions")
                || has_reason("ACCESS_TOKEN_SCOPE_INSUFFICIENT") =>
        {
            Error::Auth("Allow calendar access for this Google account".into())
        }
        StatusCode::FORBIDDEN => Error::Rejected("Google denied access to this calendar".into()),
        StatusCode::GONE => Error::CursorExpired("Google Calendar sync token expired".into()),
        StatusCode::NOT_FOUND => Error::NotFound("Google could not find this calendar".into()),
        status if status.is_server_error() => Error::Server {
            message: "Google Calendar is temporarily unavailable".into(),
            retry_after: answer.busy,
        },
        _ => Error::Rejected(format!(
            "Google Calendar refused the request (HTTP {})",
            status.as_u16()
        )),
    }
}
