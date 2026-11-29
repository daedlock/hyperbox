//! Time zones. Every TZID becomes an IANA name once, at parse (ADR 0016 D5): an event time
//! holds IANA names only. The order: a Windows name (CLDR `windowsZones`), an exact IANA name,
//! the VTIMEZONE's rules matched to an IANA zone, the VTIMEZONE's fixed offset. Zones and
//! offsets come from the system zoneinfo through jiff, as everywhere in the app.

mod windows;

use crate::expand::rules::{MAX_WORK, RruleCrate, Rules};
use crate::time::{Stamp, offset, stamps};
use calcard::icalendar::{
    ICalendar, ICalendarComponent, ICalendarComponentType, ICalendarFrequency, ICalendarProperty,
    ICalendarRecurrenceRule, ICalendarValue,
};
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, Utc};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use windows::WINDOWS_ZONES;

/// The areas of current IANA names; other names are legacy links.
const AREAS: [&str; 10] = [
    "Africa",
    "America",
    "Antarctica",
    "Arctic",
    "Asia",
    "Atlantic",
    "Australia",
    "Europe",
    "Indian",
    "Pacific",
];

/// Real VTIMEZONEs hold two observances, or one per historic rule change.
const MAX_OBSERVANCES: usize = 12;
/// Real zones change their offset at most twice a year (four is room for a rule change).
const MAX_CHANGES_PER_YEAR: usize = 4;

/// The rules of one VTIMEZONE.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct VTimezone {
    tzid: String,
    /// `X-LIC-LOCATION`: the IANA name that libical and Thunderbird write.
    location: Option<String>,
    observances: Vec<Observance>,
    /// Every rule is YEARLY with short BY lists, and there are few observances: only then are
    /// the rules matched to a zone (untrusted rules can cost seconds). Else the fixed offset.
    matchable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Observance {
    daylight: bool,
    /// Local time, in the `from` offset.
    start: NaiveDateTime,
    from: i32,
    to: i32,
    rules: Vec<String>,
    dates: Vec<NaiveDateTime>,
}

/// The onsets of one offset of a zone, for a written VTIMEZONE.
pub(crate) struct Onsets {
    pub(crate) daylight: bool,
    pub(crate) from: i32,
    pub(crate) to: i32,
    pub(crate) name: String,
    /// Local times in the `from` offset, ascending. With `rule`, only the first onset.
    pub(crate) onsets: Vec<NaiveDateTime>,
    /// A yearly RRULE that makes the onsets after the first, as libical and Thunderbird write.
    pub(crate) rule: Option<String>,
}

/// The IANA name for a TZID, with the VTIMEZONE that defines it when there is one. `None`: an
/// unknown name and no usable VTIMEZONE (the caller uses the calendar's own zone).
pub fn to_iana(tzid: &str, vtimezone: Option<&VTimezone>) -> Option<String> {
    map(tzid, vtimezone, &mut Budget::new(usize::MAX)).map(|mapped| mapped.zone)
}

/// The rule sets one `parse` may match to a zone. Each rule set costs one match the first time
/// the parse meets it, also when an earlier parse cached its result: a stored `When` then
/// does not depend on what the process read before (HB-183 re-review).
pub(crate) struct Budget {
    left: usize,
    charged: Vec<Vec<Observance>>,
}

impl Budget {
    pub(crate) fn new(left: usize) -> Self {
        Self {
            left,
            charged: Vec::new(),
        }
    }

    /// Whether the rule set may be matched; takes one match for a new rule set.
    fn take(&mut self, observances: &[Observance]) -> bool {
        if self.charged.iter().any(|c| c == observances) {
            return true;
        }
        if self.left == 0 {
            return false;
        }
        self.left -= 1;
        self.charged.push(observances.to_vec());
        true
    }
}

/// A TZID's IANA zone.
pub(crate) struct Mapped {
    pub(crate) zone: String,
    /// A fixed offset in place of the VTIMEZONE's rules: daylight saving time is lost.
    pub(crate) approximated: bool,
}

/// [`to_iana`] with a budget of rule matches; at zero, a VTIMEZONE gets its fixed offset.
pub(crate) fn map(
    tzid: &str,
    vtimezone: Option<&VTimezone>,
    budget: &mut Budget,
) -> Option<Mapped> {
    let named = windows(tzid)
        .map(str::to_owned)
        .or_else(|| iana(tzid))
        .or_else(|| vtimezone?.location.as_deref().and_then(iana));
    if let Some(zone) = named {
        return Some(Mapped {
            zone,
            approximated: false,
        });
    }
    let vtimezone = vtimezone?;
    let matching = match vtimezone.matchable && budget.take(&vtimezone.observances) {
        true => cached_match(vtimezone, Utc::now().year()),
        false => None,
    };
    match matching.and_then(|zones| choose(&zones, tzid)) {
        Some(zone) => Some(Mapped {
            zone,
            approximated: false,
        }),
        None => fixed_offset(vtimezone).map(|zone| Mapped {
            zone,
            approximated: true,
        }),
    }
}

/// The zones whose offsets equal the VTIMEZONE's rules. Matching takes about 3 ms; the
/// result is keyed by the observances only, so the zones of a calendar that repeat one rule
/// set under many TZIDs ("Customized Time Zone 1", "… 2") are matched once. The cache is
/// small: hostile input cannot grow it.
fn cached_match(vtimezone: &VTimezone, year: i32) -> Option<Vec<String>> {
    type Cache = HashMap<(Vec<Observance>, i32), Option<Vec<String>>>;
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    let cache = CACHE.get_or_init(Mutex::default);
    let key = (vtimezone.observances.clone(), year);
    if let Some(found) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return found.clone();
    }
    let found = match_rules(vtimezone, year);
    let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
    if cache.len() >= 64 {
        cache.clear();
    }
    cache.insert(key, found.clone());
    found
}

fn windows(name: &str) -> Option<&'static str> {
    let name = name.trim();
    WINDOWS_ZONES
        .binary_search_by(|(windows, _)| windows.cmp(&name))
        .ok()
        .map(|index| WINDOWS_ZONES[index].1)
}

/// The zone names of the system zoneinfo, without its `posix/` and `right/` copies.
fn names() -> &'static [String] {
    static NAMES: OnceLock<Vec<String>> = OnceLock::new();
    NAMES.get_or_init(|| {
        let mut names: Vec<String> = jiff::tz::db()
            .available()
            .map(|name| name.as_str().to_owned())
            .filter(|name| {
                !name.starts_with("posix/")
                    && !name.starts_with("right/")
                    && !matches!(name.as_str(), "posixrules" | "localtime" | "Factory")
            })
            .collect();
        names.sort();
        names
    })
}

/// Every zone, loaded once for rule matching.
fn zones() -> &'static [(String, TimeZone)] {
    static ZONES: OnceLock<Vec<(String, TimeZone)>> = OnceLock::new();
    ZONES.get_or_init(|| {
        names()
            .iter()
            .filter_map(|name| Some((name.clone(), TimeZone::get(name).ok()?)))
            .collect()
    })
}

/// An IANA name, also behind a "globally unique" prefix (RFC 5545 3.2.19) such as
/// `/mozilla.org/20050126_1/Europe/Berlin` or `/freeassociation.sourceforge.net/Tzfile/…`.
fn iana(name: &str) -> Option<String> {
    let exact = |name: &str| {
        names()
            .iter()
            .find(|known| known.eq_ignore_ascii_case(name))
            .cloned()
    };
    let name = name.trim();
    if let Some(found) = exact(name) {
        return Some(found);
    }
    let mut rest = name.strip_prefix('/')?;
    while let Some((_, tail)) = rest.split_once('/') {
        if let Some(found) = exact(tail) {
            return Some(found);
        }
        rest = tail;
    }
    None
}

impl VTimezone {
    /// The first VTIMEZONE in an iCalendar text.
    pub fn parse(text: &str) -> Option<Self> {
        crate::calendar::documents(text)
            .into_iter()
            .find_map(|calendar| {
                calendar
                    .components
                    .iter()
                    .find(|c| c.component_type == ICalendarComponentType::VTimezone)
                    .and_then(|component| Self::from_component(&calendar, component))
            })
    }

    pub fn tzid(&self) -> &str {
        &self.tzid
    }

    pub(crate) fn from_component(
        calendar: &ICalendar,
        component: &ICalendarComponent,
    ) -> Option<Self> {
        let text = |name: &ICalendarProperty| {
            component
                .entries
                .iter()
                .find(|entry| entry.name == *name)
                .and_then(|entry| entry.values.first())
                .and_then(ICalendarValue::as_text)
                .map(str::to_owned)
        };
        let parts: Vec<&ICalendarComponent> = component
            .component_ids
            .iter()
            .filter_map(|id| calendar.components.get(*id as usize))
            .filter(|c| {
                matches!(
                    c.component_type,
                    ICalendarComponentType::Standard | ICalendarComponentType::Daylight
                )
            })
            .collect();
        let mut matchable = parts.len() <= MAX_OBSERVANCES;
        let mut observances = Vec::new();
        for part in parts.iter().take(MAX_OBSERVANCES) {
            if let Some((observance, yearly)) = Observance::from_component(part) {
                matchable &= yearly;
                observances.push(observance);
            }
        }
        Some(Self {
            tzid: text(&ICalendarProperty::Tzid)?,
            location: text(&ICalendarProperty::Other("X-LIC-LOCATION".into())),
            observances,
            matchable,
        })
    }

    /// The offset changes whose onset is in `[first, last]` years, in UTC, ascending, and the
    /// offset before the first one. `None` with more changes than a real zone makes.
    fn changes(&self, first: i32, last: i32) -> Option<(i32, Vec<(NaiveDateTime, i32)>)> {
        let earliest = self.observances.iter().min_by_key(|o| o.start)?;
        let from = NaiveDate::from_ymd_opt(first, 1, 1)?.and_hms_opt(0, 0, 0)?;
        let to = NaiveDate::from_ymd_opt(last + 1, 1, 1)?.and_hms_opt(0, 0, 0)?;
        let mut changes: Vec<(NaiveDateTime, i32)> = self
            .observances
            .iter()
            .flat_map(|o| {
                o.onsets(from, to)
                    .into_iter()
                    .map(|local| (local - Duration::seconds(i64::from(o.from)), o.to))
            })
            .collect();
        let years = usize::try_from(last - first + 1).ok()?;
        if changes.len() > years * MAX_CHANGES_PER_YEAR {
            return None;
        }
        changes.sort();
        // The offset in force at `from` comes from the last onset before it.
        let before = self
            .observances
            .iter()
            .filter_map(|o| {
                o.onsets(o.start, from)
                    .into_iter()
                    .max()
                    .map(|at| (at, o.to))
            })
            .max()
            .map_or(earliest.from, |(_, to)| to);
        Some((before, changes))
    }
}

impl Observance {
    /// The observance, and whether its rules are YEARLY with short BY lists.
    fn from_component(component: &ICalendarComponent) -> Option<(Self, bool)> {
        let mut start = None;
        let mut from = None;
        let mut to = None;
        let mut rules = Vec::new();
        let mut yearly = true;
        let mut dates = Vec::new();
        for entry in &component.entries {
            match (&entry.name, entry.values.first()) {
                (ICalendarProperty::Dtstart, _) => start = local(crate::time::stamp(entry)?),
                (ICalendarProperty::Tzoffsetfrom, Some(value)) => from = utc_offset(value),
                (ICalendarProperty::Tzoffsetto, Some(value)) => to = utc_offset(value),
                (ICalendarProperty::Rrule, Some(ICalendarValue::RecurrenceRule(rule))) => {
                    yearly &= simple_yearly(rule);
                    let mut rule = rule.as_ref().clone();
                    // VTIMEZONE onsets are expanded as UTC: a local UNTIL is read the same way.
                    if let Some(until) = &mut rule.until {
                        if until.hour.is_none() {
                            until.hour = Some(23);
                            until.minute = Some(59);
                            until.second = Some(59);
                        }
                        until.tz_hour = Some(0);
                        until.tz_minute = Some(0);
                        until.tz_minus = false;
                    }
                    rules.push(rule.to_string());
                }
                (ICalendarProperty::Rdate, _) => {
                    dates.extend(stamps(entry).into_iter().filter_map(local))
                }
                _ => {}
            }
        }
        let observance = Self {
            daylight: component.component_type == ICalendarComponentType::Daylight,
            start: start?,
            from: from?,
            to: to?,
            rules,
            dates,
        };
        Some((observance, yearly))
    }

    /// Local onsets in `[from, to)`. Only short YEARLY rules get here (`matchable`).
    fn onsets(&self, from: NaiveDateTime, to: NaiveDateTime) -> Vec<NaiveDateTime> {
        let mut onsets: Vec<NaiveDateTime> = std::iter::once(self.start)
            .chain(self.dates.iter().copied())
            .filter(|onset| (from..to).contains(onset))
            .collect();
        let mut budget = MAX_WORK;
        for rule in &self.rules {
            if let Ok(starts) = RruleCrate.starts(rule, self.start, from, to, 1000, &mut budget) {
                onsets.extend(starts);
            }
        }
        onsets
    }
}

/// A YEARLY rule whose BY lists make at most 7 candidates a year (`BYMONTH=3;BYDAY=-1SU`, or
/// the old `BYMONTHDAY=8,…,14;BYDAY=SU`).
fn simple_yearly(rule: &ICalendarRecurrenceRule) -> bool {
    let candidates = [
        rule.bymonth.len(),
        rule.byweekno.len(),
        rule.byyearday.len(),
        rule.bymonthday.len(),
        rule.byday.len(),
        rule.byhour.len(),
        rule.byminute.len(),
        rule.bysecond.len(),
    ]
    .iter()
    .map(|n| (*n).max(1))
    .product::<usize>();
    rule.freq == ICalendarFrequency::Yearly && candidates <= 7
}

fn local(stamp: Stamp) -> Option<NaiveDateTime> {
    match stamp {
        Stamp::Local(time, _) | Stamp::Utc(time) => Some(time),
        Stamp::Date(date) => date.and_hms_opt(0, 0, 0),
    }
}

fn utc_offset(value: &ICalendarValue) -> Option<i32> {
    let ICalendarValue::PartialDateTime(offset) = value else {
        return None;
    };
    let seconds = i32::from(offset.tz_hour?) * 3600 + i32::from(offset.tz_minute.unwrap_or(0)) * 60;
    (seconds <= 18 * 3600).then_some(if offset.tz_minus { -seconds } else { seconds })
}

/// The IANA zones whose offsets equal the VTIMEZONE's through `year` and the next year; `None`
/// when no zone does (or the rules make more changes than a real zone).
fn match_rules(vtimezone: &VTimezone, year: i32) -> Option<Vec<String>> {
    let (before, changes) = vtimezone.changes(year, year + 1)?;
    let offset_at = |at: NaiveDateTime| match changes.partition_point(|(onset, _)| *onset <= at) {
        0 => before,
        index => changes[index - 1].1,
    };
    let noon = |month, day| NaiveDate::from_ymd_opt(year, month, day)?.and_hms_opt(12, 0, 0);
    let start = noon(1, 1)?;
    let days = (NaiveDate::from_ymd_opt(year + 2, 1, 1)? - start.date()).num_days();
    // The VTIMEZONE's offset at noon UTC of every day, and an hour around each of its changes.
    let samples: Vec<(NaiveDateTime, i32)> = (0..days)
        .map(|day| start + Duration::days(day))
        .chain(
            changes
                .iter()
                .flat_map(|(at, _)| [*at - Duration::hours(1), *at + Duration::hours(1)]),
        )
        .map(|at| (at, offset_at(at)))
        .collect();
    // A quick filter first: about 600 zones, winter and summer.
    let coarse = [noon(1, 15)?, noon(7, 15)?].map(|at| (at, offset_at(at)));
    let matches = |tz: &TimeZone, samples: &[(NaiveDateTime, i32)]| {
        samples
            .iter()
            .all(|(at, off)| offset(tz, *at) == Some(*off))
    };
    let found: Vec<String> = zones()
        .iter()
        .filter(|(_, tz)| matches(tz, &coarse) && matches(tz, &samples))
        .map(|(name, _)| name.clone())
        .collect();
    (!found.is_empty()).then_some(found)
}

/// One of the zones that match a rule set, for a TZID: a current `Area/City` name before a
/// legacy one (`US/Eastern`, `CET`), then a city that the TZID names, then CLDR's main zone of
/// the Windows name that shares most words with the TZID (`Eastern` is `Eastern Standard
/// Time`), then the first main zone in CLDR's order, then the first name.
fn choose(zones: &[String], tzid: &str) -> Option<String> {
    let hint = tzid.to_lowercase();
    let hint_words: Vec<&str> = words(&hint).collect();
    zones
        .iter()
        .min_by_key(|name| {
            let legacy = !AREAS.contains(&name.split('/').next().unwrap_or_default());
            let city = name.rsplit('/').next().unwrap_or(name).replace('_', " ");
            let named = hint.find(&city.to_lowercase()).unwrap_or(usize::MAX);
            let main = WINDOWS_ZONES.iter().position(|(_, iana)| iana == name);
            let shared = main.map_or(0, |index| {
                let windows = WINDOWS_ZONES[index].0.to_lowercase();
                let all: Vec<&str> = words(&windows).collect();
                let shared = all.iter().filter(|word| hint_words.contains(word)).count();
                shared * 100 / all.len().max(1)
            });
            (
                legacy,
                named,
                usize::MAX - shared,
                main.unwrap_or(usize::MAX),
                name.as_str(),
            )
        })
        .cloned()
}

/// The words that tell zone names apart.
fn words(name: &str) -> impl Iterator<Item = &str> {
    name.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty() && !matches!(*word, "standard" | "time" | "utc"))
}

/// A VTIMEZONE whose rules match no zone, or are not matched: the offset of its latest
/// standard observance (else its latest one), as an `Etc/GMT` zone. Nothing is expanded.
fn fixed_offset(vtimezone: &VTimezone) -> Option<String> {
    let latest = |daylight: bool| {
        vtimezone
            .observances
            .iter()
            .filter(|o| o.daylight == daylight)
            .max_by_key(|o| o.start)
    };
    let offset = latest(false).or_else(|| latest(true))?.to;
    if offset % 3600 != 0 || !(-12 * 3600..=14 * 3600).contains(&offset) {
        return None;
    }
    // POSIX signs: Etc/GMT-1 is one hour east of UTC.
    let name = match offset / 3600 {
        0 => "Etc/UTC".to_owned(),
        hours => format!("Etc/GMT{:+}", -hours),
    };
    iana(&name)
}

/// The offset changes of `zone` from `first` to `last` (years), grouped by offset, from the
/// system zoneinfo. A zone without changes gives one observance from 1970.
pub(crate) fn observances(zone: &str, first: i32, last: i32) -> Option<Vec<Onsets>> {
    let tz = TimeZone::get(zone).ok()?;
    let second = |year: i32| {
        let start = NaiveDate::from_ymd_opt(year, 1, 1)?.and_hms_opt(0, 0, 0)?;
        Timestamp::from_second(start.and_utc().timestamp()).ok()
    };
    // Readers apply a written RRULE for ever: it is checked against the zone's changes for
    // RULE_CHECK more years, and only the changes of `first..=last` are written as dates.
    let (start, end) = (second(first)?, second(last + 1 + RULE_CHECK)?);
    let mut before = tz.to_offset(start).seconds();
    let mut out: Vec<Onsets> = Vec::new();
    for change in tz
        .following(start)
        .take_while(|c| c.timestamp() < end)
        .take(1000)
    {
        let to = change.offset().seconds();
        let daylight = change.dst().is_dst();
        let name = change.abbreviation().to_owned();
        let at = change.timestamp().as_second() + i64::from(before);
        let onset = DateTime::from_timestamp(at, 0)?.naive_utc();
        let same = |o: &&mut Onsets| {
            o.daylight == daylight && o.from == before && o.to == to && o.name == name
        };
        match out.iter_mut().find(same) {
            Some(observance) => observance.onsets.push(onset),
            None => out.push(Onsets {
                daylight,
                from: before,
                to,
                name,
                onsets: vec![onset],
                rule: None,
            }),
        }
        before = to;
    }
    // The onsets that follow one yearly rule from the written years through the checked ones
    // become that rule; earlier ones (an older rule) stay as dates. Asia/Jerusalem's "Friday
    // before the last Sunday" is the last Friday only in some years: it stays dates.
    let mut written = Vec::new();
    for mut group in out {
        let rule = yearly_rule(&group.onsets, last + RULE_CHECK)
            .filter(|(split, _)| group.onsets[*split].year() <= last);
        match rule {
            None => {
                group.onsets.retain(|onset| onset.year() <= last);
                if !group.onsets.is_empty() {
                    written.push(group);
                }
            }
            Some((split, rule)) => {
                let ruled = group.onsets.split_off(split);
                if !group.onsets.is_empty() {
                    written.push(Onsets {
                        onsets: std::mem::take(&mut group.onsets),
                        name: group.name.clone(),
                        ..group
                    });
                }
                written.push(Onsets {
                    onsets: vec![ruled[0]],
                    rule: Some(rule),
                    ..group
                });
            }
        }
    }
    if written.is_empty() {
        let info = tz.to_offset_info(start);
        written.push(Onsets {
            daylight: false,
            from: info.offset().seconds(),
            to: info.offset().seconds(),
            name: info.abbreviation().to_owned(),
            onsets: vec![NaiveDate::from_ymd_opt(1970, 1, 1)?.and_hms_opt(0, 0, 0)?],
            rule: None,
        });
    }
    Some(written)
}

/// The years after a written VTIMEZONE's range through which its yearly rules must still
/// make the zone's changes: 28 years repeat every weekday and date pattern of the calendar.
const RULE_CHECK: i32 = 30;

/// The longest run at the end of `onsets` with one onset a year up to `last`, all in one month,
/// on one weekday, at one time, and all the n-th (or all the last) such weekday of the month:
/// its first index and its RRULE. A run must hold two onsets; a zone that stops changing
/// before `last` (British Columbia from 2026) has none.
fn yearly_rule(onsets: &[NaiveDateTime], last: i32) -> Option<(usize, String)> {
    const DAYS: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];
    let end = *onsets.last()?;
    if end.year() != last {
        return None;
    }
    let days_in_month = |t: NaiveDateTime| {
        let (year, month) = match t.month() {
            12 => (t.year() + 1, 1),
            month => (t.year(), month + 1),
        };
        NaiveDate::from_ymd_opt(year, month, 1)
            .and_then(|d| d.pred_opt())
            .map_or(31, |d| d.day())
    };
    let is_last = |t: NaiveDateTime| t.day() + 7 > days_in_month(t);
    let nth = |t: NaiveDateTime| (t.day() - 1) / 7 + 1;
    let alike = |t: NaiveDateTime| {
        t.month() == end.month() && t.weekday() == end.weekday() && t.time() == end.time()
    };
    // The length of the run that `same_week` keeps, counted from the end.
    let run = |same_week: &dyn Fn(NaiveDateTime) -> bool| {
        let mut length = 0;
        for (index, onset) in onsets.iter().enumerate().rev() {
            let next_year = onsets.get(index + 1).map(|next| next.year());
            let yearly = next_year.is_none_or(|year| onset.year() == year - 1);
            if !(yearly && alike(*onset) && same_week(*onset)) {
                break;
            }
            length += 1;
        }
        length
    };
    let lasts = if is_last(end) {
        run(&|t| is_last(t))
    } else {
        0
    };
    let nths = run(&|t| nth(t) == nth(end));
    let (length, week) = match lasts >= nths {
        true => (lasts, -1),
        false => (nths, nth(end) as i32),
    };
    if length < 2 {
        return None;
    }
    let day = DAYS[end.weekday().num_days_from_monday() as usize];
    let rule = format!("FREQ=YEARLY;BYMONTH={};BYDAY={week}{day}", end.month());
    Some((onsets.len() - length, rule))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vtimezone(tzid: &str, body: &str) -> VTimezone {
        let text = format!(
            "BEGIN:VCALENDAR\r\nBEGIN:VTIMEZONE\r\nTZID:{tzid}\r\n{body}END:VTIMEZONE\r\nEND:VCALENDAR\r\n"
        );
        VTimezone::parse(&text).expect("a VTIMEZONE")
    }

    const EU: &str = "BEGIN:STANDARD\r\nDTSTART:16010101T030000\r\nTZOFFSETFROM:+0200\r\n\
        TZOFFSETTO:+0100\r\nRRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10\r\nEND:STANDARD\r\n\
        BEGIN:DAYLIGHT\r\nDTSTART:16010101T020000\r\nTZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\n\
        RRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=3\r\nEND:DAYLIGHT\r\n";

    #[test]
    fn every_cldr_windows_zone_is_a_system_zone_with_its_current_name() {
        assert!(WINDOWS_ZONES.windows(2).all(|pair| pair[0].0 < pair[1].0));
        for (windows_name, name) in WINDOWS_ZONES {
            assert_eq!(iana(name).as_deref(), Some(*name), "{windows_name}");
        }
        let cases = [
            ("W. Europe Standard Time", "Europe/Berlin"),
            ("Pacific Standard Time", "America/Los_Angeles"),
            ("India Standard Time", "Asia/Kolkata"),
            ("Greenland Standard Time", "America/Nuuk"),
            ("British Columbia Standard Time", "America/Vancouver"),
        ];
        for (windows_name, name) in cases {
            assert_eq!(to_iana(windows_name, None).as_deref(), Some(name));
        }
    }

    #[test]
    fn iana_names_pass_also_behind_a_globally_unique_prefix() {
        assert_eq!(
            to_iana("Europe/Berlin", None).as_deref(),
            Some("Europe/Berlin")
        );
        assert_eq!(
            to_iana("europe/berlin", None).as_deref(),
            Some("Europe/Berlin")
        );
        assert_eq!(
            to_iana(
                "/mozilla.org/20050126_1/America/Argentina/Buenos_Aires",
                None
            )
            .as_deref(),
            Some("America/Argentina/Buenos_Aires")
        );
        assert_eq!(
            to_iana(
                "/freeassociation.sourceforge.net/Tzfile/Europe/Vienna",
                None
            )
            .as_deref(),
            Some("Europe/Vienna")
        );
        // A custom name is no IANA name only because a tail of it is one.
        assert_eq!(to_iana("Custom/EST", None), None);
        assert_eq!(to_iana("Mitteleuropäische Zeit", None), None);
        assert_eq!(to_iana("posix/Europe/Berlin", None), None);
    }

    #[test]
    fn a_vtimezone_names_its_zone_with_x_lic_location() {
        let tz = vtimezone(
            "Lokale Zeit",
            &format!("X-LIC-LOCATION:Europe/Zurich\r\n{EU}"),
        );
        assert_eq!(
            to_iana(tz.tzid(), Some(&tz)).as_deref(),
            Some("Europe/Zurich")
        );
    }

    fn matched(vtimezone: &VTimezone) -> Option<String> {
        choose(&match_rules(vtimezone, 2026)?, vtimezone.tzid())
    }

    #[test]
    fn a_custom_vtimezone_matches_a_zone_by_its_rules() {
        // No name to go by: the first CLDR main zone with these rules.
        let eu = vtimezone("Customized Time Zone", EU);
        assert_eq!(matched(&eu).as_deref(), Some("Europe/Budapest"));
        let named = vtimezone(
            "(UTC+01:00) Amsterdam, Berlin, Bern, Rome, Stockholm, Vienna",
            EU,
        );
        assert_eq!(matched(&named).as_deref(), Some("Europe/Amsterdam"));

        let us = vtimezone(
            "Eastern",
            "BEGIN:STANDARD\r\nDTSTART:20071104T020000\r\nTZOFFSETFROM:-0400\r\n\
             TZOFFSETTO:-0500\r\nRRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=1SU\r\nEND:STANDARD\r\n\
             BEGIN:DAYLIGHT\r\nDTSTART:20070311T020000\r\nTZOFFSETFROM:-0500\r\n\
             TZOFFSETTO:-0400\r\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=2SU\r\nEND:DAYLIGHT\r\n",
        );
        assert_eq!(matched(&us).as_deref(), Some("America/New_York"));

        let india = vtimezone(
            "Chennai, Kolkata",
            "BEGIN:STANDARD\r\nDTSTART:16010101T000000\r\nTZOFFSETFROM:+0530\r\n\
             TZOFFSETTO:+0530\r\nEND:STANDARD\r\n",
        );
        assert_eq!(matched(&india).as_deref(), Some("Asia/Kolkata"));
    }

    #[test]
    fn rules_that_match_no_zone_give_the_fixed_offset() {
        // Daylight time on the first Sunday of June: no zone does that.
        let odd = vtimezone(
            "Odd",
            "BEGIN:STANDARD\r\nDTSTART:16010101T030000\r\nTZOFFSETFROM:+0400\r\n\
             TZOFFSETTO:+0300\r\nRRULE:FREQ=YEARLY;BYDAY=1SU;BYMONTH=9\r\nEND:STANDARD\r\n\
             BEGIN:DAYLIGHT\r\nDTSTART:16010101T020000\r\nTZOFFSETFROM:+0300\r\n\
             TZOFFSETTO:+0400\r\nRRULE:FREQ=YEARLY;BYDAY=1SU;BYMONTH=6\r\nEND:DAYLIGHT\r\n",
        );
        assert_eq!(match_rules(&odd, 2026), None);
        assert_eq!(fixed_offset(&odd).as_deref(), Some("Etc/GMT-3"));
        assert_eq!(to_iana("Odd", Some(&odd)).as_deref(), Some("Etc/GMT-3"));
    }

    #[test]
    fn rules_that_are_not_yearly_are_not_matched_and_give_the_fixed_offset() {
        let daily = vtimezone(
            "Daily",
            "BEGIN:STANDARD\r\nDTSTART:18000101T000000\r\nTZOFFSETFROM:+0200\r\n\
             TZOFFSETTO:+0100\r\nRRULE:FREQ=DAILY\r\nEND:STANDARD\r\n",
        );
        assert!(!daily.matchable);
        assert_eq!(to_iana("Daily", Some(&daily)).as_deref(), Some("Etc/GMT-1"));
        // Thirteen observances are more than a real zone writes.
        let many = vtimezone("Many", &EU.repeat(7));
        assert!(!many.matchable);
        assert!(vtimezone("Eu", EU).matchable);
    }

    /// The UTC times at which the observances of a written VTIMEZONE change the offset up to
    /// the end of `until`: their dates, and what their rules make.
    fn implied(observances: &[Onsets], until: i32) -> (Vec<NaiveDateTime>, Vec<NaiveDateTime>) {
        let end = NaiveDate::from_ymd_opt(until + 1, 1, 1)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap();
        let (mut dates, mut ruled) = (Vec::new(), Vec::new());
        for observance in observances {
            let utc = |local: NaiveDateTime| local - Duration::seconds(i64::from(observance.from));
            match &observance.rule {
                Some(rule) => {
                    let first = observance.onsets[0];
                    let mut budget = MAX_WORK;
                    let made = RruleCrate
                        .starts(rule, first, first, end, 1000, &mut budget)
                        .unwrap();
                    ruled.extend(made.into_iter().map(utc));
                }
                None => dates.extend(observance.onsets.iter().copied().map(utc)),
            }
        }
        (dates, ruled)
    }

    #[test]
    fn a_written_yearly_rule_makes_every_change_of_the_zone_also_after_the_written_years() {
        // Asia/Jerusalem starts daylight time on the Friday before the last Sunday of March:
        // the last Friday in most years, but not in all (HB-183 re-review).
        let (first, last) = (2026, 2046);
        for name in [
            "Asia/Jerusalem",
            "Europe/Berlin",
            "America/New_York",
            "Australia/Melbourne",
            "America/Santiago",
            "Africa/Cairo",
        ] {
            let tz = TimeZone::get(name).unwrap();
            let changes = |from: i32, to: i32| -> Vec<NaiveDateTime> {
                let at = |year: i32| {
                    Timestamp::from_second(
                        NaiveDate::from_ymd_opt(year, 1, 1)
                            .unwrap()
                            .and_hms_opt(0, 0, 0)
                            .unwrap()
                            .and_utc()
                            .timestamp(),
                    )
                    .unwrap()
                };
                tz.following(at(from))
                    .take_while(|c| c.timestamp() < at(to + 1))
                    .map(|c| {
                        DateTime::from_timestamp(c.timestamp().as_second(), 0)
                            .unwrap()
                            .naive_utc()
                    })
                    .collect()
            };
            let written = observances(name, first, last).unwrap();
            let (dates, ruled) = implied(&written, last + 30);
            let year_end = NaiveDate::from_ymd_opt(last + 1, 1, 1)
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap();
            let mut within: Vec<NaiveDateTime> = dates
                .iter()
                .chain(&ruled)
                .copied()
                .filter(|at| *at < year_end)
                .collect();
            within.sort();
            within.dedup();
            assert_eq!(within, changes(first, last), "{name}");
            // Readers apply a rule for ever: each change it makes after the range is real.
            let later = changes(last + 1, last + 30);
            for at in ruled.iter().filter(|at| **at >= year_end) {
                assert!(later.contains(at), "{name}: no change at {at}");
            }
        }
    }

    #[test]
    fn a_parse_matches_rules_within_its_budget() {
        // A rule set of its own (DTSTART 1611): the match cache is keyed by the rules.
        let eu = vtimezone("Budget test zone", &EU.replace("1601", "1611"));
        let zone = |budget: &mut Budget| {
            map("Budget test zone", Some(&eu), budget).map(|m| (m.zone, m.approximated))
        };
        assert_eq!(zone(&mut Budget::new(0)), Some(("Etc/GMT-1".into(), true)));
        let mut budget = Budget::new(1);
        assert_eq!(zone(&mut budget), Some(("Europe/Budapest".into(), false)));
        assert_eq!(budget.left, 0);
        // The same rules again in this parse cost nothing more.
        assert_eq!(zone(&mut budget), Some(("Europe/Budapest".into(), false)));
        // A cached match is not free in another parse: the result does not depend on it.
        assert_eq!(zone(&mut Budget::new(0)), Some(("Etc/GMT-1".into(), true)));
    }
}
