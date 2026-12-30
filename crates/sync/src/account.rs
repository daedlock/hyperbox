//! One Account's loop. Each round sends the Outbox Messages that are due, then the queued
//! jobs, in slices (`local_work`), then (when a sync is due) asks the source what the server
//! offers (`connect`) and syncs, then loads a page of older mail when the app asked; a long
//! sync stops between pages for one slice (`syncing.rs`). A round stops at the
//! first error, and the error kind decides what happens next (contract `Error`). While the loop
//! waits after a good round, it downloads the bodies of recent mail (`bodies.rs`). While the
//! mail service is blocked (contract v14d), the loop only sends the Outbox until
//! [`Engine::retry_service`](crate::Engine::retry_service).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use hyperbox_core::contract::model::{AccountId, FolderRole};
use hyperbox_core::contract::source::{
    Action, Applied, DeltaKind, MailCapabilities, MailSource, MailSubmission,
};
use hyperbox_core::contract::{Blocked, Error, Result};
use tokio::sync::{Notify, broadcast};
use tokio::time::Instant;

use crate::bodies::InFlight;
use crate::clock::{Clock, Tries};
use crate::db::{Db, State};
use crate::edits::{AfterMove, Resolution};
use crate::jobs::{self, Job, Queued, Taken};
use crate::{AccountState, Event, Service, SyncPhase};

/// The longest the loop sleeps without a look at the clock: monotonic time stops while the
/// computer is suspended, wall time (the Outbox send times) does not.
const MAX_SLEEP: Duration = Duration::from_secs(60);

/// A slice starts no job after this many, or after this time. A send, a Folder that opens and a
/// search on the server wait for the slice: the count keeps the wait short on a fast server, the
/// time on a slow one.
const SLICE_JOBS: usize = 20;
const SLICE_TIME: Duration = Duration::from_secs(2);

/// What a batch of local work knows from slice to slice.
#[derive(Default)]
pub(crate) struct Batch {
    /// The last job ended with a server error of its own (`flush_queue`).
    server_failed: bool,
    /// A server draft did not go up: only the last slice tries the drafts again.
    draft_failed: bool,
}

/// The last state of each running Account, for the app after a restart or a lagged receiver.
pub type States = Arc<Mutex<HashMap<AccountId, AccountState>>>;

/// How the app reaches a running loop.
#[derive(Default)]
pub struct Signals {
    pub phase: tokio::sync::watch::Sender<Option<SyncPhase>>,
    /// One piece of mail work at a time: a slice of the local work, a page of a sync, a Folder
    /// that opens or a search on the server. The first in the line is the next one, so whoever
    /// has more to do asks again and never keeps it.
    pub page_gate: Arc<tokio::sync::Mutex<()>>,
    selected: tokio::sync::watch::Sender<Option<(String, Instant)>>,
    pub foreground_waiting: Notify,
    pub ready_folder: tokio::sync::watch::Sender<Option<(String, Instant)>>,
    /// Sync now ("check now", or after sign-in).
    pub wake: Notify,
    pub calendar_wake: Notify,
    pub calendar_online: Notify,
    /// A new calendar change is queued: send it without a refresh.
    pub calendar_kick: Notify,
    /// New local work (an action or an Outbox Message): do it now, without a sync.
    pub kick: Notify,
    /// Set with `kick`, so a long sync can see the kick between pages.
    pub kicked: AtomicBool,
    /// The app wants a page of older mail (contract v8 `MailSource::older`).
    pub older: AtomicBool,
}

impl Signals {
    pub fn active_folder(&self) -> Option<(String, Instant)> {
        self.selected.borrow().clone()
    }

    pub fn folder_changes(&self) -> tokio::sync::watch::Receiver<Option<(String, Instant)>> {
        self.selected.subscribe()
    }

    pub fn select(&self, folder: Option<String>) {
        if self.selected.send_if_modified(|selected| {
            if selected.as_ref().map(|(name, _)| name) == folder.as_ref() {
                return false;
            }
            self.ready_folder.send_replace(None);
            *selected = folder.map(|name| (name, Instant::now()));
            true
        }) {
            self.kick();
        }
    }

    pub fn kick(&self) {
        self.kicked.store(true, Ordering::SeqCst);
        self.kick.notify_one();
    }

    pub fn take_kick(&self) -> bool {
        self.kicked.swap(false, Ordering::SeqCst)
    }

    pub fn ask_older(&self) {
        self.older.store(true, Ordering::SeqCst);
        self.kick();
    }

    pub fn take_older(&self) -> bool {
        self.older.swap(false, Ordering::SeqCst)
    }
}

/// The time between syncs while a push stream says every change: a day, which no stream lasts.
const STREAMED: Duration = Duration::from_secs(24 * 60 * 60);

pub struct Worker {
    pub account: AccountId,
    pub source: Arc<dyn MailSource>,
    pub submit: Arc<dyn MailSubmission>,
    pub db: Db,
    pub events: broadcast::Sender<Event>,
    pub states: States,
    pub clock: Clock,
    pub signals: Arc<Signals>,
    pub poll: Duration,
    /// The last answer of [`MailSource::connect`] (contract v14b). A failed connect keeps it.
    /// The Folder watch follows its `push` (contract v14c).
    pub capabilities: tokio::sync::watch::Sender<Option<MailCapabilities>>,
    /// The poll of `semantics` when the source can only diff (`DeltaKind::FullDiff`).
    pub full_diff_poll: Mutex<Option<Duration>>,
    /// An account-wide push stream is open (`PushKind::EventSource`): it says every change, so
    /// no timed sync runs while it lasts (`watching.rs`).
    pub streaming: AtomicBool,
    /// That stream also says the calendar's changes (`CALENDAR_PUSH`): no timed calendar
    /// refresh runs while it lasts.
    pub calendar_streamed: AtomicBool,
    pub in_flight: InFlight,
    /// The calendar provider asked the queued changes to wait (`Retry-After`) until this wall
    /// time (Unix milliseconds). It outlives one calendar loop: a new calendar source keeps it.
    pub calendar_throttle: AtomicI64,
    /// When each Account last synced (the reply watches, [`crate::replies`]).
    pub(crate) synced: Arc<crate::replies::Synced>,
    /// The engine's parses of the newest sends: what a send leaves for its server copy
    /// (`sending.rs`) comes from them, without a second parse of the same Message.
    pub(crate) previews: Arc<crate::previews::Previews>,
    /// The blocked services (contract v14d), until [`Worker::unblock`]. Kept in memory only:
    /// a new start tries each service once (docs/adr/0006, contract v14d).
    pub blocked: Mutex<HashMap<Service, (Blocked, Option<String>)>>,
    /// The server answered the last sync request (true before the first; `connect` and each
    /// page set it). While it did not, the server may fail as a whole, so a job's server error
    /// does not count (`flush_queue`).
    pub sync_works: AtomicBool,
    /// `flush_queue` of this round stopped at a server error that did not count: a sync that
    /// works after it shows that the server works, and the job's next error counts.
    pub(crate) jobs_wait_for_sync: AtomicBool,
    /// A queued job waits because the keyring did not give the sign-in (`flush_queue`).
    pub(crate) jobs_wait_for_keyring: AtomicBool,
    /// How many Folders the last sync could not open: only a change of it goes to the log.
    pub(crate) unopened: AtomicUsize,
}

impl Worker {
    pub(crate) fn state(&self) -> Option<AccountState> {
        self.states
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&self.account)
            .cloned()
    }

    /// Records a blocked service and tells the app. False when `error` is not `Blocked`.
    pub(crate) fn block(&self, service: Service, error: &Error) -> bool {
        let Error::Blocked { reason, help } = error else {
            return false;
        };
        log::warn!("account {}: {service:?} blocked: {reason}", self.account.0);
        self.lock_blocked().insert(service, (*reason, help.clone()));
        self.emit(Event::ServiceBlocked {
            account: self.account,
            service,
            reason: *reason,
            help: help.clone(),
        });
        true
    }

    pub(crate) fn unblock(&self, service: Service) {
        self.lock_blocked().remove(&service);
    }

    pub(crate) fn blocked_as(&self, service: Service) -> Option<(Blocked, Option<String>)> {
        self.lock_blocked().get(&service).cloned()
    }

    pub(crate) fn is_blocked(&self, service: Service) -> bool {
        self.lock_blocked().contains_key(&service)
    }

    pub(crate) fn blocked_services(&self) -> HashMap<Service, (Blocked, Option<String>)> {
        self.lock_blocked().clone()
    }

    fn lock_blocked(
        &self,
    ) -> std::sync::MutexGuard<'_, HashMap<Service, (Blocked, Option<String>)>> {
        self.blocked.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub async fn run(self: Arc<Self>) {
        let mut tries = Tries::default();
        // The submission is another server: a wait that it asks for is not one for the mail.
        let mut sends = Tries::default();
        let mut state = None;
        let mut sync_at = Instant::now();
        loop {
            if let Some((reason, help)) = self.blocked_as(Service::Mail) {
                self.report(&mut state, AccountState::Blocked { reason, help });
                let deadline = self.send_while_blocked(&mut sends).await;
                tokio::select! {
                    () = tokio::time::sleep_until(deadline) => {}
                    () = self.signals.wake.notified() => {}
                    () = self.signals.kick.notified() => {}
                }
                // After `retry_service` the mail syncs at once.
                sync_at = Instant::now();
                continue;
            }
            let sync_due = Instant::now() >= sync_at;
            // A retry after a failure keeps the failure state until it works: no flicker.
            let failed = matches!(
                state,
                Some(AccountState::Offline(_) | AccountState::Failed(_))
            );
            if sync_due && !failed {
                self.report(&mut state, AccountState::Syncing);
            }
            // After a failure nothing runs before the next try, unless the app wakes or kicks
            // the loop; after success, the next sync or Outbox send time.
            let mut idle = false;
            let deadline = match self.round(sync_due).await {
                Ok(()) => {
                    tries.reset();
                    sends.reset();
                    if sync_due {
                        sync_at = Instant::now() + self.poll();
                        self.report(&mut state, AccountState::Idle);
                    }
                    idle = true;
                    self.deadline(sync_at).await
                }
                Err(e @ Error::Blocked { .. }) => {
                    self.block(Service::Mail, &e);
                    continue;
                }
                Err(Error::Auth(reason)) => {
                    log::info!("account {}: sign-in needed: {reason}", self.account.0);
                    self.report(&mut state, AccountState::SignInNeeded);
                    self.signals.wake.notified().await;
                    sync_at = Instant::now();
                    continue;
                }
                Err(e) if e.is_transient() => {
                    let retry_after = match e {
                        Error::Server { retry_after, .. } => retry_after,
                        _ => None,
                    };
                    sync_at = tries.next(retry_after);
                    log::warn!("account {}: offline, retrying: {e}", self.account.0);
                    self.report(&mut state, AccountState::Offline(e));
                    sync_at
                }
                Err(e) => {
                    log::warn!("account {}: sync failed: {e}", self.account.0);
                    sync_at = Instant::now() + self.poll();
                    self.report(&mut state, AccountState::Failed(e));
                    sync_at
                }
            };
            // The background bodies use the wait; a wake or a kick stops them at once.
            let wait = async {
                if idle {
                    let _ = tokio::time::timeout_at(deadline, self.backfill()).await;
                }
                tokio::time::sleep_until(deadline).await;
            };
            tokio::select! {
                () = wait => {}
                () = self.signals.wake.notified() => sync_at = Instant::now(),
                () = self.signals.kick.notified() => {}
            }
        }
    }

    /// While the mail service is blocked: the Outbox only (the submission is its own service).
    /// Returns when to try the Outbox again; a refused sign-in waits for a wake or new work.
    async fn send_while_blocked(&self, tries: &mut Tries) -> Instant {
        let sent = {
            self.signals.take_kick();
            let _guard = self.signals.page_gate.lock().await;
            self.send_due().await
        };
        match sent {
            Ok(()) => {
                tries.reset();
                self.deadline(Instant::now() + MAX_SLEEP).await
            }
            Err(Error::Auth(reason)) => {
                log::info!("account {}: sign-in needed: {reason}", self.account.0);
                Instant::now() + Duration::from_secs(24 * 60 * 60)
            }
            Err(e) => {
                log::warn!("account {}: outbox: {e}", self.account.0);
                let retry_after = match e {
                    Error::Server { retry_after, .. } => retry_after,
                    _ => None,
                };
                tries.next(retry_after)
            }
        }
    }

    /// A failed Outbox Message or job does not stop the sync, so new mail still comes; the
    /// first error is returned after it. A job that only its own Message fails gives no error
    /// here (`flush_queue`): the account shows working, and the job shows in
    /// [`Engine::failed_actions`](crate::Engine::failed_actions) when it fails for good. A
    /// refused sign-in or a blocked mail service stops everything.
    async fn round(&self, sync_due: bool) -> Result<()> {
        self.jobs_wait_for_sync.store(false, Ordering::SeqCst);
        // Connect before the jobs then: a keyring that is still locked asks the person once in
        // this round, not for the job and again for the sync.
        if sync_due
            && self.jobs_wait_for_keyring.swap(false, Ordering::SeqCst)
            && let Err(e @ Error::Storage(_)) = self.connect().await
        {
            self.jobs_wait_for_keyring.store(true, Ordering::SeqCst);
            self.sync_works.store(false, Ordering::SeqCst);
            return Err(e);
        }
        let local = self.local_work().await;
        if matches!(local, Err(Error::Auth(_) | Error::Blocked { .. })) {
            return local;
        }
        if !sync_due {
            self.older_work().await;
            return local;
        }
        if let Err(e) = &local {
            log::warn!("account {}: outbox or actions: {e}", self.account.0);
        }
        let started = self.clock.now_ms();
        let synced = match self.connect().await {
            Ok(()) => self.sync().await,
            Err(e) => {
                self.sync_works.store(false, Ordering::SeqCst);
                Err(e)
            }
        };
        self.set_phase(None);
        if synced.is_ok() {
            // Also when an action failed: the store has what the server had.
            self.synced.set(self.account, started);
            self.older_work().await;
        }
        let local = match local {
            Err(Error::Server { .. })
                if synced.is_ok() && self.jobs_wait_for_sync.load(Ordering::SeqCst) =>
            {
                Ok(())
            }
            other => other,
        };
        local.and(synced)
    }

    /// Asks the source what the server offers, once per sync round, and keeps the answer.
    async fn connect(&self) -> Result<()> {
        let capabilities = self.source.connect().await?;
        let full_diff_poll = if capabilities.delta == DeltaKind::FullDiff {
            let account = self.account;
            let semantics = self
                .db
                .call(move |s| Ok(crate::local::account(s.store.as_ref(), account)?.semantics))
                .await?;
            Some(semantics.poll)
        } else {
            None
        };
        *self
            .full_diff_poll
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = full_diff_poll;
        self.capabilities.send_if_modified(|kept| {
            let changed = kept.as_ref() != Some(&capabilities);
            *kept = Some(capabilities);
            changed
        });
        Ok(())
    }

    /// The time between calendar refreshes: none while the stream says the calendar's changes,
    /// else the source's own `poll`.
    pub(crate) fn calendar_poll(&self, poll: Duration) -> Duration {
        if self.streaming.load(Ordering::SeqCst) && self.calendar_streamed.load(Ordering::SeqCst) {
            return STREAMED;
        }
        poll
    }

    /// The time between syncs: none while an account-wide push stream is open (a day stands
    /// for never: the stream wakes each sync, and its end wakes the loop again); the
    /// profile's own poll when the server can only diff; else the app's.
    pub(crate) fn poll(&self) -> Duration {
        if self.streaming.load(Ordering::SeqCst) {
            return STREAMED;
        }
        self.full_diff_poll
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .unwrap_or(self.poll)
    }

    /// A batch of local work: the Outbox Messages that are due, then the queued jobs, in slices
    /// until no job may go. A large change is many slices, and what the person does meanwhile
    /// waits for one of them.
    async fn local_work(&self) -> Result<()> {
        let mut batch = Batch::default();
        while self.slice(&mut batch).await? {}
        Ok(())
    }

    /// One slice of the local work, a new Outbox Message first. `true` when it stopped at a
    /// limit: more jobs can be ready.
    pub(crate) async fn slice(&self, batch: &mut Batch) -> Result<bool> {
        self.signals.take_kick();
        let _guard = self.signals.page_gate.lock().await;
        self.send_due().await?;
        self.retire_drafts().await?;
        let more = self.flush_queue(batch).await?;
        if more && batch.draft_failed {
            return Ok(more);
        }
        match self.flush_drafts().await {
            // Perhaps the server cannot take this one draft: the jobs that wait do not stop for
            // it. When it is the connection, the next job says so.
            Err(
                e @ (Error::Offline(_)
                | Error::Server {
                    retry_after: None, ..
                }),
            ) if more => {
                log::warn!("account {}: a server draft waits: {e}", self.account.0);
                batch.draft_failed = true;
            }
            result => result?,
        }
        Ok(more)
    }

    /// The server drafts of other clients whose local editor was sent or discarded, when a stop
    /// came before their Trash job was queued (`drafts::trash_retired`).
    async fn retire_drafts(&self) -> Result<()> {
        for account in self.db.call(crate::drafts::trash_retired).await? {
            self.emit(Event::ThreadsChanged { account });
        }
        Ok(())
    }

    /// The next sync, or the next Outbox send time when it is sooner.
    async fn deadline(&self, sync_at: Instant) -> Instant {
        let next = sync_at.min(Instant::now() + MAX_SLEEP);
        match self.next_local_work().await {
            Ok(Some(ms)) => next.min(self.clock.instant(ms)),
            Ok(None) => next,
            Err(e) => {
                log::warn!("account {}: outbox: {e}", self.account.0);
                next
            }
        }
    }

    /// The next due Outbox Message, server draft or queued job, of the services that are not
    /// blocked.
    pub(crate) async fn next_local_work(&self) -> Result<Option<i64>> {
        let account = self.account;
        let outbox = !self.is_blocked(Service::Submit);
        let mail = !self.is_blocked(Service::Mail);
        let drafts = mail && self.mirrors_drafts() == Some(true);
        let (now, synced) = (self.clock.now_ms(), self.synced.get(account));
        self.db
            .call(move |s| {
                let outbox = if outbox {
                    s.queue.next_due_synced(account, now, synced)?
                } else {
                    None
                };
                let jobs = if mail {
                    s.queue.next_job_due(account)?
                } else {
                    None
                };
                let drafts = if drafts {
                    s.queue.next_draft_due(account)?
                } else {
                    None
                };
                Ok(outbox.into_iter().chain(drafts).chain(jobs).min())
            })
            .await
    }

    fn report(&self, state: &mut Option<AccountState>, new: AccountState) {
        if state.as_ref() != Some(&new) {
            *state = Some(new.clone());
            self.states
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(self.account, new.clone());
            self.emit(Event::Account {
                account: self.account,
                state: new,
            });
        }
    }

    pub(crate) fn set_phase(&self, phase: Option<SyncPhase>) {
        if self.signals.phase.send_replace(phase) != phase {
            self.emit(Event::SyncActivityChanged {
                account: self.account,
            });
        }
    }

    pub(crate) fn emit(&self, event: Event) {
        // No receiver is not an error: the app may not listen yet.
        let _ = self.events.send(event);
    }

    /// Sends the queued jobs that may go, in order (`jobs.rs`), up to the limits of a slice:
    /// `true` when it stopped at one. A job that waits for its time, is held or failed may not
    /// go, so it never makes one more slice. What an error does:
    /// - offline, sign-in, blocked, or a server that asked to wait (`retry_after`): the
    ///   account waits, not the job. The batch stops here and the job keeps its count.
    /// - a local failure (the keyring did not give the sign-in): the server never saw the job,
    ///   so it waits in the same way.
    /// - another server error while the account works: the job's own problem (one Message the
    ///   server cannot change). It counts, the job waits, and the batch goes on with the jobs of
    ///   other Messages; it is not the account's error, so a sync that works shows the account
    ///   working. A second one in a row, also in the next slice, stops the batch as the server's
    ///   error: the server fails as a whole, and the next jobs must not each spend a try on it.
    /// - a server error while the last sync did not work: perhaps the server's, as a whole. It
    ///   does not count, so an outage does not use up the jobs' tries, and the batch stops with
    ///   the error: the account waits. When the sync of the same round works, the round drops
    ///   this error (`round`), and the job's next error counts.
    /// - any other error: the job is dropped and reported.
    async fn flush_queue(&self, batch: &mut Batch) -> Result<bool> {
        let account = self.account;
        self.end_cut_jobs().await;
        let started = Instant::now();
        for sent in 0..SLICE_JOBS {
            if sent > 0 && started.elapsed() >= SLICE_TIME {
                break;
            }
            let now = self.clock.now_ms();
            let Some(queued) = self
                .db
                .call(move |s| s.queue.claim_job(account, now))
                .await?
            else {
                return Ok(false);
            };
            let result = match &queued.job {
                Job::Apply(action) => self.source.apply(action).await,
                Job::Append { folder, flags } => self
                    .source
                    .append(folder, &queued.raw, *flags)
                    .await
                    .map(|()| Applied::Unchanged),
                Job::Moved { .. } => Ok(Applied::Unchanged),
            };
            let id = queued.id;
            let sync_works = self.sync_works.load(Ordering::SeqCst);
            match result {
                Ok(applied) => {
                    batch.server_failed = false;
                    let ended = self
                        .db
                        .call(move |s| after_apply(s, account, queued, applied))
                        .await?;
                    self.job_ended(ended);
                    continue;
                }
                Err(
                    error @ Error::Server {
                        retry_after: None, ..
                    },
                ) if sync_works => {
                    log::warn!("account {}: a change waits: {error}", account.0);
                    let counted = error.clone();
                    let failed = self
                        .db
                        .call(move |s| s.queue.count_failure(id, now, &counted))
                        .await?;
                    if failed {
                        self.emit(Event::ActionFailed {
                            account,
                            error: error.clone(),
                        });
                    }
                    if std::mem::replace(&mut batch.server_failed, true) {
                        return Err(error);
                    }
                }
                Err(e)
                    if e.is_transient()
                        || matches!(
                            e,
                            Error::Auth(_) | Error::Blocked { .. } | Error::Storage(_)
                        ) =>
                {
                    if matches!(e, Error::Storage(_)) {
                        self.jobs_wait_for_keyring.store(true, Ordering::SeqCst);
                    }
                    if matches!(
                        e,
                        Error::Server {
                            retry_after: None,
                            ..
                        }
                    ) {
                        self.jobs_wait_for_sync.store(true, Ordering::SeqCst);
                    }
                    // A server error waits (also when it does not count), so a long sync that
                    // sends local work between its pages does not send it after each page.
                    let next_at = match &e {
                        Error::Server {
                            retry_after: Some(secs),
                            ..
                        } => now.saturating_add(
                            i64::try_from(secs.saturating_mul(1000)).unwrap_or(i64::MAX),
                        ),
                        Error::Server { .. } => now + jobs::wait_after(1).as_millis() as i64,
                        _ => 0,
                    };
                    let kept = e.clone();
                    self.db
                        .call(move |s| s.queue.retry_job(id, next_at, &kept))
                        .await?;
                    return Err(e);
                }
                Err(error) => {
                    batch.server_failed = false;
                    log::warn!("account {}: action failed: {error}", account.0);
                    self.emit(Event::ActionFailed { account, error });
                    let reconcile = self
                        .db
                        .call(move |s| {
                            s.queue.settle_action(
                                s.store.as_mut(),
                                account,
                                &queued,
                                Resolution::Rejected,
                            )
                        })
                        .await?;
                    self.emit(Event::ThreadsChanged { account });
                    if reconcile {
                        self.signals.wake.notify_one();
                    }
                }
            }
        }
        Ok(true)
    }
}

impl Worker {
    fn job_ended(&self, (sync, changed): (bool, bool)) {
        if changed {
            let account = self.account;
            self.emit(Event::ThreadsChanged { account });
        }
        if sync {
            self.signals.wake.notify_one();
        }
    }

    /// The jobs that are `sending` before a slice, when nothing is on its way: saves the end of the
    /// ones that the server took, and counts the others. An error here stops no other job.
    async fn end_cut_jobs(&self) {
        let account = self.account;
        let now = self.clock.now_ms();
        let taken = self.db.call(move |s| Ok(s.queue.taken(account))).await;
        for job in taken.unwrap_or_default() {
            match self.db.call(move |s| end_job(s, job)).await {
                Ok(ended) => self.job_ended(ended),
                Err(e) => log::warn!("account {}: the end of a change: {e}", account.0),
            }
        }
        let error = Error::Server {
            message: "Hyperbox could not save what the server answered.".into(),
            retry_after: None,
        };
        let cut = error.clone();
        match (self.db)
            .call(move |s| s.queue.count_cut_jobs(account, now, &cut))
            .await
        {
            Ok(failed) => {
                for _ in 0..failed {
                    let error = error.clone();
                    self.emit(Event::ActionFailed { account, error });
                }
            }
            Err(e) => log::warn!("account {}: the changes that were cut: {e}", account.0),
        }
    }
}

/// A job is done. A move that gave the Message a new `remote_id` renames it in the store and in
/// the later jobs; one that kept it notes it as seen for a full sync in progress. A move or
/// trash whose new id the source cannot tell holds the later jobs with the Message-ID header.
///
/// Returns whether the loop has to sync at once, to find that Message or the copies that a trash
/// left, and whether the store changed.
fn after_apply(
    s: &mut State,
    account: AccountId,
    mut queued: Queued,
    applied: Applied,
) -> Result<(bool, bool)> {
    let mut in_place = None;
    let after = match &queued.job {
        Job::Apply(action @ (Action::Move { remote_id, .. } | Action::Trash { remote_id })) => {
            match applied {
                Applied::Renamed(new) if new != *remote_id => {
                    Some(AfterMove::Rename { new, target: None })
                }
                Applied::Unknown => {
                    // The server took it, so an error of the store does not send it again.
                    let folder = destination(s, account, action).unwrap_or_else(|e| {
                        log::warn!("account {}: a moved message: {e}", account.0);
                        None
                    });
                    Some(AfterMove::Hold {
                        header: queued.header.clone(),
                        folder,
                    })
                }
                Applied::Renamed(_) | Applied::Unchanged => {
                    in_place = Some(remote_id.clone());
                    None
                }
            }
        }
        _ => None,
    };
    queued.raw = Vec::new();
    end_job(
        s,
        Taken {
            account,
            job: queued,
            after,
            in_place,
        },
    )
}

/// Saves the end of a job that the server took. When that fails, the queue keeps it in memory, and
/// the next batch tries again.
fn end_job(s: &mut State, taken: Taken) -> Result<(bool, bool)> {
    let changed = matches!(taken.after, Some(AfterMove::Rename { .. }));
    let held = matches!(taken.after, Some(AfterMove::Hold { .. }));
    let id = taken.job.id;
    s.queue.taken.insert(id, taken.clone());
    if !s.queue.has_job(id)? {
        // An earlier try saved it and failed after that.
        s.queue.taken.remove(&id);
        return Ok((held, changed));
    }
    if let Some(remote_id) = &taken.in_place {
        s.queue.moved_in_place(taken.account, remote_id)?;
    }
    let reconcile = s.queue.settle_action(
        s.store.as_mut(),
        taken.account,
        &taken.job,
        Resolution::Accepted(taken.after),
    )?;
    s.queue.taken.remove(&id);
    Ok((held || reconcile, changed))
}

/// Where a move or trash put the Message: the Folder it was added to, or the Trash Folder.
fn destination(s: &State, account: AccountId, action: &Action) -> Result<Option<String>> {
    Ok(match action {
        Action::Move { add, .. } => add.first().cloned(),
        Action::Trash { .. } => s
            .store
            .folders(account)?
            .into_iter()
            .find(|f| f.role == Some(FolderRole::Trash))
            .map(|f| f.remote_id),
        Action::SetFlags { .. } => None,
    })
}
