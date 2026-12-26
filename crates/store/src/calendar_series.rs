//! Series in the read model (docs/adr/0016 D5, D10). A `master` item keeps the series'
//! rules; `hyperbox-ical` expands them into `calendar_occurrences` for the window that a sync
//! read, as a cache made again from the master. The week shows an occurrence unless an item
//! holds its key: an exception (a changed occurrence, or a deleted one kept as a removed
//! exception), or a row with a local change. Server instances of a uid with a master are left
//! out (rows of older reads, D5).
//!
//! An occurrence has no row of its own. It is shown and acted on as a [`CalendarEvent`] whose
//! `uid` is `<master instance>_<RECURRENCE-ID>`: the queue's key for it until v16, and
//! the id Google gives the instance. A local change makes it an exception row.
use hyperbox_core::contract::Result;
use hyperbox_core::contract::calendar::{
    CalendarEvent, CalendarRange, Details, Occurrence, Recurrence, When,
};
use hyperbox_ical as ical;
use jiff::{Timestamp, tz::TimeZone};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;

use crate::{Db, codec};

/// The end of a series that does not end: 4000-01-01, inside every time library's range.
const OPEN_MS: i64 = 64_060_588_800_000;
const OPEN_DATE: &str = "4000-01-01";
/// At most this many occurrences are walked to find where a finite series ends.
const SPAN_LIMIT: usize = 4000;

/// An item at the occurrence's key hides it: an exception, or a row with a local change.
/// `?1` calendar, `?2` uid, `?3` RECURRENCE-ID, `?4` the occurrence's instance id.
pub(crate) const HIDDEN: &str = "(EXISTS(SELECT 1 FROM calendar_items x WHERE x.calendar = ?1
        AND x.uid = ?2 AND x.recurrence_id = ?3 AND (x.kind = 'exception' OR x.state <> 'synced'))
    OR EXISTS(SELECT 1 FROM calendar_items x WHERE x.calendar = ?1 AND x.instance = ?4
        AND x.state <> 'synced'))";

/// A master row's `event` value.
#[derive(Deserialize)]
pub(crate) struct MasterRow {
    pub title: String,
    pub when: When,
    pub details: Details,
    #[serde(default)]
    pub recurrence: Option<Recurrence>,
}

/// A stored master, for its occurrences.
pub(crate) struct Master {
    pub id: i64,
    pub calendar: i64,
    pub uid: String,
    /// The provider's id of the series (its uid when it has none).
    pub instance: String,
    pub row: MasterRow,
}

impl Master {
    fn all_day(&self) -> bool {
        matches!(self.row.when, When::AllDay { .. })
    }

    /// The occurrence `rid` at `when`, as the week shows it.
    pub fn occurrence(&self, rid: &str, when: When) -> CalendarEvent {
        let details = Details {
            occurrence: Occurrence::Instance,
            series_id: self.instance.clone(),
            original_start_ms: rid_ms(rid),
            ..self.row.details.clone()
        };
        CalendarEvent {
            calendar: self.calendar,
            uid: format!("{}_{rid}", self.instance),
            title: self.row.title.clone(),
            when,
            details,
        }
    }

    /// The occurrence's times from its cached row.
    pub fn when(
        &self,
        ms: (Option<i64>, Option<i64>),
        days: (Option<String>, Option<String>),
    ) -> Option<When> {
        match (&self.row.when, ms, days) {
            (When::Timed { timezone, .. }, (Some(start), Some(end)), _) => Some(When::Timed {
                start,
                end,
                timezone: timezone.clone(),
            }),
            (When::AllDay { .. }, _, (Some(start), Some(end))) => Some(When::AllDay { start, end }),
            _ => None,
        }
    }
}

/// The series' rules as `hyperbox-ical` reads them.
fn ical_master(uid: &str, when: &When, recurrence: &Recurrence) -> ical::Event {
    let Recurrence::Rule {
        rrule,
        rdate,
        exdate,
    } = recurrence;
    let mut event = ical::Event::new(uid, when.clone());
    event.recurrence = Some(ical::Recurrence {
        rrule: rrule.clone(),
        rdate: rdate.clone(),
        exdate: exdate.clone(),
    });
    event
}

/// From the first start to the last end of a series, so that a snapshot's sweep treats a
/// master like any event that overlaps its window. A series is open when a rule has no COUNT
/// or UNTIL, or when its end is not found exactly: an open series is swept only by a snapshot
/// whose window it overlaps and that does not hold it, as Google's bounds hold every series
/// with an occurrence in them.
pub(crate) fn span(uid: &str, when: &When, recurrence: &Recurrence) -> When {
    let open = || match when {
        When::Timed {
            start, timezone, ..
        } => When::Timed {
            start: *start,
            end: OPEN_MS,
            timezone: timezone.clone(),
        },
        When::AllDay { start, .. } => When::AllDay {
            start: start.clone(),
            end: OPEN_DATE.into(),
        },
    };
    let Recurrence::Rule { rrule, rdate, .. } = recurrence;
    let Some(first) = start_ms(when) else {
        return open();
    };
    // Where the last occurrence can start: UNTIL, or COUNT periods with room for BY lists that
    // skip periods. The walk is checked against COUNT below. A date of its own (RDATE) can be
    // after every rule.
    let mut last = first;
    for date in rdate {
        let Some(at) = rid_ms(date) else {
            return open();
        };
        last = last.max(at);
    }
    let mut counted = None;
    for rule in rrule {
        let part = |name: &str| {
            rule.split(';').find_map(|p| {
                let (key, value) = p.split_once('=')?;
                key.eq_ignore_ascii_case(name).then_some(value)
            })
        };
        let until = part("UNTIL").and_then(rid_ms);
        let count = part("COUNT").and_then(|c| c.parse::<i64>().ok());
        let period = match part("FREQ").map(str::to_ascii_uppercase).as_deref() {
            Some("YEARLY") => 366 * 86_400_000,
            Some("MONTHLY") => 31 * 86_400_000,
            Some("WEEKLY") => 7 * 86_400_000,
            Some("DAILY") => 86_400_000,
            _ => return open(),
        } * part("INTERVAL")
            .and_then(|i| i.parse::<i64>().ok())
            .unwrap_or(1)
            .max(1);
        let end = match (until, count) {
            (Some(until), _) => until,
            (None, Some(count)) if rrule.len() == 1 && (1..=SPAN_LIMIT as i64).contains(&count) => {
                counted = Some(count as usize);
                first.saturating_add(count.saturating_mul(period).saturating_mul(4))
            }
            _ => return open(),
        };
        last = last.max(end);
    }
    let length = match when {
        When::Timed { start, end, .. } => end - start,
        When::AllDay { .. } => 0,
    };
    let to = last
        .saturating_add(length)
        .saturating_add(2 * 86_400_000)
        .min(OPEN_MS);
    let range = match when {
        When::Timed { .. } => CalendarRange {
            start_ms: first,
            end_ms: to,
            start_date: String::new(),
            end_date: String::new(),
        },
        When::AllDay { start, .. } => CalendarRange {
            start_ms: 0,
            end_ms: 0,
            start_date: start.clone(),
            end_date: rid_of(to - to.rem_euclid(86_400_000), true)
                .map(|d| format!("{}-{}-{}", &d[..4], &d[4..6], &d[6..]))
                .unwrap_or_else(|| OPEN_DATE.into()),
        },
    };
    if let Some(count) = counted {
        let Recurrence::Rule { rrule, .. } = recurrence;
        let rules_only = Recurrence::Rule {
            rrule: rrule.clone(),
            rdate: vec![],
            exdate: vec![],
        };
        let walked = ical::expand(&ical_master(uid, when, &rules_only), &[], &range);
        if walked.refused.is_some() || walked.occurrences.len() < count {
            return open();
        }
    }
    let expansion = ical::expand(&ical_master(uid, when, recurrence), &[], &range);
    if expansion.refused.is_some() || expansion.occurrences.len() >= SPAN_LIMIT {
        return open();
    }
    let mut span = when.clone();
    for occurrence in expansion.occurrences {
        match (&mut span, occurrence.when) {
            (When::Timed { end, .. }, When::Timed { end: last, .. }) => *end = (*end).max(last),
            (When::AllDay { end, .. }, When::AllDay { end: last, .. }) => {
                if last > *end {
                    *end = last;
                }
            }
            _ => return open(),
        }
    }
    span
}

/// A series' first start in milliseconds: UTC midnight for a date.
fn start_ms(when: &When) -> Option<i64> {
    match when {
        When::Timed { start, .. } => Some(*start),
        When::AllDay { start, .. } => rid_ms(&start.replace('-', "")),
    }
}

/// The stored master of `uid`, in any state.
pub(crate) fn master(db: &Connection, calendar: i64, uid: &str) -> Result<Option<Master>> {
    db.prepare_cached(
        "SELECT id, coalesce(instance, uid), event FROM calendar_items
         WHERE calendar = ? AND uid = ? AND recurrence_id = '' AND kind = 'master'",
    )
    .db()?
    .query_row(params![calendar, uid], |r| {
        Ok(Master {
            id: r.get(0)?,
            calendar,
            uid: uid.into(),
            instance: r.get(1)?,
            row: r.get::<_, codec::Json<MasterRow>>(2)?.0,
        })
    })
    .optional()
    .db()
}

/// Makes the occurrences of `uid` again for `range`: the master's rules, without its
/// exceptions (they show as their own items). `whole`: the range is the engine's window, and
/// occurrences outside it go; else (a week read) only those in the range are made again. A
/// uid without a master has none.
pub(crate) fn expand(
    db: &Connection,
    calendar: i64,
    uid: &str,
    range: &CalendarRange,
    whole: bool,
) -> Result<()> {
    if whole {
        db.prepare_cached("DELETE FROM calendar_occurrences WHERE calendar = ? AND uid = ?")
            .db()?
            .execute(params![calendar, uid])
            .db()?;
    } else {
        db.prepare_cached(
            "DELETE FROM calendar_occurrences WHERE calendar = ?1 AND uid = ?2
             AND ((ends_ms > ?3 AND starts_ms < ?4) OR (ends_date > ?5 AND starts_date < ?6))",
        )
        .db()?
        .execute(params![
            calendar,
            uid,
            range.start_ms,
            range.end_ms,
            range.start_date,
            range.end_date
        ])
        .db()?;
    }
    let master = match master(db, calendar, uid) {
        Ok(Some(master)) => master,
        Ok(None) => return clear(db, calendar, uid),
        // A master whose value does not decode shows no occurrences.
        Err(_) => return clear(db, calendar, uid),
    };
    let Some(recurrence) = &master.row.recurrence else {
        return clear(db, calendar, uid);
    };
    let event = ical_master(uid, &master.row.when, recurrence);
    let mut expansion = ical::expand(&event, &[], range);
    if expansion.full
        && let Some(near) = from_last_week(range)
    {
        // A series too frequent for the whole window (an hourly one) keeps the occurrences
        // from a week ago on, where the person looks, not those at the window's start.
        expansion = ical::expand(&event, &[], &near);
    }
    if let Some(refused) = expansion.refused {
        log::warn!("a repeating event was not expanded in full: {refused}");
    }
    let mut insert = db
        .prepare_cached(
            "INSERT INTO calendar_occurrences(calendar, uid, recurrence_id, starts_ms, ends_ms,
                starts_date, ends_date) VALUES(?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(calendar, uid, recurrence_id) DO UPDATE SET starts_ms = excluded.starts_ms,
                ends_ms = excluded.ends_ms, starts_date = excluded.starts_date,
                ends_date = excluded.ends_date",
        )
        .db()?;
    for occurrence in expansion.occurrences {
        let (from, to, from_day, to_day) = match occurrence.when {
            // An occurrence that ends when it starts has a nonempty interval, as its master's row.
            When::Timed { start, end, .. } if start <= end => {
                (Some(start), Some(end.max(start + 1)), None, None)
            }
            When::AllDay { start, end } if start < end => (None, None, Some(start), Some(end)),
            _ => continue,
        };
        insert
            .execute(params![
                calendar,
                uid,
                occurrence.recurrence_id,
                from,
                to,
                from_day,
                to_day
            ])
            .db()?;
    }
    Ok(())
}

/// `range` from a week before now, when now is inside it.
fn from_last_week(range: &CalendarRange) -> Option<CalendarRange> {
    const WEEK_MS: i64 = 7 * 86_400_000;
    let now = Timestamp::now().as_millisecond();
    let from = now - now.rem_euclid(86_400_000) - WEEK_MS;
    if from <= range.start_ms || from >= range.end_ms {
        return None;
    }
    let date = rid_of(from, true)?;
    Some(CalendarRange {
        start_ms: from,
        start_date: format!("{}-{}-{}", &date[..4], &date[4..6], &date[6..]),
        ..range.clone()
    })
}

fn clear(db: &Connection, calendar: i64, uid: &str) -> Result<()> {
    db.prepare_cached("DELETE FROM calendar_occurrences WHERE calendar = ? AND uid = ?")
        .db()?
        .execute(params![calendar, uid])
        .db()
        .map(drop)
}

/// The original time of the occurrence `rid` of `master`, where the rules put it.
pub(crate) fn when_at(master: &Master, rid: &str) -> Option<When> {
    let recurrence = master.row.recurrence.as_ref()?;
    ical::when_at(&ical_master(&master.uid, &master.row.when, recurrence), rid)
}

/// The occurrence whose event uid is `instance` (`<master instance>_<RECURRENCE-ID>`), while
/// the week shows it: its master, its RECURRENCE-ID and its event.
pub(crate) fn by_instance(
    db: &Connection,
    calendar: i64,
    instance: &str,
) -> Result<Option<(Master, String, CalendarEvent)>> {
    let uid: Option<String> = db
        .prepare_cached(
            "SELECT uid FROM calendar_items WHERE calendar = ?1 AND kind = 'master'
             AND recurrence_id = '' AND length(?2) > length(coalesce(instance, uid)) + 1
             AND substr(?2, 1, length(coalesce(instance, uid)) + 1) = coalesce(instance, uid) || '_'
             ORDER BY length(coalesce(instance, uid)) DESC LIMIT 1",
        )
        .db()?
        .query_row(params![calendar, instance], |r| r.get(0))
        .optional()
        .db()?;
    let Some(uid) = uid else {
        return Ok(None);
    };
    let Some(master) = master(db, calendar, &uid)? else {
        return Ok(None);
    };
    let rid = instance[master.instance.len() + 1..].to_owned();
    Ok(shown(db, &master, &rid)?.map(|event| (master, rid, event)))
}

/// The occurrence card `id` (see [`occurrence_id`]).
pub(crate) fn by_id(db: &Connection, id: i64) -> Result<Option<CalendarEvent>> {
    let Some((master_id, seconds)) = decode(id) else {
        return Ok(None);
    };
    let found: Option<(i64, String)> = db
        .prepare_cached(
            "SELECT calendar, uid FROM calendar_items
             WHERE id = ? AND kind = 'master' AND state <> 'deleted'",
        )
        .db()?
        .query_row([master_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
        .db()?;
    let Some((calendar, uid)) = found else {
        return Ok(None);
    };
    let Some(master) = master(db, calendar, &uid)? else {
        return Ok(None);
    };
    let Some(rid) = rid_of(seconds * 1000, master.all_day()) else {
        return Ok(None);
    };
    shown(db, &master, &rid)
}

/// The occurrence `rid` of `master` from the cache, unless an item hides it.
fn shown(db: &Connection, master: &Master, rid: &str) -> Result<Option<CalendarEvent>> {
    let instance = format!("{}_{rid}", master.instance);
    let row = db
        .prepare_cached(&format!(
            "SELECT starts_ms, ends_ms, starts_date, ends_date FROM calendar_occurrences
             WHERE calendar = ?1 AND uid = ?2 AND recurrence_id = ?3 AND NOT {HIDDEN}"
        ))
        .db()?
        .query_row(params![master.calendar, master.uid, rid, instance], |r| {
            Ok(((r.get(0)?, r.get(1)?), (r.get(2)?, r.get(3)?)))
        })
        .optional()
        .db()?;
    Ok(row
        .and_then(|(ms, days)| master.when(ms, days))
        .map(|when| master.occurrence(rid, when)))
}

/// The occurrences of `master` whose original start is at or after `from_ms`, in start order,
/// that the week shows.
pub(crate) fn following(
    db: &Connection,
    master: &Master,
    from_ms: i64,
) -> Result<Vec<CalendarEvent>> {
    let rids: Vec<String> = db
        .prepare_cached(
            "SELECT recurrence_id FROM calendar_occurrences WHERE calendar = ? AND uid = ?",
        )
        .db()?
        .query_map(params![master.calendar, master.uid], |r| r.get(0))
        .db()?
        .collect::<rusqlite::Result<_>>()
        .db()?;
    let mut events = Vec::new();
    for rid in rids
        .into_iter()
        .filter(|rid| rid_ms(rid).is_some_and(|ms| ms >= from_ms))
    {
        if let Some(event) = shown(db, master, &rid)? {
            events.push(event);
        }
    }
    events.sort_by_key(|e| e.details.original_start_ms);
    Ok(events)
}

/// A RECURRENCE-ID's instant in milliseconds: UTC midnight for a date. Plain arithmetic: the
/// week query reads one for each occurrence it shows.
pub(crate) fn rid_ms(rid: &str) -> Option<i64> {
    let b = rid.as_bytes();
    let number = |range: std::ops::Range<usize>| -> Option<i64> {
        b.get(range)?.iter().try_fold(0i64, |n, d| {
            d.is_ascii_digit().then(|| n * 10 + i64::from(d - b'0'))
        })
    };
    let (year, month, day) = (number(0..4)?, number(4..6)?, number(6..8)?);
    let (hour, minute, second) = match b.len() {
        8 => (0, 0, 0),
        16 if b[8] == b'T' && b[15] == b'Z' => (number(9..11)?, number(11..13)?, number(13..15)?),
        _ => return None,
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days_in_month = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if !(1..=12).contains(&month)
        || !(1..=days_in_month[(month - 1) as usize]).contains(&day)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return None;
    }
    // Days from 1970-01-01 to the civil date (H. Hinnant's days_from_civil).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(((days * 24 + hour) * 60 + minute) * 60_000 + second * 1000)
}

/// The RECURRENCE-ID at `ms`: a date for an all-day series, else a UTC date-time.
pub(crate) fn rid_of(ms: i64, all_day: bool) -> Option<String> {
    let ts = Timestamp::from_millisecond(ms).ok()?;
    Some(if all_day {
        let date = ts.to_zoned(TimeZone::UTC).date();
        if TimeZone::UTC.to_timestamp(date.at(0, 0, 0, 0)).ok()? != ts {
            return None;
        }
        date.strftime("%Y%m%d").to_string()
    } else {
        ts.strftime("%Y%m%dT%H%M%SZ").to_string()
    })
}

/// Bits of an occurrence id for the RECURRENCE-ID's seconds since 1970 (to the year 2514).
const SECOND_BITS: u32 = 34;

/// A card id for the occurrence `rid` of the master item `master_id`: negative, so it never
/// meets an item id, and the same on every read. `None` for an id or a time out of range.
pub(crate) fn occurrence_id(master_id: i64, rid: &str) -> Option<i64> {
    let seconds = rid_ms(rid)?.checked_div(1000)?;
    let master_bits = 63 - SECOND_BITS;
    if !(1..1 << master_bits).contains(&master_id) || !(0..1 << SECOND_BITS).contains(&seconds) {
        return None;
    }
    Some(-((master_id << SECOND_BITS) | seconds))
}

fn decode(id: i64) -> Option<(i64, i64)> {
    let value = id.checked_neg().filter(|v| *v > 0)?;
    Some((value >> SECOND_BITS, value & ((1 << SECOND_BITS) - 1)))
}
