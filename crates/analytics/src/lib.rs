//! Hyperbox usage analytics (docs/adr/0026). On by default; the switch in Settings › General turns
//! it off, and the app then sends one last `app.settings.usage_data.disabled` and nothing more
//! until it is on again.
//!
//! The app records typed [`Event`]s and [`Count`]s from any thread; a thread of its own keeps them
//! in a file in the profile's folder, adds each minute's counts up, and sends a gzipped batch to
//! `t.hyperbox.email` every minute or at 50 events. A quit sends what waits for at most
//! `QUIT_SEND`; what does not go in time goes at the next start. Each event carries the ID of the
//! run that made it, so a journey reads as one run. After a failure it waits longer each time, up
//! to 6 hours. Nothing here blocks the caller.

mod client;
mod count;
mod event;
mod settings;
mod stack;
mod store;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::Duration;

use hyperbox_core::contract::BoxFuture;
use serde_json::json;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::{Instant, sleep_until, timeout};

pub use client::{ENDPOINT, HttpTransport, Sent, Transport};
pub use count::Count;
pub use event::*;
pub use settings::{Rule, Setting, Settings};
pub use stack::StackReport;
use store::{DAY_MS, MINUTE_MS, Queued, State};

/// The first send after a start, so the mail store and the window come first.
const FIRST_TICK: Duration = Duration::from_secs(60);
/// What waits goes out once a minute (or at once at `BATCH_AT` events).
const TICK: Duration = Duration::from_secs(60);
/// A queue this long goes out at once.
const BATCH_AT: usize = 50;
/// The most events in one request (the gate takes 100).
const PER_REQUEST: usize = 100;
/// Changed counts reach the file at least this often.
const SAVE_EVERY: Duration = Duration::from_secs(60);
const FIRST_WAIT: u64 = 60;
const LONGEST_WAIT: u64 = 6 * 3600;
/// How long a switch-off waits for the last batch (on the analytics thread).
const LAST_SEND: Duration = Duration::from_secs(3);
/// The longest a quit waits for the last batch; a slow network keeps it for the next start.
const QUIT_SEND: Duration = Duration::from_secs(2);
/// The longest a quit waits for the state file.
const QUIT_SAVE: Duration = Duration::from_millis(500);

/// What the analytics need from the app.
pub struct Config {
    /// The profile's folder: the state file goes there.
    pub dir: PathBuf,
    /// Runs first, on the analytics thread: the work that reads files or starts processes stays
    /// out of the app's start.
    pub setup: Box<dyn FnOnce() -> Setup + Send>,
    /// The facts of an active day, asked once a day; the future may run its work elsewhere
    /// (the mail store's runtime) and only report here.
    pub active: Box<dyn Fn() -> BoxFuture<'static, Active> + Send>,
    /// Runs each minute on the analytics thread (the app marks that it still runs, and where).
    pub tick: Box<dyn Fn() + Send>,
}

/// What [`Config::setup`] gives.
pub struct Setup {
    pub common: Common,
    /// None: this run sends nothing (the queue waits for a run that can).
    pub transport: Option<Box<dyn Transport>>,
    /// Events of the last run that the setup found (a crash, an installed update).
    pub events: Vec<Event>,
}

enum Command {
    Record(Event),
    /// An event whose facts are read on the analytics thread.
    RecordWith(Box<dyn FnOnce() -> Event + Send>),
    Count(Count),
    Settings(Settings),
    Switch(bool, Where),
    Quit(mpsc::Sender<()>),
}

/// The handle the app keeps; cheap to clone.
#[derive(Clone)]
pub struct Analytics {
    tx: UnboundedSender<Command>,
    enabled: Arc<AtomicBool>,
}

impl Analytics {
    /// Starts the analytics thread.
    pub fn start(config: Config) -> Analytics {
        let (tx, rx) = unbounded_channel();
        let enabled = Arc::new(AtomicBool::new(State::load(&config.dir).enabled));
        let flag = enabled.clone();
        let started = std::thread::Builder::new()
            .name("analytics".into())
            .spawn(move || {
                match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(runtime) => runtime.block_on(run(config, rx, flag, wall_clock)),
                    Err(e) => log::warn!("analytics: no runtime ({e})"),
                }
            });
        if let Err(e) = started {
            log::warn!("analytics: no thread ({e})");
        }
        Analytics { tx, enabled }
    }

    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub fn record(&self, event: Event) {
        if self.enabled() {
            let _ = self.tx.send(Command::Record(event));
        }
    }

    /// Records the event that `make` gives; `make` runs on the analytics thread, so it may read
    /// files.
    pub fn record_with(&self, make: impl FnOnce() -> Event + Send + 'static) {
        if self.enabled() {
            let _ = self.tx.send(Command::RecordWith(Box::new(make)));
        }
    }

    pub fn count(&self, count: Count) {
        if self.enabled() {
            let _ = self.tx.send(Command::Count(count));
        }
    }

    /// The current settings: a change from the last ones goes out as `app.settings.changed`, and
    /// the first of each day as `app.settings.snapshot`.
    pub fn settings(&self, settings: Settings) {
        if self.enabled() {
            let _ = self.tx.send(Command::Settings(settings));
        }
    }

    /// The switch. Off sends `app.settings.usage_data.disabled`, then forgets the install ID, the counts and
    /// the queue; on makes a new ID.
    pub fn set_enabled(&self, on: bool, place: Where) {
        self.enabled.store(on, Ordering::Relaxed);
        let _ = self.tx.send(Command::Switch(on, place));
    }

    /// Sends what waits (at most `QUIT_SEND`), then saves the rest for the next start. Call
    /// once, as the app ends.
    pub fn quit(&self) {
        let (reply, done) = mpsc::channel();
        if self.tx.send(Command::Quit(reply)).is_ok() {
            let _ = done.recv_timeout(QUIT_SEND + QUIT_SAVE);
        }
    }
}

static GLOBAL: OnceLock<Analytics> = OnceLock::new();

/// Makes `analytics` the one that [`record`] and [`count`] reach. A second call changes nothing.
pub fn install(analytics: Analytics) {
    let _ = GLOBAL.set(analytics);
}

/// The installed analytics: none in a dev build, a test or the demo.
pub fn global() -> Option<&'static Analytics> {
    GLOBAL.get()
}

/// Sends `event`, and keeps its name as the newest event before a crash (also when nothing is
/// sent: a crash report on disk names them too).
pub fn record(event: Event) {
    hyperbox_crash::crumb(event.name());
    if let Some(a) = GLOBAL.get() {
        a.record(event);
    }
}

pub fn count(count: Count) {
    if let Some(a) = GLOBAL.get() {
        a.count(count);
    }
}

fn wall_clock() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// A random UUID v4: linked to nothing, only to count one install's days.
fn new_id() -> String {
    let mut b: [u8; 16] = std::array::from_fn(|_| fastrand::u8(..));
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    uuid_text(&b)
}

/// A UUID v7 for one run: its start time and random bits, the form PostHog reads as a session.
fn new_run(now_ms: u64) -> String {
    let mut b: [u8; 16] = std::array::from_fn(|_| fastrand::u8(..));
    b[..6].copy_from_slice(&now_ms.to_be_bytes()[2..]);
    b[6] = (b[6] & 0x0f) | 0x70;
    b[8] = (b[8] & 0x3f) | 0x80;
    uuid_text(&b)
}

fn uuid_text(b: &[u8; 16]) -> String {
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

struct Service {
    dir: PathBuf,
    common: Common,
    /// This run's ID; empty while the last run's events (a crash it left) go in.
    run: String,
    transport: Option<Box<dyn Transport>>,
    active: Box<dyn Fn() -> BoxFuture<'static, Active> + Send>,
    on_tick: Box<dyn Fn() + Send>,
    state: State,
    clock: fn() -> u64,
    failures: u32,
    retry_at: Option<Instant>,
    dirty: bool,
    saved_at: Instant,
}

async fn run(
    config: Config,
    mut rx: UnboundedReceiver<Command>,
    enabled: Arc<AtomicBool>,
    clock: fn() -> u64,
) {
    let setup = (config.setup)();
    let mut s = Service {
        state: State::load(&config.dir),
        dir: config.dir,
        common: setup.common,
        run: String::new(),
        transport: setup.transport,
        active: config.active,
        on_tick: config.tick,
        clock,
        failures: 0,
        retry_at: None,
        dirty: false,
        saved_at: Instant::now(),
    };
    if s.state.enabled && s.state.id.is_none() {
        s.new_id();
    }
    let now = clock();
    s.state.expire(now);
    s.state.roll(now / MINUTE_MS, "");
    enabled.store(s.state.enabled, Ordering::Relaxed);
    if s.state.enabled {
        for event in &setup.events {
            s.push(event);
        }
    }
    s.run = new_run(now);
    s.save();
    let mut tick_at = Instant::now() + FIRST_TICK;
    loop {
        let mut wake = tick_at;
        if let Some(at) = s.retry_at.filter(|_| !s.state.queue.is_empty()) {
            wake = wake.min(at);
        }
        if s.dirty {
            wake = wake.min(s.saved_at + SAVE_EVERY);
        }
        let mut send = false;
        tokio::select! {
            command = rx.recv() => match command {
                None => break,
                Some(Command::Quit(reply)) => {
                    s.quit().await;
                    let _ = reply.send(());
                    return;
                }
                Some(command) => send = s.handle(command).await,
            },
            _ = sleep_until(wake) => {
                if Instant::now() >= tick_at {
                    tick_at = Instant::now() + TICK;
                    s.tick().await;
                    send = true;
                } else if s.retry_at.is_some_and(|at| Instant::now() >= at) {
                    send = true;
                }
            }
        }
        if send && s.state.enabled && s.retry_at.is_none_or(|at| Instant::now() >= at) {
            s.flush().await;
        }
        if s.dirty && s.saved_at.elapsed() >= SAVE_EVERY {
            s.save();
        }
    }
    s.save();
}

impl Service {
    fn now(&self) -> u64 {
        (self.clock)()
    }

    fn new_id(&mut self) {
        self.state.id = Some(new_id());
        self.state.id_made = self.now();
        self.dirty = true;
    }

    fn push(&mut self, event: &Event) {
        let at = self.now();
        self.state.push(Queued {
            event: event.name().to_owned(),
            at,
            props: event.props(),
            run: self.run.clone(),
        });
        self.dirty = true;
    }

    /// The last batch: this minute's counts and the queue, for at most `QUIT_SEND`; the rest
    /// stays in the file for the next start.
    async fn quit(&mut self) {
        if self.state.enabled {
            self.state.roll(self.now() / MINUTE_MS + 1, &self.run);
            if self.retry_at.is_none_or(|at| Instant::now() >= at) {
                let _ = timeout(QUIT_SEND, self.flush()).await;
            }
        }
        self.save();
    }

    /// Handles one command; true when the queue should go out now.
    async fn handle(&mut self, command: Command) -> bool {
        match command {
            Command::Record(event) if self.state.enabled => {
                self.push(&event);
                self.state.queue.len() >= BATCH_AT
            }
            Command::RecordWith(make) if self.state.enabled => {
                self.push(&make());
                self.state.queue.len() >= BATCH_AT
            }
            Command::Count(count) if self.state.enabled => {
                self.state.roll(self.now() / MINUTE_MS, &self.run);
                self.state.add(&count, 1);
                self.dirty = true;
                self.state.queue.len() >= BATCH_AT
            }
            Command::Settings(newer) if self.state.enabled => {
                let known = Settings::from_map(&self.state.settings);
                for (setting, value) in known.changes(&newer) {
                    self.push(&Event::SettingChanged(setting, value));
                }
                let all = known.merged(&newer);
                let today = self.now() / DAY_MS;
                if self.state.settings_day != today && !all.is_empty() {
                    self.push(&Event::SettingsSnapshot(all.clone()));
                    self.state.settings_day = today;
                }
                self.state.settings = all.to_map();
                self.dirty = true;
                self.state.queue.len() >= BATCH_AT
            }
            Command::Switch(false, place) if self.state.enabled => {
                let days = self.now().saturating_sub(self.state.id_made) / DAY_MS;
                // This minute's counts go with the last batch.
                self.state.roll(self.now() / MINUTE_MS + 1, &self.run);
                self.push(&Event::AnalyticsDisabled { place, days });
                self.retry_at = None;
                let _ = timeout(LAST_SEND, self.flush()).await;
                self.state.clear();
                self.state.enabled = false;
                self.save();
                false
            }
            Command::Switch(true, place) if !self.state.enabled => {
                self.state.enabled = true;
                self.state.minute = self.now() / MINUTE_MS;
                self.new_id();
                self.push(&Event::AnalyticsEnabled { place });
                self.save();
                true
            }
            _ => false,
        }
    }

    /// Each minute: the last minute's counts, and the day's `app.active`.
    async fn tick(&mut self) {
        if !self.state.enabled {
            return;
        }
        (self.on_tick)();
        let today = self.now() / DAY_MS;
        let before = (self.state.counts.len(), self.state.queue.len());
        self.state.roll(self.now() / MINUTE_MS, &self.run);
        self.state.expire(self.now());
        if self.state.active_day != today {
            let active = (self.active)().await;
            self.push(&Event::AppActive(active));
            self.state.active_day = today;
        }
        // An idle minute writes no file.
        if (self.state.counts.len(), self.state.queue.len()) != before {
            self.dirty = true;
        }
    }

    /// Sends the queue in batches until it is empty or the gate says later.
    async fn flush(&mut self) {
        let (Some(id), Some(transport)) = (self.state.id.clone(), self.transport.as_ref()) else {
            return;
        };
        while !self.state.queue.is_empty() {
            let n = self.state.queue.len().min(PER_REQUEST);
            let events: Vec<_> = self.state.queue[..n]
                .iter()
                .map(|e| {
                    let mut event = json!({ "event": e.event, "at": e.at, "props": e.props });
                    if !e.run.is_empty() {
                        event["run"] = json!(e.run);
                    }
                    event
                })
                .collect();
            let body = json!({ "id": id, "common": self.common.props(), "events": events });
            let Ok(bytes) = serde_json::to_vec(&body) else {
                return;
            };
            match transport.send(bytes).await {
                Sent::Done => {
                    self.state.queue.drain(..n);
                    self.failures = 0;
                    self.retry_at = None;
                }
                Sent::Refused => {
                    log::warn!("analytics: the gate refused a batch of {n} events; it is dropped");
                    self.state.queue.drain(..n);
                }
                Sent::Later(after) => {
                    let wait = after
                        .unwrap_or_else(|| (FIRST_WAIT << self.failures.min(16)).min(LONGEST_WAIT));
                    self.failures += 1;
                    self.retry_at =
                        Some(Instant::now() + Duration::from_secs(wait.min(LONGEST_WAIT)));
                    break;
                }
            }
            self.dirty = true;
        }
        self.save();
    }

    fn save(&mut self) {
        if let Err(e) = self.state.save(&self.dir) {
            log::warn!("analytics: could not save the state ({e})");
        }
        self.dirty = false;
        self.saved_at = Instant::now();
    }
}

#[cfg(test)]
mod tests;
