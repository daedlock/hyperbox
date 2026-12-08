//! The import run (docs/adr/0027): it reads other apps' local mail with `hyperbox_migrate::read`
//! and puts it in the account on this computer, batch by batch, on its own thread. The state is
//! `<data>/import.sqlite` (the profile's data folder, so each profile has its own). For each
//! batch: the run state notes the store's message count, the store gets the messages
//! ([`Service::import_batch`], which writes their files first), the problems get their files,
//! then the run state gets the position after the batch. A cut at any point repeats at most the
//! last batch, which adds nothing twice and counts what its first try added as added.
//!
//! A run stops only between batches: the person pauses or cancels it, the disk is nearly full
//! (`reason: "disk"`), a source cannot be read for now or is gone (`"error"`), or is closed to
//! Hyperbox (`"access"`). What the store got stays. A run that was running when the app ended
//! goes on by itself at the next start ([`Importer::at_start`]), once: a run that ends the app
//! again before its next batch waits for Continue, as a paused one does. Each source is counted
//! once, when the run first reaches it, and the count is kept.

use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use hyperbox_backends::local::{BatchResult, ImportItem};
use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::AccountId;
use hyperbox_migrate::{
    Batch, FoundSignature, Item, LocalStore, NewProblem, NewSource, Position, ProblemReason,
    Reader, RunId, RunState, RunStatus, SourceState, Total,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::service::Service;

/// Disk space a run always leaves free (ADR: 10% and 200 MB to spare).
pub(crate) const MARGIN: u64 = 200 * 1024 * 1024;

/// Whether `free` bytes hold `needed` bytes with the margin: 10% of `needed` and 200 MB.
pub(crate) fn enough(needed: u64, free: u64) -> bool {
    needed
        .checked_add(needed / 10)
        .and_then(|n| n.checked_add(MARGIN))
        .is_some_and(|n| n <= free)
}

/// The free bytes on the disk that holds a path. Tests give a function that runs out.
pub(crate) type FreeSpace = Arc<dyn Fn(&Path) -> std::io::Result<u64> + Send + Sync>;

/// The size of one batch (ADR: at most 500 messages or 32 MB).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    pub messages: usize,
    pub bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            messages: 500,
            bytes: 32 * 1024 * 1024,
        }
    }
}

const MAIL: &str = "mail";
const SIGNATURES: &str = "signatures";

/// The words of the pauses and ends that are not the person's own.
const ENDED_DURING: &str =
    "The import stopped when Hyperbox ended. Continue the import to go on.";
const STOPPED_AFTER_ERROR: &str =
    "Hyperbox stopped the import after an error. Continue the import to try again.";
const STATE_FAILED: &str =
    "Hyperbox could not keep the import state. Continue the import to try again.";
const SOURCE_UNREADABLE: &str =
    "Hyperbox could not read what this import holds. Cancel the import and start it again.";
const ACCOUNT_GONE: &str =
    "The account on this computer was removed, so Hyperbox stopped the import.";
const NOT_SAVED: &str = "Hyperbox could not save the mail, so it stopped the import.";
const NOT_SAVED_NOW: &str =
    "Hyperbox could not save the mail for now. Check the disk, then continue the import.";

/// The spec of a mail source, kept in the run state to go on after a restart.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct MailSpec {
    /// The app's name ("Thunderbird"), or "Files" for files the person picked.
    pub app: String,
    pub store: LocalStore,
}

/// A signature to import, as the run state keeps it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct SignatureSpec {
    pub address: String,
    pub body: String,
    pub is_html: bool,
}

impl From<&FoundSignature> for SignatureSpec {
    fn from(s: &FoundSignature) -> Self {
        SignatureSpec {
            address: s.address.clone(),
            body: s.body.clone(),
            is_html: s.is_html,
        }
    }
}

/// What a new run imports: where from (`app`, the `Migrate.apps` id or `files`), its sources in
/// order, and the bytes of their mail.
#[derive(Debug, Clone, Default)]
pub(crate) struct Plan {
    app: String,
    sources: Vec<NewSource>,
    pub bytes: u64,
}

impl Plan {
    pub(crate) fn new(app: &str) -> Plan {
        Plan {
            app: app.to_owned(),
            ..Plan::default()
        }
    }

    /// Adds a local store of the app named `app`, with its messages when they were counted.
    pub(crate) fn mail(
        &mut self,
        app: &str,
        store: LocalStore,
        total: Option<u64>,
    ) -> Result<(), String> {
        let label = store.label.clone();
        let bytes = super::apps::store_bytes(&store);
        let spec = MailSpec {
            app: app.to_owned(),
            store,
        };
        let spec = serde_json::to_string(&spec).map_err(|e| {
            log::warn!("an import source did not serialize: {e}");
            format!("Hyperbox cannot import {label}. Pick it again.")
        })?;
        self.bytes += bytes;
        self.sources.push(NewSource {
            kind: MAIL.into(),
            label,
            spec,
            total,
        });
        Ok(())
    }

    pub(crate) fn signatures(&mut self, app: &str, list: Vec<SignatureSpec>) -> Result<(), String> {
        if list.is_empty() {
            return Ok(());
        }
        let total = list.len() as u64;
        let spec = serde_json::to_string(&list).map_err(|e| {
            log::warn!("the signatures did not serialize: {e}");
            "Hyperbox cannot import these signatures.".to_owned()
        })?;
        self.sources.push(NewSource {
            kind: SIGNATURES.into(),
            label: app.to_owned(),
            spec,
            total: Some(total),
        });
        Ok(())
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.sources.is_empty()
    }
}

/// `Migrate.run` (module doc of `migrate.rs`).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RunView {
    /// `idle`, `running`, `paused`, `done` or `cancelled`.
    pub state: &'static str,
    /// Why a run paused, ended by itself or did not start: `""`, `disk`, `error` or `access`.
    pub reason: &'static str,
    pub message: String,
    /// `pause` or `cancel` while the run finishes its batch for that click, else `""`.
    pub stopping: &'static str,
    /// What the run imports from: the `Migrate.apps` id, or `files`.
    pub app_id: String,
    /// The source the run reads now.
    pub label: String,
    /// Messages read, and the messages of all sources (0 while a source is not counted yet).
    pub done: u64,
    pub total: u64,
    pub added: u64,
    pub existing: u64,
    pub copies: u64,
    pub problems: u64,
    /// The bytes the run needs on the disk (with a `disk` reason: what it did not find).
    pub bytes_needed: u64,
    /// Unix milliseconds; 0 when not known.
    pub started_at: i64,
    pub finished_at: i64,
    /// When the run last went on (a start, a Continue, an app start), and `done` then: the
    /// time left comes from what it did since.
    pub resumed_at: i64,
    pub resumed_done: u64,
    pub id: i64,
    /// The signatures saved, the ones the address had already, the ones with no account.
    pub signatures: SignatureCounts,
    pub sources: Vec<SourceView>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub(crate) struct SignatureCounts {
    pub added: u64,
    pub existing: u64,
    pub skipped: u64,
}

/// One source of `Migrate.run` and `Migrate.lastRun`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub(crate) struct SourceView {
    pub label: String,
    /// `mail` or `signatures`.
    pub kind: &'static str,
    /// `done`, `current` (the source the run reads or stopped at) or `waiting`.
    pub state: &'static str,
    pub done: u64,
    /// Its messages (or signatures); -1 while not counted, or when the count failed.
    pub total: i64,
    pub added: u64,
    pub existing: u64,
    pub copies: u64,
    pub skipped: u64,
    pub problems: u64,
    /// The folder it reads (from 1), of `folders`; 0 for signatures.
    pub folder: u32,
    pub folders: u32,
}

impl RunView {
    pub(crate) fn idle() -> RunView {
        RunView {
            state: "idle",
            ..RunView::default()
        }
    }

    /// The counts of a run's sources; `folders` holds each source's folder count.
    fn count(&mut self, sources: &[SourceState], folders: &[u32]) {
        let (mut added, mut existing, mut copies, mut problems, mut done) = (0, 0, 0, 0, 0);
        let mut total = Some(0u64);
        let mut signatures = SignatureCounts::default();
        let current = sources.iter().position(|s| !s.done);
        self.sources = sources
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let read = s.added + s.existing + s.copies + s.skipped + s.problems;
                let count = match s.total {
                    Total::Counted(n) => i64::try_from(n).unwrap_or(i64::MAX),
                    Total::Unknown | Total::Failed => -1,
                };
                let folders = folders.get(i).copied().unwrap_or(0);
                let state = if s.done {
                    "done"
                } else if Some(i) == current {
                    "current"
                } else {
                    "waiting"
                };
                let kind = if s.kind == SIGNATURES {
                    signatures.added += s.added;
                    signatures.existing += s.existing;
                    signatures.skipped += s.skipped;
                    SIGNATURES
                } else {
                    added += s.added;
                    existing += s.existing;
                    copies += s.copies;
                    problems += s.problems;
                    done += read;
                    total = match (total, s.total) {
                        (Some(sum), Total::Counted(n)) => Some(sum + n.max(read)),
                        (Some(sum), Total::Failed) => Some(sum + read),
                        (Some(sum), Total::Unknown) if s.done => Some(sum + read),
                        _ => None,
                    };
                    MAIL
                };
                SourceView {
                    label: s.label.clone(),
                    kind,
                    state,
                    done: read,
                    total: count,
                    added: s.added,
                    existing: s.existing,
                    copies: s.copies,
                    skipped: s.skipped,
                    problems: s.problems,
                    folder: if s.done || kind == SIGNATURES {
                        folders
                    } else {
                        s.position.folder.saturating_add(1).min(folders)
                    },
                    folders,
                }
            })
            .collect();
        self.added = added;
        self.existing = existing;
        self.copies = copies;
        self.problems = problems;
        self.done = done;
        self.total = total.unwrap_or(0);
        self.signatures = signatures;
    }

    /// The view of a run as the state keeps it.
    fn of(run: &hyperbox_migrate::Run, sources: &[SourceState], state: &'static str) -> RunView {
        let mut view = RunView {
            state,
            reason: reason_key(&run.reason),
            message: run.message.clone(),
            app_id: run.app.clone(),
            id: run.id.0,
            started_at: run.started_ms,
            ..RunView::default()
        };
        view.count(sources, &folder_counts(sources));
        view.label = sources
            .iter()
            .find(|s| !s.done)
            .map(|s| s.label.clone())
            .unwrap_or_default();
        view
    }
}

/// The folders of each source, from its spec; 0 for signatures.
fn folder_counts(sources: &[SourceState]) -> Vec<u32> {
    sources
        .iter()
        .map(|s| match s.kind.as_str() {
            MAIL => serde_json::from_str::<MailSpec>(&s.spec)
                .map_or(0, |m| u32::try_from(m.store.folders.len()).unwrap_or(u32::MAX)),
            _ => 0,
        })
        .collect()
}

/// A reason as the view names it.
fn reason_key(reason: &str) -> &'static str {
    match reason {
        "disk" => "disk",
        "error" => "error",
        "access" => "access",
        _ => "",
    }
}

/// What the person asked of the run on show.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Want {
    #[default]
    Run,
    Pause,
    Cancel,
}

/// Whether a driver thread runs and what the person asked of it, under one lock: a click that
/// comes while the driver ends is seen by the driver's end, never lost between them.
#[derive(Debug, Default)]
struct Control {
    driving: bool,
    want: Want,
    /// Counts the Continue clicks while a driver ran: a driver that paused goes on when one
    /// came after its start.
    continued: u64,
}

/// The import runs of one profile.
#[derive(Clone)]
pub(crate) struct Importer {
    inner: Arc<Inner>,
}

struct Inner {
    service: &'static Service,
    data: PathBuf,
    free: FreeSpace,
    limits: Limits,
    control: Mutex<Control>,
    /// Set while the person wants the run to stop, so a count stops at once.
    stop: AtomicBool,
    view: watch::Sender<RunView>,
    /// `Migrate.lastRun` (JSON), `null` before the first run ends.
    last: watch::Sender<Value>,
    /// The driver thread, for tests that wait for it.
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
    /// What a test does at each point of a batch (`read`, `saved`, `recorded`), after each
    /// count (`counted`), and after a drive stopped, before its end (`stopped`).
    #[cfg(test)]
    hook: Mutex<Option<Hook>>,
}

#[cfg(test)]
pub(crate) type Hook = Box<dyn Fn(&str) + Send>;

/// How a source ended.
enum Outcome {
    Done,
    Paused(&'static str, String),
    Cancelled,
    /// The run cannot go on: it ends, with why.
    Ended(String),
}

/// How a drive ended.
#[derive(PartialEq, Eq)]
enum Stop {
    Ended,
    Paused,
}

impl Importer {
    /// The importer of the service's data folder `data`.
    pub(crate) fn new(
        service: &'static Service,
        data: &Path,
        free: FreeSpace,
        limits: Limits,
    ) -> Importer {
        Importer {
            inner: Arc::new(Inner {
                service,
                data: data.to_path_buf(),
                free,
                limits,
                control: Mutex::new(Control::default()),
                stop: AtomicBool::new(false),
                view: watch::Sender::new(RunView::idle()),
                last: watch::Sender::new(Value::Null),
                thread: Mutex::new(None),
                #[cfg(test)]
                hook: Mutex::new(None),
            }),
        }
    }

    pub(crate) fn view(&self) -> watch::Receiver<RunView> {
        self.inner.view.subscribe()
    }

    pub(crate) fn last(&self) -> watch::Receiver<Value> {
        self.inner.last.subscribe()
    }

    /// The free bytes on the data folder's disk; 0 when it cannot be read. Blocks on the disk.
    pub(crate) fn free(&self) -> u64 {
        (self.inner.free)(&self.inner.data).unwrap_or(0)
    }

    /// At the start of the app: a run that was running goes on, once; a paused one shows and
    /// waits. Blocks on the run state file: call it off the GUI thread.
    pub(crate) fn at_start(&self) {
        let inner = &self.inner;
        inner.publish_last();
        let mut control = inner.control();
        if control.driving {
            return;
        }
        let found = (|| -> StateResult<_> {
            let mut state = inner.open_state()?;
            let Some(run) = state.unfinished()? else {
                return Ok(None);
            };
            if run.status == RunStatus::Running && state.resumed_by_itself(run.id)? > 1 {
                // The last start went on with it and ended before its next batch.
                state.pause(run.id, "error", ENDED_DURING)?;
            }
            let run = state.run(run.id)?.unwrap_or(run);
            let sources = state.sources(run.id)?;
            Ok(Some((run, sources)))
        })();
        match found {
            Ok(Some((run, _))) if run.status == RunStatus::Running => {
                inner.begin(&mut control);
                drop(control);
                self.spawn(run.id);
            }
            Ok(Some((run, sources))) => {
                inner
                    .view
                    .send_replace(RunView::of(&run, &sources, "paused"));
            }
            Ok(None) => {}
            Err(e) => log::warn!("the import state did not read: {e}"),
        }
    }

    /// Starts a run of `plan`. Blocks on the disk and the run state: call it off the GUI thread.
    /// Refused while a run is running or paused (Continue or Cancel it first), with no source,
    /// or when the disk does not hold the mail (`run` then says so with `reason: "disk"`).
    pub(crate) fn start(&self, plan: Plan) -> Result<(), String> {
        let inner = &self.inner;
        if plan.is_empty() {
            return Err("Pick something to import.".into());
        }
        let mut control = inner.control();
        if control.driving {
            return Err("An import runs now. Wait for it to end, or cancel it.".into());
        }
        let started = (|| -> StateResult<Result<RunId, String>> {
            let mut state = inner.open_state()?;
            if state.unfinished()?.is_some() {
                return Ok(Err(
                    "An import is paused. Continue it or cancel it first.".to_owned()
                ));
            }
            let free = (inner.free)(&inner.data).unwrap_or(0);
            if !enough(plan.bytes, free) {
                return Ok(Err(String::new()));
            }
            Ok(Ok(state.start(&plan.app, &plan.sources)?))
        })();
        match started {
            Ok(Ok(run)) => {
                inner.begin(&mut control);
                drop(control);
                self.spawn(run);
                Ok(())
            }
            Ok(Err(message)) if !message.is_empty() => Err(message),
            Ok(Err(_)) => {
                let needed = plan.bytes + plan.bytes / 10 + MARGIN;
                inner.view.send_replace(RunView {
                    state: "idle",
                    reason: "disk",
                    message: format!(
                        "This import needs {} free on this computer. Make space, then try again.",
                        size_text(needed)
                    ),
                    app_id: plan.app.clone(),
                    bytes_needed: needed,
                    ..RunView::default()
                });
                Err("The disk is too full for this import.".into())
            }
            Err(e) => {
                log::warn!("the import state did not start a run: {e}");
                Err("Hyperbox could not keep the import state. Try again.".into())
            }
        }
    }

    /// Continue: the paused run goes on from its positions. While a run still finishes its
    /// batch for a Pause, it goes on instead. Blocks on the run state: call it off the GUI
    /// thread.
    pub(crate) fn resume(&self) {
        let inner = &self.inner;
        let mut control = inner.control();
        if control.driving {
            if control.want == Want::Pause {
                control.want = Want::Run;
                inner.stop.store(false, Ordering::Release);
                inner.view.send_modify(|view| view.stopping = "");
            }
            control.continued += 1;
            return;
        }
        let paused = inner.open_state().and_then(|state| state.unfinished());
        match paused {
            Ok(Some(run)) => {
                inner.begin(&mut control);
                drop(control);
                self.spawn(run.id);
            }
            Ok(None) => {}
            Err(e) => log::warn!("the import state did not read: {e}"),
        }
    }

    /// The run stops after the batch it imports now, and waits for Continue.
    pub(crate) fn pause(&self) {
        let inner = &self.inner;
        let mut control = inner.control();
        if control.driving && control.want == Want::Run {
            control.want = Want::Pause;
            inner.stop.store(true, Ordering::Release);
            inner.view.send_modify(|view| view.stopping = "pause");
        }
    }

    /// The run stops after its batch and ends: what it imported stays. A paused run ends at once.
    /// Blocks on the run state when no run is running: call it off the GUI thread.
    pub(crate) fn cancel(&self) {
        let inner = &self.inner;
        let mut control = inner.control();
        if control.driving {
            control.want = Want::Cancel;
            inner.stop.store(true, Ordering::Release);
            inner.view.send_modify(|view| view.stopping = "cancel");
            return;
        }
        // Under the lock: no driver starts in between.
        inner.cancel_unfinished();
        drop(control);
    }

    /// Runs `hook` at each point of a batch (tests).
    #[cfg(test)]
    pub(crate) fn set_hook(&self, hook: Hook) {
        *self
            .inner
            .hook
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(hook);
    }

    /// Waits until no driver thread runs (tests).
    #[cfg(test)]
    pub(crate) fn wait(&self) {
        loop {
            let handle = self
                .inner
                .thread
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            match handle {
                Some(handle) => handle.join().expect("the import thread ends"),
                None if self.inner.control().driving => std::thread::yield_now(),
                None => return,
            }
        }
    }

    /// Whether a driver thread runs (tests).
    #[cfg(test)]
    pub(crate) fn driving(&self) -> bool {
        self.inner.control().driving
    }

    /// Starts the driver thread; `driving` is set ([`Inner::begin`]).
    fn spawn(&self, run: RunId) {
        let inner = Arc::clone(&self.inner);
        let started = std::thread::Builder::new()
            .name("hyperbox-import".into())
            .spawn({
                let inner = Arc::clone(&inner);
                move || inner.drive(run)
            });
        match started {
            Ok(handle) => {
                *inner.thread.lock().unwrap_or_else(PoisonError::into_inner) = Some(handle);
            }
            Err(e) => {
                log::warn!("the import thread did not start: {e}");
                inner.pause_for(run, "error", STOPPED_AFTER_ERROR.into());
                inner.control().driving = false;
            }
        }
    }
}

type StateResult<T> = Result<T, hyperbox_migrate::StateError>;

/// Sets `driving` back when the driver thread ends without its own end (a panic outside the
/// run), so Pause, Cancel and Start work again.
struct Driving<'a> {
    inner: &'a Inner,
    armed: bool,
}

impl Drop for Driving<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.inner.control().driving = false;
        }
    }
}

impl Inner {
    fn control(&self) -> MutexGuard<'_, Control> {
        self.control.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A driver starts: what the person asked of the last one goes.
    fn begin(&self, control: &mut Control) {
        control.driving = true;
        control.want = Want::Run;
        self.stop.store(false, Ordering::Release);
    }

    /// A point of a batch: a test can kill the process there
    /// (`HYPERBOX_TEST_IMPORT_CUT=<point>-<n>`: the n-th time) or act (`Importer::set_hook`).
    #[cfg(test)]
    fn point(&self, name: &str) {
        super::tests::cut_point(name);
        if let Some(hook) = self
            .hook
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
        {
            hook(name);
        }
    }

    #[cfg(not(test))]
    fn point(&self, _: &str) {}

    fn open_state(&self) -> StateResult<RunState> {
        if let Err(e) = std::fs::create_dir_all(&self.data) {
            log::warn!("the data folder is not there: {e}");
        }
        RunState::open(&self.data.join("import.sqlite"))
    }

    /// The driver thread: the run, then its end under the control lock. A Continue that came
    /// after a pause makes it go on; a Cancel that came while it paused ends it. A panic in the
    /// run pauses it with `error`.
    fn drive(&self, run: RunId) {
        crate::platform::current().lower_priority();
        let mut guard = Driving {
            inner: self,
            armed: true,
        };
        loop {
            let seen = self.control().continued;
            let stop = match std::panic::catch_unwind(AssertUnwindSafe(|| self.run(run))) {
                Ok(Ok(stop)) => stop,
                Ok(Err(message)) => {
                    self.pause_for(run, "error", message);
                    Stop::Paused
                }
                Err(_) => {
                    // The panic hook wrote the report.
                    log::error!("the import stopped after a panic");
                    self.pause_for(run, "error", STOPPED_AFTER_ERROR.into());
                    Stop::Paused
                }
            };
            self.point("stopped");
            let mut control = self.control();
            if stop == Stop::Paused && control.want == Want::Cancel {
                self.cancel_unfinished();
            } else if stop == Stop::Paused && control.continued != seen {
                self.begin(&mut control);
                continue;
            }
            control.driving = false;
            guard.armed = false;
            return;
        }
    }

    /// The run, from its first source not done to its end or a stop. `Err` holds a message for
    /// people; the run then pauses with `error`.
    fn run(&self, run: RunId) -> Result<Stop, String> {
        let mut state = self.open_state().map_err(state_failed)?;
        state
            .set_status(run, RunStatus::Running)
            .map_err(state_failed)?;
        let record = state
            .run(run)
            .map_err(state_failed)?
            .ok_or_else(|| state_failed("the run is gone"))?;
        let mut sources = state.sources(run).map_err(state_failed)?;
        let folders = folder_counts(&sources);
        let mut view = RunView::of(&record, &sources, "running");
        view.resumed_at = now_ms();
        view.resumed_done = view.done;
        self.show(&view);
        let stop = |state: &mut RunState, view: &RunView, outcome| {
            self.stop_run(state, run, view, outcome)
        };

        if self.disk_full(0) {
            return stop(&mut state, &view, disk_full());
        }
        for source in sources.iter().filter(|s| s.kind == MAIL && !s.done) {
            let spec = mail_spec(source)?;
            if let Some(outcome) = cannot_reach(&spec.store) {
                return stop(&mut state, &view, outcome);
            }
        }
        if !self.count(&mut state, &mut sources)? {
            view.count(&sources, &folders);
            return stop(&mut state, &view, self.wanted_outcome());
        }
        view.count(&sources, &folders);
        self.show(&view);

        let has_mail = sources.iter().any(|s| s.kind == MAIL && !s.done);
        let account = if has_mail {
            match self.service.block_on(self.service.local_account(true)) {
                Ok(Some(id)) => Some(id),
                Ok(None) => return Err(fail("the account on this computer", "missing")),
                Err(e) => return Err(fail("the account on this computer was not made", e)),
            }
        } else {
            None
        };

        for index in 0..sources.len() {
            if sources[index].done {
                continue;
            }
            view.label = sources[index].label.clone();
            view.count(&sources, &folders);
            self.show(&view);
            let outcome = match (sources[index].kind.as_str(), account) {
                (MAIL, Some(account)) => {
                    self.mail(&mut state, run, &mut sources, &folders, index, account, &mut view)?
                }
                (SIGNATURES, _) => self.signatures(&mut state, &mut sources, index)?,
                (other, _) => {
                    log::warn!("an import source of an unknown kind: {other}");
                    Outcome::Ended(SOURCE_UNREADABLE.into())
                }
            };
            view.count(&sources, &folders);
            if !matches!(outcome, Outcome::Done) {
                return stop(&mut state, &view, outcome);
            }
        }
        state
            .set_status(run, RunStatus::Done)
            .map_err(state_failed)?;
        if let Some(record) = state.run(run).map_err(state_failed)? {
            self.ended(&record, &sources, "done", "", String::new());
        }
        Ok(Stop::Ended)
    }

    /// Ends or pauses the run for `outcome` (not `Done`), in the state and on show.
    fn stop_run(
        &self,
        state: &mut RunState,
        run: RunId,
        view: &RunView,
        outcome: Outcome,
    ) -> Result<Stop, String> {
        match outcome {
            Outcome::Done => Ok(Stop::Ended),
            Outcome::Paused(reason, message) => {
                state
                    .pause(run, reason, &message)
                    .map_err(state_failed)?;
                self.view.send_replace(RunView {
                    state: "paused",
                    reason,
                    message,
                    stopping: "",
                    ..view.clone()
                });
                Ok(Stop::Paused)
            }
            Outcome::Cancelled | Outcome::Ended(_) => {
                state
                    .set_status(run, RunStatus::Cancelled)
                    .map_err(state_failed)?;
                let sources = state.sources(run).map_err(state_failed)?;
                if let Some(record) = state.run(run).map_err(state_failed)? {
                    match outcome {
                        Outcome::Ended(message) => {
                            self.ended(&record, &sources, "cancelled", "error", message);
                        }
                        _ => self.ended(&record, &sources, "cancelled", "", String::new()),
                    }
                }
                Ok(Stop::Ended)
            }
        }
    }

    /// Shows the running run; a Pause or Cancel click shows until the run stops for it.
    fn show(&self, view: &RunView) {
        self.view.send_modify(|shown| {
            let stopping = shown.stopping;
            *shown = RunView {
                stopping,
                ..view.clone()
            };
        });
    }

    /// What the person asked, as a source's outcome.
    fn wanted_outcome(&self) -> Outcome {
        match self.control().want {
            Want::Cancel => Outcome::Cancelled,
            _ => Outcome::Paused("", String::new()),
        }
    }

    /// Counts each mail source that has no count yet, once, and keeps the count. `false` when
    /// the person stopped the run meanwhile.
    fn count(&self, state: &mut RunState, sources: &mut [SourceState]) -> Result<bool, String> {
        for source in sources.iter_mut() {
            if source.kind != MAIL || source.done || source.total != Total::Unknown {
                continue;
            }
            if self.stop.load(Ordering::Acquire) {
                return Ok(false);
            }
            let spec = mail_spec(source)?;
            let total = match hyperbox_migrate::count(&spec.store, &self.stop) {
                Ok(counts) => Total::Counted(counts.iter().map(|c| c.messages).sum()),
                Err(_) if self.stop.load(Ordering::Acquire) => return Ok(false),
                Err(e) => {
                    log::warn!("an import source did not count: {e}");
                    Total::Failed
                }
            };
            state
                .set_total(source.id, total)
                .map_err(state_failed)?;
            source.total = total;
            self.point("counted");
        }
        Ok(true)
    }

    /// The messages of the account on this computer; `None` when the store did not answer.
    fn stored(&self, account: AccountId) -> Option<u64> {
        use hyperbox_core::contract::store::Store;
        let counted = self.service.block_on(
            self.service
                .store_read(move |store| Ok(store.remote_ids(account)?.len() as u64)),
        );
        match counted {
            Some(Ok(n)) => Some(n),
            Some(Err(e)) => {
                log::warn!("the mail on this computer was not counted: {e}");
                None
            }
            None => None,
        }
    }

    /// Imports one mail source from its position, batch by batch.
    #[allow(clippy::too_many_arguments)]
    fn mail(
        &self,
        state: &mut RunState,
        run: RunId,
        sources: &mut [SourceState],
        folders: &[u32],
        index: usize,
        account: AccountId,
        view: &mut RunView,
    ) -> Result<Outcome, String> {
        let source = sources[index].clone();
        let spec = mail_spec(&source)?;
        if let Some(outcome) = cannot_reach(&spec.store) {
            return Ok(outcome);
        }
        let mut reader = hyperbox_migrate::read(&spec.store, source.position.clone());
        let mut problems_before = source.problems;
        loop {
            match self.control().want {
                Want::Cancel => return Ok(Outcome::Cancelled),
                Want::Pause => return Ok(Outcome::Paused("", String::new())),
                Want::Run => {}
            }
            if self.disk_full(0) {
                return Ok(disk_full());
            }
            let read = self.read_batch(&mut reader, &spec, &sources[index].position);
            self.point("read");
            let result = if read.items.is_empty() {
                BatchResult::default()
            } else {
                let before = self.stored(account);
                let noted = match before {
                    Some(before) => Some(
                        state
                            .begin_batch(source.id, before)
                            .map_err(state_failed)?,
                    ),
                    None => None,
                };
                match self
                    .service
                    .block_on(self.service.import_batch(account, read.items.clone()))
                {
                    Ok(mut result) => {
                        // A batch done again after a cut: what its first try added is added.
                        if let (Some(before), Some(noted)) = (before, noted) {
                            let first = usize::try_from(before.saturating_sub(noted))
                                .unwrap_or(usize::MAX)
                                .min(result.existing);
                            result.added += first;
                            result.existing -= first;
                        }
                        result
                    }
                    Err(e) if self.disk_full(read.bytes) => {
                        log::warn!("an import batch did not save: {e}");
                        return Ok(disk_full());
                    }
                    Err(Error::Invalid(e) | Error::NotFound(e)) => {
                        log::warn!("an import batch was refused: {e}");
                        let gone = !self
                            .service
                            .account(account)
                            .is_some_and(|a| a.is_local());
                        return Ok(Outcome::Ended(
                            if gone { ACCOUNT_GONE } else { NOT_SAVED }.into(),
                        ));
                    }
                    Err(e) => {
                        log::warn!("an import batch did not save: {e}");
                        return Ok(Outcome::Paused("error", NOT_SAVED_NOW.into()));
                    }
                }
            };
            self.point("saved");
            let not_mail = result
                .unreadable
                .iter()
                .filter_map(|&i| read.items.get(i))
                .map(|item| Problem {
                    folder: item.folder.clone(),
                    bytes: item.raw.clone(),
                    reason: "It is not a mail message.".into(),
                });
            let found: Vec<Problem> = read.problems.iter().cloned().chain(not_mail).collect();
            let mut problems = Vec::new();
            for (n, problem) in found.iter().enumerate() {
                let file = self.keep_problem(run, &source, problems_before + n as u64 + 1, problem);
                problems.push(NewProblem {
                    folder: problem.folder.clone(),
                    reason: problem.reason.clone(),
                    file,
                });
            }
            let batch = Batch {
                added: result.added as u64,
                existing: result.existing as u64,
                copies: result.copies as u64,
                skipped: read.skipped,
                problems,
                next: read.next.clone(),
                done: read.done,
            };
            state.record(source.id, &batch).map_err(state_failed)?;
            self.point("recorded");
            problems_before += batch.problems.len() as u64;
            let held = &mut sources[index];
            held.added += batch.added;
            held.existing += batch.existing;
            held.copies += batch.copies;
            held.skipped += batch.skipped;
            held.problems += batch.problems.len() as u64;
            held.position = batch.next.clone();
            held.done = batch.done;
            held.pending_before = None;
            view.count(sources, folders);
            self.show(view);
            if read.lost {
                return Ok(gone(&spec.store));
            }
            if let Some(reason) = read.stopped {
                log::warn!("an import source did not read for now: {reason}");
                return Ok(Outcome::Paused(
                    "error",
                    format!(
                        "Hyperbox could not read {} for now. Check the disk, then continue the \
                         import.",
                        spec.store.label
                    ),
                ));
            }
            if read.done {
                return Ok(Outcome::Done);
            }
        }
    }

    /// The next batch of `reader`: at most `limits` messages or bytes, its problems, and where
    /// the source goes on after it. A folder that is gone because the whole store is gone (a
    /// disk that was unplugged) ends the batch before it, with `lost`.
    fn read_batch(&self, reader: &mut Reader, spec: &MailSpec, at: &Position) -> ReadBatch {
        let mut batch = ReadBatch {
            next: at.clone(),
            ..ReadBatch::default()
        };
        loop {
            if batch.items.len() >= self.limits.messages || batch.bytes >= self.limits.bytes {
                break;
            }
            let Some(item) = reader.next() else {
                batch.done = true;
                break;
            };
            let missing = matches!(
                &item,
                Item::Skipped { .. } | Item::Problem { reason: ProblemReason::Io(_), .. }
            );
            if missing && store_gone(&spec.store) {
                batch.lost = true;
                break;
            }
            batch.next = item.next();
            match item {
                Item::Message(m) => {
                    batch.bytes += m.raw.len();
                    batch.items.push(ImportItem {
                        folder: in_store(&spec.store, m.folder),
                        role: m.role,
                        raw: m.raw,
                        flags: m.flags,
                    });
                }
                Item::Problem {
                    folder,
                    bytes,
                    reason,
                    ..
                } => batch.problems.push(Problem {
                    folder: in_store(&spec.store, folder),
                    bytes,
                    reason: reason_text(&reason),
                }),
                Item::Skipped { .. } => batch.skipped += 1,
                Item::Stopped { reason, .. } => {
                    batch.stopped = Some(reason);
                    break;
                }
            }
        }
        batch
    }

    /// The disk under the data folder has less than the margin (plus `more` bytes) free.
    fn disk_full(&self, more: usize) -> bool {
        (self.free)(&self.data).is_ok_and(|free| free < MARGIN + more as u64)
    }

    /// Keeps the bytes of a message that did not import: `<data>/import-problems/<run>/<source>-
    /// <n>.eml`, written whole under a temporary name. The same problem after a cut gets the
    /// same name, so it is kept once. `None` when there are no bytes, or they could not be kept.
    fn keep_problem(
        &self,
        run: RunId,
        source: &SourceState,
        number: u64,
        problem: &Problem,
    ) -> Option<String> {
        if problem.bytes.is_empty() {
            return None;
        }
        let dir = problems_folder(&self.data, Some(run.0));
        let path = dir.join(format!("{}-{number:06}.eml", source.id.0));
        let kept = std::fs::create_dir_all(&dir).and_then(|()| {
            match hyperbox_migrate::write_new(&path, &problem.bytes) {
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
                other => other,
            }
        });
        match kept {
            Ok(()) => Some(path.display().to_string()),
            Err(e) => {
                log::warn!("an unreadable message was not kept: {e}");
                None
            }
        }
    }

    /// Imports the signatures of a source: each one whose address is an address of an account
    /// becomes that address's `Custom` signature (docs/adr/0025). An address that has a
    /// signature keeps it (`existing`), and one with no account is `skipped`.
    fn signatures(
        &self,
        state: &mut RunState,
        sources: &mut [SourceState],
        index: usize,
    ) -> Result<Outcome, String> {
        let source = &sources[index];
        let list: Vec<SignatureSpec> = serde_json::from_str(&source.spec).map_err(|e| {
            log::warn!("the signatures of an import did not read: {e}");
            SOURCE_UNREADABLE.to_owned()
        })?;
        let mut batch = Batch {
            done: true,
            ..Batch::default()
        };
        for signature in &list {
            let owner = self.service.accounts().into_iter().find(|a| {
                !a.is_local()
                    && crate::compose::sender::addresses(a).iter().any(|own| {
                        own.email
                            .trim()
                            .eq_ignore_ascii_case(signature.address.trim())
                    })
            });
            let Some(owner) = owner else {
                batch.skipped += 1;
                continue;
            };
            if crate::compose::sender::stored_signature(&owner, &signature.address).is_some() {
                batch.existing += 1;
                continue;
            }
            let Some(stored) = stored_signature(signature) else {
                batch.problems.push(NewProblem {
                    folder: Vec::new(),
                    reason: format!("The signature of {} holds no text.", signature.address),
                    file: None,
                });
                continue;
            };
            let saved = self.service.block_on(self.service.save_designed_signature(
                owner.id,
                &signature.address,
                stored,
            ));
            match saved {
                Ok(()) => batch.added += 1,
                Err(e) => {
                    log::warn!("an imported signature was not saved: {e}");
                    batch.problems.push(NewProblem {
                        folder: Vec::new(),
                        reason: format!(
                            "Hyperbox could not save the signature of {}.",
                            signature.address
                        ),
                        file: None,
                    });
                }
            }
        }
        state.record(source.id, &batch).map_err(state_failed)?;
        let held = &mut sources[index];
        held.added += batch.added;
        held.existing += batch.existing;
        held.skipped += batch.skipped;
        held.problems += batch.problems.len() as u64;
        held.done = true;
        Ok(Outcome::Done)
    }

    /// Shows a run as paused for `reason`, and keeps it paused with why in the state.
    fn pause_for(&self, run: RunId, reason: &'static str, message: String) {
        match self.open_state() {
            Ok(mut state) => {
                if let Err(e) = state.pause(run, reason, &message) {
                    log::warn!("the import state did not pause: {e}");
                }
            }
            Err(e) => log::warn!("the import state did not open: {e}"),
        }
        self.view.send_modify(|view| {
            view.state = "paused";
            view.reason = reason;
            view.message = message;
            view.stopping = "";
            view.id = run.0;
        });
    }

    /// Cancels the run that is running or paused in the state, with no driver: it ends at once.
    fn cancel_unfinished(&self) {
        let ended = self.open_state().and_then(|mut state| {
            let Some(run) = state.unfinished()? else {
                return Ok(None);
            };
            state.set_status(run.id, RunStatus::Cancelled)?;
            Ok(Some((state.run(run.id)?, state.sources(run.id)?)))
        });
        match ended {
            Ok(Some((Some(run), sources))) => self.ended(&run, &sources, "cancelled", "", String::new()),
            Ok(_) => {}
            Err(e) => log::warn!("the import state did not change: {e}"),
        }
    }

    /// Shows a run that ended, and makes it the last run.
    fn ended(
        &self,
        run: &hyperbox_migrate::Run,
        sources: &[SourceState],
        state: &'static str,
        reason: &'static str,
        message: String,
    ) {
        let mut view = RunView::of(run, sources, state);
        view.reason = reason;
        view.message = message;
        view.finished_at = run.updated_ms;
        self.view.send_replace(view);
        self.publish_last();
    }

    /// Reads the last run that ended into `last`.
    fn publish_last(&self) {
        let last = (|| {
            let state = self.open_state()?;
            let Some(run) = state.last_finished()? else {
                return Ok(Value::Null);
            };
            let sources = state.sources(run.id)?;
            let view = RunView::of(&run, &sources, "done");
            let app = sources
                .iter()
                .filter_map(|s| match s.kind.as_str() {
                    MAIL => serde_json::from_str::<MailSpec>(&s.spec)
                        .ok()
                        .map(|m| m.app),
                    _ => Some(s.label.clone()),
                })
                .next()
                .unwrap_or_default();
            let problems = problems_folder(&self.data, Some(run.id.0));
            Ok::<_, hyperbox_migrate::StateError>(json!({
                "finishedAt": run.updated_ms,
                "state": if run.status == RunStatus::Done { "done" } else { "cancelled" },
                "app": app,
                "appId": run.app,
                "added": view.added,
                "existing": view.existing,
                "copies": view.copies,
                "problems": view.problems,
                "problemsPath": if problems.is_dir() { file_url(&problems) } else { String::new() },
                "sources": view.sources,
            }))
        })();
        match last {
            Ok(last) => {
                self.last.send_replace(last);
            }
            Err(e) => log::warn!("the last import did not read: {e}"),
        }
    }
}

/// A run state error for people; the error goes to the log.
fn state_failed(e: impl std::fmt::Display) -> String {
    log::warn!("the import state did not change: {e}");
    STATE_FAILED.into()
}

/// Logs what failed and gives the words for people: the run pauses, and Continue tries again.
fn fail(what: &str, e: impl std::fmt::Display) -> String {
    log::warn!("{what}: {e}");
    STOPPED_AFTER_ERROR.into()
}

/// The spec of a mail source.
fn mail_spec(source: &SourceState) -> Result<MailSpec, String> {
    serde_json::from_str(&source.spec).map_err(|e| {
        log::warn!("an import source did not read: {e}");
        SOURCE_UNREADABLE.to_owned()
    })
}

/// Why a store cannot be read now, as an outcome: it is gone (a disk that is not there) or
/// closed to Hyperbox. `None` when it is there.
fn cannot_reach(store: &LocalStore) -> Option<Outcome> {
    if let Err(e) = std::fs::metadata(&store.root)
        && e.kind() == std::io::ErrorKind::PermissionDenied
    {
        return Some(Outcome::Paused(
            "access",
            format!(
                "Hyperbox cannot open {}. Give Hyperbox access to it, then continue.",
                store.root.display()
            ),
        ));
    }
    store_gone(store).then(|| gone(store))
}

/// The store is not there: its root is gone, or none of its folders is (an empty mount point).
fn store_gone(store: &LocalStore) -> bool {
    let absent = |path: &Path| {
        matches!(std::fs::symlink_metadata(path), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
    };
    absent(&store.root)
        || (!store.folders.is_empty() && store.folders.iter().all(|f| absent(&f.location)))
}

fn gone(store: &LocalStore) -> Outcome {
    Outcome::Paused(
        "error",
        format!(
            "Hyperbox cannot find {}. Connect the disk that holds it, then continue.",
            store.root.display()
        ),
    )
}

/// Where a run keeps the bytes of messages it could not read: `<data>/import-problems/<run>`,
/// or the folder of all runs.
pub(crate) fn problems_folder(data: &Path, run: Option<i64>) -> PathBuf {
    let all = data.join("import-problems");
    match run {
        Some(run) => all.join(run.to_string()),
        None => all,
    }
}

fn disk_full() -> Outcome {
    Outcome::Paused(
        "disk",
        "The disk of this computer is almost full. Make space, then continue.".into(),
    )
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// A message that did not import, with the bytes to keep.
#[derive(Debug, Clone, Default)]
struct Problem {
    folder: Vec<String>,
    bytes: Vec<u8>,
    reason: String,
}

#[derive(Default)]
struct ReadBatch {
    items: Vec<ImportItem>,
    problems: Vec<Problem>,
    skipped: u64,
    bytes: usize,
    next: Position,
    done: bool,
    stopped: Option<String>,
    /// The store went in the middle of the batch: `next` is where it went.
    lost: bool,
}

/// The folder path of a message in the account on this computer: under the store's name
/// ("Local Folders/Inbox"), unless the store's one folder is the store itself (a picked file).
pub(super) fn in_store(store: &LocalStore, folder: Vec<String>) -> Vec<String> {
    if folder.first() == Some(&store.label) {
        return folder;
    }
    std::iter::once(store.label.clone()).chain(folder).collect()
}

/// A reason in plain words for the problems list.
fn reason_text(reason: &ProblemReason) -> String {
    match reason {
        ProblemReason::Io(e) => format!("Hyperbox could not read it: {e}"),
        ProblemReason::TooLarge {
            file,
            offset,
            length,
        } => format!(
            "It is larger than Hyperbox reads ({}). It is in {} at byte {offset}.",
            size_text(*length),
            file.display()
        ),
        ProblemReason::NotMbox => "The file has text before its first message.".into(),
        ProblemReason::Empty => "The file is empty.".into(),
        ProblemReason::BadEmlx => "The .emlx file is damaged.".into(),
        ProblemReason::MissingParts(parts) => {
            format!("Parts of it are missing: {}.", parts.join(", "))
        }
    }
}

/// A size for people: "1.4 GB", "320 MB".
pub(crate) fn size_text(bytes: u64) -> String {
    const MB: f64 = 1_000_000.0;
    let mb = bytes as f64 / MB;
    if mb >= 1000.0 {
        format!("{:.1} GB", mb / 1000.0)
    } else {
        format!("{} MB", mb.ceil() as u64)
    }
}

/// A `file://` URL of a local path, for QML.
pub(crate) fn file_url(path: &Path) -> String {
    url::Url::from_file_path(path).map_or_else(|()| String::new(), String::from)
}

/// The stored form of an imported signature: a `Custom` design with the other app's HTML (or
/// its text as HTML) after the sanitizer, and its mail HTML. `None` when no text is left.
pub(crate) fn stored_signature(signature: &SignatureSpec) -> Option<Value> {
    let html = if signature.is_html {
        signature.body.clone()
    } else {
        text_html(&signature.body)
    };
    let clean = hyperbox_signature::sanitize(&html, &hyperbox_signature::Policy::default())
        .ok()?
        .html;
    // The first form of a stored signature reads as `Custom`, with its fields guessed from its
    // text, as ADR 0025 moves an old signature; it is stored in the current form.
    let custom = hyperbox_signature::Signature::from_stored(&json!({ "html": clean })).ok()?;
    let mut stored = custom.to_stored();
    stored[crate::compose::sender::MAIL_HTML] = Value::String(clean);
    crate::compose::sender::sending(&stored).map(|_| stored)
}

/// Plain text as HTML lines. The "-- " line above a signature is Hyperbox's to add.
fn text_html(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    let body = text
        .strip_prefix("-- \n")
        .or_else(|| text.strip_prefix("--\n"))
        .unwrap_or(&text);
    let lines: Vec<String> = body
        .lines()
        .map(|line| {
            line.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('"', "&quot;")
        })
        .collect();
    format!("<div>{}</div>", lines.join("<br>"))
}
