//! Helpers for the demo source tests.

#![allow(dead_code)] // Each test file uses a part.

use std::future::Future;
use std::task::{Context, Poll, Waker};

use hyperbox_core::contract::model::Timestamp;
use hyperbox_core::contract::source::{Change, MailSource, RemoteMessage};
use hyperbox_demo::{DEMO_NOW, DemoSource};

pub const DAY: Timestamp = 24 * 60 * 60;
/// Midnight UTC of the demo day.
pub const TODAY: Timestamp = DEMO_NOW - DEMO_NOW % DAY;

/// Runs a demo future: they are ready at once.
pub fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    match future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("a demo future waited"),
    }
}

/// A first sync of `source` to the end, `limit` Messages a call.
pub fn sync_all(source: &DemoSource, limit: usize) -> Vec<Vec<RemoteMessage>> {
    let mut pages = Vec::new();
    let mut cursor = None;
    loop {
        let changes = block_on(source.sync(cursor.as_ref(), limit)).expect("demo sync");
        pages.push(
            changes
                .changes
                .into_iter()
                .map(|change| match change {
                    Change::New(message) => message,
                    other => panic!("a first sync sends only new mail: {other:?}"),
                })
                .collect(),
        );
        cursor = Some(changes.cursor);
        if !changes.more {
            return pages;
        }
    }
}

/// The date a `demo.json` row shows, from its `time`: "09:41" today, "Mon" … "Tue" the days
/// before (only the day: rows pick their own time).
pub fn row_day(time: &str) -> Timestamp {
    let days_ago = ["", "Mon", "Sun", "Sat", "Fri", "Thu", "Wed", "Tue"]
        .iter()
        .position(|day| *day == time)
        .unwrap_or(0);
    TODAY - days_ago as Timestamp * DAY
}

/// `time` as minutes after midnight, for rows of the demo day.
pub fn clock(time: &str) -> Option<Timestamp> {
    let (h, m) = time.split_once(':')?;
    Some(h.parse::<Timestamp>().ok()? * 3600 + m.parse::<Timestamp>().ok()? * 60)
}

/// Paragraphs of a text body, without line-ending differences.
pub fn paragraphs(text: &str) -> Vec<String> {
    text.replace("\r\n", "\n")
        .split("\n\n")
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect()
}
