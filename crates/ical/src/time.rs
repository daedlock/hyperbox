//! Date and time values: iCalendar property values to instants, and the normalized keys that
//! RECURRENCE-ID, RDATE and EXDATE share (`YYYYMMDD` for a date, `YYYYMMDDTHHMMSSZ` for a time).
//!
//! Offsets come from the system zoneinfo through jiff, the one time zone database of the app
//! (CTO, 2026-11-18). chrono holds civil dates and times only.

use calcard::common::PartialDateTime;
use calcard::icalendar::{
    ICalendarEntry, ICalendarParameterName, ICalendarParameterValue, ICalendarPeriod,
    ICalendarValue, ICalendarValueType,
};
use chrono::{DateTime, Datelike, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use jiff::Timestamp;
use jiff::tz::TimeZone;

/// One DATE or DATE-TIME value as a property wrote it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Stamp {
    Date(NaiveDate),
    /// A time with `Z` or a numeric offset, as UTC.
    Utc(NaiveDateTime),
    /// A local time with its TZID, or a floating time (`None`).
    Local(NaiveDateTime, Option<String>),
}

/// A resolved key: a calendar date, or an instant in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Key {
    Date(NaiveDate),
    Instant(i64),
}

impl Key {
    pub(crate) fn parse(text: &str) -> Option<Self> {
        if let Some(time) = text.strip_suffix('Z') {
            let time = NaiveDateTime::parse_from_str(time, "%Y%m%dT%H%M%S").ok()?;
            Some(Self::Instant(time.and_utc().timestamp_millis()))
        } else {
            NaiveDate::parse_from_str(text, "%Y%m%d")
                .ok()
                .map(Self::Date)
        }
    }
}

impl std::fmt::Display for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Date(date) => write!(f, "{}", date.format("%Y%m%d")),
            Self::Instant(ms) => match DateTime::from_timestamp_millis(*ms) {
                Some(time) => write!(f, "{}", time.format("%Y%m%dT%H%M%SZ")),
                None => Err(std::fmt::Error),
            },
        }
    }
}

pub(crate) fn zone(name: &str) -> Option<TimeZone> {
    TimeZone::get(name).ok()
}

/// A wall-clock time in `tz` as milliseconds. RFC 5545 3.3.5: a time in a gap uses the offset
/// before the gap, a repeated time is its first occurrence; that is jiff's `compatible`.
pub(crate) fn resolve(local: NaiveDateTime, tz: &TimeZone) -> Option<i64> {
    let civil = jiff::civil::DateTime::new(
        i16::try_from(local.year()).ok()?,
        local.month() as i8,
        local.day() as i8,
        local.hour() as i8,
        local.minute() as i8,
        local.second() as i8,
        0,
    )
    .ok()?;
    let instant = tz.to_ambiguous_timestamp(civil).compatible().ok()?;
    Some(instant.as_millisecond())
}

/// The wall-clock time in `tz` at an instant.
pub(crate) fn wall(ms: i64, tz: &TimeZone) -> Option<NaiveDateTime> {
    let civil = tz.to_datetime(Timestamp::from_millisecond(ms).ok()?);
    NaiveDate::from_ymd_opt(
        i32::from(civil.year()),
        civil.month() as u32,
        civil.day() as u32,
    )?
    .and_hms_opt(
        civil.hour() as u32,
        civil.minute() as u32,
        civil.second() as u32,
    )
}

/// The UTC offset of `tz` at an instant, in seconds.
pub(crate) fn offset(tz: &TimeZone, utc: NaiveDateTime) -> Option<i32> {
    let instant = Timestamp::from_second(utc.and_utc().timestamp()).ok()?;
    Some(tz.to_offset(instant).seconds())
}

pub(crate) fn ms_of(utc: NaiveDateTime) -> i64 {
    utc.and_utc().timestamp_millis()
}

pub(crate) fn date_to_string(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

pub(crate) fn date_from_string(text: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()
}

pub(crate) fn midnight(date: NaiveDate) -> NaiveDateTime {
    date.and_time(NaiveTime::MIN)
}

/// The first DATE or DATE-TIME value of an entry (DTSTART, DTEND, RECURRENCE-ID).
pub(crate) fn stamp(entry: &ICalendarEntry) -> Option<Stamp> {
    stamps(entry).into_iter().next()
}

/// Every DATE or DATE-TIME value of an entry (RDATE, EXDATE). A PERIOD gives its start.
pub(crate) fn stamps(entry: &ICalendarEntry) -> Vec<Stamp> {
    let tzid = entry.tz_id().map(str::to_owned);
    let date_only = entry.params.iter().any(|param| {
        param.name == ICalendarParameterName::Value
            && param.value == ICalendarParameterValue::Value(ICalendarValueType::Date)
    });
    entry
        .values
        .iter()
        .filter_map(|value| match value {
            ICalendarValue::PartialDateTime(time) => Some(time.as_ref()),
            ICalendarValue::Period(ICalendarPeriod::Range { start, .. })
            | ICalendarValue::Period(ICalendarPeriod::Duration { start, .. }) => Some(start),
            _ => None,
        })
        .filter_map(|time| convert(time, tzid.as_deref(), date_only))
        .collect()
}

fn convert(time: &PartialDateTime, tzid: Option<&str>, date_only: bool) -> Option<Stamp> {
    let date = NaiveDate::from_ymd_opt(
        i32::from(time.year?),
        u32::from(time.month?),
        u32::from(time.day?),
    )?;
    let Some(hour) = time.hour.filter(|_| !date_only) else {
        return Some(Stamp::Date(date));
    };
    // A leap second (60) becomes the last second of its minute.
    let local = date.and_hms_opt(
        u32::from(hour),
        u32::from(time.minute.unwrap_or(0)),
        u32::from(time.second.unwrap_or(0).min(59)),
    )?;
    match time.tz_hour {
        Some(tz_hour) => {
            let offset = i64::from(tz_hour) * 3600 + i64::from(time.tz_minute.unwrap_or(0)) * 60;
            let offset = if time.tz_minus { -offset } else { offset };
            Some(Stamp::Utc(local - chrono::Duration::seconds(offset)))
        }
        None => Some(Stamp::Local(local, tzid.map(str::to_owned))),
    }
}

/// A stored UNTIL (a date, or a time with `Z`) as a key.
pub(crate) fn until_key(until: &PartialDateTime) -> Option<Key> {
    match convert(until, None, false)? {
        Stamp::Date(date) => Some(Key::Date(date)),
        Stamp::Utc(time) => Some(Key::Instant(ms_of(time))),
        Stamp::Local(..) => None,
    }
}

pub(crate) fn local_time(time: NaiveDateTime) -> PartialDateTime {
    PartialDateTime {
        year: u16::try_from(time.year()).ok(),
        month: Some(time.month() as u8),
        day: Some(time.day() as u8),
        hour: Some(time.hour() as u8),
        minute: Some(time.minute() as u8),
        second: Some(time.second() as u8),
        ..Default::default()
    }
}

/// A time written with `Z`.
pub(crate) fn utc_time(time: NaiveDateTime) -> PartialDateTime {
    PartialDateTime {
        tz_hour: Some(0),
        tz_minute: Some(0),
        ..local_time(time)
    }
}

pub(crate) fn date_time(date: NaiveDate) -> PartialDateTime {
    PartialDateTime {
        year: u16::try_from(date.year()).ok(),
        month: Some(date.month() as u8),
        day: Some(date.day() as u8),
        ..Default::default()
    }
}

/// A local time as a property value (no offset).
pub(crate) fn local_value(time: NaiveDateTime) -> ICalendarValue {
    ICalendarValue::PartialDateTime(Box::new(local_time(time)))
}

pub(crate) fn utc_value(time: NaiveDateTime) -> ICalendarValue {
    ICalendarValue::PartialDateTime(Box::new(utc_time(time)))
}

pub(crate) fn date_value(date: NaiveDate) -> ICalendarValue {
    ICalendarValue::PartialDateTime(Box::new(date_time(date)))
}

pub(crate) fn utc_from_ms(ms: i64) -> Option<NaiveDateTime> {
    DateTime::from_timestamp_millis(ms).map(|t| t.naive_utc())
}
