//! Layouts of the ranges next to the visible one, made ahead off the GUI thread, so a step to
//! the previous or next range never waits for Rust (docs/adr/0012, "layout ahead").
use super::{qobject::CalendarWeekModel, range, service};
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use std::{collections::VecDeque, pin::Pin};

/// About the visible range, its two neighbours and the ranges just left.
const KEPT: usize = 6;

#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct Key {
    start: String,
    mode: String,
    scope: String,
    hidden: String,
    /// The theme's grounds (`setTheme`): the calendar colors depend on them.
    theme: String,
}

impl Key {
    pub(super) fn new(
        start: &QString,
        mode: &str,
        scope: &QString,
        hidden: &QString,
        theme: &str,
    ) -> Self {
        Self {
            start: start.to_string(),
            mode: mode.to_owned(),
            scope: scope.to_string(),
            hidden: hidden.to_string(),
            theme: theme.to_owned(),
        }
    }

    /// The same range in another theme.
    pub(super) fn with_theme(self, theme: String) -> Self {
        Self { theme, ..self }
    }

    /// The starts of the 7-day ranges that cover this range.
    pub(super) fn weeks(&self) -> Vec<String> {
        use jiff::ToSpan;
        let Ok(first) = self.start.parse::<jiff::civil::Date>() else {
            return Vec::new();
        };
        (0..self.days().unwrap_or(0).div_ceil(7))
            .filter_map(|week| first.checked_add((7 * week as i64).days()).ok())
            .map(|day| day.to_string())
            .collect()
    }

    /// The days of a mode; `None` for a mode the model does not know.
    pub(super) fn days(&self) -> Option<usize> {
        match self.mode.as_str() {
            "day" => Some(1),
            "week" => Some(7),
            "month" => Some(42),
            _ => None,
        }
    }
}

struct Entry {
    key: Key,
    /// The store epoch read before the layout was made: a later write makes the entry stale.
    epoch: u64,
    json: String,
}

/// The ready layouts, least recently used first, and the ones being made.
#[derive(Default)]
pub(super) struct Ahead {
    entries: VecDeque<Entry>,
    pending: Vec<Key>,
}

impl Ahead {
    pub(super) fn get(&mut self, key: &Key, epoch: u64) -> Option<&str> {
        let at = self.entries.iter().position(|e| &e.key == key)?;
        let entry = self.entries.remove(at)?;
        if entry.epoch != epoch {
            return None;
        }
        self.entries.push_back(entry);
        self.entries.back().map(|e| e.json.as_str())
    }

    pub(super) fn put(&mut self, key: Key, epoch: u64, json: String) {
        self.entries.retain(|e| e.key != key);
        if self.entries.len() == KEPT {
            self.entries.pop_front();
        }
        self.entries.push_back(Entry { key, epoch, json });
    }

    pub(super) fn clear(&mut self) {
        self.entries.clear();
    }
}

/// Lays out one range on the read pool; returns the store epoch it was made at.
pub(super) async fn layout(key: Key) -> (u64, hyperbox_core::contract::Result<String>) {
    let s = service();
    let epoch = s.calendar_epoch();
    let Some(days) = key.days() else {
        return (
            epoch,
            Err(hyperbox_core::contract::Error::Invalid(
                "Unknown calendar range.".into(),
            )),
        );
    };
    let json = s
        .calendar_read(move |store| {
            range::read_days(
                store,
                &key.start,
                &key.scope,
                &key.hidden,
                &jiff::tz::TimeZone::system(),
                days,
                super::colors::grounds(&key.theme).as_ref(),
            )
        })
        .await;
    (epoch, json)
}

impl CalendarWeekModel {
    pub(super) fn prefetch(
        mut self: Pin<&mut Self>,
        start: QString,
        mode: QString,
        scope: QString,
        hidden: QString,
    ) {
        let key = Key::new(&start, &mode.to_string(), &scope, &hidden, &self.theme);
        if key.days().is_none() || self.ahead.pending.contains(&key) {
            return;
        }
        let epoch = service().calendar_epoch();
        if self.as_mut().rust_mut().ahead.get(&key, epoch).is_some() {
            self.range_ready(start, mode);
            return;
        }
        self.as_mut().rust_mut().ahead.pending.push(key.clone());
        let qt = self.qt_thread();
        service().spawn(async move {
            let (epoch, json) = layout(key.clone()).await;
            let _ = qt.queue(move |mut model| {
                model
                    .as_mut()
                    .rust_mut()
                    .ahead
                    .pending
                    .retain(|k| *k != key);
                match json {
                    Ok(json) => {
                        let (start, mode) = (
                            QString::from(key.start.as_str()),
                            QString::from(key.mode.as_str()),
                        );
                        model.as_mut().rust_mut().ahead.put(key, epoch, json);
                        model.range_ready(start, mode);
                    }
                    Err(e) => eprintln!("hyperbox: a calendar range was not laid out ahead: {e}"),
                }
            });
        });
    }

    pub(super) fn cached_range(
        mut self: Pin<&mut Self>,
        start: QString,
        mode: QString,
        scope: QString,
        hidden: QString,
    ) -> QString {
        let key = Key::new(&start, &mode.to_string(), &scope, &hidden, &self.theme);
        let epoch = service().calendar_epoch();
        self.as_mut()
            .rust_mut()
            .ahead
            .get(&key, epoch)
            .map(QString::from)
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(start: &str) -> Key {
        Key {
            start: start.into(),
            mode: "week".into(),
            scope: String::new(),
            hidden: "[]".into(),
            theme: String::new(),
        }
    }

    #[test]
    fn keeps_the_recent_ranges_and_drops_stale_ones() {
        let mut ahead = Ahead::default();
        for day in 1..=KEPT + 1 {
            ahead.put(key(&format!("2026-11-{day:02}")), 1, day.to_string());
        }
        assert_eq!(ahead.get(&key("2026-11-01"), 1), None);
        assert_eq!(ahead.get(&key("2026-11-02"), 1), Some("2"));
        // A used entry is the newest: the next put drops 03, not 02.
        ahead.put(key("2026-11-20"), 1, "20".into());
        assert_eq!(ahead.get(&key("2026-11-02"), 1), Some("2"));
        assert_eq!(ahead.get(&key("2026-11-03"), 1), None);
        // A write since the layout was made: not served.
        assert_eq!(ahead.get(&key("2026-11-04"), 2), None);
        ahead.clear();
        assert_eq!(ahead.get(&key("2026-11-05"), 1), None);
    }
}
