//! [`FakeGraph`](crate::graph::FakeGraph)'s own expansion of a series master into the
//! occurrences Graph gives in `calendarView`: Microsoft's `patternedRecurrence` rules as the
//! Graph docs state them (recurrencePattern, recurrenceRange), walked day by day. It is written
//! apart from `hyperbox-ical` and the RRULE converter, so a parity test that compares the two
//! checks the conversion, not one code against itself.
//!
//! - The interval counts from the range's `startDate`: days, weeks (from the week that holds
//!   it, weeks starting on `firstDayOfWeek`), months or years.
//! - `relative*`: the `index`th of the days in `daysOfWeek` in the month (`last`: the last).
//! - `absolute*` with a day the month does not have: no occurrence that month (the fake's
//!   choice; the source leaves such series to the server's instances, so the parity test does
//!   not depend on it).
//! - An occurrence is the series' local time of day on its date in the start's zone; a time in
//!   a daylight saving gap is the instant after the gap. It lasts as long as the master.
//! - `cancelledOccurrences` (`OID.{master}.{date}`) are left out.

use jiff::civil::{Date, DateTime, Weekday};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use serde_json::{Value, json};

/// The Windows zone names the fake knows, apart from `hyperbox-ical`'s table.
pub fn zone(name: &str) -> Option<&'static str> {
    Some(match name {
        "UTC" => "UTC",
        "W. Europe Standard Time" => "Europe/Berlin",
        "GMT Standard Time" => "Europe/London",
        "Eastern Standard Time" => "America/New_York",
        "Pacific Standard Time" => "America/Los_Angeles",
        "Tokyo Standard Time" => "Asia/Tokyo",
        _ => return None,
    })
}

/// The zone of a timed series: a Windows name the fake knows, or an IANA name (P-20d: Hyperbox
/// writes IANA names).
pub fn series_zone(master: &Value) -> Option<TimeZone> {
    let name = master["originalStartTimeZone"].as_str()?;
    zone(name)
        .map_or_else(|| TimeZone::get(name), TimeZone::get)
        .ok()
}

/// The occurrences of `master` up to the day before `horizon`, as Graph gives them: id
/// `{master}-{YYYYMMDD}` (the local date), `type: occurrence`, `seriesMasterId`, `originalStart`
/// in UTC, and the master's other fields.
pub fn occurrences(master: &Value, horizon: Date) -> Vec<Value> {
    let id = master["id"].as_str().expect("a master id");
    let pattern = &master["recurrence"]["pattern"];
    let range = &master["recurrence"]["range"];
    let all_day = master["isAllDay"] == true;
    let utc = |key: &str| -> Timestamp {
        let at: DateTime = master[key]["dateTime"].as_str().unwrap()[..19]
            .parse()
            .unwrap();
        at.to_zoned(TimeZone::UTC).unwrap().timestamp()
    };
    let (start, end) = (utc("start"), utc("end"));
    let zone = if all_day {
        TimeZone::UTC
    } else {
        series_zone(master).expect("a zone the fake knows")
    };
    let time = start.to_zoned(zone.clone()).time();
    let first = date(&range["startDate"]);
    let last = match range["type"].as_str() {
        Some("endDate") => Some(date(&range["endDate"])),
        _ => None,
    };
    let count = match range["type"].as_str() {
        Some("numbered") => range["numberOfOccurrences"].as_u64(),
        _ => None,
    };
    let cancelled: Vec<Date> = master["cancelledOccurrences"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|o| o.as_str()?.rsplit_once('.')?.1.parse().ok())
        .collect();
    let mut out = Vec::new();
    let mut made = 0;
    for day in first.series(1.day()).take_while(|d| *d < horizon) {
        if last.is_some_and(|last| day > last) || count.is_some_and(|n| made >= n) {
            break;
        }
        if !on(pattern, first, day) {
            continue;
        }
        made += 1;
        if cancelled.contains(&day) {
            continue;
        }
        let (from, to, original) = if all_day {
            let days = end.duration_since(start).as_secs() / 86_400;
            let to = day.checked_add(days.days()).unwrap();
            (
                format!("{day}T00:00:00.0000000"),
                format!("{to}T00:00:00.0000000"),
                format!("{day}T00:00:00Z"),
            )
        } else {
            let at = day
                .to_datetime(time)
                .to_zoned(zone.clone())
                .unwrap()
                .timestamp();
            let until = at.checked_add(end.duration_since(start)).unwrap();
            let utc = |t: Timestamp| t.strftime("%Y-%m-%dT%H:%M:%S").to_string();
            (
                format!("{}.0000000", utc(at)),
                format!("{}.0000000", utc(until)),
                format!("{}Z", utc(at)),
            )
        };
        let mut occurrence = master.clone();
        let fields = occurrence.as_object_mut().unwrap();
        for key in ["recurrence", "cancelledOccurrences", "exceptionOccurrences"] {
            fields.remove(key);
        }
        fields.insert(
            "id".into(),
            format!("{id}-{}", day.strftime("%Y%m%d")).into(),
        );
        fields.insert("type".into(), "occurrence".into());
        fields.insert("seriesMasterId".into(), id.into());
        fields.insert("originalStart".into(), original.into());
        fields.insert(
            "start".into(),
            json!({ "dateTime": from, "timeZone": "UTC" }),
        );
        fields.insert("end".into(), json!({ "dateTime": to, "timeZone": "UTC" }));
        out.push(occurrence);
    }
    out
}

fn date(value: &Value) -> Date {
    value.as_str().expect("a date")[..10].parse().unwrap()
}

fn weekday(name: &str) -> Weekday {
    match name {
        "sunday" => Weekday::Sunday,
        "monday" => Weekday::Monday,
        "tuesday" => Weekday::Tuesday,
        "wednesday" => Weekday::Wednesday,
        "thursday" => Weekday::Thursday,
        "friday" => Weekday::Friday,
        "saturday" => Weekday::Saturday,
        other => panic!("not a day: {other}"),
    }
}

/// Whether the pattern has an occurrence on `day`, for a range that starts on `first`.
fn on(pattern: &Value, first: Date, day: Date) -> bool {
    let interval = pattern["interval"].as_i64().unwrap_or(1);
    let days: Vec<Weekday> = pattern["daysOfWeek"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|d| weekday(d.as_str().unwrap()))
        .collect();
    let months = i64::from(day.year() - first.year()) * 12 + i64::from(day.month() - first.month());
    let years = i64::from(day.year() - first.year());
    let month = pattern["month"].as_i64().unwrap_or(0);
    let day_of_month = pattern["dayOfMonth"].as_i64().unwrap_or(0);
    let nth = || {
        let matching: Vec<Date> = (1..=day.days_in_month())
            .map(|n| day.with().day(n).build().unwrap())
            .filter(|d| days.contains(&d.weekday()))
            .collect();
        let pick = match pattern["index"].as_str().unwrap_or("first") {
            "first" => matching.first(),
            "second" => matching.get(1),
            "third" => matching.get(2),
            "fourth" => matching.get(3),
            "last" => matching.last(),
            other => panic!("not an index: {other}"),
        };
        pick == Some(&day)
    };
    match pattern["type"].as_str().unwrap() {
        "daily" => i64::from((day - first).get_days()) % interval == 0,
        "weekly" => {
            let first_day = weekday(pattern["firstDayOfWeek"].as_str().unwrap_or("sunday"));
            let week = |d: Date| {
                let back = (d.weekday().to_sunday_zero_offset()
                    - first_day.to_sunday_zero_offset())
                .rem_euclid(7);
                d.checked_sub(i64::from(back).days()).unwrap()
            };
            let weeks = i64::from((week(day) - week(first)).get_days()) / 7;
            days.contains(&day.weekday()) && weeks % interval == 0
        }
        "absoluteMonthly" => i64::from(day.day()) == day_of_month && months % interval == 0,
        "relativeMonthly" => months % interval == 0 && nth(),
        "absoluteYearly" => {
            i64::from(day.month()) == month
                && i64::from(day.day()) == day_of_month
                && years % interval == 0
        }
        "relativeYearly" => i64::from(day.month()) == month && years % interval == 0 && nth(),
        other => panic!("not a pattern the fake knows: {other}"),
    }
}
