//! The attachment cache and attachment downloads (contract v11).
//!
//! Files and their thumbnails live in a private folder of the profile: `<message>-<part>/<name>`
//! and `<message>-<part>/.thumbnail.png`, folders 0700 and files 0600. The store keeps a record
//! of each file; a file without a record is deleted (left from a removed Message, a removed
//! Account, or a crash). A download is written to `.partial/` first and renamed into place
//! with its record in one store call, so a cut-off download never leaves a file that looks
//! whole. The cache holds at most `cap` bytes: the least recently used files go first.
//!
//! One download per file: a person's request and the background join the same transfer. A
//! download ends when nobody waits for it any more (the previewer closed), and a person's
//! request takes over a background download that has not received a byte yet at once.
//!
//! The background prefetch downloads files of at most `prefetch_max` bytes in the sync window,
//! one at a time, newest Message first: only after the Account's first sync, never on a
//! metered connection or in power-saver mode, never a file the app refuses (`may_prefetch`),
//! and only 5 s after the person's last input. It uses [`Priority::Background`] (the lowest
//! quota lane, or the IMAP connection only while sync leaves it free).

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use hyperbox_core::contract::model::{AccountId, AttachmentInfo, MessageId};
use hyperbox_core::contract::source::{MailSource, Priority, Progress};
use hyperbox_core::contract::store::{CachedFile, CachedKind};
use hyperbox_core::contract::{Error, Result};
use hyperbox_core::private_fs;
use tokio::sync::{Notify, watch};
use tokio::task::AbortHandle;

use crate::db::Db;
use crate::{Engine, Event, Inner, SyncPhase};

/// Where interrupted downloads are written; cleared when the cache opens.
const PARTIAL: &str = ".partial";
const THUMBNAIL: &str = ".thumbnail.png";
/// Input this recent pauses the background prefetch.
pub const QUIET: Duration = Duration::from_secs(5);
/// A busy IMAP connection is asked again after this.
const BUSY_RETRY: Duration = Duration::from_secs(2);
/// The prefetch looks for new files at least this often.
const IDLE_CHECK: Duration = Duration::from_secs(60);
/// After a failed background download, its file waits this long (gone: for this run).
const RETRY_FAILED: Duration = Duration::from_secs(10 * 60);
/// A file that is gone or refused is not asked again for this long.
const GONE: Duration = Duration::from_secs(24 * 60 * 60);
/// The sync window when the source has none.
const DEFAULT_WINDOW_DAYS: u32 = 14;

/// How the app sets up the attachment cache ([`Engine::open_files`]).
pub struct FileOptions {
    /// A folder in the profile; made owner-only, and refused when others can enter it.
    pub dir: PathBuf,
    /// Bytes the cache may keep (files and thumbnails).
    pub cap: u64,
    /// The largest file the background downloads.
    pub prefetch_max: u64,
    /// Whether the background may download this file (the app refuses files that run code).
    pub may_prefetch: Box<dyn Fn(&AttachmentInfo) -> bool + Send + Sync>,
    /// The time since the person's last input.
    pub quiet_for: Box<dyn Fn() -> Duration + Send + Sync>,
}

type Key = (MessageId, String);

pub(crate) struct Files {
    dir: PathBuf,
    cap: u64,
    prefetch_max: u64,
    may_prefetch: Box<dyn Fn(&AttachmentInfo) -> bool + Send + Sync>,
    quiet_for: Box<dyn Fn() -> Duration + Send + Sync>,
    metered: AtomicBool,
    power_saver: AtomicBool,
    downloads: Mutex<HashMap<Key, Arc<Download>>>,
    /// Background downloads that failed, and when they may go again.
    failed: Mutex<HashMap<Key, tokio::time::Instant>>,
    /// Wakes the prefetch: new mail, a change of the metered or power-saver state.
    wake: Notify,
    /// Names the partial files of this run.
    partials: AtomicU64,
}

/// One transfer, shared by everybody who waits for it.
struct Download {
    progress: watch::Sender<(u64, u64)>,
    done: watch::Sender<Option<Result<PathBuf>>>,
    state: Mutex<Waiting>,
}

struct Waiting {
    people: usize,
    background: bool,
    priority: Priority,
    task: Option<AbortHandle>,
}

/// One waiter; dropping it (a cancelled request) ends the transfer when nobody else waits.
struct Claim {
    files: Arc<Files>,
    key: Key,
    download: Arc<Download>,
    priority: Priority,
}

impl Drop for Claim {
    fn drop(&mut self) {
        let mut state = self.download.lock();
        match self.priority {
            Priority::Now => state.people -= 1,
            Priority::Background => state.background = false,
        }
        if state.people == 0 && !state.background {
            if let Some(task) = state.task.take() {
                task.abort();
            }
            drop(state);
            self.files.forget_download(&self.key, &self.download);
        }
    }
}

impl Download {
    fn lock(&self) -> std::sync::MutexGuard<'_, Waiting> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Files {
    fn forget_download(&self, key: &Key, download: &Arc<Download>) {
        let mut all = self
            .downloads
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if all.get(key).is_some_and(|d| Arc::ptr_eq(d, download)) {
            all.remove(key);
        }
    }

    fn busy_for_people(&self) -> bool {
        self.downloads
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .any(|d| d.lock().people > 0)
    }
}

impl Engine {
    /// Opens the attachment cache in `options.dir` and starts the background prefetch. Clears
    /// interrupted downloads and the files that have no record. Call it once.
    pub async fn open_files(&self, options: FileOptions) -> Result<()> {
        let dir = options.dir.clone();
        let storage = |e: std::io::Error| Error::Storage(format!("{}: {e}", dir.display()));
        let root = dir.clone();
        tokio::task::spawn_blocking(move || -> std::io::Result<()> {
            private_root(&root)?;
            let partial = root.join(PARTIAL);
            if std::fs::symlink_metadata(&partial).is_ok() {
                remove_any(&partial)?;
            }
            private_dir(&root, PARTIAL).map(drop)
        })
        .await
        .map_err(|e| Error::Storage(e.to_string()))?
        .map_err(storage)?;
        let files = Arc::new(Files {
            dir: options.dir,
            cap: options.cap,
            prefetch_max: options.prefetch_max,
            may_prefetch: options.may_prefetch,
            quiet_for: options.quiet_for,
            metered: AtomicBool::new(*self.inner.metered.borrow()),
            power_saver: AtomicBool::new(*self.inner.power_saver.borrow()),
            downloads: Mutex::default(),
            failed: Mutex::default(),
            wake: Notify::new(),
            partials: AtomicU64::new(0),
        });
        if self.inner.files.set(Arc::clone(&files)).is_err() {
            return Err(Error::Invalid(
                "The attachment cache is open already.".into(),
            ));
        }
        sweep(&self.inner.db, &files).await?;
        let weak = Arc::downgrade(&self.inner);
        self.inner.runtime.spawn(prefetch(weak, files));
        Ok(())
    }

    /// The desktop says whether the connection is metered: the background prefetch stops while
    /// it is.
    pub fn set_metered(&self, metered: bool) {
        self.inner.metered.send_if_modified(|old| {
            let changed = *old != metered;
            *old = metered;
            changed
        });
        if let Some(files) = self.inner.files.get() {
            files.metered.store(metered, Ordering::Relaxed);
            files.wake.notify_one();
        }
    }

    /// The desktop says whether its power profile is power-saver: the background prefetch and
    /// the calendar window sync wait while it is. A person's refresh and download, and the
    /// queued calendar changes, still go.
    pub fn set_power_saver(&self, on: bool) {
        self.inner.power_saver.send_if_modified(|old| {
            let changed = *old != on;
            *old = on;
            changed
        });
        if let Some(files) = self.inner.files.get() {
            files.power_saver.store(on, Ordering::Relaxed);
            files.wake.notify_one();
        }
    }

    /// The file of one attachment on this computer: from the cache, else downloaded into it.
    /// `progress` gets the bytes as they arrive. Dropping the future cancels the download
    /// unless someone else waits for it. `Error::NotFound` when the Message has no such part;
    /// `Error::Invalid` before [`Engine::open_files`] or when the Account does not sync.
    pub async fn attachment_file(
        &self,
        message: MessageId,
        part: &str,
        priority: Priority,
        progress: impl Fn(u64, u64) + Send + Sync,
    ) -> Result<PathBuf> {
        let files = self.files()?;
        if let Some(path) = self.cached(message, part, CachedKind::File).await? {
            return Ok(path);
        }
        let claim = self.claim(&files, message, part, priority).await?;
        let mut done = claim.download.done.subscribe();
        let mut moved = claim.download.progress.subscribe();
        loop {
            if let Some(result) = done.borrow_and_update().clone() {
                return result;
            }
            let (got, of) = *moved.borrow_and_update();
            if got > 0 || of > 0 {
                progress(got, of);
            }
            tokio::select! {
                _ = done.changed() => {}
                _ = moved.changed() => {}
            }
        }
    }

    /// The cached file of an attachment, without a download.
    pub async fn cached_attachment(
        &self,
        message: MessageId,
        part: &str,
    ) -> Result<Option<PathBuf>> {
        self.files()?;
        self.cached(message, part, CachedKind::File).await
    }

    /// The cached thumbnail of an attachment.
    pub async fn thumbnail(&self, message: MessageId, part: &str) -> Result<Option<PathBuf>> {
        self.files()?;
        self.cached(message, part, CachedKind::Thumbnail).await
    }

    /// Keeps a thumbnail (a PNG the app made from the cached file) in the cache.
    pub async fn add_thumbnail(
        &self,
        message: MessageId,
        part: &str,
        png: Vec<u8>,
    ) -> Result<PathBuf> {
        let files = self.files()?;
        let partial = write_partial(&files, message, part, png).await?;
        commit(
            &self.inner.db,
            &files,
            message,
            part,
            CachedKind::Thumbnail,
            THUMBNAIL.into(),
            partial,
        )
        .await
    }

    pub(crate) async fn sweep_files(&self) {
        if let Some(files) = self.inner.files.get()
            && let Err(e) = sweep(&self.inner.db, files).await
        {
            log::warn!("the attachment cache was not cleared: {e}");
        }
    }

    fn files(&self) -> Result<Arc<Files>> {
        self.inner
            .files
            .get()
            .cloned()
            .ok_or_else(|| Error::Invalid("The attachment cache is not open.".into()))
    }

    async fn cached(
        &self,
        message: MessageId,
        part: &str,
        kind: CachedKind,
    ) -> Result<Option<PathBuf>> {
        let dir = self.files()?.dir.clone();
        let part = part.to_owned();
        let now = self.now();
        self.inner
            .db
            .call(move |s| {
                let Some(file) = s.store.cached_file(message, &part, kind, now)? else {
                    return Ok(None);
                };
                let path = dir.join(&file.path);
                // A file removed by hand is downloaded again.
                if std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
                    Ok(Some(path))
                } else {
                    s.store.forget_cached_file(message, &part, kind)?;
                    Ok(None)
                }
            })
            .await
    }

    fn now(&self) -> i64 {
        self.inner.clock.now_ms() / 1000
    }

    /// Joins the download of this file, or starts it.
    async fn claim(
        &self,
        files: &Arc<Files>,
        message: MessageId,
        part: &str,
        priority: Priority,
    ) -> Result<Claim> {
        let key = (message, part.to_owned());
        let existing = files
            .downloads
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
            .cloned();
        let start = match existing {
            Some(download) => {
                let mut state = download.lock();
                match priority {
                    Priority::Now => state.people += 1,
                    Priority::Background => state.background = true,
                }
                // A person takes over a background download that has no byte yet.
                let restart = priority == Priority::Now
                    && state.priority == Priority::Background
                    && download.progress.borrow().0 == 0;
                if restart {
                    if let Some(task) = state.task.take() {
                        task.abort();
                    }
                    state.priority = Priority::Now;
                }
                drop(state);
                let claim = Claim {
                    files: Arc::clone(files),
                    key,
                    download,
                    priority,
                };
                if !restart {
                    return Ok(claim);
                }
                claim
            }
            None => {
                let download = Arc::new(Download {
                    progress: watch::channel((0, 0)).0,
                    done: watch::channel(None).0,
                    state: Mutex::new(Waiting {
                        people: usize::from(priority == Priority::Now),
                        background: priority == Priority::Background,
                        priority,
                        task: None,
                    }),
                });
                let raced = {
                    let mut all = files
                        .downloads
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner);
                    let raced = all.contains_key(&key);
                    if !raced {
                        all.insert(key.clone(), Arc::clone(&download));
                    }
                    raced
                };
                if raced {
                    // Another request started it meanwhile: join that one.
                    return Box::pin(self.claim(files, message, part, priority)).await;
                }
                Claim {
                    files: Arc::clone(files),
                    key,
                    download,
                    priority,
                }
            }
        };
        let meta = {
            let id = message;
            self.inner
                .db
                .call(move |s| s.store.message(id).map(|(_, meta, _)| meta))
                .await
        };
        let meta = match meta {
            Ok(meta) => meta,
            Err(e) => {
                start.download.done.send_replace(Some(Err(e)));
                return Ok(start);
            }
        };
        let Some(info) = meta.attachments.iter().find(|a| a.part == part).cloned() else {
            start.download.done.send_replace(Some(Err(Error::NotFound(
                "The message has no such attachment.".into(),
            ))));
            return Ok(start);
        };
        let source = self
            .loops()
            .running
            .get(&meta.account)
            .map(|r| Arc::clone(&r.worker.source));
        let Some(source) = source else {
            start.download.done.send_replace(Some(Err(Error::Invalid(
                "The account does not sync.".into(),
            ))));
            return Ok(start);
        };
        let priority = start.download.lock().priority;
        let task = self.inner.runtime.spawn(transfer(
            self.inner.db.clone(),
            Arc::clone(files),
            Arc::clone(&start.download),
            source,
            meta.remote_id,
            info,
            message,
            priority,
        ));
        start.download.lock().task = Some(task.abort_handle());
        Ok(start)
    }
}

/// Downloads one file into the cache, then tells everybody who waits.
#[allow(clippy::too_many_arguments)]
async fn transfer(
    db: Db,
    files: Arc<Files>,
    download: Arc<Download>,
    source: Arc<dyn MailSource>,
    remote_id: String,
    info: AttachmentInfo,
    message: MessageId,
    priority: Priority,
) {
    let moved = Arc::clone(&download);
    let progress: &Progress = &move |got, of| {
        moved.progress.send_replace((got, of));
    };
    let bytes = loop {
        match source
            .fetch_attachment(&remote_id, &info.part, priority, progress)
            .await
        {
            Ok(Some(bytes)) => break Ok(bytes),
            Ok(None) => tokio::time::sleep(BUSY_RETRY).await,
            Err(e) => break Err(e),
        }
    };
    let result = match bytes {
        Ok(bytes) => match write_partial(&files, message, &info.part, bytes).await {
            Ok(partial) => {
                commit(
                    &db,
                    &files,
                    message,
                    &info.part,
                    CachedKind::File,
                    safe_name(&info.name),
                    partial,
                )
                .await
            }
            Err(e) => Err(e),
        },
        Err(e) => Err(e),
    };
    download.done.send_replace(Some(result));
    download.lock().task = None;
    files.forget_download(&(message, info.part), &download);
}

/// A partial file, removed when it is dropped before it was renamed into place.
struct Partial(PathBuf);

impl Drop for Partial {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

async fn write_partial(
    files: &Files,
    message: MessageId,
    part: &str,
    bytes: Vec<u8>,
) -> Result<Partial> {
    let n = files.partials.fetch_add(1, Ordering::Relaxed);
    let path = files
        .dir
        .join(PARTIAL)
        .join(format!("{}-{}-{n}", message.0, safe_name(part)));
    tokio::task::spawn_blocking(move || {
        let partial = Partial(path);
        let mut file = private_fs::file_options()
            .write(true)
            .create_new(true)
            .open(&partial.0)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        Ok(partial)
    })
    .await
    .map_err(|e| Error::Storage(e.to_string()))?
    .map_err(|e: std::io::Error| Error::Storage(e.to_string()))
}

/// Renames a written file into place and records it in one store call, then makes room.
async fn commit(
    db: &Db,
    files: &Arc<Files>,
    message: MessageId,
    part: &str,
    kind: CachedKind,
    name: String,
    partial: Partial,
) -> Result<PathBuf> {
    let files = Arc::clone(files);
    let part = part.to_owned();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    db.call(move |s| {
        let storage = |e: std::io::Error| Error::Storage(e.to_string());
        let folder = format!("{}-{}", message.0, safe_name(&part));
        let dir = private_dir(&files.dir, &folder).map_err(storage)?;
        let size = std::fs::metadata(&partial.0).map_err(storage)?.len();
        let path = dir.join(&name);
        std::fs::rename(&partial.0, &path).map_err(storage)?;
        let record = CachedFile {
            message,
            part: part.clone(),
            kind,
            path: format!("{folder}/{name}"),
            size,
        };
        if let Err(e) = s.store.add_cached_file(&record, now) {
            let _ = std::fs::remove_file(&path);
            remove_if_empty(&dir);
            return Err(e);
        }
        for gone in s.store.evict_cached_files(files.cap, (message, &part))? {
            remove_cached(&files.dir, &gone);
        }
        Ok(path)
    })
    .await
}

/// Deletes the files that have no record (a removed Message or Account, a crash).
async fn sweep(db: &Db, files: &Arc<Files>) -> Result<()> {
    let root = files.dir.clone();
    db.call(move |s| {
        let known: HashSet<String> = s.store.cached_paths()?.into_iter().collect();
        let entries = std::fs::read_dir(&root).map_err(|e| Error::Storage(e.to_string()))?;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == PARTIAL {
                continue;
            }
            let path = entry.path();
            let is_dir = std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir());
            if !is_dir {
                let _ = remove_any(&path);
                continue;
            }
            for file in std::fs::read_dir(&path).into_iter().flatten().flatten() {
                let rel = format!("{name}/{}", file.file_name().to_string_lossy());
                if !known.contains(&rel) {
                    let _ = remove_any(&file.path());
                }
            }
            remove_if_empty(&path);
        }
        Ok(())
    })
    .await
}

/// The background prefetch (module docs). It ends with the engine.
async fn prefetch(engine: Weak<Inner>, files: Arc<Files>) {
    loop {
        let wait = next_wait(&files);
        if !wait.is_zero() {
            tokio::select! {
                _ = tokio::time::sleep(wait) => {}
                _ = files.wake.notified() => {}
            }
            continue;
        }
        let Some(inner) = engine.upgrade() else {
            return;
        };
        let engine = Engine { inner };
        let next = match next_file(&engine, &files).await {
            Ok(next) => next,
            Err(e) => {
                log::warn!("the background download could not read the store: {e}");
                None
            }
        };
        let Some((message, part)) = next else {
            drop(engine);
            tokio::select! {
                _ = tokio::time::sleep(IDLE_CHECK) => {}
                _ = files.wake.notified() => {}
            }
            continue;
        };
        let result = engine
            .attachment_file(message, &part, Priority::Background, |_, _| {})
            .await;
        match result {
            Ok(_) => engine.emit(Event::AttachmentCached { message, part }),
            Err(e) => {
                drop(engine);
                let wait = match e {
                    // Gone, or a file the server refuses: not again in this run.
                    Error::NotFound(_) | Error::Rejected(_) | Error::Parse(_) => GONE,
                    _ => RETRY_FAILED,
                };
                files
                    .failed
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert((message, part), tokio::time::Instant::now() + wait);
                if e.is_transient() {
                    tokio::time::sleep(BUSY_RETRY * 15).await;
                }
            }
        }
    }
}

/// How long the prefetch must wait before its next file: the person acts, the connection is
/// metered, the desktop saves power, or a person's download runs.
fn next_wait(files: &Files) -> Duration {
    let quiet = (files.quiet_for)();
    if quiet < QUIET {
        return QUIET - quiet;
    }
    if files.metered.load(Ordering::Relaxed) || files.power_saver.load(Ordering::Relaxed) {
        return IDLE_CHECK;
    }
    if files.busy_for_people() {
        return Duration::from_secs(1);
    }
    Duration::ZERO
}

/// The next file to download ahead, from the Accounts that have finished their first sync.
async fn next_file(engine: &Engine, files: &Files) -> Result<Option<Key>> {
    let accounts: Vec<(AccountId, u32)> = engine
        .loops()
        .running
        .iter()
        .filter(|(_, r)| *r.worker.signals.phase.borrow() != Some(SyncPhase::Headers))
        .map(|(&id, r)| {
            (
                id,
                r.worker.source.sync_window().unwrap_or(DEFAULT_WINDOW_DAYS),
            )
        })
        .collect();
    let now = engine.now();
    for (account, days) in accounts {
        let since = now - i64::from(days) * 86_400;
        let max = files.prefetch_max;
        let found = engine
            .inner
            .db
            .call(move |s| {
                // Not during a first sync (or a full sync that starts again), also when it
                // stopped between pages.
                if s.store.cursor(account)?.is_none() || s.queue.full_sync(account)?.is_some() {
                    return Ok(Vec::new());
                }
                s.store.uncached_attachments(account, since, max, 50)
            })
            .await?;
        let failed = {
            let mut failed = files.failed.lock().unwrap_or_else(PoisonError::into_inner);
            let now = tokio::time::Instant::now();
            failed.retain(|_, until| *until > now);
            failed.keys().cloned().collect::<HashSet<_>>()
        };
        let next = found.into_iter().find(|(message, info)| {
            (files.may_prefetch)(info) && !failed.contains(&(*message, info.part.clone()))
        });
        if let Some((message, info)) = next {
            return Ok(Some((message, info.part)));
        }
    }
    Ok(None)
}

/// Deletes a cached file and its folder when that is empty now.
fn remove_cached(root: &Path, rel: &str) {
    let path = root.join(rel);
    let _ = std::fs::remove_file(&path);
    if let Some(dir) = path.parent() {
        remove_if_empty(dir);
    }
}

fn remove_if_empty(dir: &Path) {
    let _ = std::fs::remove_dir(dir);
}

/// Removes a file, a link (never what it points to) or a folder.
fn remove_any(path: &Path) -> std::io::Result<()> {
    if std::fs::symlink_metadata(path)?.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    }
}

/// The cache folder, owner-only. An existing one must be a real folder only its owner can enter.
fn private_root(root: &Path) -> std::io::Result<()> {
    if let Some(parent) = root.parent() {
        std::fs::create_dir_all(parent)?;
    }
    match private_fs::dir_builder().create(root) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => check_private(root),
        Err(e) => Err(e),
    }
}

fn check_private(dir: &Path) -> std::io::Result<()> {
    let meta = std::fs::symlink_metadata(dir)?;
    if !meta.is_dir() || !private_fs::owner_only(&meta) {
        return Err(std::io::Error::other(
            "the attachment folder is not private",
        ));
    }
    Ok(())
}

/// `root/sub`, both made owner-only when new. An existing folder must be a real folder (not a
/// link another user could have placed) that only its owner can enter.
pub fn private_dir(root: &Path, sub: &str) -> std::io::Result<PathBuf> {
    let dir = root.join(sub);
    for d in [root, dir.as_path()] {
        match private_fs::dir_builder().create(d) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => check_private(d)?,
            Err(e) => return Err(e),
        }
    }
    Ok(dir)
}

/// A file name from mail, safe to use in a folder: no folders, no control characters, no
/// leading dots (hidden files), at most 200 bytes, never empty. On Windows, replace
/// characters that Windows does not allow in a file name with underscores.
pub fn safe_name(name: &str) -> String {
    safe_name_for_os(name, cfg!(windows))
}

fn safe_name_for_os(name: &str, windows: bool) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = last.chars().filter(|c| !c.is_control()).collect();
    let clean = clean.trim().trim_start_matches('.').trim();
    let mut out = String::new();
    for c in clean.chars() {
        if out.len() + c.len_utf8() > 200 {
            break;
        }
        if windows && matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') {
            out.push('_');
        } else {
            out.push(c);
        }
    }
    if out.is_empty() {
        "attachment".into()
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::safe_name_for_os;

    #[test]
    fn only_windows_replaces_reserved_characters_in_attachment_names() {
        for (name, expected) in [
            ("Fwd: Test.eml", "Fwd_ Test.eml"),
            (r#"Test "60".eml"#, "Test _60_.eml"),
            ("文<件>|?*.txt", "文_件____.txt"),
        ] {
            assert_eq!(safe_name_for_os(name, true), expected);
            assert_eq!(safe_name_for_os(name, false), name);
        }
    }
}
