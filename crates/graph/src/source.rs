//! [`Graph`] as the engine's calendar source (contract v15, docs/adr/0016 D5): the
//! read of the primary calendar through `calendarView/delta`, one engine page per Graph page.
//! The writes are in `put.rs`.
//!
//! - Keys: an event is keyed by its own immutable id, except an event that Hyperbox made: its
//!   `transactionId` (`hb1.<request>.<uid>`, `put.rs`) holds the client id the engine stored the
//!   create under, and the event is keyed by that id, so the next read names the same item. The
//!   source keeps, in memory, the Graph id of each such key it read or made (a removal names
//!   the Graph id only), and the cursor marks a calendar that has them, as for series below.
//!
//! - Primary calendar only: Microsoft documents `calendarView/delta` on v1.0 only for
//!   `/me/calendarView` (event: delta, page updated 2026-05-14). So `calendars` lists the
//!   primary calendar alone, read from `GET /me/calendar`: the `isDefaultCalendar` flags of the
//!   list can be missing (an empty list would delete the stored calendar) or be on a shared
//!   calendar too (its rows would be the primary's again). `changes` refuses any other id.
//! - The cursor holds the window, the step and Graph's link: a `nextLink` of a `Window` or a
//!   `Delta` page set, or the `deltaLink` of a finished one. A cursor for another window, or one
//!   whose link left Graph's root, starts a `Window` snapshot of the engine's window.
//! - The window in parts: Exchange expands every instance of a calendar view before its first
//!   page and refuses a view of more than its find limit (`ErrorExceededFindCountLimit`, a 500).
//!   A calendar with a few daily series passes it within the engine's three years. A refused
//!   part is split in two at a day's start and read again, down to one day (then `Rejected`).
//!   The cursor keeps the parts, each with its own link, so later sets read each part's delta
//!   in turn; one page set covers every part. An event that moves between parts is `@removed`
//!   in one part and live in the other, in either order: the removals of a set in parts wait
//!   for its last page, and leave only when no part gave the id live. That memory is not
//!   stored: a set in parts that a restart cut starts again as a `Window` snapshot.
//! - A single event is a `Single` item keyed by its own immutable id, with that id as
//!   `instance`: `@removed` carries only the id, so a removal names the same key and the store
//!   deletes only a SYNCED row of it.
//! - Series: Graph sends occurrences and exceptions, never masters. For each series an
//!   occurrence or an exception names, the source GETs the master once per page set and
//!   converts its pattern (`recurrence.rs`). A converted series is a `Master` item keyed by the
//!   master's id (the store expands it); its exceptions, and occurrences Outlook marks
//!   cancelled, are `Exception` items keyed by the series and their RECURRENCE-ID (the original
//!   start), with their own id as `instance`; its plain occurrences are not sent. A series that
//!   does not convert keeps the server's instances: `ServerInstance` items keyed by their own
//!   id, and a removal of the series key, so a stored master of an older pattern leaves.
//! - A removed occurrence or exception of a converted series comes as `@removed` with its id
//!   only. The source keeps, in memory, the series and RECURRENCE-ID of each one it read, and
//!   removes that key (the store keeps it as a removed occurrence) and reads the master again
//!   (a 404 removes the series with its rows). After a restart this memory is empty: a delta
//!   with an id it does not know, of a calendar with converted series (a mark in the cursor),
//!   becomes a `Window` snapshot, which removes what the server no longer has.
//! - A master that Graph answers with 404 while its occurrences are live, or refuses with
//!   another 4xx, makes its instances skipped (the sweep waits); a 403 or a master
//!   that does not read keeps the server's instances; a transient failure (5xx, 429, offline)
//!   fails the page, so the engine reads it again with the same cursor. None of them removes
//!   the series.
//! - Graph also sends `@removed` for events outside the window that changed there; the key then
//!   deletes the row only when the store holds it, and a later read of that week brings it back.
//! - An event this crate cannot read is left out and counted in `skipped`, never taken as a
//!   removal; the store does not sweep a snapshot with skips.
//! - A page Graph does not answer is an error (`Server`, `Offline`, …), never an empty page:
//!   an outage never looks like an empty calendar.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, MutexGuard};
use std::time::Duration;

use hyperbox_core::contract::calendar::{
    CalendarCapabilities, CalendarCursor, CalendarInfo, CalendarItem, CalendarObject, CalendarPage,
    CalendarRange, CalendarSource, ConferenceKind, ConferenceState, Coverage, Details,
    Event as Values, Guest, GuestStatus, ItemKey, ItemKind, ObjectInfo, Occurrence, Role,
    RoomState, Rsvp, Scheduling, When, WriteResult,
};
use hyperbox_core::contract::{self, BoxFuture};
use jiff::Timestamp;
use jiff::civil::Date;
use reqwest::{StatusCode, Url};
use serde_json::Value;

use crate::api::{self, PAGE_SIZE};
use crate::error::{self, Asked, Blocked, Error, Result};
use crate::event::{Event, EventType, Span};
use crate::{Calendar, Graph};
use crate::{put, recurrence};

/// How often the engine reads the window when nothing wakes it (as Google).
const POLL: Duration = Duration::from_secs(120);
/// `graph4`: the window in parts. An older cursor than `graph3` keyed series by their
/// instances, so its first read is a `Window` snapshot whose sweep removes them.
const CURSOR_TAG: &str = "graph4";
/// `graph3`: one window, read as one part.
const OLD_CURSOR_TAG: &str = "graph3";
/// Parts of the window at most: halving a 37-month window down to single days gives about
/// 1,100.
const MAX_PARTS: usize = 2_048;
/// At most this many occurrences are kept in memory; past it the memory starts again empty.
const MAX_MEMBERS: usize = 100_000;
/// Hosts of Outlook's own pages for an event (`webLink`).
const WEB_HOSTS: [&str; 3] = [
    "outlook.office365.com",
    "outlook.office.com",
    "outlook.live.com",
];

impl CalendarSource for Graph {
    fn capabilities(&self) -> CalendarCapabilities {
        CalendarCapabilities {
            scheduling: Scheduling::Provider,
            conferences: vec![ConferenceKind::Teams],
            poll: POLL,
            writes: true,
        }
    }

    fn calendars(&self) -> BoxFuture<'_, contract::Result<Vec<CalendarInfo>>> {
        Box::pin(async move {
            let primary = self.primary().await.map_err(|e| self.contract(e))?;
            let _ = self.primary_id.set(primary.id.clone());
            Ok(vec![info(primary)])
        })
    }

    fn changes<'a>(
        &'a self,
        calendar: &'a str,
        window: &'a CalendarRange,
        cursor: Option<&'a CalendarCursor>,
    ) -> BoxFuture<'a, contract::Result<CalendarPage>> {
        Box::pin(async move {
            if calendar != self.primary_id().await.map_err(|e| self.contract(e))? {
                return Err(contract::Error::Rejected(
                    "Hyperbox reads only the primary Outlook calendar".into(),
                ));
            }
            self.read(window, cursor)
                .await
                .map_err(|e| self.contract(e))
        })
    }

    fn put<'a>(
        &'a self,
        calendar: &'a str,
        object: &'a CalendarObject,
        previous: Option<&'a CalendarObject>,
        request: &'a str,
    ) -> BoxFuture<'a, contract::Result<WriteResult>> {
        Box::pin(async move {
            let calendar = self.writable(calendar).await?;
            self.put_object(&calendar, object, previous, request)
                .await
                .map_err(|e| self.contract(e))
        })
    }

    fn delete<'a>(
        &'a self,
        calendar: &'a str,
        uid: &'a str,
        revision: &'a str,
    ) -> BoxFuture<'a, contract::Result<WriteResult>> {
        Box::pin(async move {
            let calendar = self.writable(calendar).await?;
            self.delete_object(&calendar, uid, revision)
                .await
                .map_err(|e| self.contract(e))
        })
    }

    fn respond<'a>(
        &'a self,
        calendar: &'a str,
        key: &'a ItemKey,
        answer: Rsvp,
        notify: bool,
    ) -> BoxFuture<'a, contract::Result<WriteResult>> {
        Box::pin(async move {
            let calendar = self.writable(calendar).await?;
            self.respond_to(&calendar, key, answer, notify)
                .await
                .map_err(|e| self.contract(e))
        })
    }
}

/// `err`, with `page` (the admin-consent page of the client) as the `help` of a
/// refused consent that names none.
pub(crate) fn with_page(err: Error, page: Option<&crate::ConsentPage>) -> Error {
    match err {
        Error::Blocked {
            reason: Blocked::AdminConsent,
            help: None,
        } => Error::Blocked {
            reason: Blocked::AdminConsent,
            help: page.and_then(|page| page()),
        },
        err => err,
    }
}

fn info(calendar: Calendar) -> CalendarInfo {
    CalendarInfo {
        remote_id: calendar.id,
        name: calendar.name,
        primary: true,
        writable: calendar.can_edit,
        color: calendar.color,
        timezone: None,
    }
}

/// Where a page set is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// The next page of a `Window` snapshot.
    Window,
    /// The next page of a `Delta`.
    Delta,
    /// The set is finished: the link is the `deltaLink`.
    Done,
}

impl Step {
    fn name(self) -> &'static str {
        match self {
            Self::Window => "window",
            Self::Delta => "delta",
            Self::Done => "done",
        }
    }

    fn named(name: &str) -> Option<Self> {
        [Self::Window, Self::Delta, Self::Done]
            .into_iter()
            .find(|s| s.name() == name)
    }
}

/// The engine's cursor of the primary calendar.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Position {
    window: Span,
    step: Step,
    /// A converted series was read since the last fresh `Window` snapshot.
    series: bool,
    /// The page set: a new one gets a new number, so the memo can tell it holds this set's
    /// removals.
    round: u64,
    /// The part the next page is of; 0 when `Done`.
    at: usize,
    /// The window in parts, in order: one, unless Exchange refused a part as too large.
    parts: Vec<Part>,
}

/// One part of the window. It starts where the one before it ends (the first at the window's
/// start).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Part {
    end: Timestamp,
    /// The part's next page: a `nextLink`, or its `deltaLink`. `None`: a new read of the part
    /// (a `Window` snapshot only).
    link: Option<Url>,
}

impl Position {
    /// A `Window` snapshot of `window` in `parts`, in a new page set.
    fn snapshot(window: Span, parts: Vec<Timestamp>) -> Self {
        Self {
            window,
            step: Step::Window,
            series: false,
            round: new_round(),
            at: 0,
            parts: parts
                .into_iter()
                .map(|end| Part { end, link: None })
                .collect(),
        }
    }

    fn ends(&self) -> Vec<Timestamp> {
        self.parts.iter().map(|part| part.end).collect()
    }

    /// The span of the part the next page is of.
    fn part(&self) -> Span {
        let start = match self.at {
            0 => self.window.start,
            at => self.parts[at - 1].end,
        };
        Span {
            start,
            end: self.parts[self.at].end,
        }
    }

    /// Splits the current part in two at a day's start, so each half expands fewer instances;
    /// both halves are read anew. `false` when the part is too short to split.
    fn split(&mut self) -> bool {
        let Some(middle) = middle(&self.part()) else {
            return false;
        };
        self.parts[self.at].link = None;
        self.parts.insert(
            self.at,
            Part {
                end: middle,
                link: None,
            },
        );
        true
    }

    fn encode(&self) -> CalendarCursor {
        let Span { start, end } = self.window;
        let mut text = format!(
            "{CURSOR_TAG} {start} {end} {} {} {} {}",
            self.step.name(),
            u8::from(self.series),
            self.round,
            self.at
        );
        for part in &self.parts {
            let link = part.link.as_ref().map_or("-", Url::as_str);
            text.push_str(&format!(" {} {link}", part.end));
        }
        CalendarCursor(text)
    }

    /// `None` for a cursor of another build or backend, for parts that do not cover the window
    /// in order, and for a link off Graph's root: a stored value is not trusted with the token.
    /// A `graph3` cursor (one window, no parts) reads as one part.
    fn decode(cursor: &CalendarCursor) -> Option<Self> {
        let mut parts = cursor.0.split(' ');
        let tag = parts.next()?;
        if tag != CURSOR_TAG && tag != OLD_CURSOR_TAG {
            return None;
        }
        let start: Timestamp = parts.next()?.parse().ok()?;
        let end: Timestamp = parts.next()?.parse().ok()?;
        let step = Step::named(parts.next()?)?;
        let series = match parts.next()? {
            "0" => false,
            "1" => true,
            _ => return None,
        };
        let window = Span { start, end };
        if tag == OLD_CURSOR_TAG {
            let link = api::delta_link(parts.next()?)?;
            return parts.next().is_none().then_some(Self {
                window,
                step,
                series,
                round: 0,
                at: 0,
                parts: vec![Part {
                    end,
                    link: Some(link),
                }],
            });
        }
        let round = parts.next()?.parse().ok()?;
        let at = parts.next()?.parse().ok()?;
        let mut list = Vec::new();
        while let Some(part_end) = parts.next() {
            let link = match parts.next()? {
                "-" => None,
                link => Some(api::delta_link(link)?),
            };
            list.push(Part {
                end: part_end.parse().ok()?,
                link,
            });
        }
        let ordered = list.len() <= MAX_PARTS
            && list.last()?.end == end
            && list.first()?.end > start
            && list.windows(2).all(|pair| pair[0].end < pair[1].end);
        let linked = |part: &Part| part.link.is_some();
        let complete = match step {
            Step::Window => list.iter().skip(at + 1).all(|part| !linked(part)),
            Step::Delta | Step::Done => list.iter().all(linked),
        };
        (ordered && at < list.len() && complete).then_some(Self {
            window,
            step,
            series,
            round,
            at,
            parts: list,
        })
    }
}

/// A number for a new page set, never the last one's.
fn new_round() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let now = Timestamp::now().as_nanosecond() as u64;
    now.wrapping_add(NEXT.fetch_add(1, Ordering::Relaxed))
}

/// The start of the UTC day nearest below the middle of `span`, when it is inside `span`.
fn middle(span: &Span) -> Option<Timestamp> {
    const DAY: i64 = 86_400;
    let (start, end) = (span.start.as_second(), span.end.as_second());
    let middle = start + (end - start) / 2;
    let middle = middle - middle.rem_euclid(DAY);
    (start < middle && middle < end)
        .then(|| Timestamp::from_second(middle).ok())
        .flatten()
}

/// The engine's window as UTC instants.
fn span(window: &CalendarRange) -> Result<Span> {
    let at = |ms| Timestamp::from_millisecond(ms).ok();
    match (at(window.start_ms), at(window.end_ms)) {
        (Some(start), Some(end)) if start < end => Ok(Span { start, end }),
        _ => Err(Error::Invalid("the sync window is empty".into())),
    }
}

impl Graph {
    /// The primary calendar's id: read once, then kept.
    async fn primary_id(&self) -> Result<&str> {
        if let Some(id) = self.primary_id.get() {
            return Ok(id);
        }
        let id = self.primary().await?.id;
        Ok(self.primary_id.get_or_init(|| id))
    }

    /// Marks the account's own attendee entry in `items`.
    pub(crate) fn mark_self(&self, items: &mut [CalendarItem]) {
        if self.address.is_empty() {
            return;
        }
        for guest in items.iter_mut().flat_map(|i| &mut i.event.details.guests) {
            guest.is_self = guest.email.eq_ignore_ascii_case(&self.address);
        }
    }

    /// The primary calendar, when it is `calendar` and the mailbox may change it.
    async fn writable(&self, calendar: &str) -> Result<Calendar> {
        let primary = self.primary().await.map_err(|e| self.contract(e))?;
        let _ = self.primary_id.set(primary.id.clone());
        if primary.id != calendar {
            return Err(Error::Rejected(
                "Hyperbox changes only the primary Outlook calendar".into(),
            ));
        }
        if !primary.can_edit {
            return Err(Error::Rejected("This Outlook calendar is read only".into()));
        }
        Ok(primary)
    }

    pub(crate) fn memo(&self) -> MutexGuard<'_, Memo> {
        self.series
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    async fn read(
        &self,
        window: &CalendarRange,
        cursor: Option<&CalendarCursor>,
    ) -> Result<CalendarPage> {
        let window = span(window)?;
        let mut at = match cursor
            .and_then(Position::decode)
            .filter(|at| at.window == window)
        {
            Some(at) => at,
            None => self.snapshot(window, vec![window.end]),
        };
        loop {
            // A page set in parts that this process did not begin: the removals it held are
            // lost, so it starts again.
            if at.parts.len() > 1
                && at.step != Step::Done
                && self.memo().round.as_ref().map(|r| r.id) != Some(at.round)
            {
                at = self.snapshot(window, at.ends());
            }
            if at.step == Step::Done {
                at.step = Step::Delta;
                at.round = new_round();
                let mut memo = self.memo();
                memo.masters.clear();
                memo.round = Some(Round::new(at.round));
            }
            let coverage = match at.step {
                Step::Window => Coverage::Window,
                _ => Coverage::Delta,
            };
            let url = match &at.parts[at.at].link {
                Some(link) => link.clone(),
                None => {
                    let part = at.part();
                    let mut url = self.api.url(&["me", "calendarView", "delta"]);
                    url.query_pairs_mut()
                        .append_pair("startDateTime", &part.start.to_string())
                        .append_pair("endDateTime", &part.end.to_string());
                    url
                }
            };
            let mut page_size = PAGE_SIZE;
            let body = match self.api.delta_page(&url, &mut page_size).await? {
                Ok(body) => body,
                // Exchange expands every instance of the part before its first page, up to a
                // limit: the same part always fails, its halves can pass.
                Err(answer) if error::is_find_limit(&answer.body) => {
                    if !at.split() {
                        return Err(error::find_limit());
                    }
                    if coverage == Coverage::Delta {
                        at = self.snapshot(window, at.ends());
                    }
                    continue;
                }
                Err(answer) => return Err(self.api.failure(&answer, Asked::Delta).await),
            };
            let mut raw = parse_page(&body)?;
            if coverage == Coverage::Delta
                && at.series
                && !self.memo().knows_removals(&window, &raw)
            {
                at = self.snapshot(window, at.ends());
                continue;
            }
            let last_part = at.at + 1 == at.parts.len();
            if at.parts.len() > 1 {
                let last = !raw.more && last_part;
                self.memo().hold(&mut raw, last);
            }
            let wanted: BTreeSet<String> = {
                let memo = self.memo();
                raw.said
                    .iter()
                    .filter_map(|(id, said)| match said {
                        Said::Live(event) => member_of(event).map(str::to_owned),
                        Said::Removed => memo.members.get(id).map(|(series, _)| series.clone()),
                    })
                    .filter(|series| !memo.masters.contains_key(series))
                    .collect()
            };
            let mut fetched = Vec::with_capacity(wanted.len());
            if !wanted.is_empty() {
                let calendar = self.primary_id().await?.to_owned();
                for series in wanted {
                    let master = self.series_master(&calendar, &series).await?;
                    fetched.push((series, master));
                }
            }
            let mut memo = self.memo();
            let mut page = assemble(raw, &mut memo, &fetched);
            at.series = at.series
                || !memo.keys.is_empty()
                || memo
                    .masters
                    .values()
                    .any(|master| matches!(master, Master::Mapped(_)));
            at.parts[at.at].link = Some(page.link.clone());
            let more = match (page.more, last_part) {
                (true, _) => true,
                (false, false) => {
                    at.at += 1;
                    true
                }
                (false, true) => {
                    at.step = Step::Done;
                    at.at = 0;
                    false
                }
            };
            if !more && coverage == Coverage::Window && memo.filling == Some(window) {
                memo.complete = Some(window);
                memo.filling = None;
            }
            drop(memo);
            self.mark_self(&mut page.items);
            return Ok(CalendarPage {
                objects: page.objects,
                items: page.items,
                removed: page.removed,
                cursor: at.encode(),
                more,
                coverage,
                skipped: page.skipped,
            });
        }
    }

    /// A new `Window` snapshot of `window` in parts that end at `ends`: the memory of series
    /// starts again, filling for this window.
    fn snapshot(&self, window: Span, ends: Vec<Timestamp>) -> Position {
        let at = Position::snapshot(window, ends);
        *self.memo() = Memo {
            filling: Some(window),
            round: Some(Round::new(at.round)),
            ..Memo::default()
        };
        at
    }

    /// The master of `series`, read once per page set.
    async fn series_master(&self, calendar: &str, series: &str) -> Result<Master> {
        let request = self.event_request(calendar, series);
        let answer = self.api.send(&request).await?;
        if answer.is_success() {
            return Ok(serde_json::from_slice::<Event>(&answer.body)
                .ok()
                .map_or(Master::Hidden, master));
        }
        match answer.status {
            StatusCode::NOT_FOUND if answer.busy.is_none() => Ok(Master::Gone),
            StatusCode::FORBIDDEN => Ok(Master::Hidden),
            _ => match self.api.failure(&answer, Asked::Item).await {
                Error::Rejected(_) => Ok(Master::Refused),
                err => Err(err),
            },
        }
    }
}

/// What the source keeps in memory of series. Never stored: after a restart it is empty.
#[derive(Debug, Default)]
pub(crate) struct Memo {
    /// The masters read in the page set in progress: each is read once per set.
    masters: HashMap<String, Master>,
    /// The occurrences and exceptions of converted series that this process read: by id,
    /// their series and RECURRENCE-ID, for an `@removed` that names only the id.
    members: HashMap<String, (String, String)>,
    /// `members` holds every one in this window: a `Window` snapshot that began in this
    /// process ended.
    complete: Option<Span>,
    /// The window of the `Window` snapshot that began in this process and goes on.
    filling: Option<Span>,
    /// The series whose instances this process read as the server's (their master did not
    /// convert): `members` does not hold them, so when one converts the memory is not complete.
    unconverted: HashSet<String>,
    /// The key of each event that Hyperbox made (its client id), by Graph id.
    keys: HashMap<String, String>,
    /// The Graph id of each such key.
    ids: HashMap<String, String>,
    /// The page set in progress, when the window is in parts.
    round: Option<Round>,
}

/// A page set of a window in parts. An event that moves from one part to another is
/// `@removed` in one and live in the other, in either order: a removal waits for the set's last
/// page, and leaves only when no part of the set gave the id live.
#[derive(Debug, Default)]
pub(crate) struct Round {
    id: u64,
    live: HashSet<String>,
    held: BTreeSet<String>,
}

impl Round {
    fn new(id: u64) -> Self {
        Self {
            id,
            ..Self::default()
        }
    }
}

impl Memo {
    /// Takes the removals out of `raw` until the set's `last` page, which gets every one that
    /// no part gave live.
    fn hold(&mut self, raw: &mut Raw, last: bool) {
        let Some(round) = self.round.as_mut() else {
            return;
        };
        raw.said.retain(|(id, said)| match said {
            Said::Live(_) => {
                round.held.remove(id);
                round.live.insert(id.clone());
                true
            }
            Said::Removed => {
                if !round.live.contains(id) {
                    round.held.insert(id.clone());
                }
                false
            }
        });
        if last {
            let held = std::mem::take(&mut round.held);
            raw.said
                .extend(held.into_iter().map(|id| (id, Said::Removed)));
        }
    }

    /// Whether each id that `raw` removes can be keyed: the memory is complete for `window`,
    /// or knows every one.
    fn knows_removals(&self, window: &Span, raw: &Raw) -> bool {
        self.complete == Some(*window)
            || raw.said.iter().all(|(id, said)| {
                matches!(said, Said::Live(_))
                    || self.members.contains_key(id)
                    || self.keys.contains_key(id)
            })
    }

    /// The key of the event `id`: the client id Hyperbox made it with, else `id`.
    pub(crate) fn key_of(&self, id: &str) -> String {
        self.keys.get(id).cloned().unwrap_or_else(|| id.to_owned())
    }

    /// The Graph id of the key `uid`, when it is the client id of an event this process read
    /// or made.
    pub(crate) fn id_of(&self, uid: &str) -> Option<String> {
        self.ids.get(uid).cloned()
    }

    /// Whether the key `uid` names another event than `id`.
    fn taken(&self, uid: &str, id: &str) -> bool {
        uid != id && self.ids.get(uid).is_some_and(|other| other != id)
    }

    /// The event `id` is keyed by `uid`.
    pub(crate) fn alias(&mut self, id: &str, uid: &str) {
        if id == uid {
            return;
        }
        if self.keys.len() >= MAX_MEMBERS {
            self.forget();
        }
        self.keys.insert(id.to_owned(), uid.to_owned());
        self.ids.insert(uid.to_owned(), id.to_owned());
    }

    fn remember(&mut self, id: String, series: String, rid: String) {
        if self.members.len() >= MAX_MEMBERS {
            self.forget();
        }
        self.members.insert(id, (series, rid));
    }

    fn not_converted(&mut self, series: String) {
        if self.unconverted.len() >= MAX_MEMBERS {
            self.forget();
        }
        self.unconverted.insert(series);
    }

    /// A series that converts after its instances were read as the server's.
    fn converted(&mut self, series: &str) {
        if self.unconverted.remove(series) {
            self.complete = None;
        }
    }

    /// Drops what the memory holds: it is not complete, and the snapshot in progress cannot
    /// make it so.
    fn forget(&mut self) {
        self.members.clear();
        self.unconverted.clear();
        self.keys.clear();
        self.ids.clear();
        self.complete = None;
        self.filling = None;
    }
}

/// What the GET of a series master gave.
#[derive(Debug, Clone)]
pub(crate) enum Master {
    /// Converted to RRULE: the master's item and object, and how its occurrences are keyed.
    Mapped(Arc<Mapped>),
    /// Read, with a pattern that does not map: the instances stay the server's, and a stored
    /// master leaves.
    Unknown,
    /// Not given (403), or not a master that reads: the instances stay the server's; a stored
    /// master stays.
    Hidden,
    /// 404: the series is gone.
    Gone,
    /// Another 4xx: its instances are skipped, so the sweep waits.
    Refused,
}

#[derive(Debug, Clone)]
pub(crate) struct Mapped {
    pub(crate) item: CalendarItem,
    object: ObjectInfo,
    all_day: bool,
    /// The IANA zone of a timed series.
    zone: Option<String>,
}

/// A series master as Graph gives it by id.
pub(crate) fn master(event: Event) -> Master {
    if event.kind != EventType::SeriesMaster || event.id.is_empty() {
        return Master::Hidden;
    }
    let zone = event
        .original_start_time_zone
        .as_deref()
        .and_then(|name| hyperbox_ical::tz::to_iana(name, None));
    let (Some(when), Some(pattern)) = (when(&event), event.recurrence.as_ref()) else {
        return Master::Hidden;
    };
    // A timed series repeats in its zone: without one, daylight saving would move it.
    if !event.is_all_day && zone.is_none() {
        return Master::Unknown;
    }
    let Some(recurrence) = recurrence::rules(pattern, &when, &event.cancelled_occurrences) else {
        return Master::Unknown;
    };
    let all_day = event.is_all_day;
    match keyed(build(
        event,
        ItemKind::Master { recurrence },
        Occurrence::Single,
    )) {
        Some((item, object)) => Master::Mapped(Arc::new(Mapped {
            item,
            object,
            all_day,
            zone,
        })),
        None => Master::Hidden,
    }
}

/// The series of an occurrence or an exception.
fn member_of(event: &Event) -> Option<&str> {
    matches!(event.kind, EventType::Occurrence | EventType::Exception)
        .then_some(event.series_master_id.as_deref()?)
        .filter(|series| !series.is_empty())
}

/// An occurrence or an exception of the converted series `mapped`: its RECURRENCE-ID, and its
/// `Exception` item when it is not a plain occurrence (an exception, or one Outlook marks
/// cancelled).
pub(crate) fn member(event: Event, mapped: &Mapped) -> Option<(String, Option<CalendarItem>)> {
    let rid = recurrence::recurrence_id(
        event.original_start.as_deref()?,
        mapped.all_day,
        mapped.zone.as_deref(),
    )?;
    if event.kind == EventType::Occurrence && !event.is_cancelled {
        return Some((rid, None));
    }
    let (mut item, _) = item(event)?;
    item.key = ItemKey {
        uid: mapped.item.key.uid.clone(),
        recurrence_id: Some(rid.clone()),
    };
    item.kind = ItemKind::Exception;
    item.event.details.series_id = mapped.item.key.uid.clone();
    Some((rid, Some(item)))
}

/// One delta page as items.
#[derive(Debug)]
struct Read {
    objects: Vec<ObjectInfo>,
    items: Vec<CalendarItem>,
    removed: Vec<ItemKey>,
    skipped: usize,
    /// The `nextLink` when `more`, else the `deltaLink`.
    link: Url,
    more: bool,
}

/// One delta page as Graph sent it: what it said last of each id, in order.
#[derive(Debug)]
struct Raw {
    said: Vec<(String, Said)>,
    skipped: usize,
    link: Url,
    more: bool,
}

/// What a page said last of one id.
#[derive(Debug)]
enum Said {
    Live(Box<Event>),
    Removed,
}

/// A page without series: its items as they read.
#[cfg(test)]
fn read_page(body: &Value) -> Result<Read> {
    Ok(assemble(parse_page(body)?, &mut Memo::default(), &[]))
}

/// A page body as Graph sent it: untrusted, so nothing in it panics. A page with no link or two,
/// a link off Graph's root, or no `value` list is an error; one event that does not read is
/// skipped.
fn parse_page(body: &Value) -> Result<Raw> {
    let next = body.get("@odata.nextLink").and_then(Value::as_str);
    let delta = body.get("@odata.deltaLink").and_then(Value::as_str);
    let (link, more) = match (next, delta) {
        (Some(link), None) => (link, true),
        (None, Some(link)) => (link, false),
        _ => return Err(error::unreadable()),
    };
    let link = api::delta_link(link).ok_or_else(error::foreign_link)?;
    let entries = body
        .get("value")
        .and_then(Value::as_array)
        .ok_or_else(error::unreadable)?;
    let mut said: Vec<(String, Said)> = Vec::new();
    let mut skipped = 0;
    for entry in entries {
        let id = entry
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty());
        let what = match (id, entry.get("@removed")) {
            (Some(id), Some(_)) => Some((id.to_owned(), Said::Removed)),
            (_, Some(_)) => None,
            (_, None) => serde_json::from_value::<Event>(entry.clone())
                .ok()
                .filter(|event| !event.id.is_empty())
                .map(|event| (event.id.clone(), Said::Live(Box::new(event)))),
        };
        let Some((id, what)) = what else {
            skipped += 1;
            continue;
        };
        said.retain(|(seen, _)| *seen != id);
        said.push((id, what));
    }
    Ok(Raw {
        said,
        skipped,
        link,
        more,
    })
}

/// The items of a page, with the masters read for it (`fetched`, kept in the memo for the
/// rest of the page set): a converted series as its master and its exceptions, any other event
/// as the delta read gives it.
fn assemble(raw: Raw, memo: &mut Memo, fetched: &[(String, Master)]) -> Read {
    // A second event with the key of another (a create Graph made twice) keeps its own id.
    let mut own = Vec::with_capacity(fetched.len());
    for (series, master) in fetched {
        let master = match master {
            Master::Mapped(mapped) if memo.taken(&mapped.item.key.uid, series) => {
                let mut copy = Mapped::clone(mapped);
                copy.item.key.uid.clone_from(series);
                copy.object.uid.clone_from(series);
                Master::Mapped(Arc::new(copy))
            }
            Master::Mapped(mapped) => {
                memo.alias(series, &mapped.item.key.uid);
                master.clone()
            }
            _ => master.clone(),
        };
        own.push((series.clone(), master));
    }
    let fetched = own.as_slice();
    for (series, master) in fetched {
        memo.masters.insert(series.clone(), master.clone());
    }
    let mut page = Read {
        objects: Vec::new(),
        items: Vec::new(),
        removed: Vec::new(),
        skipped: raw.skipped,
        link: raw.link,
        more: raw.more,
    };
    let series_key = |uid: &str| ItemKey {
        uid: uid.into(),
        recurrence_id: None,
    };
    for (series, master) in fetched {
        if let Master::Mapped(mapped) = master {
            memo.converted(series);
            memo.alias(series, &mapped.item.key.uid);
            page.items.push(mapped.item.clone());
            page.objects.push(mapped.object.clone());
        }
    }
    // Series with a live instance in this page.
    let mut live = HashSet::new();
    for (id, said) in raw.said {
        let event = match said {
            Said::Removed => {
                if let Some((series, rid)) = memo.members.remove(&id) {
                    page.removed.push(ItemKey {
                        uid: series,
                        recurrence_id: Some(rid),
                    });
                }
                let key = memo.key_of(&id);
                if key != id {
                    page.removed.push(series_key(&key));
                }
                page.removed.push(series_key(&id));
                continue;
            }
            Said::Live(event) => *event,
        };
        let series = member_of(&event).map(str::to_owned);
        let master = series.as_ref().and_then(|s| memo.masters.get(s)).cloned();
        match (series, master) {
            (Some(series), Some(Master::Mapped(mapped))) => {
                live.insert(series.clone());
                match member(event, &mapped) {
                    Some((rid, item)) => {
                        memo.remember(id, mapped.item.key.uid.clone(), rid);
                        page.items.extend(item);
                    }
                    None => page.skipped += 1,
                }
            }
            (Some(series), Some(Master::Gone | Master::Refused)) => {
                memo.not_converted(series.clone());
                live.insert(series);
                page.skipped += 1;
            }
            (series, _) => match item(event) {
                Some((mut item, mut object)) => {
                    if memo.taken(&item.key.uid, &object.handle) {
                        item.key.uid.clone_from(&object.handle);
                        object.uid.clone_from(&object.handle);
                    }
                    if let Some(series) = series {
                        memo.not_converted(series);
                    }
                    memo.alias(&object.handle, &item.key.uid);
                    page.items.push(item);
                    page.objects.push(object);
                }
                None => page.skipped += 1,
            },
        }
    }
    for (series, master) in fetched {
        let leaves = match master {
            Master::Unknown => true,
            Master::Gone => !live.contains(series),
            _ => false,
        };
        if leaves {
            // The series key takes its rows; a removed occurrence would stay as a marker.
            let key = memo.key_of(series);
            page.removed
                .retain(|k| k.uid != key || k.recurrence_id.is_none());
            page.removed.push(series_key(&key));
        }
    }
    page
}

/// The item and object of one Graph instance; `None` when it does not read (no id, no times,
/// an end before its start, a series master, an unknown type).
pub(crate) fn item(event: Event) -> Option<(CalendarItem, ObjectInfo)> {
    match event.kind {
        EventType::SingleInstance => keyed(build(event, ItemKind::Single, Occurrence::Single)),
        EventType::Occurrence | EventType::Exception => {
            build(event, ItemKind::ServerInstance, Occurrence::Instance)
                .map(|(item, object, _)| (item, object))
        }
        EventType::SeriesMaster | EventType::Unknown => None,
    }
}

/// The prefix of the `transactionId` of an event Hyperbox made: `hb1.<request>.<uid>`.
pub(crate) const TRANSACTION: &str = "hb1.";

/// The client id an event that Hyperbox made carries in its `transactionId`. Any other app can
/// set a `transactionId`: only Hyperbox's exact form, with two client ids, names a key, so a
/// forged one can never take the key of another event.
pub(crate) fn own_uid(transaction: Option<&str>) -> Option<&str> {
    let (request, uid) = transaction?.strip_prefix(TRANSACTION)?.split_once('.')?;
    (put::client_id(request) && put::client_id(uid)).then_some(uid)
}

/// A single event or a series master that Hyperbox made, keyed by its client id.
fn keyed(
    built: Option<(CalendarItem, ObjectInfo, Option<String>)>,
) -> Option<(CalendarItem, ObjectInfo)> {
    let (mut item, mut object, own) = built?;
    if let Some(uid) = own {
        item.key.uid.clone_from(&uid);
        object.uid = uid;
    }
    Some((item, object))
}

/// The item of `event` as `kind`, keyed by its own id, its object, and the client id it
/// carries when Hyperbox made it.
fn build(
    event: Event,
    kind: ItemKind,
    occurrence: Occurrence,
) -> Option<(CalendarItem, ObjectInfo, Option<String>)> {
    if event.id.is_empty() {
        return None;
    }
    let own = own_uid(event.transaction_id.as_deref()).map(str::to_owned);
    let when = when(&event)?;
    let revision = event.etag.clone().or_else(|| event.change_key.clone());
    let (role, response) = if event.is_organizer {
        (Role::Organizer, None)
    } else {
        let answer = event
            .response_status
            .as_ref()
            .and_then(|s| s.response.as_deref());
        (Role::Guest, Some(rsvp(answer)))
    };
    let title = match event.subject.as_deref().map(str::trim) {
        Some(subject) if !subject.is_empty() => subject.to_owned(),
        _ if event.sensitivity.as_deref() == Some("private") => "Busy".into(),
        _ => "(No title)".into(),
    };
    let details = Details {
        occurrence,
        series_id: event.series_master_id.clone().unwrap_or_default(),
        original_start_ms: event
            .original_start
            .as_deref()
            .and_then(|at| at.parse::<Timestamp>().ok())
            .map(Timestamp::as_millisecond),
        own_guest_copy: false,
        web_url: event
            .web_link
            .as_deref()
            .and_then(|link| https(link, Some(&WEB_HOSTS)))
            .unwrap_or_default(),
        etag: revision.clone().unwrap_or_default(),
        conference: event
            .online_meeting
            .as_ref()
            .and_then(|m| m.join_url.as_deref())
            .and_then(|url| https(url, None))
            .map(|url| ConferenceState {
                kind: if event
                    .online_meeting_provider
                    .as_deref()
                    .is_some_and(|p| p.eq_ignore_ascii_case("teamsForBusiness"))
                {
                    ConferenceKind::Teams
                } else {
                    ConferenceKind::Other
                },
                state: RoomState::Ready(url),
            }),
        location: event
            .location
            .as_ref()
            .map(|l| l.display_name.clone())
            .unwrap_or_default(),
        notes: event
            .body
            .as_ref()
            .filter(|b| b.content_type.eq_ignore_ascii_case("text"))
            .map(|b| b.content.trim().to_owned())
            .unwrap_or_default(),
        role,
        response,
        cancelled: event.is_cancelled,
        pending: false,
        guests: guests(&event),
    };
    let object = ObjectInfo {
        uid: event.id.clone(),
        revision,
        handle: event.id.clone(),
        raw: None,
    };
    let item = CalendarItem {
        key: ItemKey {
            uid: event.id.clone(),
            recurrence_id: None,
        },
        kind,
        instance: Some(event.id),
        event: Values {
            title,
            when,
            details,
        },
    };
    Some((item, object, own))
}

/// The event's time. Graph sends UTC (`outlook.timezone="UTC"`); an all-day event keeps its
/// dates. The zone is the organizer's (`originalStartTimeZone`, a Windows name) as IANA, else
/// UTC.
fn when(event: &Event) -> Option<When> {
    let (start, end) = (event.start.as_ref()?, event.end.as_ref()?);
    if event.is_all_day {
        let date = |at: &str| at.get(..10)?.parse::<Date>().ok();
        let (start, end) = (date(&start.date_time)?, date(&end.date_time)?);
        return (start < end).then(|| When::AllDay {
            start: start.to_string(),
            end: end.to_string(),
        });
    }
    let (start, end) = (start.utc()?, end.utc()?);
    if end < start {
        return None;
    }
    let start = start.as_millisecond();
    let timezone = event
        .original_start_time_zone
        .as_deref()
        .and_then(|name| hyperbox_ical::tz::to_iana(name, None))
        .unwrap_or_else(|| "UTC".into());
    Some(When::Timed {
        start,
        // An event of no length needs a nonempty interval in the overlap index.
        end: end.as_millisecond().max(start + 1),
        timezone,
    })
}

/// Graph's `responseType`.
fn rsvp(response: Option<&str>) -> Rsvp {
    match response {
        Some("accepted") => Rsvp::Yes,
        Some("tentativelyAccepted") => Rsvp::Maybe,
        Some("declined") => Rsvp::No,
        _ => Rsvp::Unanswered,
    }
}

/// The organizer first, then the attendees, when the event has attendees. The account's own
/// entry is marked later (`Graph::mark_self`).
fn guests(event: &Event) -> Vec<Guest> {
    if event.attendees.is_empty() {
        return Vec::new();
    }
    let guest = |name: &str, email: &str, status| Guest {
        email: email.into(),
        name: if name.trim().is_empty() { email } else { name }.into(),
        status,
        is_self: false,
    };
    let organizer = event
        .organizer
        .as_ref()
        .map(|o| &o.email_address)
        .filter(|o| !o.address.is_empty())
        .filter(|o| {
            !event
                .attendees
                .iter()
                .any(|a| a.email_address.address.eq_ignore_ascii_case(&o.address))
        })
        .map(|o| guest(&o.name, &o.address, GuestStatus::Organizer));
    let attendees = event.attendees.iter().map(|a| {
        let response = a.status.as_ref().and_then(|s| s.response.as_deref());
        let status = if response == Some("organizer") {
            GuestStatus::Organizer
        } else {
            rsvp(response).into()
        };
        guest(&a.email_address.name, &a.email_address.address, status)
    });
    organizer.into_iter().chain(attendees).collect()
}

/// `link` when it is HTTPS without a user or a port, on one of `hosts` when given: a link the
/// person opens from an event.
fn https(link: &str, hosts: Option<&[&str]>) -> Option<String> {
    let url = Url::parse(link).ok()?;
    let host = url.host_str()?;
    let ok = url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && hosts.is_none_or(|hosts| hosts.iter().any(|h| host.eq_ignore_ascii_case(h)));
    ok.then(|| url.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const NEXT: &str = "https://graph.microsoft.com/v1.0/me/calendarView/delta?$skiptoken=s1";
    const DELTA: &str = "https://graph.microsoft.com/v1.0/me/calendarView/delta?$deltatoken=d1";

    fn event(id: &str) -> Value {
        json!({
            "id": id, "@odata.etag": "W/\"ck1\"", "type": "singleInstance", "subject": "Planning",
            "start": { "dateTime": "2026-11-20T09:00:00.0000000", "timeZone": "UTC" },
            "end": { "dateTime": "2026-11-20T10:00:00.0000000", "timeZone": "UTC" },
            "originalStartTimeZone": "W. Europe Standard Time", "isOrganizer": true,
            "body": { "contentType": "text", "content": "Agenda" },
            "webLink": "https://outlook.office365.com/owa/?itemid=x"
        })
    }

    fn window() -> Span {
        Span {
            start: "2025-11-18T00:00:00Z".parse().unwrap(),
            end: "2028-11-18T00:00:00Z".parse().unwrap(),
        }
    }

    fn position(step: Step, links: &[Option<&str>]) -> Position {
        let ends = [
            "2026-11-18T00:00:00Z",
            "2027-11-18T00:00:00Z",
            "2028-11-18T00:00:00Z",
        ];
        let mut parts: Vec<Part> = links
            .iter()
            .zip(ends)
            .map(|(link, end)| Part {
                end: end.parse().unwrap(),
                link: link.map(|l| Url::parse(l).unwrap()),
            })
            .collect();
        parts.last_mut().unwrap().end = window().end;
        Position {
            window: window(),
            step,
            series: true,
            round: 7,
            at: 0,
            parts,
        }
    }

    #[test]
    fn a_cursor_keeps_its_window_parts_and_step_and_refuses_a_link_off_graph() {
        let at = position(Step::Window, &[Some(NEXT), None, None]);
        let cursor = at.encode();
        assert_eq!(Position::decode(&cursor), Some(at));
        assert!(cursor.0.starts_with("graph4 ") && cursor.0.contains(" window 1 7 0 "));
        let done = position(Step::Done, &[Some(DELTA), Some(DELTA), Some(DELTA)]);
        assert_eq!(Position::decode(&done.encode()), Some(done.clone()));
        let moved = CalendarCursor(cursor.0.replace("graph.microsoft.com", "graph.example.com"));
        assert_eq!(Position::decode(&moved), None);
        let mail = CalendarCursor(cursor.0.replace("/me/calendarView/delta", "/me/messages"));
        assert_eq!(Position::decode(&mail), None);
        let bad_mark = CalendarCursor(cursor.0.replace(" window 1 ", " window 2 "));
        assert_eq!(Position::decode(&bad_mark), None);
        let bad_step = CalendarCursor(cursor.0.replace(" window ", " later "));
        assert_eq!(Position::decode(&bad_step), None);
        assert_eq!(
            Position::decode(&CalendarCursor(format!("{} x", cursor.0))),
            None
        );
        // A finished set needs every part's delta link.
        let mut gap = done.clone();
        gap.parts[1].link = None;
        assert_eq!(Position::decode(&gap.encode()), None);
        // Parts cover the window in order, and `at` names one of them.
        let mut short = done.clone();
        short.parts.last_mut().unwrap().end = "2028-01-01T00:00:00Z".parse().unwrap();
        assert_eq!(Position::decode(&short.encode()), None);
        let mut swapped = done.clone();
        swapped.parts.swap(0, 1);
        assert_eq!(Position::decode(&swapped.encode()), None);
        let mut past = done;
        past.at = 3;
        assert_eq!(Position::decode(&past.encode()), None);
    }

    /// A cursor from before the parts reads as one part, so an update starts no snapshot.
    #[test]
    fn a_graph3_cursor_is_one_part() {
        let Span { start, end } = window();
        let old = CalendarCursor(format!("graph3 {start} {end} done 1 {DELTA}"));
        assert_eq!(
            Position::decode(&old),
            Some(Position {
                round: 0,
                ..position(Step::Done, &[Some(DELTA)])
            })
        );
        let graph2 = CalendarCursor(format!("graph2 {start} {end} done {DELTA}"));
        assert_eq!(Position::decode(&graph2), None);
    }

    #[test]
    fn a_part_splits_at_a_day_start_down_to_one_day() {
        let mut at = position(Step::Window, &[Some(NEXT)]);
        assert!(at.split());
        let middle: Timestamp = "2027-05-20T00:00:00Z".parse().unwrap();
        assert_eq!(at.ends(), [middle, window().end]);
        assert!(at.parts.iter().all(|part| part.link.is_none()));
        assert_eq!(
            at.part(),
            Span {
                start: window().start,
                end: middle
            }
        );
        let mut day = Position::snapshot(
            Span {
                start: "2026-01-01T00:00:00Z".parse().unwrap(),
                end: "2026-01-03T00:00:00Z".parse().unwrap(),
            },
            vec!["2026-01-03T00:00:00Z".parse().unwrap()],
        );
        assert!(day.split());
        assert_eq!(
            day.ends()[0],
            "2026-01-02T00:00:00Z".parse::<Timestamp>().unwrap()
        );
        assert!(!day.split(), "one day does not split");
    }

    fn said(entries: &[(&str, bool)]) -> Raw {
        Raw {
            said: entries
                .iter()
                .map(|(id, live)| {
                    let what = match live {
                        true => Said::Live(Box::new(serde_json::from_value(event(id)).unwrap())),
                        false => Said::Removed,
                    };
                    (id.to_string(), what)
                })
                .collect(),
            skipped: 0,
            link: Url::parse(DELTA).unwrap(),
            more: false,
        }
    }

    fn ids(raw: &Raw) -> Vec<(String, bool)> {
        raw.said
            .iter()
            .map(|(id, said)| (id.clone(), matches!(said, Said::Live(_))))
            .collect()
    }

    /// An event moved across parts is live in one and `@removed` in the other: it stays, in
    /// either order. A removal no part answers live leaves on the set's last page.
    #[test]
    fn a_removal_in_one_part_waits_and_loses_to_a_live_id_in_another() {
        let mut memo = Memo {
            round: Some(Round::new(1)),
            ..Memo::default()
        };
        let mut first = said(&[("moved-in", true), ("moved-out", false), ("gone", false)]);
        memo.hold(&mut first, false);
        assert_eq!(ids(&first), [("moved-in".to_string(), true)]);
        let mut last = said(&[("moved-in", false), ("moved-out", true)]);
        memo.hold(&mut last, true);
        assert_eq!(
            ids(&last),
            [("moved-out".to_string(), true), ("gone".to_string(), false)]
        );
        assert!(memo.round.unwrap().held.is_empty());
    }

    #[test]
    fn an_event_is_a_single_item_keyed_by_its_id_with_its_zone_as_iana() {
        let page =
            read_page(&json!({ "value": [event("e1")], "@odata.deltaLink": DELTA })).unwrap();
        assert!(!page.more);
        assert_eq!(page.skipped, 0);
        let item = &page.items[0];
        assert_eq!(item.key.uid, "e1");
        assert_eq!(item.key.recurrence_id, None);
        assert_eq!(item.kind, ItemKind::Single);
        assert_eq!(item.instance.as_deref(), Some("e1"));
        let start: Timestamp = "2026-11-20T09:00:00Z".parse().unwrap();
        assert_eq!(
            item.event.when,
            When::Timed {
                start: start.as_millisecond(),
                end: start.as_millisecond() + 3_600_000,
                timezone: "Europe/Berlin".into(),
            }
        );
        assert_eq!(item.event.details.etag, "W/\"ck1\"");
        assert_eq!(item.event.details.notes, "Agenda");
        assert_eq!(item.event.details.role, Role::Organizer);
        assert_eq!(page.objects[0].revision.as_deref(), Some("W/\"ck1\""));
    }

    /// An event that Hyperbox made is keyed by the client id in its `transactionId`, and a
    /// removal of its Graph id names that key too; any other event keeps its own id.
    #[test]
    fn an_event_hyperbox_made_is_keyed_by_its_client_id() {
        const UID: &str = "6f1c2b9a-5d1e-4c3b-9a7f-2e8d4c1b0a9e";
        let mut made = event("AAMk1");
        made["transactionId"] = format!("hb1.00000000-0000-4000-8000-0000000000e1.{UID}").into();
        let mut other = event("AAMk2");
        other["transactionId"] = "someone-elses-id".into();
        let mut memo = Memo::default();
        let page = assemble(
            parse_page(&json!({ "value": [made, other], "@odata.deltaLink": DELTA })).unwrap(),
            &mut memo,
            &[],
        );
        let keys: Vec<(&str, Option<&str>)> = page
            .items
            .iter()
            .map(|i| (i.key.uid.as_str(), i.instance.as_deref()))
            .collect();
        assert_eq!(keys, [(UID, Some("AAMk1")), ("AAMk2", Some("AAMk2"))]);
        assert_eq!(page.objects[0].uid, UID);
        assert_eq!(page.objects[0].handle, "AAMk1");
        assert_eq!(memo.id_of(UID).as_deref(), Some("AAMk1"));
        let removed = assemble(
            parse_page(&json!({
                "value": [{ "id": "AAMk1", "@removed": { "reason": "deleted" } }],
                "@odata.deltaLink": DELTA
            }))
            .unwrap(),
            &mut memo,
            &[],
        );
        assert!(removed.removed.contains(&ItemKey {
            uid: UID.into(),
            recurrence_id: None
        }));
    }

    /// Any app can set a `transactionId`: one in Hyperbox's form that does not hold two client
    /// ids (here another event's Graph id) keys nothing, and its removal removes only itself.
    #[test]
    fn a_forged_transaction_id_never_takes_another_events_key() {
        let mut forged = event("AAMkOther");
        forged["transactionId"] = "hb1.x.AAMkReal".into();
        let mut odd_request = event("AAMkThird");
        odd_request["transactionId"] = "hb1.req.6f1c2b9a-5d1e-4c3b-9a7f-2e8d4c1b0a9e".into();
        let mut memo = Memo::default();
        let page = assembled(
            json!({ "value": [event("AAMkReal"), forged, odd_request], "@odata.deltaLink": DELTA }),
            &mut memo,
            &[],
        );
        let keys: Vec<&str> = page.items.iter().map(|i| i.key.uid.as_str()).collect();
        assert_eq!(keys, ["AAMkReal", "AAMkOther", "AAMkThird"]);
        let removed = assembled(
            json!({
                "value": [{ "id": "AAMkOther", "@removed": { "reason": "deleted" } }],
                "@odata.deltaLink": DELTA
            }),
            &mut memo,
            &[],
        );
        assert_eq!(
            removed.removed,
            [ItemKey {
                uid: "AAMkOther".into(),
                recurrence_id: None
            }]
        );
    }

    /// Two events with one Hyperbox `transactionId` (a create Graph made twice): the first
    /// keeps the client id, the other is keyed by its Graph id, so both show; also when the
    /// other comes in a later page.
    #[test]
    fn two_events_with_one_transaction_id_both_show() {
        const UID: &str = "6f1c2b9a-5d1e-4c3b-9a7f-2e8d4c1b0a9e";
        let made = |id: &str| {
            let mut made = event(id);
            made["transactionId"] =
                format!("hb1.00000000-0000-4000-8000-0000000000e1.{UID}").into();
            made
        };
        let mut memo = Memo::default();
        let page = assembled(
            json!({ "value": [made("AAMk1"), made("AAMk2")], "@odata.deltaLink": DELTA }),
            &mut memo,
            &[],
        );
        let keys: Vec<(&str, &str)> = (page.items.iter().zip(&page.objects))
            .map(|(i, o)| (i.key.uid.as_str(), o.uid.as_str()))
            .collect();
        assert_eq!(keys, [(UID, UID), ("AAMk2", "AAMk2")]);
        assert_eq!(memo.id_of(UID).as_deref(), Some("AAMk1"));
        let later = assembled(
            json!({ "value": [made("AAMk3"), made("AAMk1")], "@odata.deltaLink": DELTA }),
            &mut memo,
            &[],
        );
        let keys: Vec<&str> = later.items.iter().map(|i| i.key.uid.as_str()).collect();
        assert_eq!(keys, ["AAMk3", UID]);
        assert_eq!(memo.id_of(UID).as_deref(), Some("AAMk1"));
    }

    #[test]
    fn an_occurrence_is_a_server_instance_with_its_series_and_original_start() {
        let mut occurrence = event("e1-o1");
        occurrence["type"] = "occurrence".into();
        occurrence["seriesMasterId"] = "e1".into();
        occurrence["originalStart"] = "2026-11-20T09:00:00Z".into();
        occurrence["originalStartTimeZone"] = "tzone://Microsoft/Custom".into();
        let page = read_page(&json!({ "value": [occurrence], "@odata.nextLink": NEXT })).unwrap();
        assert!(page.more);
        let item = &page.items[0];
        assert_eq!(item.kind, ItemKind::ServerInstance);
        assert_eq!(item.key.uid, "e1-o1");
        assert_eq!(item.event.details.occurrence, Occurrence::Instance);
        assert_eq!(item.event.details.series_id, "e1");
        let start: Timestamp = "2026-11-20T09:00:00Z".parse().unwrap();
        assert_eq!(
            item.event.details.original_start_ms,
            Some(start.as_millisecond())
        );
        assert!(matches!(&item.event.when, When::Timed { timezone, .. } if timezone == "UTC"));
    }

    #[test]
    fn an_all_day_event_keeps_its_dates() {
        let mut day = event("d1");
        day["isAllDay"] = true.into();
        day["start"]["dateTime"] = "2026-11-20T00:00:00.0000000".into();
        day["end"]["dateTime"] = "2026-11-21T00:00:00.0000000".into();
        let page = read_page(&json!({ "value": [day], "@odata.deltaLink": DELTA })).unwrap();
        assert_eq!(
            page.items[0].event.when,
            When::AllDay {
                start: "2026-11-20".into(),
                end: "2026-11-21".into()
            }
        );
    }

    #[test]
    fn an_event_that_does_not_read_is_skipped_and_never_removed() {
        let mut no_end = event("e2");
        no_end["end"] = Value::Null;
        let mut backwards = event("e3");
        backwards["end"]["dateTime"] = "2026-11-19T00:00:00.0000000".into();
        let mut local = event("e4");
        local["start"]["timeZone"] = "Pacific Standard Time".into();
        let mut master = event("e5");
        master["type"] = "seriesMaster".into();
        let page = read_page(&json!({
            "value": [no_end, backwards, local, master, { "@removed": {} }, 7, event("e1")],
            "@odata.deltaLink": DELTA
        }))
        .unwrap();
        assert_eq!(page.skipped, 6);
        assert!(page.removed.is_empty());
        assert_eq!(page.items.len(), 1);
    }

    #[test]
    fn removed_names_the_key_and_the_last_word_on_an_id_wins() {
        let page = read_page(&json!({
            "value": [
                event("e1"), { "id": "e1", "@removed": { "reason": "deleted" } },
                { "id": "e2", "@removed": { "reason": "deleted" } }, event("e2")
            ],
            "@odata.deltaLink": DELTA
        }))
        .unwrap();
        assert_eq!(
            page.removed,
            [ItemKey {
                uid: "e1".into(),
                recurrence_id: None
            }]
        );
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].key.uid, "e2");
        assert_eq!(page.objects.len(), 1);
    }

    #[test]
    fn a_page_without_one_graph_link_is_an_error_without_a_url_in_its_text() {
        let foreign = "https://graph.microsoft.com.example.com/v1.0/me/calendarView/delta?x=1";
        for body in [
            json!({ "value": [] }),
            json!({ "value": [], "@odata.nextLink": NEXT, "@odata.deltaLink": DELTA }),
            json!({ "value": [], "@odata.nextLink": foreign }),
            json!({ "value": [], "@odata.deltaLink": "http://graph.microsoft.com/v1.0/x" }),
            json!({ "@odata.deltaLink": DELTA }),
            json!({ "value": {}, "@odata.deltaLink": DELTA }),
        ] {
            let err = read_page(&body).unwrap_err();
            assert!(matches!(err, Error::Server { .. }), "{body}: {err:?}");
            let text = err.to_string();
            assert!(
                !text.contains("http") && !text.contains("graph.microsoft"),
                "{text}"
            );
        }
    }

    #[test]
    fn only_https_outlook_pages_are_web_links() {
        let hosts = Some(&WEB_HOSTS[..]);
        assert!(https("https://outlook.office.com/calendar/item/x", hosts).is_some());
        for bad in [
            "http://outlook.office.com/x",
            "https://outlook.office.com.example.com/x",
            "https://user@outlook.office.com/x",
            "https://outlook.office.com:8443/x",
            "javascript:alert(1)",
        ] {
            assert!(https(bad, hosts).is_none(), "{bad}");
        }
    }

    /// Fuzz-style: mutated pages (any node replaced by an odd value) never panic, and whatever
    /// reads keeps the page's rules.
    #[test]
    fn untrusted_pages_never_panic() {
        let odd = [
            Value::Null,
            json!(true),
            json!(-1),
            json!(1e308),
            json!(""),
            json!("9999-99-99T99:99:99"),
            json!("-009999-01-01T00:00:00.0000000"),
            json!("\u{0}\u{202e}"),
            json!([]),
            json!({}),
            json!({ "@removed": null }),
            json!({ "dateTime": "2026-11-20", "timeZone": "UTC" }),
        ];
        let mut occurrence = event("o1");
        occurrence["type"] = "exception".into();
        occurrence["attendees"] = json!([{
            "emailAddress": { "name": "Sam", "address": "sam@example.com" },
            "status": { "response": "accepted" }
        }]);
        occurrence["onlineMeeting"] = json!({ "joinUrl": "https://teams.example.com/l/1" });
        occurrence["organizer"] = json!({ "emailAddress": { "address": "lina@example.com" } });
        let seed = json!({
            "value": [event("e1"), occurrence, { "id": "e2", "@removed": { "reason": "deleted" } }],
            "@odata.deltaLink": DELTA
        });
        let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut next = move || {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 33) as usize
        };
        for _ in 0..20_000 {
            let mut page = seed.clone();
            for _ in 0..1 + next() % 4 {
                let value = odd[next() % odd.len()].clone();
                mutate(&mut page, &mut next, value);
            }
            if let Ok(read) = read_page(&page) {
                assert_eq!(read.items.len(), read.objects.len());
                assert!(read.items.len() + read.removed.len() + read.skipped <= 3);
            }
        }
    }

    fn weekly_master(id: &str) -> Value {
        let mut master = event(id);
        master["type"] = "seriesMaster".into();
        // Friday 2026-11-20 09:00 UTC is 10:00 in Berlin.
        master["recurrence"] = json!({
            "pattern": { "type": "weekly", "interval": 1, "daysOfWeek": ["friday"], "firstDayOfWeek": "monday" },
            "range": { "type": "numbered", "startDate": "2026-11-20", "numberOfOccurrences": 10, "recurrenceTimeZone": "W. Europe Standard Time" }
        });
        master["cancelledOccurrences"] = json!(["OID.s1.2026-12-04"]);
        master
    }

    fn member(id: &str, kind: &str, original: &str) -> Value {
        let mut occurrence = event(id);
        occurrence["type"] = kind.into();
        occurrence["seriesMasterId"] = "s1".into();
        occurrence["originalStart"] = original.into();
        occurrence
    }

    fn fetched(master_json: Value) -> Vec<(String, Master)> {
        let found = master(serde_json::from_value(master_json).unwrap());
        vec![("s1".to_owned(), found)]
    }

    fn assembled(body: Value, memo: &mut Memo, fetched: &[(String, Master)]) -> Read {
        assemble(parse_page(&body).unwrap(), memo, fetched)
    }

    #[test]
    fn a_converted_series_is_its_master_and_its_exceptions() {
        let mut cancelled = member("s1-o3", "occurrence", "2026-12-11T09:00:00Z");
        cancelled["isCancelled"] = true.into();
        let body = json!({
            "value": [
                member("s1-o0", "occurrence", "2026-11-20T09:00:00Z"),
                member("s1-o1", "exception", "2026-11-27T09:00:00Z"),
                cancelled,
                event("e1"),
            ],
            "@odata.deltaLink": DELTA
        });
        let mut memo = Memo::default();
        let page = assembled(body, &mut memo, &fetched(weekly_master("s1")));
        assert_eq!(page.skipped, 0);
        let keys: Vec<_> = page
            .items
            .iter()
            .map(|i| {
                (
                    i.key.uid.as_str(),
                    i.key.recurrence_id.as_deref(),
                    i.instance.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            keys,
            [
                ("s1", None, Some("s1")),
                ("s1", Some("20261127T090000Z"), Some("s1-o1")),
                ("s1", Some("20261211T090000Z"), Some("s1-o3")),
                ("e1", None, Some("e1")),
            ]
        );
        let ItemKind::Master { recurrence } = &page.items[0].kind else {
            panic!("{:?}", page.items[0].kind);
        };
        assert_eq!(
            recurrence,
            &hyperbox_core::contract::calendar::Recurrence::Rule {
                rrule: vec!["FREQ=WEEKLY;BYDAY=FR;WKST=MO;COUNT=10".into()],
                rdate: vec![],
                exdate: vec!["20261204T090000Z".into()],
            }
        );
        assert_eq!(page.items[1].kind, ItemKind::Exception);
        assert!(page.items[2].event.details.cancelled);
        assert_eq!(page.items[1].event.details.series_id, "s1");
        assert_eq!(
            page.objects
                .iter()
                .map(|o| o.uid.as_str())
                .collect::<Vec<_>>(),
            ["s1", "e1"]
        );
        assert_eq!(memo.members.len(), 3);
    }

    #[test]
    fn a_removed_member_names_its_series_key_and_its_own() {
        let mut memo = Memo::default();
        memo.remember("s1-o1".into(), "s1".into(), "20261127T090000Z".into());
        let body = json!({
            "value": [{ "id": "s1-o1", "@removed": { "reason": "deleted" } }],
            "@odata.deltaLink": DELTA
        });
        let page = assembled(body, &mut memo, &[]);
        assert_eq!(
            page.removed,
            [
                ItemKey {
                    uid: "s1".into(),
                    recurrence_id: Some("20261127T090000Z".into())
                },
                ItemKey {
                    uid: "s1-o1".into(),
                    recurrence_id: None
                },
            ]
        );
        assert!(memo.members.is_empty());
    }

    #[test]
    fn a_series_that_does_not_convert_keeps_the_server_instances() {
        let mut odd = weekly_master("s1");
        odd["recurrence"]["pattern"] = json!({ "type": "absoluteMonthly", "dayOfMonth": 31 });
        let body = json!({
            "value": [member("s1-o0", "occurrence", "2026-11-20T09:00:00Z")],
            "@odata.deltaLink": DELTA
        });
        let mut memo = Memo::default();
        let page = assembled(body.clone(), &mut memo, &fetched(odd));
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].kind, ItemKind::ServerInstance);
        assert_eq!(page.items[0].key.uid, "s1-o0");
        // A stored master of an older pattern leaves.
        assert_eq!(
            page.removed,
            [ItemKey {
                uid: "s1".into(),
                recurrence_id: None
            }]
        );
        assert!(memo.members.is_empty());

        // Hidden (403, or no master): the server's instances, and a stored master stays.
        let mut memo = Memo::default();
        let page = assembled(body, &mut memo, &[("s1".into(), Master::Hidden)]);
        assert_eq!(page.items[0].kind, ItemKind::ServerInstance);
        assert!(page.removed.is_empty());
    }

    #[test]
    fn a_gone_or_refused_master_never_removes_a_live_series() {
        let live = json!({
            "value": [member("s1-o0", "occurrence", "2026-11-20T09:00:00Z")],
            "@odata.deltaLink": DELTA
        });
        for failed in [Master::Gone, Master::Refused] {
            let page = assembled(live.clone(), &mut Memo::default(), &[("s1".into(), failed)]);
            assert!(page.items.is_empty() && page.removed.is_empty());
            assert_eq!(page.skipped, 1);
        }
        // Only removals of it: a 404 removes the series.
        let mut memo = Memo::default();
        memo.remember("s1-o0".into(), "s1".into(), "20261120T090000Z".into());
        let gone = json!({
            "value": [{ "id": "s1-o0", "@removed": { "reason": "deleted" } }],
            "@odata.deltaLink": DELTA
        });
        let page = assembled(gone, &mut memo, &[("s1".into(), Master::Gone)]);
        assert!(page.removed.contains(&ItemKey {
            uid: "s1".into(),
            recurrence_id: None
        }));
    }

    #[test]
    fn a_removal_the_memory_cannot_key_is_known_only_when_it_is_complete() {
        let window = window();
        let raw = parse_page(&json!({
            "value": [{ "id": "x", "@removed": {} }, event("e1")],
            "@odata.deltaLink": DELTA
        }))
        .unwrap();
        let mut memo = Memo::default();
        assert!(!memo.knows_removals(&window, &raw));
        memo.remember("x".into(), "s1".into(), "20261120T090000Z".into());
        assert!(memo.knows_removals(&window, &raw));
        let mut memo = Memo {
            complete: Some(window),
            ..Memo::default()
        };
        assert!(memo.knows_removals(&window, &raw));
        for n in 0..=MAX_MEMBERS {
            memo.remember(format!("o{n}"), "s1".into(), String::new());
        }
        assert_eq!(memo.complete, None);
        assert!(!memo.knows_removals(&window, &raw));
    }

    /// A snapshot whose memory passed the limit does not make it complete: what it forgot
    /// cannot be keyed.
    #[test]
    fn a_snapshot_past_the_member_limit_is_not_complete() {
        let mut memo = Memo {
            filling: Some(window()),
            ..Memo::default()
        };
        for n in 0..=MAX_MEMBERS {
            memo.remember(format!("o{n}"), "s1".into(), String::new());
        }
        assert_eq!(memo.filling, None);
    }

    /// A series read as the server's instances that converts later: the memory holds none of
    /// its occurrences, so it is no longer complete.
    #[test]
    fn a_series_that_converts_later_makes_the_memory_incomplete() {
        let live = json!({
            "value": [member("s1-o0", "occurrence", "2026-11-20T09:00:00Z")],
            "@odata.deltaLink": DELTA
        });
        let mut memo = Memo {
            complete: Some(window()),
            ..Memo::default()
        };
        assembled(live.clone(), &mut memo, &[("s1".into(), Master::Hidden)]);
        assert_eq!(memo.complete, Some(window()));
        memo.masters.clear();
        let mapped = serde_json::from_value::<Event>(weekly_master("s1"))
            .map(master)
            .unwrap();
        assert!(matches!(mapped, Master::Mapped(_)));
        assembled(live, &mut memo, &[("s1".into(), mapped)]);
        assert_eq!(memo.complete, None);
    }

    /// Fuzz-style: mutated pages of a converted series and mutated masters never panic.
    #[test]
    fn untrusted_series_pages_never_panic() {
        let odd = [
            Value::Null,
            json!(-1),
            json!(""),
            json!("seriesMaster"),
            json!("exception"),
            json!("2026-11-20T09:00:00Z"),
            json!("9999-99-99"),
            json!([]),
            json!({}),
            json!(true),
        ];
        let seed = json!({
            "value": [
                member("s1-o0", "occurrence", "2026-11-20T09:00:00Z"),
                member("s1-o1", "exception", "2026-11-27T09:00:00Z"),
                { "id": "s1-o2", "@removed": { "reason": "deleted" } }
            ],
            "@odata.deltaLink": DELTA
        });
        let mut state: u64 = 0x51_7cc1_b727_220a;
        let mut next = move || {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 33) as usize
        };
        for _ in 0..10_000 {
            let mut page = seed.clone();
            let mut master_json = weekly_master("s1");
            for _ in 0..1 + next() % 3 {
                let value = odd[next() % odd.len()].clone();
                if next() % 2 == 0 {
                    mutate(&mut page, &mut next, value);
                } else {
                    mutate(&mut master_json, &mut next, value);
                }
            }
            let Ok(raw) = parse_page(&page) else { continue };
            let found = serde_json::from_value::<Event>(master_json).map_or(Master::Hidden, master);
            let mut memo = Memo::default();
            memo.remember("s1-o2".into(), "s1".into(), "20261204T090000Z".into());
            let read = assemble(raw, &mut memo, &[("s1".into(), found)]);
            assert!(read.items.len() <= 4, "{:?}", read.items);
            assert!(read.objects.len() <= read.items.len());
        }
    }

    /// Replaces one node of `value`, picked at random, with `with`, or removes a field.
    fn mutate(value: &mut Value, next: &mut impl FnMut() -> usize, with: Value) {
        let children: usize = match value {
            Value::Object(map) => map.len(),
            Value::Array(list) => list.len(),
            _ => 0,
        };
        if children == 0 || next().is_multiple_of(5) {
            *value = with;
            return;
        }
        let pick = next() % children;
        match value {
            Value::Object(map) if next().is_multiple_of(5) => {
                let key = map.keys().nth(pick).unwrap().clone();
                map.remove(&key);
            }
            Value::Object(map) => {
                let child = map.values_mut().nth(pick).unwrap();
                mutate(child, next, with);
            }
            Value::Array(list) => mutate(&mut list[pick], next, with),
            _ => unreachable!(),
        }
    }
}
