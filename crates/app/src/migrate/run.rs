//! The import run (docs/adr/0027): it reads other apps' local mail with `hyperbox_migrate::read`
//! and puts it in the account on this computer, batch by batch, on its own thread. The state is
//! `<data>/import.sqlite` (the profile's data folder, so each profile has its own). For each
//! batch: the store gets the messages ([`Service::import_batch`], which writes their files
//! first), then the problems get their files, then the run state gets the position after the
//! batch. A cut at any point repeats at most the last batch, which adds nothing twice.
//!
//! A run stops only between batches: the person pauses or cancels it, the disk is nearly full
//! (`reason: "disk"`), a source cannot be read for now (`"error"`, `"access"`). What the store
//! got stays. A run that was running when the app ended goes on by itself at the next start
//! ([`Importer::at_start`]); a paused one waits for Continue.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use hyperbox_backends::local::{BatchResult, ImportItem};
use hyperbox_core::contract::model::AccountId;
use hyperbox_migrate::{
    Batch, FoundSignature, Item, LocalStore, NewProblem, NewSource, Position, ProblemReason,
    Reader, RunId, RunState, RunStatus, SourceState,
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

/// What a new run imports: its sources in order, and the bytes of their mail.
#[derive(Debug, Clone, Default)]
pub(crate) struct Plan {
    sources: Vec<NewSource>,
    pub bytes: u64,
}

impl Plan {
    pub(crate) fn mail(&mut self, app: &str, store: LocalStore) {
        self.bytes += super::apps::store_bytes(&store);
        let label = store.label.clone();
        let spec = MailSpec {
            app: app.to_owned(),
            store,
        };
        self.sources.push(NewSource {
            kind: MAIL.into(),
            label,
            spec: serde_json::to_string(&spec).unwrap_or_default(),
        });
    }

    pub(crate) fn signatures(&mut self, app: &str, list: Vec<SignatureSpec>) {
        if list.is_empty() {
            return;
        }
        self.sources.push(NewSource {
            kind: SIGNATURES.into(),
            label: app.to_owned(),
            spec: serde_json::to_string(&list).unwrap_or_default(),
        });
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
    /// Why a run paused or did not start: `""`, `disk`, `error` or `access`.
    pub reason: &'static str,
    pub message: String,
    /// The source the run reads now.
    pub label: String,
    /// Messages read, and the messages of all sources (0 while not counted).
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
    pub id: i64,
    /// The signatures saved, the ones the address had already, the ones with no account.
    pub signatures: SignatureCounts,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub(crate) struct SignatureCounts {
    pub added: u64,
    pub existing: u64,
    pub skipped: u64,
}

impl RunView {
    pub(crate) fn idle() -> RunView {
        RunView {
            state: "idle",
            ..RunView::default()
        }
    }

    /// The counts of a run's sources.
    fn count(&mut self, sources: &[SourceState]) {
        let (mut added, mut existing, mut copies, mut problems, mut done) = (0, 0, 0, 0, 0);
        let mut signatures = SignatureCounts::default();
        for s in sources {
            if s.kind == SIGNATURES {
                signatures.added += s.added;
                signatures.existing += s.existing;
                signatures.skipped += s.skipped;
                continue;
            }
            added += s.added;
            existing += s.existing;
            copies += s.copies;
            problems += s.problems;
            done += s.added + s.existing + s.copies + s.skipped + s.problems;
        }
        self.added = added;
        self.existing = existing;
        self.copies = copies;
        self.problems = problems;
        self.done = done;
        self.signatures = signatures;
    }
}

/// What stops a run between two batches.
#[derive(Default)]
struct Control {
    /// A driver thread runs.
    driving: AtomicBool,
    /// Pause or cancel: the driver stops at the next batch (and a count stops at once).
    stop: AtomicBool,
    cancel: AtomicBool,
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
    control: Control,
    view: watch::Sender<RunView>,
    /// `Migrate.lastRun` (JSON), `null` before the first run ends.
    last: watch::Sender<Value>,
    /// The driver thread, for tests that wait for it.
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
    /// What a test does at each point of a batch (`read`, `saved`, `recorded`).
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
                control: Control::default(),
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

    /// The free bytes on the data folder's disk; 0 when it cannot be read.
    pub(crate) fn free(&self) -> u64 {
        (self.inner.free)(&self.inner.data).unwrap_or(0)
    }

    /// Where a run keeps the bytes of messages it could not read: `<data>/import-problems/<run>`,
    /// or the folder of all runs.
    pub(crate) fn problems_folder(&self, run: Option<i64>) -> PathBuf {
        problems_folder(&self.inner.data, run)
    }

    /// At the start of the app: a run that was running goes on, a paused one shows and waits.
    /// Blocks on the run state file: call it off the GUI thread.
    pub(crate) fn at_start(&self) {
        let inner = &self.inner;
        let found = inner.open_state().and_then(|state| {
            let run = state.unfinished()?;
            let sources = match &run {
                Some(run) => state.sources(run.id)?,
                None => Vec::new(),
            };
            Ok((run, sources))
        });
        inner.publish_last();
        match found {
            Ok((Some(run), _)) if run.status == RunStatus::Running => self.drive(run.id),
            Ok((Some(run), sources)) => {
                let mut view = RunView {
                    state: "paused",
                    id: run.id.0,
                    started_at: run.started_ms,
                    ..RunView::default()
                };
                view.count(&sources);
                inner.view.send_replace(view);
            }
            Ok((None, _)) => {}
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
        if inner.control.driving.swap(true, Ordering::AcqRel) {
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
            Ok(Ok(state.start(&plan.sources)?))
        })();
        match started {
            Ok(Ok(run)) => {
                self.spawn(run);
                Ok(())
            }
            Ok(Err(message)) => {
                inner.control.driving.store(false, Ordering::Release);
                if !message.is_empty() {
                    return Err(message);
                }
                let needed = plan.bytes + plan.bytes / 10 + MARGIN;
                inner.view.send_replace(RunView {
                    state: "idle",
                    reason: "disk",
                    message: format!(
                        "This import needs {} free on this computer.",
                        size_text(needed)
                    ),
                    bytes_needed: needed,
                    ..RunView::default()
                });
                Err("The disk is too full for this import.".into())
            }
            Err(e) => {
                inner.control.driving.store(false, Ordering::Release);
                Err(format!("Hyperbox could not keep the import state: {e}"))
            }
        }
    }

    /// Continue: the paused run goes on from its positions.
    pub(crate) fn resume(&self) {
        let paused = self.inner.open_state().and_then(|state| state.unfinished());
        match paused {
            Ok(Some(run)) => self.drive(run.id),
            Ok(None) => {}
            Err(e) => log::warn!("the import state did not read: {e}"),
        }
    }

    /// The run stops after the batch it imports now, and waits for Continue.
    pub(crate) fn pause(&self) {
        let control = &self.inner.control;
        if control.driving.load(Ordering::Acquire) {
            control.stop.store(true, Ordering::Release);
        }
    }

    /// The run stops after its batch and ends: what it imported stays. A paused run ends at once.
    /// Blocks on the run state when no run is running: call it off the GUI thread.
    pub(crate) fn cancel(&self) {
        let inner = &self.inner;
        let control = &inner.control;
        if control.driving.load(Ordering::Acquire) {
            control.cancel.store(true, Ordering::Release);
            control.stop.store(true, Ordering::Release);
            return;
        }
        let ended = inner.open_state().and_then(|mut state| {
            let Some(run) = state.unfinished()? else {
                return Ok(None);
            };
            state.set_status(run.id, RunStatus::Cancelled)?;
            Ok(Some((state.run(run.id)?, state.sources(run.id)?)))
        });
        match ended {
            Ok(Some((Some(run), sources))) => inner.ended(&run, &sources, "cancelled", 0),
            Ok(_) => {}
            Err(e) => log::warn!("the import state did not change: {e}"),
        }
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
        let handle = self
            .inner
            .thread
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(handle) = handle {
            handle.join().expect("the import thread ends");
        }
    }

    /// Runs `run` on a driver thread, unless one runs.
    fn drive(&self, run: RunId) {
        if self.inner.control.driving.swap(true, Ordering::AcqRel) {
            return;
        }
        self.spawn(run);
    }

    /// Starts the driver thread; `driving` is set.
    fn spawn(&self, run: RunId) {
        let inner = Arc::clone(&self.inner);
        inner.control.stop.store(false, Ordering::Release);
        inner.control.cancel.store(false, Ordering::Release);
        let started = std::thread::Builder::new()
            .name("hyperbox-import".into())
            .spawn({
                let inner = Arc::clone(&inner);
                move || {
                    crate::platform::current().lower_priority();
                    if let Err(e) = inner.run(run) {
                        log::warn!("the import paused: {e}");
                        inner.pause_for(run, "error", format!("Hyperbox paused the import: {e}"));
                    }
                    inner.control.driving.store(false, Ordering::Release);
                }
            });
        match started {
            Ok(handle) => {
                *inner.thread.lock().unwrap_or_else(PoisonError::into_inner) = Some(handle);
            }
            Err(e) => {
                log::warn!("the import thread did not start: {e}");
                inner.control.driving.store(false, Ordering::Release);
            }
        }
    }
}

type StateResult<T> = Result<T, hyperbox_migrate::StateError>;

impl Inner {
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

    /// The run, from its first source not done to its end or a stop.
    fn run(&self, run: RunId) -> Result<(), String> {
        let mut state = self.open_state().map_err(|e| e.to_string())?;
        state
            .set_status(run, RunStatus::Running)
            .map_err(|e| e.to_string())?;
        let record = state
            .run(run)
            .map_err(|e| e.to_string())?
            .ok_or("the run is gone")?;
        let mut sources = state.sources(run).map_err(|e| e.to_string())?;
        let mut view = RunView {
            state: "running",
            id: run.0,
            started_at: record.started_ms,
            ..RunView::default()
        };
        view.count(&sources);
        self.view.send_replace(view.clone());

        let has_mail = sources.iter().any(|s| s.kind == MAIL && !s.done);
        let account = if has_mail {
            match self.service.block_on(self.service.local_account(true)) {
                Ok(Some(id)) => Some(id),
                Ok(None) => return Err("the account on this computer is missing".into()),
                Err(e) => return Err(e.to_string()),
            }
        } else {
            None
        };
        view.total = self.total(&sources);
        self.view.send_replace(view.clone());

        for index in 0..sources.len() {
            if sources[index].done {
                continue;
            }
            view.label = sources[index].label.clone();
            self.view.send_replace(view.clone());
            let outcome = match sources[index].kind.as_str() {
                MAIL => self.mail(
                    &mut state,
                    run,
                    &mut sources,
                    index,
                    account.ok_or("no account")?,
                    &mut view,
                )?,
                SIGNATURES => self.signatures(&mut state, &mut sources, index)?,
                other => return Err(format!("a source of an unknown kind ({other})")),
            };
            view.count(&sources);
            match outcome {
                Outcome::Done => {}
                Outcome::Paused(reason, message) => {
                    state
                        .set_status(run, RunStatus::Paused)
                        .map_err(|e| e.to_string())?;
                    self.view.send_replace(RunView {
                        state: "paused",
                        reason,
                        message,
                        ..view
                    });
                    return Ok(());
                }
                Outcome::Cancelled => {
                    state
                        .set_status(run, RunStatus::Cancelled)
                        .map_err(|e| e.to_string())?;
                    let record = state.run(run).map_err(|e| e.to_string())?;
                    if let Some(record) = record {
                        self.ended(&record, &sources, "cancelled", view.total);
                    }
                    return Ok(());
                }
            }
        }
        state
            .set_status(run, RunStatus::Done)
            .map_err(|e| e.to_string())?;
        if let Some(record) = state.run(run).map_err(|e| e.to_string())? {
            self.ended(&record, &sources, "done", view.total);
        }
        Ok(())
    }

    /// The messages of every mail source, for the progress: 0 when a count failed or stopped.
    fn total(&self, sources: &[SourceState]) -> u64 {
        let mut total = 0;
        for source in sources.iter().filter(|s| s.kind == MAIL) {
            let Ok(spec) = serde_json::from_str::<MailSpec>(&source.spec) else {
                return 0;
            };
            match hyperbox_migrate::count(&spec.store, &self.control.stop) {
                Ok(counts) => total += counts.iter().map(|c| c.messages).sum::<u64>(),
                Err(_) => return 0,
            }
        }
        total
    }

    /// Imports one mail source from its position, batch by batch.
    fn mail(
        &self,
        state: &mut RunState,
        run: RunId,
        sources: &mut [SourceState],
        index: usize,
        account: AccountId,
        view: &mut RunView,
    ) -> Result<Outcome, String> {
        let source = sources[index].clone();
        let spec: MailSpec = serde_json::from_str(&source.spec)
            .map_err(|_| "the import state of a source does not read".to_owned())?;
        if let Err(e) = std::fs::metadata(&spec.store.root)
            && e.kind() == std::io::ErrorKind::PermissionDenied
        {
            return Ok(Outcome::Paused(
                "access",
                format!(
                    "Hyperbox cannot open {}. Give Hyperbox access to it, then continue.",
                    spec.store.root.display()
                ),
            ));
        }
        let mut reader = hyperbox_migrate::read(&spec.store, source.position.clone());
        let mut problems_before = source.problems;
        loop {
            if self.control.cancel.load(Ordering::Acquire) {
                return Ok(Outcome::Cancelled);
            }
            if self.control.stop.load(Ordering::Acquire) {
                return Ok(Outcome::Paused("", String::new()));
            }
            if self.disk_full(0) {
                return Ok(disk_full());
            }
            let read = self.read_batch(&mut reader, &spec, &sources[index].position);
            self.point("read");
            let result = if read.items.is_empty() {
                BatchResult::default()
            } else {
                match self
                    .service
                    .block_on(self.service.import_batch(account, read.items.clone()))
                {
                    Ok(result) => result,
                    Err(e) if self.disk_full(read.bytes) => {
                        log::warn!("an import batch did not save: {e}");
                        return Ok(disk_full());
                    }
                    Err(e) => {
                        return Ok(Outcome::Paused(
                            "error",
                            format!("Hyperbox could not save the mail: {e}"),
                        ));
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
            state.record(source.id, &batch).map_err(|e| e.to_string())?;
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
            view.count(sources);
            self.view.send_replace(view.clone());
            if let Some(reason) = read.stopped {
                return Ok(Outcome::Paused(
                    "error",
                    format!("Hyperbox could not read the mail for now: {reason}"),
                ));
            }
            if read.done {
                return Ok(Outcome::Done);
            }
        }
    }

    /// The next batch of `reader`: at most `limits` messages or bytes, its problems, and where
    /// the source goes on after it.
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
        let list: Vec<SignatureSpec> = serde_json::from_str(&source.spec)
            .map_err(|_| "the import state of a source does not read".to_owned())?;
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
                Err(e) => batch.problems.push(NewProblem {
                    folder: Vec::new(),
                    reason: format!("The signature of {} was not saved: {e}", signature.address),
                    file: None,
                }),
            }
        }
        state.record(source.id, &batch).map_err(|e| e.to_string())?;
        let held = &mut sources[index];
        held.added += batch.added;
        held.existing += batch.existing;
        held.skipped += batch.skipped;
        held.problems += batch.problems.len() as u64;
        held.done = true;
        Ok(Outcome::Done)
    }

    /// Shows a run as paused for `reason`, and keeps it paused in the state.
    fn pause_for(&self, run: RunId, reason: &'static str, message: String) {
        if let Ok(mut state) = self.open_state() {
            let _ = state.set_status(run, RunStatus::Paused);
        }
        self.view.send_modify(|view| {
            view.state = "paused";
            view.reason = reason;
            view.message = message;
            view.id = run.0;
        });
    }

    /// Shows a run that ended (`total`: its count, 0 when not known), and makes it the last run.
    fn ended(
        &self,
        run: &hyperbox_migrate::Run,
        sources: &[SourceState],
        state: &'static str,
        total: u64,
    ) {
        let mut view = RunView {
            state,
            id: run.id.0,
            started_at: run.started_ms,
            finished_at: run.updated_ms,
            ..RunView::default()
        };
        view.count(sources);
        view.total = total.max(view.done);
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
            let mut view = RunView::default();
            view.count(&sources);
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
                "app": app,
                "added": view.added,
                "existing": view.existing,
                "problems": view.problems,
                "problemsPath": if problems.is_dir() { file_url(&problems) } else { String::new() },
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

/// `<data>/import-problems/<run>`, or the folder of all runs.
fn problems_folder(data: &Path, run: Option<i64>) -> PathBuf {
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
