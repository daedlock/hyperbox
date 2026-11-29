//! The engine's writes on the primary Outlook calendar (contract v16, docs/adr/0016 D6, plan
//! P-20d): `put`, `delete` and `respond` of `CalendarSource for Graph`, on the helpers of
//! `write.rs`.
//!
//! - Keys: a create sends `transactionId = hb1.<request>.<uid>` (`source.rs` keys the event by
//!   `<uid>` when it reads it back). A Hyperbox client id is a UUID; a Graph id never is. A write
//!   that names a client id finds its Graph id in the source's memory, else in one listing of
//!   the calendar's events.
//! - A create sent again by this process (its answer was lost) first looks for the event with
//!   its `transactionId`; Graph's refusal of a known `transactionId` looks for it too. A found
//!   event is the create, made. The lookup reads the newest events first and stops after
//!   [`MAX_TRANSACTION_PAGES`]: not found, a replay POSTs again (a duplicate shows, `source.rs`)
//!   and a refusal is `Rejected`.
//! - `put` diffs the object against the stored copy. The master or the single event is PATCHed
//!   at the object's revision (`If-Match`). An occurrence is Graph's own instance: the id of its
//!   row, else the instance at its RECURRENCE-ID (`/instances` of one day). A stored exception
//!   is written at its own etag; a plain occurrence only while the master is still at the
//!   object's revision (Exchange changes the master when an occurrence becomes an exception).
//!   The master goes first: the occurrence check then uses the master's new etag.
//! - A 412 (or a 409 `ErrorIrresolvableConflict`) whose server copy already has the values the
//!   write sends is this write's own earlier send (its answer was lost): it is done, not a
//!   conflict. Any other is `Conflict` with the server copy: the master and its exceptions.
//! - A cleared field is sent as JSON `null` where Graph takes it (`location`), else as Graph's
//!   empty value (`event.rs`); never left out.
//! - A series rule goes as `patternedRecurrence` only when `recurrence.rs` reads it back as the
//!   same occurrences; any other rule is `Rejected`. An EXDATE deletes that occurrence.
//! - The body of an online meeting holds its join information (Microsoft: removing it can turn
//!   the meeting off), and the read has only its text. A notes change of such an event is
//!   `Rejected`; a write that keeps the notes sends no body. A put checks each occurrence it
//!   writes for this before the first write. An attendee keeps its `type` from the server's
//!   copy; a new one is required.
//! - A Teams meeting is asked with `conference: Some(Teams, Pending)`, on a calendar that offers
//!   it. Graph cannot take one away, and makes no Google Meet: both are `Rejected`. A create
//!   cannot copy a made online meeting of any kind (a "this and following" split of a Teams
//!   series, "Keep mine" over a Teams event deleted elsewhere): `Rejected` before any write.
//! - `delete`: the organizer of a meeting with attendees cancels it (`cancel`, which tells
//!   them), after a GET that checks the revision; any other event, and a guest's own copy, goes
//!   with a `DELETE` at its revision. Gone at the first read: `NotFound`; gone after a lost
//!   answer: done.
//! - `respond`: `accept`, `tentativelyAccept` or `decline` on the item's own Graph id, with
//!   `sendResponse` = `notify`, then a GET for its new etag.
//! - Time zones: a timed event is sent in its IANA zone. ASSUMPTION (Microsoft lists IANA names
//!   among the zones `dateTimeTimeZone` takes; not checked on a real account).

use std::collections::{BTreeMap, BTreeSet};

use hyperbox_core::contract::calendar::{
    CalendarItem, CalendarObject, ConferenceKind, ConferenceState, GuestStatus, ItemKey, ItemKind,
    Recurrence, RoomState, Rsvp as Answer, When, WriteResult, Written,
};
use hyperbox_core::contract::{self};
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use reqwest::Method;
use serde_json::Value;

use crate::api::{self, Request};
use crate::error::{self, Asked, Result};
use crate::event::{
    Attendee, DateTimeTimeZone, Draft, EmailAddress, Event, EventType, ItemBody, Location,
    MeetingProvider,
};
use crate::recurrence;
use crate::source::{self, Master, TRANSACTION};
use crate::write::{Made, Rsvp, Write};
use crate::{Calendar, Graph};

/// Pages of the event listing that looks for a client id.
const MAX_LIST_PAGES: usize = 200;
/// Pages of the newest events that the lookup of a create's `transactionId` reads: a create
/// replayed minutes later is on the first.
const MAX_TRANSACTION_PAGES: usize = 10;

/// How a listing of the calendar's events ended.
enum Listed {
    Found(String),
    Missing,
    /// The listing stopped before its end: the page limit, or a page link seen before.
    Limit,
}

/// A Hyperbox client id: a UUID, or its 32 hex digits.
pub(crate) fn client_id(uid: &str) -> bool {
    let compact = uid.replace('-', "");
    compact.len() == 32
        && compact.bytes().all(|b| b.is_ascii_hexdigit())
        && (uid.len() == 32
            || (uid.len() == 36 && [8, 13, 18, 23].iter().all(|&i| uid.as_bytes()[i] == b'-')))
}

/// The `transactionId` of a create: the request, and the client id when it fits.
fn transaction(request: &str, uid: &str) -> Result<String> {
    if !client_id(request) {
        return Err(contract::Error::Invalid("Invalid edit identifier.".into()).into());
    }
    Ok(if client_id(uid) {
        format!("{TRANSACTION}{request}.{uid}")
    } else {
        // "Keep mine" over an Outlook event deleted elsewhere: its key is a Graph id, too
        // long for the transaction id. This process keys the new event by it (`alias`).
        format!("{TRANSACTION}{request}")
    })
}

fn gone() -> error::Error {
    contract::Error::NotFound("This event was deleted on another device.".into()).into()
}

fn refresh() -> error::Error {
    contract::Error::Invalid("Refresh this event before you change it.".into()).into()
}

/// The values of an item that a write changes.
#[derive(Debug, PartialEq)]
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
        guests: (details.guests.iter())
            .filter(|g| g.status != GuestStatus::Organizer)
            .map(|g| g.email.trim().to_ascii_lowercase())
            .filter(|g| !g.is_empty())
            .collect(),
        room: details.conference.is_some(),
    }
}

fn rules(item: &CalendarItem) -> Option<&Recurrence> {
    match &item.kind {
        ItemKind::Master { recurrence } => Some(recurrence),
        _ => None,
    }
}

/// Graph's start and end of `when`: a timed event in its zone, an all-day event by date.
fn bounds(when: &When) -> Result<(DateTimeTimeZone, DateTimeTimeZone)> {
    let invalid = || -> error::Error {
        contract::Error::Invalid("Choose a valid start and end for this event.".into()).into()
    };
    match when {
        When::Timed {
            start,
            end,
            timezone,
        } if start < end => {
            let zone = TimeZone::get(timezone).map_err(|_| invalid())?;
            let local = |ms: i64| -> Result<DateTimeTimeZone> {
                let at = Timestamp::from_millisecond(ms).map_err(|_| invalid())?;
                Ok(DateTimeTimeZone {
                    date_time: at
                        .to_zoned(zone.clone())
                        .datetime()
                        .strftime("%Y-%m-%dT%H:%M:%S")
                        .to_string(),
                    time_zone: timezone.clone(),
                })
            };
            Ok((local(*start)?, local(*end)?))
        }
        When::AllDay { start, end } => {
            let first: Date = start.parse().map_err(|_| invalid())?;
            let until: Date = end.parse().map_err(|_| invalid())?;
            if first >= until {
                return Err(invalid());
            }
            let day = |date: Date| DateTimeTimeZone {
                date_time: format!("{date}T00:00:00"),
                time_zone: "UTC".into(),
            };
            Ok((day(first), day(until)))
        }
        _ => Err(invalid()),
    }
}

/// The fields of `item` this crate writes. `room`: the online meeting it asks for.
fn draft(item: &CalendarItem, room: Option<MeetingProvider>) -> Result<Draft> {
    let shown = values(item);
    let (start, end) = bounds(&item.event.when)?;
    let text = |t: &str| Some(t.trim()).filter(|t| !t.is_empty()).map(str::to_owned);
    let names: BTreeMap<String, &str> = (item.event.details.guests.iter())
        .map(|g| (g.email.trim().to_ascii_lowercase(), g.name.as_str()))
        .collect();
    Ok(Draft {
        subject: Some(item.event.title.trim().to_owned()),
        body: text(shown.notes).map(|content| ItemBody {
            content_type: "text".into(),
            content,
        }),
        start: Some(start),
        end: Some(end),
        is_all_day: matches!(item.event.when, When::AllDay { .. }),
        location: text(shown.location).map(|display_name| Location { display_name }),
        attendees: shown
            .guests
            .iter()
            .map(|address| Attendee {
                email_address: EmailAddress {
                    name: names
                        .get(address)
                        .filter(|n| !n.trim().is_empty() && !n.eq_ignore_ascii_case(address))
                        .map(|n| (*n).to_owned())
                        .unwrap_or_default(),
                    address: address.clone(),
                },
                kind: Some("required".into()),
                status: None,
            })
            .collect(),
        online_meeting: room,
        ..Draft::default()
    })
}

/// The online meeting `item` asks for: a pending Teams room. A pending Meet room is
/// `Rejected`: Outlook makes none.
fn asked_room(item: &CalendarItem) -> Result<Option<MeetingProvider>> {
    match &item.event.details.conference {
        Some(ConferenceState {
            kind: ConferenceKind::Teams,
            state: RoomState::Pending,
        }) => Ok(Some(MeetingProvider::TeamsForBusiness)),
        Some(ConferenceState {
            kind: ConferenceKind::Meet,
            state: RoomState::Pending,
        }) => Err(error::rejected(
            "Outlook calendars make Teams meetings, not Google Meet",
        )),
        _ => Ok(None),
    }
}

/// The occurrence `rid` (a `YYYYMMDD` date for an all-day series, else UTC
/// `YYYYMMDDTHHMMSSZ`) with the master's length.
fn occurrence_when(master: &When, rid: &str) -> Result<When> {
    match master {
        When::Timed {
            start,
            end,
            timezone,
        } if rid.len() == 16 => {
            let at = DateTime::strptime("%Y%m%dT%H%M%SZ", rid)
                .ok()
                .and_then(|t| t.to_zoned(TimeZone::UTC).ok())
                .ok_or_else(refresh)?
                .timestamp()
                .as_millisecond();
            Ok(When::Timed {
                start: at,
                end: (end.checked_sub(*start))
                    .and_then(|length| at.checked_add(length))
                    .ok_or_else(refresh)?,
                timezone: timezone.clone(),
            })
        }
        When::AllDay { start, end } if rid.len() == 8 => {
            let parse = |s: &str| s.parse::<Date>().map_err(|_| refresh());
            let days = (parse(end)? - parse(start)?).get_days();
            let first = Date::strptime("%Y%m%d", rid).map_err(|_| refresh())?;
            let last = first.checked_add(days.days()).map_err(|_| refresh())?;
            Ok(When::AllDay {
                start: first.to_string(),
                end: last.to_string(),
            })
        }
        _ => Err(refresh()),
    }
}

/// What a put changes on one occurrence.
enum Change<'a> {
    Patch {
        after: &'a CalendarItem,
        before: &'a CalendarItem,
    },
    Delete,
}

/// How one occurrence write ended.
enum Sent {
    /// Done; the instance's etag when it still exists.
    Done(Option<String>),
    Stale,
}

/// The series an occurrence write belongs to.
struct Series<'a> {
    /// The master's Graph id.
    id: &'a str,
    /// The master's time: the occurrences' length, and the zone of their RECURRENCE-IDs.
    when: &'a When,
    /// The master's etag the plain occurrences are checked against; `None` once checked.
    baseline: Option<String>,
}

impl Graph {
    /// `CalendarSource::put` on the primary `calendar`.
    pub(crate) async fn put_object(
        &self,
        calendar: &Calendar,
        object: &CalendarObject,
        previous: Option<&CalendarObject>,
        request: &str,
    ) -> Result<WriteResult> {
        match previous {
            None => self.make(calendar, object, request).await,
            Some(previous) => self.change(calendar, object, previous).await,
        }
    }

    async fn make(
        &self,
        calendar: &Calendar,
        object: &CalendarObject,
        request: &str,
    ) -> Result<WriteResult> {
        let master = object
            .master
            .as_ref()
            .filter(|m| matches!(m.kind, ItemKind::Single | ItemKind::Master { .. }))
            .filter(|m| !m.event.details.cancelled)
            .ok_or_else(|| contract::Error::Invalid("Choose a time for this event.".into()))?;
        if master.event.title.trim().is_empty() {
            return Err(contract::Error::Invalid("Enter an event title.".into()).into());
        }
        if let Some(ConferenceState {
            kind,
            state: RoomState::Ready(_),
        }) = &master.event.details.conference
        {
            // Graph makes a new meeting or none; the attendees' join link would go.
            return Err(match kind {
                ConferenceKind::Teams => teams_meeting(),
                _ => error::rejected("Change this online meeting in Outlook."),
            });
        }
        let transaction = transaction(request, &object.uid)?;
        let mut draft = draft(master, asked_room(master)?)?;
        let excluded = match rules(master) {
            Some(rules) => {
                draft.recurrence = Some(
                    recurrence::pattern(rules, &master.event.when).ok_or_else(|| {
                        error::rejected("Outlook cannot repeat an event this way")
                    })?,
                );
                let Recurrence::Rule { exdate, .. } = rules;
                exdate.clone()
            }
            None => Vec::new(),
        };
        let made = self.made(calendar, &draft, &transaction).await?;
        if made.id.is_empty() {
            return Err(error::unreadable());
        }
        self.memo().alias(&made.id, &object.uid);
        let mut etag = made.etag.clone().ok_or_else(error::unreadable)?;
        let mut series = Series {
            id: &made.id,
            when: &master.event.when,
            baseline: None,
        };
        for rid in &excluded {
            self.occurrence(calendar, &mut series, rid, None, Change::Delete)
                .await?;
        }
        if !excluded.is_empty() {
            etag = self.etag_of(&calendar.id, &made.id).await?;
        }
        let stored = CalendarObject {
            uid: object.uid.clone(),
            revision: Some(etag.clone()),
            handle: made.id.clone(),
            raw: None,
            master: object.master.clone().map(|mut m| {
                m.instance = Some(made.id.clone());
                m
            }),
            overrides: Vec::new(),
        };
        if !object.overrides.is_empty() {
            // The exceptions a split moves to the new series.
            let object = CalendarObject {
                handle: made.id.clone(),
                master: stored.master.clone(),
                ..object.clone()
            };
            return self.change(calendar, &object, &stored).await;
        }
        Ok(WriteResult::Applied(Written {
            revision: Some(etag.clone()),
            handle: made.id.clone(),
            conference: room(&made),
            items: vec![(master.key.clone(), etag)],
            raw: None,
        }))
    }

    /// The event of the create `transaction`: the one an earlier try made, else a new one.
    async fn made(&self, calendar: &Calendar, draft: &Draft, transaction: &str) -> Result<Event> {
        let again = !self
            .sent
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(transaction.to_owned());
        if again && let Some(made) = self.made_with(&calendar.id, transaction).await? {
            return Ok(made);
        }
        match self.post(calendar, draft, transaction).await? {
            Made::Event(made) => Ok(made),
            Made::Duplicate(_) => {
                self.made_with(&calendar.id, transaction)
                    .await?
                    .ok_or_else(|| {
                        error::rejected(
                            "Outlook already has this event. Refresh the calendar to show it.",
                        )
                    })
            }
        }
    }

    /// The event of `calendar` that carries `transaction`.
    async fn made_with(&self, calendar: &str, transaction: &str) -> Result<Option<Event>> {
        let found = self
            .listed(calendar, MAX_TRANSACTION_PAGES, true, |_, carried| {
                carried == Some(transaction)
            })
            .await?;
        match found {
            Listed::Found(id) => self.event(calendar, &id).await,
            Listed::Missing | Listed::Limit => Ok(None),
        }
    }

    async fn change(
        &self,
        calendar: &Calendar,
        object: &CalendarObject,
        previous: &CalendarObject,
    ) -> Result<WriteResult> {
        if object.uid != previous.uid || previous.handle.is_empty() {
            return Err(refresh());
        }
        let handle = previous.handle.as_str();
        let whole = |m: &&CalendarItem| {
            matches!(
                m.kind,
                ItemKind::Single | ItemKind::Master { .. } | ItemKind::ServerInstance
            )
        };
        let master_before = previous.master.as_ref().filter(whole);
        let master_after = object.master.as_ref().filter(whole);
        if master_before.is_some() != master_after.is_some()
            || master_after.is_some_and(|m| m.event.details.cancelled)
        {
            return Err(contract::Error::Invalid(
                "Delete the whole event, or change one of its occurrences.".into(),
            )
            .into());
        }
        let revision = previous.revision.clone().ok_or_else(refresh)?;
        // A rule that only gains EXDATEs deletes those occurrences; any other rule change is
        // written as the master's pattern, and Outlook makes its occurrences again.
        let (pattern, excluded) = match (master_before, master_after) {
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
                ) if r0 == r1
                    && d0 == d1
                    && x0.iter().all(|x| x1.contains(x))
                    && before.event.when == after.event.when =>
                {
                    let added: Vec<String> =
                        x1.iter().filter(|x| !x0.contains(x)).cloned().collect();
                    (None, added)
                }
                (None, None) => (None, Vec::new()),
                (_, Some(a)) => {
                    let pattern = recurrence::pattern(a, &after.event.when).ok_or_else(|| {
                        error::rejected("Outlook cannot repeat an event this way")
                    })?;
                    let Recurrence::Rule { exdate, .. } = a;
                    (Some(pattern), exdate.clone())
                }
                (Some(_), None) => {
                    return Err(error::rejected(
                        "Outlook cannot turn a series into a single event",
                    ));
                }
            },
            _ => (None, Vec::new()),
        };
        // The handle is the Graph id of the master, the single event or the server instance;
        // a new event's own item still carries its client id until the next read.
        let master_id = handle;
        // A new pattern makes every occurrence again: the exceptions are written again.
        let rewritten = pattern.is_some();
        let key = |i: &CalendarItem| i.key.recurrence_id.clone().unwrap_or_default();
        let others = |o: &CalendarObject| -> BTreeMap<String, CalendarItem> {
            o.overrides.iter().map(|i| (key(i), i.clone())).collect()
        };
        let (before, after) = (others(previous), others(object));
        let mut changes: BTreeMap<String, Option<&CalendarItem>> = BTreeMap::new();
        for (rid, now) in &after {
            if rewritten || before.get(rid) != Some(now) {
                changes.insert(rid.clone(), Some(now));
            }
        }
        for rid in before.keys() {
            if !after.contains_key(rid) && !rewritten {
                changes.insert(rid.clone(), None);
            }
        }
        for rid in excluded {
            changes.entry(rid).or_insert(None);
        }
        // The occurrences of the master as it is after its own write.
        let master = master_after.or(master_before);
        if !changes.is_empty() {
            let master = master.ok_or_else(refresh)?;
            self.check_occurrences(calendar, master_id, master, &changes, &before, rewritten)
                .await?;
        }
        let mut final_master: Option<Event> = None;
        if let (Some(before), Some(after)) = (master_before, master_after)
            && (before != after || rewritten)
        {
            match self
                .write_master(calendar, master_id, &revision, before, after, pattern)
                .await?
            {
                Write::Applied(event) => final_master = event,
                Write::Conflict(server) => return self.conflict(calendar, handle, *server).await,
            }
        }
        let mut items = Vec::new();
        if let Some(master) = master.filter(|_| !changes.is_empty()) {
            // A master written here has its new etag; else it must still be at the revision.
            let mut series = Series {
                id: master_id,
                when: &master.event.when,
                baseline: final_master.is_none().then(|| revision.clone()),
            };
            for (rid, now) in &changes {
                // After a new pattern every occurrence is plain again, with a new id.
                let row = before.get(rid).filter(|_| !rewritten);
                let shown;
                let change = match now {
                    Some(now) if !now.event.details.cancelled => {
                        shown = shown_before(master, rid, row)?;
                        Change::Patch {
                            after: now,
                            before: &shown,
                        }
                    }
                    _ => Change::Delete,
                };
                let own = match rewritten {
                    true => None,
                    false => row.or(*now).filter(|r| r.instance.is_some()),
                };
                match self
                    .occurrence(calendar, &mut series, rid, own, change)
                    .await?
                {
                    Sent::Stale => return self.conflict_of(calendar, handle).await,
                    Sent::Done(Some(tag)) => {
                        if let Some(now) = now {
                            items.push((now.key.clone(), tag));
                        }
                    }
                    Sent::Done(None) => {}
                }
            }
            // The occurrences changed the master's etag.
            final_master = Some(
                self.event(&calendar.id, master_id)
                    .await?
                    .ok_or_else(gone)?,
            );
        }
        let (revision, conference) = match (&final_master, master_after) {
            (Some(event), after) => {
                let tag = event.etag.clone().ok_or_else(error::unreadable)?;
                if let Some(after) = after {
                    items.push((after.key.clone(), tag.clone()));
                }
                (Some(tag), room(event))
            }
            (None, after) => (
                previous.revision.clone(),
                after.and_then(|a| a.event.details.conference.clone()),
            ),
        };
        Ok(WriteResult::Applied(Written {
            revision,
            handle: handle.to_owned(),
            conference,
            items,
            raw: None,
        }))
    }

    /// Refuses the occurrence `changes` of the series `master_id` (`master` after the put)
    /// before any write when one of them would be refused in the middle: a Teams meeting it
    /// asks for that the calendar does not offer, or a notes change of an online meeting.
    async fn check_occurrences(
        &self,
        calendar: &Calendar,
        master_id: &str,
        master: &CalendarItem,
        changes: &BTreeMap<String, Option<&CalendarItem>>,
        rows: &BTreeMap<String, CalendarItem>,
        rewritten: bool,
    ) -> Result<()> {
        let mut notes = false;
        for (rid, now) in changes {
            let Some(now) = now.filter(|n| !n.event.details.cancelled) else {
                continue;
            };
            let before = shown_before(master, rid, rows.get(rid).filter(|_| !rewritten))?;
            let room = match before.event.details.conference.is_some() {
                true => None,
                false => asked_room(now)?,
            };
            if room.is_some() {
                allowed(calendar, MeetingProvider::TeamsForBusiness)?;
            }
            notes |= (draft(now, room)?.patch(&draft(&before, None)?))
                .is_some_and(|b| b.contains_key("body"));
        }
        if !notes {
            return Ok(());
        }
        let online = master.event.details.conference.is_some()
            || rows.values().any(|r| r.event.details.conference.is_some())
            || self
                .event(&calendar.id, master_id)
                .await?
                .is_some_and(|m| online(&m));
        match online {
            // A rewrite gives each exception its notes again: not the person's change.
            true if rewritten => Err(teams_meeting()),
            true => Err(teams_notes()),
            false => Ok(()),
        }
    }

    /// PATCHes the master or single event `id` from `before` to `after` at `revision`. `None`:
    /// nothing to send. A stale revision whose server copy has `after`'s values is done.
    async fn write_master(
        &self,
        calendar: &Calendar,
        id: &str,
        revision: &str,
        before: &CalendarItem,
        after: &CalendarItem,
        pattern: Option<crate::event::PatternedRecurrence>,
    ) -> Result<Write<Option<Event>>> {
        if after.event.title.trim().is_empty() {
            return Err(contract::Error::Invalid("Enter an event title.".into()).into());
        }
        let had_room = before.event.details.conference.is_some();
        if had_room && after.event.details.conference.is_none() {
            return Err(error::rejected(
                "an online meeting cannot be taken off an Outlook event",
            ));
        }
        let room = if had_room { None } else { asked_room(after)? };
        let mut body = draft(after, room)?
            .patch(&draft(before, None)?)
            .ok_or_else(refresh)?;
        if let Some(pattern) = pattern {
            body.insert(
                "recurrence".into(),
                serde_json::to_value(pattern).map_err(|_| error::unreadable())?,
            );
        }
        if room.is_some() {
            allowed(calendar, MeetingProvider::TeamsForBusiness)?;
        }
        if body.is_empty() {
            return Ok(Write::Applied(None));
        }
        if body.contains_key("body") && had_room {
            return Err(teams_notes());
        }
        if body.contains_key("body") || body.contains_key("attendees") {
            // A server copy that is gone or changed fails at the PATCH.
            if let Some(server) = self.event(&calendar.id, id).await? {
                guard(&mut body, &server)?;
            }
        }
        let request = Request {
            if_match: Some(revision.into()),
            ..Request::write(
                Method::PATCH,
                self.item_url(&calendar.id, id),
                Some(Value::Object(body)),
            )
        };
        match self.conditional(&calendar.id, id, &request).await? {
            Write::Applied(value) => Ok(Write::Applied(Some(
                serde_json::from_value(value).map_err(|_| error::unreadable())?,
            ))),
            Write::Conflict(server) if holds(&server, after) => Ok(Write::Applied(Some(*server))),
            Write::Conflict(server) => Ok(Write::Conflict(server)),
        }
    }

    /// One occurrence `rid` of `series`: its stored row `own` (with its instance id), and the
    /// change.
    async fn occurrence(
        &self,
        calendar: &Calendar,
        series: &mut Series<'_>,
        rid: &str,
        own: Option<&CalendarItem>,
        change: Change<'_>,
    ) -> Result<Sent> {
        // A row's own id is Graph's; an override made here has none, or a local one.
        let current = match own.and_then(|o| o.instance.as_deref()) {
            Some(id) => self.event(&calendar.id, id).await?,
            None => None,
        };
        let current = match current {
            Some(current) => Some(current),
            None => self.instance(&calendar.id, series, rid).await?,
        };
        let Some(current) = current else {
            return match change {
                // Gone already: the delete of an earlier send whose answer was lost.
                Change::Delete => Ok(Sent::Done(None)),
                Change::Patch { .. } => Err(gone()),
            };
        };
        if current.series_master_id.as_deref() != Some(series.id) {
            return Err(error::unreadable());
        }
        if !current.is_organizer {
            return Err(error::rejected("only the organizer can change this event"));
        }
        let tag = current.etag.clone().ok_or_else(error::unreadable)?;
        let body = match &change {
            Change::Patch { after, before } => {
                if holds(&current, after) {
                    return Ok(Sent::Done(Some(tag)));
                }
                let room = match before.event.details.conference.is_some() {
                    true => None,
                    false => asked_room(after)?,
                };
                if room.is_some() {
                    allowed(calendar, MeetingProvider::TeamsForBusiness)?;
                }
                let mut body = draft(after, room)?
                    .patch(&draft(before, None)?)
                    .ok_or_else(refresh)?;
                guard(&mut body, &current)?;
                Some(body)
            }
            Change::Delete => None,
        };
        // A stored exception is written at its own etag; a plain occurrence while the master
        // is still at the revision the person saw.
        match own
            .map(|o| o.event.details.etag.as_str())
            .filter(|t| !t.is_empty())
        {
            Some(shown) if own.is_some_and(|o| o.kind == ItemKind::Exception) => {
                if shown != tag {
                    return Ok(Sent::Stale);
                }
            }
            _ => {
                if let Some(baseline) = series.baseline.take()
                    && self.etag_of(&calendar.id, series.id).await? != baseline
                {
                    return Ok(Sent::Stale);
                }
            }
        }
        let id = current.id.as_str();
        let request = match body {
            Some(body) => Request {
                if_match: Some(tag),
                ..Request::write(
                    Method::PATCH,
                    self.item_url(&calendar.id, id),
                    Some(Value::Object(body)),
                )
            },
            None => Request {
                if_match: Some(tag),
                ..Request::write(Method::DELETE, self.item_url(&calendar.id, id), None)
            },
        };
        let deleting = matches!(change, Change::Delete);
        match self.conditional(&calendar.id, id, &request).await {
            Ok(Write::Applied(_)) if deleting => Ok(Sent::Done(None)),
            Ok(Write::Applied(value)) => {
                let saved: Event =
                    serde_json::from_value(value).map_err(|_| error::unreadable())?;
                Ok(Sent::Done(saved.etag))
            }
            Ok(Write::Conflict(server)) => match change {
                Change::Patch { after, .. } if holds(&server, after) => {
                    Ok(Sent::Done(server.etag.clone()))
                }
                _ => Ok(Sent::Stale),
            },
            Err(contract::Error::NotFound(_)) if deleting => Ok(Sent::Done(None)),
            Err(err) => Err(err),
        }
    }

    /// The instance of `series` at its RECURRENCE-ID `rid`: `/instances` of the days around it.
    async fn instance(
        &self,
        calendar: &str,
        series: &Series<'_>,
        rid: &str,
    ) -> Result<Option<Event>> {
        let at = occurrence_when(series.when, rid)?;
        let (from, to, all_day, zone) = match &at {
            When::Timed {
                start, timezone, ..
            } => {
                let at = Timestamp::from_millisecond(*start).map_err(|_| refresh())?;
                (at, at, false, Some(timezone.as_str()))
            }
            When::AllDay { start, .. } => {
                let day: Date = start.parse().map_err(|_| refresh())?;
                let at = day
                    .to_zoned(TimeZone::UTC)
                    .map_err(|_| refresh())?
                    .timestamp();
                (at, at, true, None)
            }
        };
        let around = |t: Timestamp, days: i64| t.checked_add((days * 24).hours()).ok();
        let (Some(from), Some(to)) = (around(from, -1), around(to, 2)) else {
            return Err(refresh());
        };
        let mut url = self.api.url(&[
            "me",
            "calendars",
            calendar,
            "events",
            series.id,
            "instances",
        ]);
        url.query_pairs_mut()
            .append_pair("startDateTime", &from.to_string())
            .append_pair("endDateTime", &to.to_string())
            .append_pair("$top", "100");
        let page = self.api.json(&Request::get(url, Asked::Item)).await?;
        let list = page
            .get("value")
            .and_then(Value::as_array)
            .ok_or_else(error::unreadable)?;
        for entry in list {
            let Ok(event) = serde_json::from_value::<Event>(entry.clone()) else {
                continue;
            };
            let key = event
                .original_start
                .as_deref()
                .and_then(|o| recurrence::recurrence_id(o, all_day, zone));
            if key.as_deref() == Some(rid) && !event.id.is_empty() {
                return Ok(Some(event));
            }
        }
        Ok(None)
    }

    /// `CalendarSource::delete` on the primary `calendar`.
    pub(crate) async fn delete_object(
        &self,
        calendar: &Calendar,
        uid: &str,
        revision: &str,
    ) -> Result<WriteResult> {
        if revision.is_empty() {
            return Err(contract::Error::Invalid(
                "Refresh this event before you delete it.".into(),
            )
            .into());
        }
        let (current, shown) = self.target(&calendar.id, uid).await?.ok_or_else(gone)?;
        let id = current.id.clone();
        if shown.as_deref().or(current.etag.as_deref()) != Some(revision) {
            return self.conflict_of(calendar, &id).await;
        }
        let done = || {
            WriteResult::Applied(Written {
                revision: None,
                handle: id.clone(),
                conference: None,
                items: Vec::new(),
                raw: None,
            })
        };
        if current.is_organizer && !current.attendees.is_empty() && !current.is_cancelled {
            return match self.cancel(&calendar.id, &id, None).await {
                Ok(()) => Ok(done()),
                Err(contract::Error::NotFound(_)) => Ok(done()),
                Err(err) => Err(err),
            };
        }
        let tag = current.etag.as_deref().ok_or_else(error::unreadable)?;
        match self.delete(&calendar.id, &id, tag).await? {
            Write::Applied(()) => Ok(done()),
            Write::Conflict(server) => self.conflict(calendar, &id, *server).await,
        }
    }

    /// The event a delete names by `uid`: its own Graph id or client id, or `<series>_<rid>`,
    /// the row of a plain occurrence that Graph never sent. For such an occurrence, also the
    /// master's etag, which the row shows. `None`: gone.
    async fn target(&self, calendar: &str, uid: &str) -> Result<Option<(Event, Option<String>)>> {
        if let Some(id) = self.graph_id(calendar, uid).await?
            && let Some(event) = self.event(calendar, &id).await?
        {
            return Ok(Some((event, None)));
        }
        let Some((series, rid)) = uid.rsplit_once('_') else {
            return Ok(None);
        };
        let recurrence_id = |c: u8| c.is_ascii_digit() || c == b'T' || c == b'Z';
        if !matches!(rid.len(), 8 | 16) || !rid.bytes().all(recurrence_id) {
            return Ok(None);
        }
        let Some(master_id) = self.graph_id(calendar, series).await? else {
            return Ok(None);
        };
        let Some(master) = self.event(calendar, &master_id).await? else {
            return Ok(None);
        };
        let tag = master.etag.clone();
        let (Some(item), _) = master_item(master) else {
            return Ok(None);
        };
        let series = Series {
            id: &master_id,
            when: &item.event.when,
            baseline: None,
        };
        Ok(self
            .instance(calendar, &series, rid)
            .await?
            .map(|event| (event, tag)))
    }

    /// `CalendarSource::respond` on the primary `calendar`: the account's own answer on the
    /// item `key`.
    pub(crate) async fn respond_to(
        &self,
        calendar: &Calendar,
        key: &ItemKey,
        answer: Answer,
        notify: bool,
    ) -> Result<WriteResult> {
        let answer = match answer {
            Answer::Yes => Rsvp::Accept,
            Answer::Maybe => Rsvp::Tentative,
            Answer::No => Rsvp::Decline,
            Answer::Unanswered => {
                return Err(error::rejected("Outlook cannot take an answer back"));
            }
        };
        let id = self
            .graph_id(&calendar.id, &key.uid)
            .await?
            .ok_or_else(gone)?;
        let target = match &key.recurrence_id {
            None => id.clone(),
            Some(rid) => {
                let master = self.event(&calendar.id, &id).await?.ok_or_else(gone)?;
                let (Some(item), _) = master_item(master) else {
                    return Err(error::rejected("answer this occurrence in Outlook"));
                };
                let series = Series {
                    id: &id,
                    when: &item.event.when,
                    baseline: None,
                };
                self.instance(&calendar.id, &series, rid)
                    .await?
                    .ok_or_else(gone)?
                    .id
            }
        };
        self.respond(&calendar.id, &target, answer, None, notify)
            .await?;
        let event = self.event(&calendar.id, &target).await?.ok_or_else(gone)?;
        let tag = event.etag.clone().ok_or_else(error::unreadable)?;
        let whole = key.recurrence_id.is_none();
        Ok(WriteResult::Applied(Written {
            revision: whole.then(|| tag.clone()),
            handle: id,
            conference: if whole { room(&event) } else { None },
            items: vec![(key.clone(), tag)],
            raw: None,
        }))
    }

    /// The Graph id of the key `uid`: a Graph id is its own; a client id is found in the
    /// source's memory, else in the calendar's events. `None`: no event has it.
    async fn graph_id(&self, calendar: &str, uid: &str) -> Result<Option<String>> {
        if !client_id(uid) {
            return Ok(Some(uid.to_owned()));
        }
        if let Some(id) = self.memo().id_of(uid) {
            return Ok(Some(id));
        }
        let found = self
            .listed(calendar, MAX_LIST_PAGES, false, |_, carried| {
                source::own_uid(carried) == Some(uid)
            })
            .await?;
        match found {
            Listed::Found(id) => Ok(Some(id)),
            Listed::Missing => Ok(None),
            Listed::Limit => Err(error::rejected(
                "Hyperbox cannot find this event in Outlook. Refresh the calendar, then try again.",
            )),
        }
    }

    /// The first of the calendar's events (single events and series masters), newest first
    /// when `newest`, whose id and `transactionId` are `wanted`, in at most `pages` pages. The
    /// listing keeps the key of each event Hyperbox made. ASSUMPTION: Graph orders events by
    /// `createdDateTime` (Microsoft documents OData `$orderby` for this list in general); only
    /// the `transactionId` lookup asks for it, so a refusal of the sort cannot stop edits.
    async fn listed(
        &self,
        calendar: &str,
        pages: usize,
        newest: bool,
        wanted: impl Fn(&str, Option<&str>) -> bool,
    ) -> Result<Listed> {
        let mut url = self.api.url(&["me", "calendars", calendar, "events"]);
        url.query_pairs_mut()
            .append_pair("$select", "id,transactionId");
        if newest {
            url.query_pairs_mut()
                .append_pair("$orderby", "createdDateTime desc");
        }
        url.query_pairs_mut().append_pair("$top", "100");
        let mut seen = BTreeSet::new();
        for _ in 0..pages {
            let page = self.api.json(&Request::get(url, Asked::Item)).await?;
            let list = page
                .get("value")
                .and_then(Value::as_array)
                .ok_or_else(error::unreadable)?;
            for entry in list {
                let id = entry.get("id").and_then(Value::as_str).unwrap_or_default();
                if id.is_empty() {
                    continue;
                }
                let carried = entry.get("transactionId").and_then(Value::as_str);
                if let Some(own) = source::own_uid(carried) {
                    let mut memo = self.memo();
                    if memo.id_of(own).is_none() {
                        memo.alias(id, own);
                    }
                }
                if wanted(id, carried) {
                    return Ok(Listed::Found(id.to_owned()));
                }
            }
            let Some(next) = page.get("@odata.nextLink").and_then(Value::as_str) else {
                return Ok(Listed::Missing);
            };
            url = api::graph_link(next).ok_or_else(error::foreign_link)?;
            if !seen.insert(url.to_string()) {
                return Ok(Listed::Limit);
            }
        }
        Ok(Listed::Limit)
    }

    async fn etag_of(&self, calendar: &str, id: &str) -> Result<String> {
        let event = self.event(calendar, id).await?.ok_or_else(gone)?;
        event.etag.ok_or_else(error::unreadable)
    }

    /// The conflict after a stale write of the object `handle`.
    async fn conflict_of(&self, calendar: &Calendar, handle: &str) -> Result<WriteResult> {
        let server = self.event(&calendar.id, handle).await?.ok_or_else(gone)?;
        self.conflict(calendar, handle, server).await
    }

    /// The server's copy of the object whose event `handle` Graph gave as `server`: the event,
    /// and for a series its exceptions.
    async fn conflict(
        &self,
        calendar: &Calendar,
        handle: &str,
        server: Event,
    ) -> Result<WriteResult> {
        let revision = server.etag.clone().or_else(|| server.change_key.clone());
        let exceptions: Vec<String> = server
            .exception_occurrences
            .iter()
            .map(|e| e.id.clone())
            .collect();
        let (master, mapped) = master_item(server);
        let mut master = master.ok_or_else(|| {
            error::rejected("Outlook has a newer copy of this event that Hyperbox cannot show")
        })?;
        let mut overrides = Vec::new();
        if let Some(mapped) = mapped {
            for id in exceptions {
                if let Some(event) = self.event(&calendar.id, &id).await?
                    && let Some((_, Some(item))) = source::member(event, &mapped)
                {
                    overrides.push(item);
                }
            }
            overrides.sort_by(|a, b| a.key.recurrence_id.cmp(&b.key.recurrence_id));
        }
        self.mark_self(std::slice::from_mut(&mut master));
        self.mark_self(&mut overrides);
        Ok(WriteResult::Conflict(Box::new(CalendarObject {
            uid: master.key.uid.clone(),
            revision,
            handle: handle.to_owned(),
            raw: None,
            master: Some(master),
            overrides,
        })))
    }

    fn item_url(&self, calendar: &str, id: &str) -> reqwest::Url {
        self.api.url(&["me", "calendars", calendar, "events", id])
    }
}

/// The master or single event of `event` as Hyperbox reads it, and the converted series when it
/// is one.
fn master_item(event: Event) -> (Option<CalendarItem>, Option<std::sync::Arc<source::Mapped>>) {
    if event.kind == EventType::SeriesMaster {
        return match source::master(event) {
            Master::Mapped(mapped) => (Some(mapped.item.clone()), Some(mapped)),
            _ => (None, None),
        };
    }
    (source::item(event).map(|(item, _)| item), None)
}

/// Whether the server copy `server` already has the values of `after`: then a stale write was
/// this write's own earlier send.
fn holds(server: &Event, after: &CalendarItem) -> bool {
    let read = match server.kind {
        EventType::SeriesMaster => master_item(server.clone()).0,
        _ => source::item(server.clone()).map(|(item, _)| item),
    };
    let Some(read) = read else {
        return false;
    };
    values(after) == values(&read) && rules(after) == rules(&read)
}

/// A notes change of a Teams meeting. The engine's edits keep the notes, so the change is
/// "Keep mine" over notes that changed in Outlook.
fn teams_notes() -> error::Error {
    error::rejected(
        "The notes of this Teams meeting changed in Outlook. Use Microsoft's version, or make your change in Outlook.",
    )
}

fn teams_meeting() -> error::Error {
    error::rejected("Change this Teams meeting in Outlook.")
}

/// Checks a PATCH `body` against the server's copy `server`: a notes change of an online
/// meeting is refused (the body holds its join information), and each attendee that the copy
/// has keeps its `type`.
fn guard(body: &mut serde_json::Map<String, Value>, server: &Event) -> Result<()> {
    if online(server) && body.contains_key("body") {
        return Err(teams_notes());
    }
    let Some(Value::Array(attendees)) = body.get_mut("attendees") else {
        return Ok(());
    };
    for attendee in attendees {
        let address = attendee["emailAddress"]["address"].as_str().unwrap_or("");
        let kind = (server.attendees.iter())
            .find(|a| a.email_address.address.eq_ignore_ascii_case(address))
            .and_then(|a| a.kind.as_deref())
            .filter(|k| matches!(*k, "required" | "optional" | "resource"));
        if let Some(kind) = kind {
            attendee["type"] = kind.into();
        }
    }
    Ok(())
}

/// Whether `event` is an online meeting: its body holds the join information.
fn online(event: &Event) -> bool {
    event.is_online_meeting || (event.online_meeting.as_ref()).is_some_and(|m| m.join_url.is_some())
}

/// The occurrence `rid` as the stored copy shows it: its row, else the master at its time.
fn shown_before<'a>(
    master: &CalendarItem,
    rid: &str,
    row: Option<&'a CalendarItem>,
) -> Result<std::borrow::Cow<'a, CalendarItem>> {
    if let Some(row) = row {
        return Ok(std::borrow::Cow::Borrowed(row));
    }
    let mut at = master.clone();
    at.event.when = occurrence_when(&master.event.when, rid)?;
    Ok(std::borrow::Cow::Owned(at))
}

/// The room Graph made for `event`.
fn room(event: &Event) -> Option<ConferenceState> {
    let (item, _) = master_item(event.clone());
    item.and_then(|i| i.event.details.conference)
}

/// `provider` is one the calendar offers: Graph would make the event without the meeting.
fn allowed(calendar: &Calendar, provider: MeetingProvider) -> Result<()> {
    if calendar.meeting_providers.contains(&provider) {
        return Ok(());
    }
    Err(error::rejected(
        "this calendar does not offer Teams meetings",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_client_id_is_a_uuid_and_a_graph_id_is_not() {
        assert!(client_id("6f1c2b9a-5d1e-4c3b-9a7f-2e8d4c1b0a9e"));
        assert!(client_id("6f1c2b9a5d1e4c3b9a7f2e8d4c1b0a9e"));
        for other in [
            "AAMkADimm1",
            "AAMkAGI2TG93AAA=",
            "6f1c2b9a-5d1e-4c3b-9a7f-2e8d4c1b0a9",
            "6f1c2b9a_5d1e_4c3b_9a7f_2e8d4c1b0a9e",
            "",
        ] {
            assert!(!client_id(other), "{other}");
        }
    }

    #[test]
    fn a_transaction_id_carries_the_client_id_that_the_read_takes_back() {
        let request = "00000000-0000-4000-8000-0000000000aa";
        let uid = "6f1c2b9a-5d1e-4c3b-9a7f-2e8d4c1b0a9e";
        let id = transaction(request, uid).unwrap();
        assert!(id.len() <= 128);
        assert_eq!(source::own_uid(Some(&id)), Some(uid));
        // A Graph id as the key: not in the transaction id, and no key read back.
        let long = transaction(request, &"A".repeat(150)).unwrap();
        assert_eq!(source::own_uid(Some(&long)), None);
        assert!(transaction("action-17", uid).is_err());
        assert_eq!(source::own_uid(Some("action-17")), None);
        assert_eq!(source::own_uid(Some("hb1.x.")), None);
        assert_eq!(source::own_uid(Some(&format!("hb1.x.{uid}"))), None);
        assert_eq!(
            source::own_uid(Some(&format!("hb1.{request}.AAMkReal"))),
            None
        );
    }

    #[test]
    fn hostile_times_never_panic() {
        let edges = [i64::MIN, -1, 0, 1, i64::MAX];
        for start in edges {
            for end in edges {
                for zone in ["UTC", "Europe/Berlin", "Nowhere/Zone", ""] {
                    let when = When::Timed {
                        start,
                        end,
                        timezone: zone.into(),
                    };
                    let _ = bounds(&when);
                    for rid in ["20261123T080000Z", "99991231T235959Z", "2026", ""] {
                        let _ = occurrence_when(&when, rid);
                    }
                }
            }
        }
        let days = When::AllDay {
            start: "-009999-01-01".into(),
            end: "9999-12-31".into(),
        };
        let _ = bounds(&days);
        for rid in ["99991231", "00010101", "x"] {
            let _ = occurrence_when(&days, rid);
        }
    }
}
