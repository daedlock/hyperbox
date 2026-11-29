//! The Google calendar cursor (contract v15): the window of the request that made the sync
//! token, the token, and, between pages, the page token. Opaque to everyone else.
use hyperbox_core::contract::calendar::{CalendarCursor, CalendarRange};
use hyperbox_core::contract::{Error, Result};
use jiff::{civil::Date, tz::TimeZone};
use serde::{Deserialize, Serialize};

/// Where the next request starts.
#[derive(Serialize, Deserialize)]
pub(super) struct Position {
    /// The bounds of the snapshot that the token continues.
    pub window: CalendarRange,
    /// `None`: a snapshot of `window` (the first fill, or one Google gave no token for).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// The next page of this page set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
    /// The token reads series as masters (`singleEvents=false`, P-15). A token of expanded
    /// reads cannot continue: its deltas would bring server instances.
    #[serde(default)]
    pub masters: bool,
}

impl Position {
    /// The request for `window` after `cursor`. A finished cursor whose window does not cover
    /// `window` starts a snapshot of `window`; a page set cannot change its window.
    pub fn resume(cursor: Option<&CalendarCursor>, window: &CalendarRange) -> Result<Self> {
        let snapshot = || Self {
            window: window.clone(),
            token: None,
            page: None,
            masters: true,
        };
        let Some(cursor) = cursor else {
            return Ok(snapshot());
        };
        let position: Self = serde_json::from_str(&cursor.0)
            .map_err(|_| Error::CursorExpired("Unreadable calendar cursor".into()))?;
        if days(&position.window).is_none() {
            return Err(Error::CursorExpired("Damaged calendar cursor".into()));
        }
        if covers(&position.window, window) && position.masters {
            Ok(position)
        } else if position.page.is_some() {
            Err(Error::CursorExpired("The calendar window moved".into()))
        } else {
            Ok(snapshot())
        }
    }

    pub fn next(self, page: String) -> Self {
        Self {
            page: Some(page),
            ..self
        }
    }

    pub fn done(self, token: Option<String>) -> Self {
        Self {
            window: self.window,
            token,
            page: None,
            masters: self.masters,
        }
    }

    pub fn encode(&self) -> Result<CalendarCursor> {
        serde_json::to_string(self)
            .map(CalendarCursor)
            .map_err(|e| Error::Invalid(e.to_string()))
    }
}

/// The UTC midnights of a window's first and end dates, in milliseconds; `None` when the window
/// is empty in either time domain or a date is no date.
pub(super) fn days(window: &CalendarRange) -> Option<(i64, i64)> {
    let midnight = |s: &str| -> Option<i64> {
        let date: Date = s.parse().ok()?;
        let ts = TimeZone::UTC.to_timestamp(date.at(0, 0, 0, 0)).ok()?;
        Some(ts.as_millisecond())
    };
    let (start, end) = (midnight(&window.start_date)?, midnight(&window.end_date)?);
    (window.start_ms < window.end_ms && start < end).then_some((start, end))
}

/// Whether `outer` holds `inner` in both time domains.
fn covers(outer: &CalendarRange, inner: &CalendarRange) -> bool {
    outer.start_ms <= inner.start_ms
        && outer.end_ms >= inner.end_ms
        && outer.start_date <= inner.start_date
        && outer.end_date >= inner.end_date
}
