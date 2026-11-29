//! Graph's `patternedRecurrence` as RRULE (docs/adr/0016 D5, plan P-20b): a series master
//! becomes a `Master` item that `hyperbox-ical` expands, but only when the pattern maps
//! exactly. Every other series keeps the server's instances (`ServerInstance` rows): no lossy
//! master is written.
//!
//! What maps: `daily`, `weekly` (with `firstDayOfWeek` as WKST), `absoluteMonthly` on days 1–28,
//! `relativeMonthly`, `absoluteYearly` on a date every year has (not February 29),
//! `relativeYearly`; ranges `endDate` (UNTIL at the end of that day in the range's zone),
//! `noEnd` and `numbered` (COUNT). The master's start must be the first occurrence of its own
//! pattern on or after the range's start: Outlook counts the interval and COUNT from the
//! range's start, RRULE from DTSTART, and both agree only then. Cancelled occurrences (`OID.{master}.{date}`, the
//! date in the range's zone) become EXDATEs at the series' time of day.
//!
//! Left to the server's instances: days 29–31 of a month and February 29 (Outlook moves such an
//! occurrence to the month's last day, RRULE skips the month: ASSUMPTION from Outlook's
//! behavior, not documented on Graph), a zone that does not map to IANA, a range zone other than
//! the start's, a start that is not the first occurrence, and any value this module does not know.
//! The pattern is untrusted JSON: nothing here panics, and the numbers are bounded (the
//! expansion itself is bounded by `hyperbox-ical`).

use hyperbox_core::contract::calendar::{Recurrence, When};
use jiff::civil::{Date, Time, Weekday};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use serde_json::Value;

use crate::event::PatternedRecurrence;

/// Outlook's limits are 999 for both; a larger value is not Outlook's.
const MAX_INTERVAL: i64 = 999;
const MAX_COUNT: i64 = 999;
/// More cancelled occurrences than this: the series keeps the server's instances.
const MAX_CANCELLED: usize = 5_000;
/// A master that starts later than this after the range's start keeps the server's instances:
/// Outlook writes the start's own date as the range's start.
const MAX_LEAD_DAYS: i32 = 731;

/// The rules of a master whose first occurrence is `when` (an IANA zone for a timed series), or
/// `None` when the pattern does not map exactly.
pub(crate) fn rules(
    recurrence: &PatternedRecurrence,
    when: &When,
    cancelled: &[String],
) -> Option<Recurrence> {
    let start = Start::of(when)?;
    let pattern = &recurrence.pattern;
    let range = &recurrence.range;
    let range_start = date(range.get("startDate")?)?;
    if start.date < range_start {
        return None;
    }
    if let (When::Timed { timezone, .. }, Some(name)) = (when, text(range, "recurrenceTimeZone"))
        && hyperbox_ical::tz::to_iana(name, None) != hyperbox_ical::tz::to_iana(timezone, None)
    {
        return None;
    }
    let interval = match pattern.get("interval") {
        None | Some(Value::Null) => 1,
        Some(value) => value.as_i64().filter(|n| (1..=MAX_INTERVAL).contains(n))?,
    };
    // The rule, and the test that a date is an occurrence (the interval counted from the
    // range's start, as Outlook counts it).
    let (rule, occurs): (String, Box<dyn Fn(Date) -> bool>) = match text(pattern, "type")? {
        "daily" => (
            "FREQ=DAILY".to_owned(),
            Box::new(move |day: Date| {
                i64::from((day - range_start).get_days()).rem_euclid(interval) == 0
            }),
        ),
        "weekly" => {
            let days = weekdays(pattern)?;
            let first = match text(pattern, "firstDayOfWeek") {
                None => Weekday::Sunday,
                Some(name) => weekday(name)?,
            };
            let rule = format!("FREQ=WEEKLY;BYDAY={};WKST={}", by_day(&days), code(first));
            let origin = week_start(range_start, first);
            let occurs = move |day: Date| {
                let weeks = (week_start(day, first) - origin).get_days() / 7;
                days.contains(&day.weekday()) && i64::from(weeks) % interval == 0
            };
            (rule, Box::new(occurs))
        }
        "absoluteMonthly" => {
            let dom = day_of_month(pattern, 28)?;
            (
                format!("FREQ=MONTHLY;BYMONTHDAY={dom}"),
                Box::new(move |day: Date| {
                    day.day() == dom && months(range_start, day) % interval == 0
                }),
            )
        }
        "relativeMonthly" => {
            let (by_day, nth) = relative(pattern)?;
            (
                format!("FREQ=MONTHLY;{by_day}"),
                Box::new(move |day: Date| nth(day) && months(range_start, day) % interval == 0),
            )
        }
        "absoluteYearly" => {
            let month = month(pattern)?;
            // A day every year has: 2001 is not a leap year.
            let dom = day_of_month(pattern, 31)?;
            Date::new(2001, month, dom).ok()?;
            (
                format!("FREQ=YEARLY;BYMONTH={month};BYMONTHDAY={dom}"),
                Box::new(move |day: Date| {
                    day.month() == month
                        && day.day() == dom
                        && years(range_start, day) % interval == 0
                }),
            )
        }
        "relativeYearly" => {
            let month = month(pattern)?;
            let (by_day, nth) = relative(pattern)?;
            (
                format!("FREQ=YEARLY;BYMONTH={month};{by_day}"),
                Box::new(move |day: Date| {
                    day.month() == month && nth(day) && years(range_start, day) % interval == 0
                }),
            )
        }
        _ => return None,
    };
    if (start.date - range_start).get_days() > MAX_LEAD_DAYS
        || !occurs(start.date)
        || range_start
            .series(1.day())
            .take_while(|day| *day < start.date)
            .any(&occurs)
    {
        return None;
    }
    let interval = if interval > 1 {
        format!(";INTERVAL={interval}")
    } else {
        String::new()
    };
    let end = match text(range, "type")? {
        "noEnd" => String::new(),
        "endDate" => {
            let last = date(range.get("endDate")?)?;
            if last < start.date {
                return None;
            }
            format!(";UNTIL={}", start.until(last)?)
        }
        "numbered" => {
            let count = range
                .get("numberOfOccurrences")?
                .as_i64()
                .filter(|n| (1..=MAX_COUNT).contains(n))?;
            format!(";COUNT={count}")
        }
        _ => return None,
    };
    if cancelled.len() > MAX_CANCELLED {
        return None;
    }
    let exdate = cancelled
        .iter()
        .map(|id| {
            let (_, day) = id.rsplit_once('.')?;
            start.key(day.parse().ok()?)
        })
        .collect::<Option<Vec<_>>>()?;
    Some(Recurrence::Rule {
        rrule: vec![format!("{rule}{interval}{end}")],
        rdate: Vec::new(),
        exdate,
    })
}

/// The RECURRENCE-ID of an occurrence whose original start Graph gives as `original` (UTC):
/// a UTC date-time for a timed series; for an all-day series the date, either as written at
/// midnight UTC or, when Graph wrote the local midnight in UTC, in the series' `zone`.
pub(crate) fn recurrence_id(original: &str, all_day: bool, zone: Option<&str>) -> Option<String> {
    let at: Timestamp = original.parse().ok()?;
    if !all_day {
        return Some(at.strftime("%Y%m%dT%H%M%SZ").to_string());
    }
    let utc = at.to_zoned(TimeZone::UTC);
    let day = if utc.time() == Time::midnight() {
        utc.date()
    } else {
        let zone = zone.and_then(|name| TimeZone::get(name).ok())?;
        at.to_zoned(zone).date()
    };
    Some(day.strftime("%Y%m%d").to_string())
}

/// The series' first occurrence: its local date and time of day, and its zone (`None`: all-day).
struct Start {
    date: Date,
    time: Time,
    zone: Option<TimeZone>,
}

impl Start {
    fn of(when: &When) -> Option<Self> {
        match when {
            When::AllDay { start, .. } => Some(Self {
                date: start.parse().ok()?,
                time: Time::midnight(),
                zone: None,
            }),
            When::Timed {
                start, timezone, ..
            } => {
                let zone = TimeZone::get(timezone).ok()?;
                let local = Timestamp::from_millisecond(*start)
                    .ok()?
                    .to_zoned(zone.clone());
                Some(Self {
                    date: local.date(),
                    time: local.time(),
                    zone: Some(zone),
                })
            }
        }
    }

    /// The key of the occurrence on `day`, at the series' time of day.
    fn key(&self, day: Date) -> Option<String> {
        match &self.zone {
            None => Some(day.strftime("%Y%m%d").to_string()),
            Some(zone) => {
                let at = day.to_datetime(self.time).to_zoned(zone.clone()).ok()?;
                Some(at.timestamp().strftime("%Y%m%dT%H%M%SZ").to_string())
            }
        }
    }

    /// UNTIL for a last day `last`: the date, or the last second of that day in the zone.
    fn until(&self, last: Date) -> Option<String> {
        match &self.zone {
            None => Some(last.strftime("%Y%m%d").to_string()),
            Some(zone) => {
                let next = last.tomorrow().ok()?.to_zoned(zone.clone()).ok()?;
                let end = next.timestamp().checked_sub(1.second()).ok()?;
                Some(end.strftime("%Y%m%dT%H%M%SZ").to_string())
            }
        }
    }
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key)?.as_str().filter(|s| !s.is_empty())
}

fn date(value: &Value) -> Option<Date> {
    value.as_str()?.get(..10)?.parse().ok()
}

fn month(pattern: &Value) -> Option<i8> {
    let month = pattern
        .get("month")?
        .as_i64()
        .filter(|m| (1..=12).contains(m))?;
    i8::try_from(month).ok()
}

/// `dayOfMonth` from 1 to `max`.
fn day_of_month(pattern: &Value, max: i64) -> Option<i8> {
    let day = pattern
        .get("dayOfMonth")?
        .as_i64()
        .filter(|d| (1..=max).contains(d))?;
    i8::try_from(day).ok()
}

/// Whole years from `from`'s year to `to`'s.
fn years(from: Date, to: Date) -> i64 {
    i64::from(to.year() - from.year())
}

/// Whole months from `from`'s month to `to`'s.
fn months(from: Date, to: Date) -> i64 {
    i64::from(to.year() - from.year()) * 12 + i64::from(to.month() - from.month())
}

fn weekday(name: &str) -> Option<Weekday> {
    Some(match name {
        "sunday" => Weekday::Sunday,
        "monday" => Weekday::Monday,
        "tuesday" => Weekday::Tuesday,
        "wednesday" => Weekday::Wednesday,
        "thursday" => Weekday::Thursday,
        "friday" => Weekday::Friday,
        "saturday" => Weekday::Saturday,
        _ => return None,
    })
}

fn code(day: Weekday) -> &'static str {
    match day {
        Weekday::Monday => "MO",
        Weekday::Tuesday => "TU",
        Weekday::Wednesday => "WE",
        Weekday::Thursday => "TH",
        Weekday::Friday => "FR",
        Weekday::Saturday => "SA",
        Weekday::Sunday => "SU",
    }
}

/// `daysOfWeek`: one to seven known days, in week order, each once.
fn weekdays(pattern: &Value) -> Option<Vec<Weekday>> {
    let names = pattern.get("daysOfWeek")?.as_array()?;
    if names.is_empty() || names.len() > 7 {
        return None;
    }
    let mut days = names
        .iter()
        .map(|n| weekday(n.as_str()?))
        .collect::<Option<Vec<_>>>()?;
    days.sort_by_key(|d| d.to_monday_zero_offset());
    days.dedup();
    Some(days)
}

fn by_day(days: &[Weekday]) -> String {
    days.iter().map(|d| code(*d)).collect::<Vec<_>>().join(",")
}

fn week_start(day: Date, first: Weekday) -> Date {
    let back =
        (day.weekday().to_monday_zero_offset() - first.to_monday_zero_offset()).rem_euclid(7);
    day.checked_sub(i64::from(back).days()).unwrap_or(day)
}

/// A relative pattern's BYDAY (and BYSETPOS for more than one day), and the test that a date
/// is the pattern's day of its month.
fn relative(pattern: &Value) -> Option<(String, impl Fn(Date) -> bool)> {
    let days = weekdays(pattern)?;
    let nth: i8 = match text(pattern, "index").unwrap_or("first") {
        "first" => 1,
        "second" => 2,
        "third" => 3,
        "fourth" => 4,
        "last" => -1,
        _ => return None,
    };
    let by_day = if let [day] = days[..] {
        format!("BYDAY={nth}{}", code(day))
    } else {
        format!("BYDAY={};BYSETPOS={nth}", by_day(&days))
    };
    let test = move |date: Date| {
        let matching: Vec<Date> = date
            .first_of_month()
            .series(1.day())
            .take_while(|d| d.month() == date.month())
            .filter(|d| days.contains(&d.weekday()))
            .collect();
        let pick = if nth > 0 {
            matching.get(nth as usize - 1)
        } else {
            matching.last()
        };
        pick == Some(&date)
    };
    Some((by_day, test))
}

/// The `patternedRecurrence` of a series whose first occurrence is `when` (P-20d): the inverse
/// of [`rules`], for one RRULE without RDATE and EXDATE (the caller deletes the excluded
/// occurrences). `None` when Outlook cannot hold the rule exactly: the pattern is written only
/// when [`rules`] reads it back as the same occurrences.
pub(crate) fn pattern(recurrence: &Recurrence, when: &When) -> Option<PatternedRecurrence> {
    let Recurrence::Rule { rrule, rdate, .. } = recurrence;
    let ([rule], true) = (rrule.as_slice(), rdate.is_empty()) else {
        return None;
    };
    let start = Start::of(when)?;
    let wanted = canonical(rule, &start)?;
    let get = |key: &str| wanted.get(key).map(String::as_str);
    let mut pattern = serde_json::Map::new();
    let interval: i64 = get("INTERVAL")?.parse().ok()?;
    pattern.insert("interval".into(), interval.into());
    let days = |list: &str| -> Option<Vec<Value>> {
        list.split(',')
            .map(|code| Some(Value::from(day_name(code)?)))
            .collect()
    };
    match get("FREQ")? {
        "DAILY" => {
            pattern.insert("type".into(), "daily".into());
        }
        "WEEKLY" => {
            pattern.insert("type".into(), "weekly".into());
            pattern.insert("daysOfWeek".into(), days(get("BYDAY")?)?.into());
            pattern.insert("firstDayOfWeek".into(), day_name(get("WKST")?)?.into());
        }
        frequency @ ("MONTHLY" | "YEARLY") => {
            let yearly = frequency == "YEARLY";
            if yearly {
                pattern.insert("month".into(), get("BYMONTH")?.parse::<i64>().ok()?.into());
            }
            if let Some(day) = get("BYMONTHDAY") {
                let kind = if yearly {
                    "absoluteYearly"
                } else {
                    "absoluteMonthly"
                };
                pattern.insert("type".into(), kind.into());
                pattern.insert("dayOfMonth".into(), day.parse::<i64>().ok()?.into());
            } else {
                let kind = if yearly {
                    "relativeYearly"
                } else {
                    "relativeMonthly"
                };
                pattern.insert("type".into(), kind.into());
                let index = match get("BYSETPOS")? {
                    "1" => "first",
                    "2" => "second",
                    "3" => "third",
                    "4" => "fourth",
                    "-1" => "last",
                    _ => return None,
                };
                pattern.insert("index".into(), index.into());
                pattern.insert("daysOfWeek".into(), days(get("BYDAY")?)?.into());
            }
        }
        _ => return None,
    }
    let mut range = serde_json::Map::new();
    range.insert("startDate".into(), start.date.to_string().into());
    if let When::Timed { timezone, .. } = when {
        range.insert("recurrenceTimeZone".into(), timezone.clone().into());
    }
    match (get("COUNT"), get("UNTIL")) {
        (Some(count), None) => {
            range.insert("type".into(), "numbered".into());
            range.insert(
                "numberOfOccurrences".into(),
                count.parse::<i64>().ok()?.into(),
            );
        }
        (None, Some(last)) => {
            range.insert("type".into(), "endDate".into());
            range.insert("endDate".into(), last.into());
        }
        (None, None) => {
            range.insert("type".into(), "noEnd".into());
        }
        (Some(_), Some(_)) => return None,
    }
    let written = PatternedRecurrence {
        pattern: pattern.into(),
        range: range.into(),
    };
    let Recurrence::Rule { rrule: back, .. } = rules(&written, when, &[])?;
    let [back] = back.as_slice() else {
        return None;
    };
    (canonical(back, &start)? == wanted).then_some(written)
}

/// An RRULE as the values that decide its occurrences, with every default written out (the
/// start's weekday, day and month; WKST Monday; INTERVAL 1), BYDAY sorted, a single relative
/// BYDAY as BYDAY plus BYSETPOS, and UNTIL as the last local date that holds an occurrence.
/// `None` for a part Outlook has no pattern for.
fn canonical(rule: &str, start: &Start) -> Option<std::collections::BTreeMap<String, String>> {
    let mut parts = std::collections::BTreeMap::new();
    for part in rule.split(';') {
        let (key, value) = part.split_once('=')?;
        if parts.insert(key.to_owned(), value.to_owned()).is_some() {
            return None;
        }
    }
    let allowed = [
        "FREQ",
        "INTERVAL",
        "BYDAY",
        "BYMONTHDAY",
        "BYMONTH",
        "BYSETPOS",
        "WKST",
        "COUNT",
        "UNTIL",
    ];
    if parts.keys().any(|key| !allowed.contains(&key.as_str())) {
        return None;
    }
    let frequency = parts.get("FREQ")?.clone();
    parts.entry("INTERVAL".into()).or_insert_with(|| "1".into());
    let wkst = parts.remove("WKST").unwrap_or_else(|| "MO".into());
    let start_day = code(start.date.weekday());
    // `nXX` to `XX` with BYSETPOS `n`.
    if let Some(by_day) = parts.get("BYDAY").cloned()
        && !by_day.contains(',')
        && by_day.len() > 2
    {
        let (nth, day) = by_day.split_at(by_day.len() - 2);
        if parts
            .insert("BYSETPOS".into(), nth.trim_start_matches('+').into())
            .is_some()
        {
            return None;
        }
        parts.insert("BYDAY".into(), day.into());
    }
    if let Some(by_day) = parts.get_mut("BYDAY") {
        let mut days: Vec<Weekday> = by_day.split(',').map(weekday_code).collect::<Option<_>>()?;
        days.sort_by_key(|d| d.to_monday_zero_offset());
        days.dedup();
        *by_day = self::by_day(&days);
    }
    match frequency.as_str() {
        "DAILY" => {}
        "WEEKLY" => {
            parts
                .entry("BYDAY".into())
                .or_insert_with(|| start_day.into());
            parts.insert("WKST".into(), wkst);
        }
        "MONTHLY" | "YEARLY" => {
            if frequency == "YEARLY" {
                parts
                    .entry("BYMONTH".into())
                    .or_insert_with(|| start.date.month().to_string());
            }
            if !parts.contains_key("BYDAY") {
                parts
                    .entry("BYMONTHDAY".into())
                    .or_insert_with(|| start.date.day().to_string());
            }
        }
        _ => return None,
    }
    if let Some(until) = parts.get_mut("UNTIL") {
        *until = start.last_day(until)?.to_string();
    }
    Some(parts)
}

impl Start {
    /// The last local date with an occurrence for an UNTIL value: the UNTIL date, or the day
    /// before when the series' time of day is after UNTIL on that date.
    fn last_day(&self, until: &str) -> Option<Date> {
        let Some(zone) = &self.zone else {
            return until
                .get(..8)
                .and_then(|d| Date::strptime("%Y%m%d", d).ok());
        };
        let at = if until.len() == 8 {
            // A date UNTIL on a timed series: the end of that day, as Outlook writes it.
            let day = Date::strptime("%Y%m%d", until).ok()?;
            day.tomorrow()
                .ok()?
                .to_zoned(zone.clone())
                .ok()?
                .timestamp()
                .checked_sub(1.second())
                .ok()?
        } else {
            jiff::civil::DateTime::strptime("%Y%m%dT%H%M%SZ", until)
                .ok()?
                .to_zoned(TimeZone::UTC)
                .ok()?
                .timestamp()
        };
        let local = at.to_zoned(zone.clone());
        if local.time() >= self.time {
            Some(local.date())
        } else {
            local.date().yesterday().ok()
        }
    }
}

fn weekday_code(code: &str) -> Option<Weekday> {
    Some(match code {
        "MO" => Weekday::Monday,
        "TU" => Weekday::Tuesday,
        "WE" => Weekday::Wednesday,
        "TH" => Weekday::Thursday,
        "FR" => Weekday::Friday,
        "SA" => Weekday::Saturday,
        "SU" => Weekday::Sunday,
        _ => return None,
    })
}

/// Graph's name of the weekday `code` (`MO`).
fn day_name(code: &str) -> Option<&'static str> {
    Some(match weekday_code(code)? {
        Weekday::Monday => "monday",
        Weekday::Tuesday => "tuesday",
        Weekday::Wednesday => "wednesday",
        Weekday::Thursday => "thursday",
        Weekday::Friday => "friday",
        Weekday::Saturday => "saturday",
        Weekday::Sunday => "sunday",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn timed(local: &str, zone: &str) -> When {
        let start = local
            .parse::<jiff::civil::DateTime>()
            .unwrap()
            .to_zoned(TimeZone::get(zone).unwrap())
            .unwrap()
            .timestamp()
            .as_millisecond();
        When::Timed {
            start,
            end: start + 3_600_000,
            timezone: zone.into(),
        }
    }

    fn day(date: &str) -> When {
        let end = date
            .parse::<Date>()
            .unwrap()
            .tomorrow()
            .unwrap()
            .to_string();
        When::AllDay {
            start: date.into(),
            end,
        }
    }

    fn series(pattern: Value, range: Value) -> PatternedRecurrence {
        PatternedRecurrence { pattern, range }
    }

    fn rule(recurrence: &PatternedRecurrence, when: &When) -> Option<String> {
        match rules(recurrence, when, &[])? {
            Recurrence::Rule { rrule, .. } => Some(rrule.join("|")),
        }
    }

    fn no_end(start: &str) -> Value {
        json!({ "type": "noEnd", "startDate": start, "recurrenceTimeZone": "W. Europe Standard Time" })
    }

    #[test]
    fn each_mapped_pattern_gives_its_rrule() {
        let monday = timed("2026-11-16T09:00", "Europe/Berlin");
        let cases = [
            (
                json!({ "type": "daily", "interval": 2 }),
                no_end("2026-11-16"),
                &monday,
                "FREQ=DAILY;INTERVAL=2",
            ),
            (
                json!({ "type": "weekly", "interval": 2, "daysOfWeek": ["wednesday", "monday", "monday"], "firstDayOfWeek": "monday" }),
                json!({ "type": "endDate", "startDate": "2026-11-16", "endDate": "2027-03-31", "recurrenceTimeZone": "W. Europe Standard Time" }),
                &monday,
                // The end of 31 March in Berlin (summer time): 21:59:59 UTC.
                "FREQ=WEEKLY;BYDAY=MO,WE;WKST=MO;INTERVAL=2;UNTIL=20270331T215959Z",
            ),
            (
                json!({ "type": "relativeMonthly", "interval": 1, "daysOfWeek": ["monday"], "index": "third" }),
                json!({ "type": "numbered", "startDate": "2026-11-01", "numberOfOccurrences": 10 }),
                &monday,
                "FREQ=MONTHLY;BYDAY=3MO;COUNT=10",
            ),
            (
                json!({ "type": "relativeMonthly", "daysOfWeek": ["monday", "tuesday", "wednesday", "thursday", "friday"], "index": "first" }),
                no_end("2026-11-03"),
                &timed("2026-12-01T09:00", "Europe/Berlin"),
                "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=1",
            ),
            (
                json!({ "type": "absoluteMonthly", "interval": 3, "dayOfMonth": 16 }),
                no_end("2026-08-17"),
                &monday,
                "FREQ=MONTHLY;BYMONTHDAY=16;INTERVAL=3",
            ),
            (
                json!({ "type": "absoluteYearly", "month": 11, "dayOfMonth": 16 }),
                json!({ "type": "endDate", "startDate": "2026-11-16", "endDate": "2030-11-16" }),
                &day("2026-11-16"),
                "FREQ=YEARLY;BYMONTH=11;BYMONTHDAY=16;UNTIL=20301116",
            ),
            (
                json!({ "type": "relativeYearly", "month": 11, "daysOfWeek": ["friday"], "index": "last" }),
                no_end("2026-01-01"),
                &timed("2026-11-27T17:00", "Europe/Berlin"),
                "FREQ=YEARLY;BYMONTH=11;BYDAY=-1FR",
            ),
            // The first occurrence on or after a range start that is not one of its days.
            (
                json!({ "type": "weekly", "daysOfWeek": ["monday", "wednesday"], "firstDayOfWeek": "monday" }),
                no_end("2026-11-17"),
                &timed("2026-11-18T09:00", "Europe/Berlin"),
                "FREQ=WEEKLY;BYDAY=MO,WE;WKST=MO",
            ),
        ];
        for (pattern, range, when, want) in cases {
            assert_eq!(
                rule(&series(pattern.clone(), range), when).as_deref(),
                Some(want),
                "{pattern}"
            );
        }
    }

    #[test]
    fn what_does_not_map_exactly_is_left_to_the_server() {
        let monday = timed("2026-11-16T09:00", "Europe/Berlin");
        let cases = [
            // Outlook moves day 29-31 and February 29 to the month's last day.
            (
                json!({ "type": "absoluteMonthly", "dayOfMonth": 31 }),
                no_end("2026-11-16"),
                monday.clone(),
            ),
            (
                json!({ "type": "absoluteYearly", "month": 2, "dayOfMonth": 29 }),
                no_end("2028-02-29"),
                day("2028-02-29"),
            ),
            (
                json!({ "type": "absoluteYearly", "month": 4, "dayOfMonth": 31 }),
                no_end("2026-04-01"),
                monday.clone(),
            ),
            (
                json!({ "type": "hourly", "interval": 1 }),
                no_end("2026-11-16"),
                monday.clone(),
            ),
            (
                json!({ "type": "daily", "interval": 0 }),
                no_end("2026-11-16"),
                monday.clone(),
            ),
            (
                json!({ "type": "daily", "interval": 1000 }),
                no_end("2026-11-16"),
                monday.clone(),
            ),
            (
                json!({ "type": "weekly", "daysOfWeek": [] }),
                no_end("2026-11-16"),
                monday.clone(),
            ),
            (
                json!({ "type": "weekly", "daysOfWeek": ["someday"] }),
                no_end("2026-11-16"),
                monday.clone(),
            ),
            // The start is not an occurrence of the pattern.
            (
                json!({ "type": "weekly", "daysOfWeek": ["tuesday"] }),
                no_end("2026-11-16"),
                monday.clone(),
            ),
            (
                json!({ "type": "daily", "interval": 3 }),
                no_end("2026-11-15"),
                monday.clone(),
            ),
            (
                json!({ "type": "weekly", "interval": 2, "daysOfWeek": ["monday"] }),
                no_end("2026-11-09"),
                monday.clone(),
            ),
            (
                json!({ "type": "daily" }),
                no_end("2026-11-17"),
                monday.clone(),
            ),
            // An occurrence, but not the first on or after the range's start: the Monday and
            // the first weekday of November come before it.
            (
                json!({ "type": "weekly", "daysOfWeek": ["monday", "wednesday"], "firstDayOfWeek": "monday" }),
                no_end("2026-11-16"),
                timed("2026-11-18T09:00", "Europe/Berlin"),
            ),
            (
                json!({ "type": "relativeMonthly", "daysOfWeek": ["monday", "tuesday", "wednesday", "thursday", "friday"], "index": "first" }),
                no_end("2026-11-02"),
                timed("2026-12-01T09:00", "Europe/Berlin"),
            ),
            (
                json!({ "type": "absoluteMonthly", "interval": 3, "dayOfMonth": 16 }),
                no_end("2026-08-16"),
                monday.clone(),
            ),
            // Too far after the range's start to walk.
            (
                json!({ "type": "absoluteYearly", "month": 11, "dayOfMonth": 16 }),
                json!({ "type": "noEnd", "startDate": "2024-11-17" }),
                day("2026-11-16"),
            ),
            // Another range zone, a custom zone, an unknown range.
            (
                json!({ "type": "daily" }),
                json!({ "type": "noEnd", "startDate": "2026-11-16", "recurrenceTimeZone": "Eastern Standard Time" }),
                monday.clone(),
            ),
            (
                json!({ "type": "daily" }),
                json!({ "type": "noEnd", "startDate": "2026-11-16", "recurrenceTimeZone": "tzone://Microsoft/Custom" }),
                monday.clone(),
            ),
            (
                json!({ "type": "daily" }),
                json!({ "type": "someday", "startDate": "2026-11-16" }),
                monday.clone(),
            ),
            (
                json!({ "type": "daily" }),
                json!({ "type": "numbered", "startDate": "2026-11-16", "numberOfOccurrences": 0 }),
                monday.clone(),
            ),
            (
                json!({ "type": "daily" }),
                json!({ "type": "endDate", "startDate": "2026-11-16", "endDate": "2026-11-15" }),
                monday.clone(),
            ),
        ];
        for (pattern, range, when) in cases {
            assert_eq!(
                rule(&series(pattern.clone(), range.clone()), &when),
                None,
                "{pattern} {range}"
            );
        }
        let custom = When::Timed {
            start: 0,
            end: 1,
            timezone: "Not/AZone".into(),
        };
        assert_eq!(
            rule(
                &series(json!({ "type": "daily" }), no_end("1970-01-01")),
                &custom
            ),
            None
        );
    }

    #[test]
    fn cancelled_occurrences_are_exdates_at_the_series_time() {
        let recurrence = series(json!({ "type": "daily" }), no_end("2026-03-27"));
        let start = timed("2026-03-27T09:00", "Europe/Berlin");
        let cancelled = [
            "OID.AAMkAD1=.2026-03-27".to_owned(),
            // After the change to summer time: 07:00 UTC.
            "OID.AAMkAD1=.2026-03-30".to_owned(),
        ];
        let Recurrence::Rule { exdate, .. } = rules(&recurrence, &start, &cancelled).unwrap();
        assert_eq!(exdate, ["20260327T080000Z", "20260330T070000Z"]);
        let Recurrence::Rule { exdate, .. } =
            rules(&recurrence, &day("2026-03-27"), &cancelled).unwrap();
        assert_eq!(exdate, ["20260327", "20260330"]);
        let bad = ["OID.AAMkAD1=.yesterday".to_owned()];
        assert!(rules(&recurrence, &start, &bad).is_none());
    }

    #[test]
    fn a_recurrence_id_is_utc_or_the_all_day_date() {
        assert_eq!(
            recurrence_id("2026-11-20T08:00:00.0000000Z", false, None).as_deref(),
            Some("20261120T080000Z")
        );
        assert_eq!(
            recurrence_id("2026-11-20T00:00:00Z", true, Some("America/New_York")).as_deref(),
            Some("20261120")
        );
        // Berlin's midnight written in UTC.
        assert_eq!(
            recurrence_id("2026-11-19T23:00:00Z", true, Some("Europe/Berlin")).as_deref(),
            Some("20261120")
        );
        assert_eq!(recurrence_id("not a time", false, None), None);
    }

    /// Fuzz-style: patterns and ranges with odd values never panic, and what maps is one rule.
    #[test]
    fn untrusted_patterns_never_panic() {
        let odd = [
            Value::Null,
            json!(true),
            json!(-1),
            json!(0),
            json!(i64::MAX),
            json!(1e308),
            json!(""),
            json!("last"),
            json!("monday"),
            json!("9999-12-31"),
            json!("-009999-01-01"),
            json!("\u{0}\u{202e}"),
            json!([]),
            json!(["friday", 7]),
            json!({}),
        ];
        let keys = [
            "type",
            "interval",
            "month",
            "dayOfMonth",
            "daysOfWeek",
            "firstDayOfWeek",
            "index",
            "startDate",
            "endDate",
            "numberOfOccurrences",
            "recurrenceTimeZone",
        ];
        let types = [
            "daily",
            "weekly",
            "absoluteMonthly",
            "relativeMonthly",
            "absoluteYearly",
            "relativeYearly",
        ];
        let ranges = ["noEnd", "endDate", "numbered"];
        let whens = [
            timed("2026-11-16T09:00", "Europe/Berlin"),
            day("2026-11-16"),
            When::Timed {
                start: i64::MAX,
                end: i64::MAX,
                timezone: "UTC".into(),
            },
            When::AllDay {
                start: "x".into(),
                end: "y".into(),
            },
        ];
        let mut state: u64 = 0x2545_f491_4f6c_dd1d;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as usize
        };
        let mut mapped = 0;
        for _ in 0..20_000 {
            let mut pattern = json!({
                "type": types[next() % types.len()], "interval": 1 + next() % 3,
                "month": 11, "dayOfMonth": 16, "daysOfWeek": ["monday"],
                "firstDayOfWeek": "sunday", "index": "third"
            });
            let mut range = json!({
                "type": ranges[next() % ranges.len()], "startDate": "2026-11-01",
                "endDate": "2027-11-01", "numberOfOccurrences": 5
            });
            for _ in 0..next() % 4 {
                let target = if next() % 2 == 0 {
                    &mut pattern
                } else {
                    &mut range
                };
                target[keys[next() % keys.len()]] = odd[next() % odd.len()].clone();
            }
            let cancelled = vec![format!(
                "OID.x.{}",
                ["2026-11-23", "", "2026-13-01"][next() % 3]
            )];
            let when = &whens[next() % whens.len()];
            if let Some(Recurrence::Rule { rrule, .. }) =
                rules(&series(pattern, range), when, &cancelled)
            {
                assert_eq!(rrule.len(), 1);
                assert!(!rrule[0].contains(['\r', '\n', ':']));
                mapped += 1;
            }
        }
        assert!(mapped > 100, "{mapped}");
    }

    fn one(rule: &str) -> Recurrence {
        Recurrence::Rule {
            rrule: vec![rule.into()],
            rdate: vec![],
            exdate: vec![],
        }
    }

    /// Each rule the composer writes goes to Graph as a pattern that reads back as the same
    /// rule, in both time domains.
    #[test]
    fn a_rule_goes_out_as_a_pattern_that_reads_back_the_same() {
        // Monday 2026-11-16 09:00 in Berlin.
        let monday = timed("2026-11-16T09:00", "Europe/Berlin");
        for (rule, kind) in [
            ("FREQ=DAILY", "daily"),
            ("FREQ=DAILY;INTERVAL=3;COUNT=10", "daily"),
            ("FREQ=WEEKLY", "weekly"),
            ("FREQ=WEEKLY;BYDAY=MO,WE,FR;WKST=SU", "weekly"),
            (
                "FREQ=WEEKLY;INTERVAL=2;BYDAY=WE,MO;UNTIL=20261231T225959Z",
                "weekly",
            ),
            ("FREQ=MONTHLY", "absoluteMonthly"),
            ("FREQ=MONTHLY;BYMONTHDAY=16;COUNT=5", "absoluteMonthly"),
            ("FREQ=MONTHLY;BYDAY=3MO", "relativeMonthly"),
            ("FREQ=YEARLY", "absoluteYearly"),
            ("FREQ=YEARLY;BYMONTH=11;BYDAY=3MO", "relativeYearly"),
        ] {
            let pattern = pattern(&one(rule), &monday).unwrap_or_else(|| panic!("{rule}"));
            assert_eq!(pattern.pattern["type"], kind, "{rule}");
            assert_eq!(pattern.range["startDate"], "2026-11-16", "{rule}");
            assert_eq!(
                pattern.range["recurrenceTimeZone"], "Europe/Berlin",
                "{rule}"
            );
            let start = Start::of(&monday).unwrap();
            let back = match rules(&pattern, &monday, &[]).unwrap() {
                Recurrence::Rule { rrule, .. } => rrule[0].clone(),
            };
            assert_eq!(canonical(&back, &start), canonical(rule, &start), "{rule}");
        }
        // UNTIL: the last day with an occurrence, also when UNTIL is before the time of day.
        let until = pattern(&one("FREQ=DAILY;UNTIL=20261120T070000Z"), &monday).unwrap();
        assert_eq!(until.range["type"], "endDate");
        assert_eq!(until.range["endDate"], "2026-11-19");
        let day = pattern(&one("FREQ=WEEKLY;BYDAY=FR;COUNT=3"), &day("2026-11-20")).unwrap();
        assert_eq!(day.range.get("recurrenceTimeZone"), None);
        assert_eq!(day.range["numberOfOccurrences"], 3);
    }

    /// A rule Outlook cannot hold exactly is never written as a pattern that means less.
    #[test]
    fn a_rule_outlook_cannot_hold_is_refused() {
        let monday = timed("2026-11-16T09:00", "Europe/Berlin");
        for rule in [
            "FREQ=HOURLY",
            "FREQ=DAILY;BYDAY=MO,TU",
            "FREQ=WEEKLY;BYDAY=TU",
            "FREQ=MONTHLY;BYMONTHDAY=31",
            "FREQ=MONTHLY;BYMONTH=1",
            "FREQ=MONTHLY;BYDAY=MO,TU",
            "FREQ=MONTHLY;BYDAY=1MO,3MO",
            "FREQ=WEEKLY;BYDAY=1MO",
            "FREQ=DAILY;COUNT=2;UNTIL=20261231T000000Z",
            "FREQ=DAILY;BYHOUR=9",
            "FREQ=DAILY;INTERVAL=1000",
            "FREQ=DAILY;FREQ=WEEKLY",
            "FREQ=DAILY;COUNT=x",
            "",
            "garbage",
        ] {
            assert!(pattern(&one(rule), &monday).is_none(), "{rule}");
        }
        let two = Recurrence::Rule {
            rrule: vec!["FREQ=DAILY".into(), "FREQ=WEEKLY".into()],
            rdate: vec![],
            exdate: vec![],
        };
        assert!(pattern(&two, &monday).is_none());
        let rdate = Recurrence::Rule {
            rrule: vec!["FREQ=DAILY".into()],
            rdate: vec!["20261201T080000Z".into()],
            exdate: vec![],
        };
        assert!(pattern(&rdate, &monday).is_none());
    }
}
