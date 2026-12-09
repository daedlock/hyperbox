//! What the analytics keep between runs, in one JSON file in the profile's folder: the switch, the
//! install ID, the minute's counts and the events not sent yet. Written whole to a new file, then
//! renamed over the old one, so a cut write leaves the last good state.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::count::Count;

/// The most events kept: the oldest go first.
pub const MAX_QUEUE: usize = 500;
/// An event older than this is not sent (the Worker takes 8 days).
pub const MAX_AGE_MS: u64 = 7 * DAY_MS;
pub const DAY_MS: u64 = 86_400_000;
/// Counts (errors, mail pages that fell back) add up for a minute, then go out as one event.
pub const MINUTE_MS: u64 = 60_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Queued {
    pub event: String,
    /// Milliseconds since 1970.
    pub at: u64,
    pub props: Map<String, Value>,
    /// The ID of the run that made it; empty for the events of an earlier run (a crash it left)
    /// and for events kept by an older version.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub run: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// On by default (owner, 2026-12-08).
    pub enabled: bool,
    /// A random UUID v4, linked to no account; none while the switch is off.
    pub id: Option<String>,
    /// When the ID was made, in milliseconds since 1970.
    pub id_made: u64,
    /// The minute (minutes since 1970) that `counts` belong to.
    pub minute: u64,
    /// The last day an `app_active` went into the queue.
    pub active_day: u64,
    pub counts: BTreeMap<String, u64>,
    pub queue: Vec<Queued>,
    /// The last settings the app gave, so a change can be told apart from a start.
    pub settings: Map<String, Value>,
    /// The last day an `app.settings.snapshot` went into the queue.
    pub settings_day: u64,
}

impl Default for State {
    fn default() -> State {
        State {
            enabled: true,
            id: None,
            id_made: 0,
            minute: 0,
            active_day: 0,
            counts: BTreeMap::new(),
            queue: Vec::new(),
            settings: Map::new(),
            settings_day: 0,
        }
    }
}

impl State {
    pub fn file(dir: &Path) -> PathBuf {
        dir.join("analytics.json")
    }

    /// The stored state; a missing or unreadable file starts again (with the switch on).
    pub fn load(dir: &Path) -> State {
        match fs::read(State::file(dir)) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                log::warn!("analytics: the stored state is not readable ({e}); starting again");
                State::default()
            }),
            Err(_) => State::default(),
        }
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        fs::create_dir_all(dir)?;
        let file = State::file(dir);
        let new = file.with_extension("json.new");
        let mut out = fs::File::create(&new)?;
        out.write_all(&serde_json::to_vec(self).map_err(std::io::Error::other)?)?;
        out.sync_all()?;
        fs::rename(new, file)
    }

    /// Adds an event; the oldest go when the queue is full.
    pub fn push(&mut self, event: Queued) {
        self.queue.push(event);
        if self.queue.len() > MAX_QUEUE {
            let extra = self.queue.len() - MAX_QUEUE;
            self.queue.drain(..extra);
        }
    }

    /// Drops what is too old to send.
    pub fn expire(&mut self, now: u64) {
        self.queue.retain(|e| e.at + MAX_AGE_MS > now);
    }

    pub fn add(&mut self, count: &Count, n: u64) {
        *self.counts.entry(count.key()).or_default() += n;
    }

    /// The counts of an earlier minute as events, stamped at that minute's end, and the counts
    /// cleared for `minute`. `run` is the run they were counted in.
    pub fn roll(&mut self, minute: u64, run: &str) {
        if self.minute == minute {
            return;
        }
        let at = (self.minute + 1) * MINUTE_MS - 1_000;
        for (key, n) in std::mem::take(&mut self.counts) {
            if let Some(event) = Count::parse(&key).map(|c| c.event(n)) {
                self.push(Queued {
                    event: event.name().to_owned(),
                    at,
                    props: event.props(),
                    run: run.to_owned(),
                });
            }
        }
        self.minute = minute;
    }

    /// Off: no ID, no counts, no queue.
    pub fn clear(&mut self) {
        self.id = None;
        self.id_made = 0;
        self.counts.clear();
        self.queue.clear();
        self.settings.clear();
        self.settings_day = 0;
    }
}
