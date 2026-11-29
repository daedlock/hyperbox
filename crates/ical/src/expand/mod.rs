//! A series' occurrences in a window: DTSTART, RRULE, RDATE minus EXDATE, with the overrides
//! in place of the occurrences they replace. Rules are expanded in wall-clock time (a timed
//! series repeats at the same local time across daylight saving changes), and each wall-clock
//! start becomes an instant in the series' zone through the system zoneinfo.
//!
//! A start in a daylight saving gap (02:30 on a spring-forward day) is the instant after the
//! gap (03:30, RFC 5545 3.3.5). A series whose DTSTART is in a gap keeps that instant as its
//! start, so it continues at the shifted time (03:30) on the other days, as Google and
//! Outlook show it; `When` holds no nominal wall time to go back to 02:30 as libical does.

pub(crate) mod rules;

use crate::calendar::parse_rule;
use crate::event::Event;
use crate::time::{
    Key, date_from_string, date_to_string, midnight, resolve, until_key, utc_from_ms, utc_time,
    wall, zone,
};
use calcard::icalendar::{ICalendarFrequency, ICalendarRecurrenceRule, ICalendarValue};
use chrono::{Datelike, Days, Duration, Months, NaiveDateTime};
use hyperbox_core::contract::calendar::{CalendarRange, When};
use jiff::tz::TimeZone;
use rules::{MAX_WORK, RruleCrate, Rules};
use std::collections::{BTreeSet, HashMap};

/// One occurrence of a series.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Occurrence {
    /// The occurrence's original start, in the form of [`Event::recurrence_id`].
    pub recurrence_id: String,
    pub when: When,
    /// The index in `overrides` of the override that replaces this occurrence.
    pub exception: Option<usize>,
}

/// The occurrences of a series in a window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Expansion {
    pub occurrences: Vec<Occurrence>,
    /// A rule that was not expanded. The series still shows: its DTSTART, RDATE and override
    /// occurrences are in `occurrences`, and the UI says why the others are missing.
    pub refused: Option<ExpandError>,
    /// The window holds more occurrences than [`LIMIT`]: `occurrences` are the first ones.
    pub full: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExpandError {
    /// The master's times or one of its rules do not parse.
    Invalid,
    /// A rule repeats more often than hourly (FREQ × INTERVAL), or its walk from DTSTART to
    /// the window tests too many candidates (see `rules::MAX_WORK`).
    Unsupported,
}

impl std::fmt::Display for ExpandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Invalid => "The repeat rule of this event is not valid.",
            Self::Unsupported => {
                "This event repeats too often: Hyperbox shows only its first date."
            }
        })
    }
}

impl std::error::Error for ExpandError {}

/// At most this many occurrences per series and window.
pub const LIMIT: u16 = 5000;
/// At most this many RRULEs of one series are expanded.
const MAX_RULES: usize = 4;

/// The occurrences of `master` that overlap `range`, in start order. An override replaces the
/// occurrence its RECURRENCE-ID names, also when it moves it into the window from outside;
/// an override of an EXDATE occurrence is not shown. An override with `RANGE=THISANDFUTURE`
/// also moves the later occurrences by its change of start and length (a move of more than a
/// day can miss an occurrence at the window's edge). A master without rules is one occurrence.
pub fn expand(master: &Event, overrides: &[Event], range: &CalendarRange) -> Expansion {
    expand_with(&RruleCrate, master, overrides, range)
}

fn expand_with(
    rules: &dyn Rules,
    master: &Event,
    overrides: &[Event],
    range: &CalendarRange,
) -> Expansion {
    let Some(series) = Series::of(&master.when) else {
        return Expansion {
            occurrences: Vec::new(),
            refused: Some(ExpandError::Invalid),
            full: false,
        };
    };
    let recurrence = master.recurrence.clone().unwrap_or_default();
    let excluded: BTreeSet<Key> = recurrence
        .exdate
        .iter()
        .filter_map(|k| Key::parse(k))
        .collect();
    let mut starts: BTreeSet<Key> = recurrence
        .rdate
        .iter()
        .filter_map(|k| Key::parse(k))
        .filter(|key| series.same_kind(key))
        .collect();
    starts.insert(series.start);
    // One budget for the whole series: its RDATEs and overrides take one unit each, its rules
    // their walks. RFC 5545: RRULE SHOULD NOT occur more than once; more than MAX_RULES are
    // ignored and flagged.
    let explicit = recurrence.rdate.len().saturating_add(overrides.len());
    let mut budget = MAX_WORK.saturating_sub(i64::try_from(explicit).unwrap_or(i64::MAX));
    let mut refused = (recurrence.rrule.len() > MAX_RULES).then_some(ExpandError::Unsupported);
    let mut full = false;
    for rule in recurrence.rrule.iter().take(MAX_RULES) {
        match series.expand(rules, rule, range, &mut budget) {
            Ok(keys) => {
                full |= keys.len() >= usize::from(LIMIT);
                starts.extend(keys);
            }
            Err(error) => refused = Some(error),
        }
    }

    let by_id: HashMap<&str, usize> = overrides
        .iter()
        .enumerate()
        .filter_map(|(i, o)| Some((o.recurrence_id.as_deref()?, i)))
        .collect();
    let mut ranged: Vec<(Key, usize)> = overrides
        .iter()
        .enumerate()
        .filter(|(_, o)| o.this_and_future())
        .filter_map(|(i, o)| Some((Key::parse(o.recurrence_id.as_deref()?)?, i)))
        .collect();
    ranged.sort();
    let mut occurrences = Vec::new();
    for key in starts.difference(&excluded) {
        let id = key.to_string();
        let earlier = ranged.iter().rev().find(|(from, _)| from < key);
        let (when, exception) = match (by_id.get(id.as_str()), earlier) {
            (Some(&i), _) => (overrides[i].when.clone(), Some(i)),
            (None, Some(&(from, i))) => match series.shifted(*key, from, &overrides[i].when) {
                Some(when) => (when, Some(i)),
                None => continue,
            },
            (None, None) => match series.when_at(*key) {
                Some(when) => (when, None),
                None => continue,
            },
        };
        if overlaps(&when, range) {
            occurrences.push(Occurrence {
                recurrence_id: id,
                when,
                exception,
            });
        }
    }
    // Overrides moved into the window from an occurrence outside it.
    for (i, event) in overrides.iter().enumerate() {
        let Some(id) = &event.recurrence_id else {
            continue;
        };
        let key = Key::parse(id);
        let shown = key.is_some_and(|k| starts.contains(&k) || excluded.contains(&k));
        if !shown && overlaps(&event.when, range) {
            occurrences.push(Occurrence {
                recurrence_id: id.clone(),
                when: event.when.clone(),
                exception: Some(i),
            });
        }
    }
    occurrences.sort_by_key(|o| (sort_key(&o.when), o.recurrence_id.clone()));
    full |= occurrences.len() > usize::from(LIMIT);
    occurrences.truncate(usize::from(LIMIT));
    Expansion {
        occurrences,
        refused,
        full,
    }
}

/// The original time of the occurrence at `id` (a RECURRENCE-ID key): where the rules put
/// it, whatever an override made of it. `None` when `id` is not of the series' kind.
pub fn when_at(master: &Event, id: &str) -> Option<When> {
    let series = Series::of(&master.when)?;
    let key = Key::parse(id).filter(|key| series.same_kind(key))?;
    series.when_at(key)
}

/// The THISANDFUTURE override that moves the occurrence at `id` (the latest one before it):
/// its index in `overrides`, and where it shows the occurrence.
pub(crate) fn ranged(master: &Event, overrides: &[Event], id: &str) -> Option<(usize, When)> {
    let series = Series::of(&master.when)?;
    let key = Key::parse(id).filter(|key| series.same_kind(key))?;
    let (from, index) = overrides
        .iter()
        .enumerate()
        .filter(|(_, o)| o.this_and_future())
        .filter_map(|(i, o)| Some((Key::parse(o.recurrence_id.as_deref()?)?, i)))
        .filter(|(from, _)| *from < key)
        .max()?;
    Some((index, series.shifted(key, from, &overrides[index].when)?))
}

/// The first occurrence of the series after `id` (rules and RDATEs, without EXDATEs),
/// searched in growing spans up to about a century.
pub(crate) fn next_after(master: &Event, id: &str) -> Option<String> {
    let series = Series::of(&master.when)?;
    let after = Key::parse(id).filter(|key| series.same_kind(key))?;
    let recurrence = master.recurrence.as_ref()?;
    let live = |key: &Key| {
        *key > after
            && !recurrence
                .exdate
                .iter()
                .any(|e| Key::parse(e) == Some(*key))
    };
    let mut best = recurrence
        .rdate
        .iter()
        .filter_map(|k| Key::parse(k))
        .chain([series.start])
        .filter(live)
        .min();
    let mut days = 8;
    while days <= 40_000 {
        let end = match after {
            Key::Instant(ms) => Key::Instant(ms.checked_add(days * 86_400_000)?),
            Key::Date(date) => {
                Key::Date(date.checked_add_days(Days::new(u64::try_from(days).ok()?))?)
            }
        };
        if best.is_some_and(|best| best < end) {
            break;
        }
        let range = between(after, end)?;
        for rule in &recurrence.rrule {
            let mut budget = MAX_WORK;
            let keys = series
                .expand(&RruleCrate, rule, &range, &mut budget)
                .unwrap_or_default();
            let first = keys.into_iter().filter(live).min();
            best = best.into_iter().chain(first).min();
        }
        days *= 4;
    }
    best.map(|key| key.to_string())
}

/// Whether the series has an occurrence at `id`, also one that an override moved away.
pub(crate) fn occurs(master: &Event, overrides: &[Event], id: &str) -> bool {
    let excluded = master
        .recurrence
        .as_ref()
        .is_some_and(|r| r.exdate.iter().any(|e| e == id));
    if excluded {
        return false;
    }
    if overrides
        .iter()
        .any(|o| o.recurrence_id.as_deref() == Some(id))
    {
        return true;
    }
    let Some(range) = when_at(master, id).map(|when| range_of(&when)) else {
        return false;
    };
    expand(master, &[], &range)
        .occurrences
        .iter()
        .any(|o| o.recurrence_id == id)
}

/// The starts that one RRULE of `master` makes in `[from, to)`. `Unsupported` when there are
/// more than the expansion limit.
pub(crate) fn rule_keys(
    master: &Event,
    rule: &str,
    from: Key,
    to: Key,
) -> Result<Vec<Key>, ExpandError> {
    let series = Series::of(&master.when).ok_or(ExpandError::Invalid)?;
    let range = between(from, to).ok_or(ExpandError::Invalid)?;
    let mut budget = MAX_WORK;
    let keys = series.expand(&RruleCrate, rule, &range, &mut budget)?;
    if keys.len() >= usize::from(LIMIT) {
        return Err(ExpandError::Unsupported);
    }
    Ok(keys.into_iter().filter(|k| *k >= from && *k < to).collect())
}

/// The window from one key to another of the same kind.
fn between(from: Key, to: Key) -> Option<CalendarRange> {
    match (from, to) {
        (Key::Instant(start), Key::Instant(end)) => Some(CalendarRange {
            start_ms: start,
            end_ms: end,
            start_date: String::new(),
            end_date: String::new(),
        }),
        (Key::Date(start), Key::Date(end)) => Some(CalendarRange {
            start_ms: 0,
            end_ms: 0,
            start_date: date_to_string(start),
            end_date: date_to_string(end),
        }),
        _ => None,
    }
}

/// A window that holds `when`.
fn range_of(when: &When) -> CalendarRange {
    match when {
        When::Timed { start, end, .. } => CalendarRange {
            start_ms: *start,
            end_ms: (*end).max(start + 1),
            start_date: String::new(),
            end_date: String::new(),
        },
        When::AllDay { start, end } => CalendarRange {
            start_ms: 0,
            end_ms: 0,
            start_date: start.clone(),
            end_date: end.clone(),
        },
    }
}

/// The master's start, length and zone.
struct Series {
    start: Key,
    /// The wall-clock start (midnight for a date series).
    wall: NaiveDateTime,
    /// Milliseconds for a timed series, days for a date series.
    length: i64,
    /// `None` for a date series.
    zone: Option<(TimeZone, String)>,
}

impl Series {
    fn of(when: &When) -> Option<Self> {
        match when {
            When::Timed {
                start,
                end,
                timezone,
            } => {
                let tz = zone(timezone)?;
                Some(Self {
                    start: Key::Instant(*start),
                    wall: wall(*start, &tz)?,
                    length: (end - start).max(0),
                    zone: Some((tz, timezone.clone())),
                })
            }
            When::AllDay { start, end } => {
                let first = date_from_string(start)?;
                let last = date_from_string(end)?;
                Some(Self {
                    start: Key::Date(first),
                    wall: midnight(first),
                    length: (last - first).num_days().max(1),
                    zone: None,
                })
            }
        }
    }

    fn same_kind(&self, key: &Key) -> bool {
        matches!(
            (self.start, key),
            (Key::Date(_), Key::Date(_)) | (Key::Instant(_), Key::Instant(_))
        )
    }

    /// A wall-clock start as a key: an instant in the zone, or the date. Two wall-clock times
    /// that resolve to one instant at a DST change (02:30 and 03:30 on a spring-forward day,
    /// RFC 5545 3.3.5) are one key, so one occurrence: a COUNT can then come out short for an
    /// HOURLY or BYHOUR rule across a change.
    fn key(&self, start: NaiveDateTime) -> Option<Key> {
        match &self.zone {
            Some((tz, _)) => Some(Key::Instant(resolve(start, tz)?)),
            None => Some(Key::Date(start.date())),
        }
    }

    /// The keys one RRULE makes for `range`, with its work taken from the series' `budget`.
    fn expand(
        &self,
        rules: &dyn Rules,
        rule: &str,
        range: &CalendarRange,
        budget: &mut i64,
    ) -> Result<Vec<Key>, ExpandError> {
        let (from, to) = self.query(range).ok_or(ExpandError::Invalid)?;
        let Some((rule, start)) = self.rule(rules, rule, from, budget)? else {
            return Ok(Vec::new());
        };
        let starts = rules.starts(&rule, start, from, to, LIMIT, budget)?;
        Ok(starts
            .into_iter()
            .filter_map(|start| self.key(start))
            .collect())
    }

    /// The wall-clock range of starts whose occurrence can overlap `range`. Offsets are below
    /// a day, so a day more on each side covers every zone; `overlaps` keeps the exact ones.
    fn query(&self, range: &CalendarRange) -> Option<(NaiveDateTime, NaiveDateTime)> {
        match self.zone {
            Some(_) => Some((
                utc_from_ms(range.start_ms.checked_sub(self.length)?)? - Duration::days(1),
                utc_from_ms(range.end_ms)? + Duration::days(1),
            )),
            None => {
                let first = date_from_string(&range.start_date)?
                    .checked_sub_days(Days::new(u64::try_from(self.length).ok()?))?;
                let last = date_from_string(&range.end_date)?;
                Some((midnight(first), midnight(last)))
            }
        }
    }

    /// The rule as the expander reads it, and the start its walk begins at: UNTIL as a
    /// wall-clock time, and COUNT less one when the rule does not make DTSTART itself, which
    /// RFC 5545 counts as the first instance. `None` when nothing is left to count.
    fn rule(
        &self,
        rules: &dyn Rules,
        text: &str,
        from: NaiveDateTime,
        budget: &mut i64,
    ) -> Result<Option<(String, NaiveDateTime)>, ExpandError> {
        let Some(ICalendarValue::RecurrenceRule(mut rule)) = parse_rule(text) else {
            return Err(ExpandError::Invalid);
        };
        if let Some(until) = &mut rule.until {
            let local = match (&self.zone, until_key(until)) {
                (Some((tz, _)), Some(Key::Instant(ms))) => wall(ms, tz),
                (None, Some(Key::Date(date))) => Some(midnight(date)),
                _ => None,
            };
            *until = utc_time(local.ok_or(ExpandError::Invalid)?);
        }
        if let Some(count) = rule.count {
            let made = rules.starts(
                &rule.to_string(),
                self.wall,
                self.wall,
                self.wall + Duration::seconds(1),
                1,
                budget,
            )?;
            if made.first() != Some(&self.wall) {
                if count <= 1 {
                    return Ok(None);
                }
                rule.count = Some(count - 1);
            }
        }
        let start = match rule.count {
            None => self.walk_start(&rule, from),
            Some(_) => self.wall,
        };
        Ok(Some((rule.to_string(), start)))
    }

    /// A start for the walk of a YEARLY or MONTHLY rule without COUNT: whole periods
    /// (FREQ × INTERVAL) after DTSTART, the last one at least one period before `from`, on a
    /// date that exists (29 February, a 31st). Such a rule makes the same starts from there,
    /// so a birthday from year 1 costs a few periods, not 2,000 years (HB-183 re-review).
    fn walk_start(&self, rule: &ICalendarRecurrenceRule, from: NaiveDateTime) -> NaiveDateTime {
        let months = match rule.freq {
            ICalendarFrequency::Yearly => 12,
            ICalendarFrequency::Monthly => 1,
            _ => return self.wall,
        } * i64::from(rule.interval.unwrap_or(1).max(1));
        let between = i64::from(from.year() - self.wall.year()) * 12 + i64::from(from.month())
            - i64::from(self.wall.month());
        let periods = between / months - 1;
        // A 29 February is in a leap year within eight periods back (2100 is not one).
        (0..8)
            .map(|back| periods - back)
            .take_while(|n| *n > 0)
            .filter_map(|n| {
                let shift = u32::try_from(n.checked_mul(months)?).ok()?;
                let date = self.wall.date().checked_add_months(Months::new(shift))?;
                (date.day() == self.wall.day()).then(|| date.and_time(self.wall.time()))
            })
            .next()
            .unwrap_or(self.wall)
    }

    /// The occurrence at `key` moved as the THISANDFUTURE override of the occurrence at
    /// `from` moved it: by the same wall-clock change of start, with its length. `None` when
    /// the override changes the kind (a date to a time, or back).
    fn shifted(&self, key: Key, from: Key, moved: &When) -> Option<When> {
        match (key, from, moved, &self.zone) {
            (
                Key::Instant(at),
                Key::Instant(origin),
                When::Timed { start, end, .. },
                Some((tz, name)),
            ) => {
                let change = wall(*start, tz)? - wall(origin, tz)?;
                let begin = resolve(wall(at, tz)?.checked_add_signed(change)?, tz)?;
                Some(When::Timed {
                    start: begin,
                    end: begin.checked_add(end - start)?,
                    timezone: name.clone(),
                })
            }
            (Key::Date(day), Key::Date(origin), When::AllDay { start, end }, None) => {
                let (first, last) = (date_from_string(start)?, date_from_string(end)?);
                let begin = day.checked_add_signed(first - origin)?;
                Some(When::AllDay {
                    start: date_to_string(begin),
                    end: date_to_string(begin.checked_add_signed(last - first)?),
                })
            }
            _ => None,
        }
    }

    fn when_at(&self, key: Key) -> Option<When> {
        match key {
            Key::Instant(start) => Some(When::Timed {
                start,
                end: start.checked_add(self.length)?,
                timezone: self.zone.as_ref()?.1.clone(),
            }),
            Key::Date(date) => Some(When::AllDay {
                start: date_to_string(date),
                end: date_to_string(
                    date.checked_add_days(Days::new(u64::try_from(self.length).ok()?))?,
                ),
            }),
        }
    }
}

/// Half-open overlap; an event of no length counts when it starts in the window.
fn overlaps(when: &When, range: &CalendarRange) -> bool {
    match when {
        When::Timed { start, end, .. } => {
            *start < range.end_ms && (*end).max(start + 1) > range.start_ms
        }
        When::AllDay { start, end } => {
            let dates = (
                date_from_string(start),
                date_from_string(end),
                date_from_string(&range.start_date),
                date_from_string(&range.end_date),
            );
            match dates {
                (Some(start), Some(end), Some(from), Some(to)) => start < to && end > from,
                _ => false,
            }
        }
    }
}

fn sort_key(when: &When) -> i64 {
    match when {
        When::Timed { start, .. } => *start,
        When::AllDay { start, .. } => {
            date_from_string(start).map_or(i64::MIN, |d| midnight(d).and_utc().timestamp_millis())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Object, parse};
    use std::time::{Duration as Elapsed, Instant};

    fn object(events: &str, floating: &str) -> Object {
        let text = format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{events}END:VCALENDAR\r\n");
        let mut parsed = parse(text.as_bytes(), floating).unwrap();
        assert_eq!(parsed.skipped, 0);
        parsed.objects.remove(0)
    }

    fn range(start: &str, end: &str) -> CalendarRange {
        let ms = |date: &str| {
            midnight(date_from_string(date).unwrap())
                .and_utc()
                .timestamp_millis()
        };
        CalendarRange {
            start_ms: ms(start),
            end_ms: ms(end),
            start_date: start.into(),
            end_date: end.into(),
        }
    }

    fn ids(occurrences: &[Occurrence]) -> Vec<(&str, Option<usize>)> {
        occurrences
            .iter()
            .map(|o| (o.recurrence_id.as_str(), o.exception))
            .collect()
    }

    fn run(object: &Object, start: &str, end: &str) -> Expansion {
        expand(
            object.master.as_ref().unwrap(),
            &object.overrides,
            &range(start, end),
        )
    }

    fn rule(rule: &str, start: &str) -> Object {
        object(
            &format!(
                "BEGIN:VEVENT\r\nUID:r@example.com\r\nDTSTART:{start}\r\nRRULE:{rule}\r\n\
                 END:VEVENT\r\n"
            ),
            "UTC",
        )
    }

    const DAILY: &str = "BEGIN:VEVENT\r\nUID:d@example.com\r\n\
        DTSTART:20261201T100000Z\r\nDTEND:20261201T110000Z\r\nRRULE:FREQ=DAILY;COUNT=5\r\n\
        EXDATE:20261204T100000Z\r\nEND:VEVENT\r\n";

    #[test]
    fn overrides_moved_across_the_window_edge_show_where_they_are_now() {
        let series = object(
            &format!(
                "{DAILY}BEGIN:VEVENT\r\nUID:d@example.com\r\nRECURRENCE-ID:20261202T100000Z\r\n\
                 DTSTART:20261203T150000Z\r\nDTEND:20261203T160000Z\r\nEND:VEVENT\r\n\
                 BEGIN:VEVENT\r\nUID:d@example.com\r\nRECURRENCE-ID:20261203T100000Z\r\n\
                 DTSTART:20261210T100000Z\r\nDTEND:20261210T110000Z\r\nEND:VEVENT\r\n"
            ),
            "UTC",
        );
        // 2 December, before the window, moved into it; 3 December moved out of it.
        let occurrences = run(&series, "2026-12-03", "2026-12-06").occurrences;
        assert_eq!(
            ids(&occurrences),
            [("20261202T100000Z", Some(0)), ("20261205T100000Z", None)]
        );
    }

    #[test]
    fn an_override_of_an_exdate_occurrence_is_not_shown() {
        // The EXDATE of 4 December moved to 5 December: still excluded.
        let series = object(
            &format!(
                "{DAILY}BEGIN:VEVENT\r\nUID:d@example.com\r\nRECURRENCE-ID:20261204T100000Z\r\n\
                 DTSTART:20261205T120000Z\r\nDTEND:20261205T130000Z\r\nEND:VEVENT\r\n"
            ),
            "UTC",
        );
        let occurrences = run(&series, "2026-12-05", "2026-12-06").occurrences;
        assert_eq!(ids(&occurrences), [("20261205T100000Z", None)]);
    }

    #[test]
    fn an_override_that_makes_a_date_occurrence_timed_replaces_it() {
        // Google lets a person give one day of a whole-day series a time.
        let series = object(
            "BEGIN:VEVENT\r\nUID:a@example.com\r\nDTSTART;VALUE=DATE:20261201\r\n\
             RRULE:FREQ=DAILY;COUNT=3\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:a@example.com\r\nRECURRENCE-ID;VALUE=DATE:20261202\r\n\
             DTSTART;TZID=Europe/Berlin:20261202T100000\r\n\
             DTEND;TZID=Europe/Berlin:20261202T110000\r\nEND:VEVENT\r\n",
            "UTC",
        );
        assert_eq!(
            series.overrides[0].recurrence_id.as_deref(),
            Some("20261202")
        );
        let occurrences = run(&series, "2026-12-01", "2026-12-31").occurrences;
        assert_eq!(
            ids(&occurrences),
            [
                ("20261201", None),
                ("20261202", Some(0)),
                ("20261203", None)
            ]
        );
    }

    #[test]
    fn an_override_that_makes_a_timed_occurrence_a_whole_day_replaces_it() {
        let series = object(
            "BEGIN:VEVENT\r\nUID:t@example.com\r\nDTSTART;TZID=Europe/Berlin:20261201T100000\r\n\
             RRULE:FREQ=DAILY;COUNT=3\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:t@example.com\r\nRECURRENCE-ID;VALUE=DATE:20261202\r\n\
             DTSTART;VALUE=DATE:20261202\r\nEND:VEVENT\r\n",
            "UTC",
        );
        // A date names the occurrence at the master's start time, 10:00 in Berlin.
        assert_eq!(
            series.overrides[0].recurrence_id.as_deref(),
            Some("20261202T090000Z")
        );
        let occurrences = run(&series, "2026-12-01", "2026-12-31").occurrences;
        assert_eq!(
            ids(&occurrences),
            [
                ("20261201T090000Z", None),
                ("20261202T090000Z", Some(0)),
                ("20261203T090000Z", None)
            ]
        );
    }

    #[test]
    fn a_date_series_until_is_inclusive_also_when_written_as_utc_midnight_of_the_zone() {
        // Apple writes the UNTIL of a date series as the UTC time of local midnight.
        let series = object(
            "BEGIN:VEVENT\r\nUID:a@example.com\r\nDTSTART;VALUE=DATE:20261201\r\n\
             RRULE:FREQ=DAILY;UNTIL=20261202T230000Z\r\nEND:VEVENT\r\n",
            "Europe/Berlin",
        );
        let master = series.master.as_ref().unwrap();
        assert_eq!(
            master.recurrence.as_ref().unwrap().rrule,
            ["FREQ=DAILY;UNTIL=20261203"]
        );
        let occurrences = run(&series, "2026-11-01", "2027-01-01").occurrences;
        assert_eq!(
            ids(&occurrences),
            [("20261201", None), ("20261202", None), ("20261203", None)]
        );
        assert_eq!(
            occurrences[2].when,
            When::AllDay {
                start: "2026-12-03".into(),
                end: "2026-12-04".into()
            }
        );
    }

    #[test]
    fn a_wall_clock_time_in_the_spring_gap_moves_forward_by_the_gap() {
        // 02:30 does not exist in Berlin on 29 March 2026: RFC 5545 3.3.5 reads it as 03:30.
        // The start keeps that instant, so the series goes on at 03:30, where libical would
        // go back to 02:30 (`When` holds no nominal wall time; no provider UI makes such a start).
        let series = object(
            "BEGIN:VEVENT\r\nUID:g@example.com\r\n\
             DTSTART;TZID=Europe/Berlin:20260329T023000\r\nRRULE:FREQ=DAILY;COUNT=2\r\n\
             END:VEVENT\r\n",
            "UTC",
        );
        let starts: Vec<_> = run(&series, "2026-03-01", "2026-04-01")
            .occurrences
            .into_iter()
            .map(|o| o.recurrence_id)
            .collect();
        assert_eq!(starts, ["20260329T013000Z", "20260330T013000Z"]);
        // A series that crosses the gap keeps 02:30 on the other days.
        let across = object(
            "BEGIN:VEVENT\r\nUID:h@example.com\r\n\
             DTSTART;TZID=Europe/Berlin:20260328T023000\r\nRRULE:FREQ=DAILY;COUNT=3\r\n\
             END:VEVENT\r\n",
            "UTC",
        );
        let starts: Vec<_> = run(&across, "2026-03-01", "2026-04-01")
            .occurrences
            .into_iter()
            .map(|o| o.recurrence_id)
            .collect();
        assert_eq!(
            starts,
            ["20260328T013000Z", "20260329T013000Z", "20260330T003000Z"]
        );
    }

    #[test]
    fn count_includes_a_dtstart_that_the_rule_does_not_make() {
        // 1 December 2026 is a Tuesday; RFC 5545 counts DTSTART as the first instance.
        let series = rule("FREQ=WEEKLY;BYDAY=MO;COUNT=2", "20261201T100000Z");
        let ids: Vec<_> = run(&series, "2026-11-01", "2027-02-01")
            .occurrences
            .into_iter()
            .map(|o| o.recurrence_id)
            .collect();
        assert_eq!(ids, ["20261201T100000Z", "20261207T100000Z"]);
        let matching = rule("FREQ=WEEKLY;BYDAY=TU;COUNT=2", "20261201T100000Z");
        assert_eq!(
            run(&matching, "2026-11-01", "2027-02-01").occurrences.len(),
            2
        );
    }

    #[test]
    fn a_refused_rule_still_shows_the_first_date_and_says_why() {
        let window = ("2026-01-01", "2027-01-01");
        let secondly = run(
            &rule("FREQ=SECONDLY", "20260101T000000Z"),
            window.0,
            window.1,
        );
        assert_eq!(secondly.refused, Some(ExpandError::Unsupported));
        assert_eq!(ids(&secondly.occurrences), [("20260101T000000Z", None)]);
        let hourly_since_1900 = run(&rule("FREQ=HOURLY", "19000101T000000Z"), window.0, window.1);
        assert_eq!(hourly_since_1900.refused, Some(ExpandError::Unsupported));
        // The effective period counts: every 1,440 minutes is daily.
        let daily_in_minutes = run(
            &rule("FREQ=MINUTELY;INTERVAL=1440", "20261201T090000Z"),
            window.0,
            window.1,
        );
        assert_eq!(daily_in_minutes.refused, None);
        assert_eq!(daily_in_minutes.occurrences.len(), 31);
        let daily_since_1900 = run(&rule("FREQ=DAILY", "19000101T090000Z"), window.0, window.1);
        assert_eq!(daily_since_1900.occurrences.len(), 365);
        // Apple writes a birthday without a year from 1604.
        let birthday = run(&rule("FREQ=YEARLY", "16040314T000000Z"), window.0, window.1);
        assert_eq!(birthday.refused, None);
        assert_eq!(birthday.occurrences.len(), 1);
    }

    #[test]
    fn yearly_and_monthly_series_from_any_year_expand_without_the_refusal() {
        let window = ("2026-01-01", "2027-01-01");
        // A birthday from year 1 walked 741,000 candidates and was refused (HB-183 re-review).
        let birthday = run(&rule("FREQ=YEARLY", "00010314T000000Z"), window.0, window.1);
        assert_eq!(birthday.refused, None);
        assert_eq!(ids(&birthday.occurrences), [("20260314T000000Z", None)]);
        let dated = object(
            "BEGIN:VEVENT\r\nUID:b@example.com\r\nDTSTART;VALUE=DATE:00010314\r\n\
             RRULE:FREQ=YEARLY\r\nEND:VEVENT\r\n",
            "UTC",
        );
        assert_eq!(
            ids(&run(&dated, window.0, window.1).occurrences),
            [("20260314", None)]
        );
        // 29 February from year 4: only leap years.
        let leap = rule("FREQ=YEARLY", "00040229T090000Z");
        assert_eq!(run(&leap, window.0, window.1).occurrences, []);
        assert_eq!(run(&leap, window.0, window.1).refused, None);
        assert_eq!(
            ids(&run(&leap, "2028-01-01", "2029-01-01").occurrences),
            [("20280229T090000Z", None)]
        );
        // The same starts as a walk from DTSTART: COUNT keeps the whole walk.
        for (text, start) in [
            ("FREQ=YEARLY", "19960229T090000Z"),
            ("FREQ=YEARLY;INTERVAL=3", "19800704T090000Z"),
            ("FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU", "19900101T020000Z"),
            ("FREQ=YEARLY;BYWEEKNO=20;BYDAY=MO", "19900514T080000Z"),
            ("FREQ=MONTHLY;BYDAY=-1FR", "19900126T170000Z"),
            ("FREQ=MONTHLY;INTERVAL=5", "19900131T120000Z"),
            ("FREQ=MONTHLY;BYMONTHDAY=31", "19900131T120000Z"),
        ] {
            let walked = run(&rule(text, start), "2027-11-01", "2029-03-01");
            let counted = run(
                &rule(&format!("{text};COUNT=1000"), start),
                "2027-11-01",
                "2029-03-01",
            );
            assert_eq!(walked.refused, None, "{text}");
            assert!(!walked.occurrences.is_empty(), "{text}");
            assert_eq!(walked, counted, "{text}");
        }
    }

    #[test]
    fn a_this_and_future_override_moves_the_later_occurrences() {
        let series = object(
            "BEGIN:VEVENT\r\nUID:f@example.com\r\nDTSTART;TZID=Europe/Berlin:20260325T100000\r\n\
                 DTEND;TZID=Europe/Berlin:20260325T110000\r\nRRULE:FREQ=DAILY;COUNT=8\r\n\
                 END:VEVENT\r\n\
                 BEGIN:VEVENT\r\nUID:f@example.com\r\n\
                 RECURRENCE-ID;RANGE=THISANDFUTURE;TZID=Europe/Berlin:20260327T100000\r\n\
                 DTSTART;TZID=Europe/Berlin:20260327T120000\r\n\
                 DTEND;TZID=Europe/Berlin:20260327T140000\r\nEND:VEVENT\r\n\
                 BEGIN:VEVENT\r\nUID:f@example.com\r\n\
                 RECURRENCE-ID;TZID=Europe/Berlin:20260330T100000\r\n\
                 DTSTART;TZID=Europe/Berlin:20260330T080000\r\n\
                 DTEND;TZID=Europe/Berlin:20260330T090000\r\nEND:VEVENT\r\n",
            "UTC",
        );
        let occurrences = run(&series, "2026-03-01", "2026-04-01").occurrences;
        let shown: Vec<_> = occurrences
            .iter()
            .map(|o| match &o.when {
                When::Timed { start, end, .. } => {
                    let berlin = zone("Europe/Berlin").unwrap();
                    let at = wall(*start, &berlin)
                        .unwrap()
                        .format("%d %H:%M")
                        .to_string();
                    (at, (end - start) / 60_000, o.exception)
                }
                When::AllDay { .. } => unreachable!(),
            })
            .collect();
        let expected = [
            ("25 10:00", 60, None),
            ("26 10:00", 60, None),
            ("27 12:00", 120, Some(0)),
            // Two hours later and two hours long, also after the change to summer time.
            ("28 12:00", 120, Some(0)),
            ("29 12:00", 120, Some(0)),
            // An override of its own wins over the range.
            ("30 08:00", 60, Some(1)),
            ("31 12:00", 120, Some(0)),
        ];
        let expected: Vec<_> = expected
            .iter()
            .map(|(at, minutes, exception)| (at.to_string(), *minutes, *exception))
            .collect();
        assert_eq!(shown, expected);
    }

    #[test]
    fn the_rules_of_one_series_share_one_budget_and_extra_rules_are_ignored() {
        // Each rule alone fits the budget (13,509 days × 24 hours from 1990); two do not.
        let text =
            "FREQ=DAILY;BYHOUR=0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23";
        let rules = |count: usize| {
            object(
                &format!(
                    "BEGIN:VEVENT\r\nUID:m@example.com\r\nDTSTART:19900101T000000Z\r\n{}\
                     END:VEVENT\r\n",
                    format!("RRULE:{text}\r\n").repeat(count)
                ),
                "UTC",
            )
        };
        let one = run(&rules(1), "2026-12-01", "2026-12-25");
        assert_eq!(one.refused, None);
        let two = run(&rules(2), "2026-12-01", "2026-12-25");
        assert_eq!(two.refused, Some(ExpandError::Unsupported));
        assert_eq!(two.occurrences, one.occurrences);
        // RFC 5545 allows one RRULE: the fifth and later are not read, and the result says so.
        let small = |count: usize| {
            object(
                &format!(
                    "BEGIN:VEVENT\r\nUID:s@example.com\r\nDTSTART:20261201T090000Z\r\n{}\
                     END:VEVENT\r\n",
                    "RRULE:FREQ=WEEKLY;COUNT=2\r\n".repeat(count)
                ),
                "UTC",
            )
        };
        assert_eq!(run(&small(4), "2026-11-01", "2027-01-01").refused, None);
        let five = run(&small(5), "2026-11-01", "2027-01-01");
        assert_eq!(five.refused, Some(ExpandError::Unsupported));
        assert_eq!(five.occurrences.len(), 2);
    }

    #[test]
    fn rules_with_long_time_lists_are_refused_at_once() {
        // The two rules of the HB-183 review: 17 s and 5 s of walking before this limit.
        let minutes = (0..60).map(|m| m.to_string()).collect::<Vec<_>>().join(",");
        let hours = (0..24).map(|h| h.to_string()).collect::<Vec<_>>().join(",");
        let days = (1..32).map(|d| d.to_string()).collect::<Vec<_>>().join(",");
        let cases = [
            (
                format!("FREQ=DAILY;BYHOUR={hours};BYMINUTE={minutes};BYSECOND={minutes}"),
                "20200101T000000Z",
            ),
            (
                format!(
                    "FREQ=YEARLY;BYMONTH=1,2,3,4,5,6,7,8,9,10,11,12;BYMONTHDAY={days};\
                     BYHOUR={hours};BYMINUTE={minutes}"
                ),
                "19000101T000000Z",
            ),
        ];
        for (text, start) in cases {
            let series = rule(&text, start);
            let started = Instant::now();
            let expansion = run(&series, "2026-01-01", "2027-01-01");
            assert!(started.elapsed() < Elapsed::from_millis(100), "{text}");
            assert_eq!(expansion.refused, Some(ExpandError::Unsupported), "{text}");
        }
    }
}
