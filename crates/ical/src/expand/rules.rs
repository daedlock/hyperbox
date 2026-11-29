//! RRULE expansion behind [`Rules`], so that calcard's own expander can replace the `rrule`
//! crate (no release for 19 months, ADR 0016 risks) without a change elsewhere.

use super::ExpandError;
use chrono::{NaiveDateTime, TimeZone};

pub(crate) trait Rules {
    /// The wall-clock starts that one RRULE value makes from `start` in `[from, to)`,
    /// ascending, at most `limit`. All times are wall-clock times of the series' zone (a date
    /// series runs at midnight); an UNTIL in `rule` is a wall-clock time written with `Z`.
    /// `start` itself is not added when the rule does not make it. The walk's work is taken
    /// from `budget`; a walk that needs more is refused and takes nothing.
    fn starts(
        &self,
        rule: &str,
        start: NaiveDateTime,
        from: NaiveDateTime,
        to: NaiveDateTime,
        limit: u16,
        budget: &mut i64,
    ) -> Result<Vec<NaiveDateTime>, ExpandError>;
}

pub(crate) struct RruleCrate;

/// The shortest effective period (FREQ × INTERVAL) that Hyperbox expands.
const MIN_PERIOD: i64 = 3_600;
/// The candidates the `rrule` iterator may test for one series (all its rules) on the walks
/// from DTSTART to the window: about 45 ms in a debug build at the limit. A yearly rule from
/// 1604 (Apple's birthdays without a year) is 156,000, a daily one from 1900 is 47,000.
pub(crate) const MAX_WORK: i64 = 500_000;

impl Rules for RruleCrate {
    fn starts(
        &self,
        rule: &str,
        start: NaiveDateTime,
        from: NaiveDateTime,
        to: NaiveDateTime,
        limit: u16,
        budget: &mut i64,
    ) -> Result<Vec<NaiveDateTime>, ExpandError> {
        if rule.contains(['\r', '\n', ':']) {
            return Err(ExpandError::Invalid);
        }
        // Wall-clock times have no zone: UTC is the frame in which none of them is skipped.
        let text = format!("DTSTART:{}Z\nRRULE:{rule}", start.format("%Y%m%dT%H%M%S"));
        let set: rrule::RRuleSet = text.parse().map_err(|_| ExpandError::Invalid)?;
        let parsed = set.get_rrule().first().ok_or(ExpandError::Invalid)?;
        let work = work(parsed, start, to)?;
        if work > *budget {
            return Err(ExpandError::Unsupported);
        }
        *budget -= work;
        let utc = |time: NaiveDateTime| rrule::Tz::UTC.from_utc_datetime(&time);
        let result = set.after(utc(from)).before(utc(to)).all(limit);
        Ok(result
            .dates
            .into_iter()
            .map(|time| time.naive_utc())
            .filter(|time| *time >= from && *time < to)
            .collect())
    }
}

/// An upper bound of the candidates the iterator tests from `start` to `to`: the periods it
/// walks, times the days in a period, times the times of day the BY lists make. The iterator
/// walks every period from DTSTART, also the ones before the window.
fn work(rule: &rrule::RRule, start: NaiveDateTime, to: NaiveDateTime) -> Result<i64, ExpandError> {
    use rrule::Frequency::*;
    let lists = |sizes: &[usize]| sizes.iter().map(|n| (*n).max(1) as i64).product::<i64>();
    let (seconds, days, times) = match rule.get_freq() {
        Yearly | Monthly | Weekly | Daily => {
            let times = lists(&[
                rule.get_by_hour().len(),
                rule.get_by_minute().len(),
                rule.get_by_second().len(),
            ]);
            match rule.get_freq() {
                Yearly => (365 * 86_400, 366, times),
                Monthly => (28 * 86_400, 31, times),
                Weekly => (7 * 86_400, 7, times),
                _ => (86_400, 1, times),
            }
        }
        Hourly => (
            3_600,
            1,
            lists(&[rule.get_by_minute().len(), rule.get_by_second().len()]),
        ),
        Minutely => (60, 1, lists(&[rule.get_by_second().len()])),
        Secondly => (1, 1, 1),
    };
    let period = seconds * i64::from(rule.get_interval().max(1));
    if period < MIN_PERIOD {
        return Err(ExpandError::Unsupported);
    }
    let periods = (to - start).num_seconds().max(0) / period + 1;
    Ok(periods.saturating_mul(days).saturating_mul(times))
}
