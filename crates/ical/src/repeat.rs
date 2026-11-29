//! The event composer's repeat form as an RRULE value, for every provider (ADR 0016 D5:
//! `RepeatRule.draft` becomes an RRULE built here). A timed series repeats in its named zone;
//! a whole-day series by date. Provider limits (Google's 730 occurrences) stay with the
//! provider.

use hyperbox_core::contract::calendar::When;
use hyperbox_core::contract::{Error, Result};
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::Deserialize;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "UPPERCASE")]
enum Frequency {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

/// The composer's form, as JSON.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Draft {
    frequency: Frequency,
    interval: u16,
    /// ISO weekdays, Monday 1 to Sunday 7.
    #[serde(default)]
    weekdays: BTreeSet<i8>,
    /// A monthly series on the n-th weekday of the start (1 to 5, or -1 for the last).
    ordinal: Option<i8>,
    count: Option<u16>,
    /// The last date, inclusive, as `YYYY-MM-DD`.
    until: Option<String>,
}

const DAYS: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];

fn invalid(message: &str) -> Error {
    Error::Invalid(message.into())
}

/// The RRULE value (without `RRULE:`) of the composer's `draft` for a series that starts at
/// `when`. The start's own weekday and date must be part of the pattern.
pub fn rule(draft: &str, when: &When) -> Result<String> {
    let draft: Draft =
        serde_json::from_str(draft).map_err(|_| invalid("Choose a valid repeat schedule."))?;
    let (first, zone) = match when {
        When::Timed {
            start, timezone, ..
        } => {
            let zone = TimeZone::get(timezone)
                .ok()
                .filter(|zone| zone.iana_name().is_some())
                .ok_or_else(|| invalid("Choose a named time zone for this series."))?;
            let instant = Timestamp::from_millisecond(*start)
                .map_err(|_| invalid("Invalid series start."))?;
            (instant.to_zoned(zone.clone()).date(), Some(zone))
        }
        When::AllDay { start, .. } => (
            start
                .parse::<Date>()
                .map_err(|_| invalid("Invalid series start."))?,
            None,
        ),
    };
    let weekday = first.weekday().to_monday_one_offset();
    if !(1..=999).contains(&draft.interval)
        || draft.count == Some(0)
        || (draft.count.is_some() && draft.until.is_some())
    {
        return Err(invalid("Choose a positive repeat interval and one ending."));
    }
    if !draft.weekdays.is_empty()
        && (draft.frequency != Frequency::Weekly
            || !draft.weekdays.contains(&weekday)
            || draft.weekdays.iter().any(|day| !(1..=7).contains(day)))
    {
        return Err(invalid(
            "Include the event’s starting weekday in its weekly schedule.",
        ));
    }
    if let Some(ordinal) = draft.ordinal {
        let nth = 1 + (first.day() - 1) / 7;
        let last = first.day() + 7 > first.days_in_month();
        if draft.frequency != Frequency::Monthly || !(ordinal == nth || (ordinal == -1 && last)) {
            return Err(invalid(
                "Choose a monthly pattern that includes the event date.",
            ));
        }
    }
    let until = draft
        .until
        .as_deref()
        .map(|text| {
            text.parse::<Date>()
                .map_err(|_| invalid("Choose a valid series end date."))
        })
        .transpose()?;
    if until.is_some_and(|end| end < first) {
        return Err(invalid("End the series on or after its first date."));
    }
    let freq = match draft.frequency {
        Frequency::Daily => "DAILY",
        Frequency::Weekly => "WEEKLY",
        Frequency::Monthly => "MONTHLY",
        Frequency::Yearly => "YEARLY",
    };
    let mut parts = vec![format!("FREQ={freq}")];
    if draft.interval != 1 {
        parts.push(format!("INTERVAL={}", draft.interval));
    }
    if !draft.weekdays.is_empty() {
        let days: Vec<_> = draft
            .weekdays
            .iter()
            .map(|day| DAYS[(*day - 1) as usize])
            .collect();
        parts.push(format!("BYDAY={}", days.join(",")));
    }
    if let Some(ordinal) = draft.ordinal {
        parts.push(format!("BYDAY={ordinal}{}", DAYS[(weekday - 1) as usize]));
    }
    if let Some(count) = draft.count {
        parts.push(format!("COUNT={count}"));
    }
    // RFC 5545: UNTIL is a date for a date series, and UTC for a series in a zone: the end of
    // the last day there.
    match (until, zone) {
        (Some(end), Some(zone)) => {
            let end = end
                .to_zoned(zone)
                .and_then(|day| day.end_of_day())
                .map_err(|_| invalid("Series end date is out of range."))?;
            parts.push(format!(
                "UNTIL={}",
                end.timestamp().strftime("%Y%m%dT%H%M%SZ")
            ));
        }
        (Some(end), None) => parts.push(format!("UNTIL={}", end.strftime("%Y%m%d"))),
        (None, _) => {}
    }
    Ok(parts.join(";"))
}

#[cfg(test)]
mod tests {
    use super::rule;
    use crate::{Event, Recurrence, expand};
    use hyperbox_core::contract::calendar::{CalendarRange, When};
    use jiff::Timestamp;
    use serde_json::json;

    fn time(iso: &str) -> i64 {
        iso.parse::<Timestamp>().unwrap().as_millisecond()
    }

    fn timed(start: &str, zone: &str) -> When {
        When::Timed {
            start: time(start),
            end: time(start) + 3_600_000,
            timezone: zone.into(),
        }
    }

    /// The starts a series with `rrule` makes in 2026 and 2027.
    fn starts(when: &When, rrule: &str) -> Vec<When> {
        let mut event = Event::new("r@example.com", when.clone());
        event.recurrence = Some(Recurrence {
            rrule: vec![rrule.into()],
            ..Recurrence::default()
        });
        let range = CalendarRange {
            start_ms: time("2026-01-01T00:00:00Z"),
            end_ms: time("2028-01-01T00:00:00Z"),
            start_date: "2026-01-01".into(),
            end_date: "2028-01-01".into(),
        };
        let expansion = expand(&event, &[], &range);
        assert_eq!(expansion.refused, None);
        expansion.occurrences.into_iter().map(|o| o.when).collect()
    }

    fn start(when: &When) -> i64 {
        match when {
            When::Timed { start, .. } => *start,
            When::AllDay { .. } => unreachable!(),
        }
    }

    #[test]
    fn a_weekly_rule_keeps_its_wall_clock_through_dst_and_ends_on_its_local_date() {
        let when = timed("2026-03-06T14:30:00Z", "America/New_York");
        let draft =
            json!({"frequency":"WEEKLY","interval":1,"weekdays":[1,5],"until":"2026-03-09"});
        let text = rule(&draft.to_string(), &when).unwrap();
        assert_eq!(text, "FREQ=WEEKLY;BYDAY=MO,FR;UNTIL=20260310T035959Z");
        let made: Vec<i64> = starts(&when, &text).iter().map(start).collect();
        assert_eq!(
            made,
            [time("2026-03-06T14:30:00Z"), time("2026-03-09T13:30:00Z")]
        );
    }

    #[test]
    fn a_monthly_rule_skips_missing_dates_and_supports_the_last_weekday() {
        let when = timed("2026-01-31T10:00:00Z", "UTC");
        for (ordinal, second) in [
            (None, "2026-03-31T10:00:00Z"),
            (Some(-1), "2026-02-28T10:00:00Z"),
        ] {
            let draft = json!({"frequency":"MONTHLY","interval":1,"ordinal":ordinal,"count":2});
            let text = rule(&draft.to_string(), &when).unwrap();
            let made: Vec<i64> = starts(&when, &text).iter().map(start).collect();
            assert_eq!(made, [time("2026-01-31T10:00:00Z"), time(second)], "{text}");
        }
        for (freq, second) in [
            ("DAILY", "2026-02-02T10:00:00Z"),
            ("YEARLY", "2028-01-31T10:00:00Z"),
        ] {
            let draft = json!({"frequency":freq,"interval":2,"count":2});
            let text = rule(&draft.to_string(), &when).unwrap();
            assert_eq!(text, format!("FREQ={freq};INTERVAL=2;COUNT=2"));
            if freq == "DAILY" {
                let made: Vec<i64> = starts(&when, &text).iter().map(start).collect();
                assert_eq!(made, [time("2026-01-31T10:00:00Z"), time(second)]);
            }
        }
    }

    #[test]
    fn a_whole_day_series_ends_on_a_date() {
        let when = When::AllDay {
            start: "2026-12-24".into(),
            end: "2026-12-25".into(),
        };
        let draft = json!({"frequency":"DAILY","interval":1,"until":"2026-12-26"});
        let text = rule(&draft.to_string(), &when).unwrap();
        assert_eq!(text, "FREQ=DAILY;UNTIL=20261226");
        assert_eq!(starts(&when, &text).len(), 3);
    }

    #[test]
    fn ambiguous_limits_a_pattern_without_the_start_and_a_bad_zone_are_refused() {
        let when = timed("2026-03-06T14:30:00Z", "America/New_York");
        for draft in [
            json!({"frequency":"WEEKLY","interval":0}),
            json!({"frequency":"DAILY","interval":1,"count":0}),
            json!({"frequency":"DAILY","interval":1,"until":"2026-03-05"}),
            json!({"frequency":"DAILY","interval":1,"until":"2026-03-06","count":3}),
            json!({"frequency":"WEEKLY","interval":1,"weekdays":[1,2]}),
            json!({"frequency":"MONTHLY","interval":1,"ordinal":2}),
            json!({"frequency":"HOURLY","interval":2}),
            json!({"frequency":"DAILY","interval":1,"byday":"MO"}),
        ] {
            assert!(rule(&draft.to_string(), &when).is_err(), "{draft}");
        }
        let draft = r#"{"frequency":"DAILY","interval":1}"#;
        assert!(rule(draft, &timed("2026-03-06T14:30:00Z", "Bad/Zone")).is_err());
        assert!(rule(draft, &timed("2026-03-06T14:30:00Z", "+05:00")).is_err());
        assert!(rule("not json", &when).is_err());
    }
}
