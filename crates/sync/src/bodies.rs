//! Expanded messages use the foreground provider quota. New mail fetches its bodies as it
//! arrives, the same way. The selected folder fetches missing bodies newest first, starting one
//! second after selection, in 512 KiB chunks separated by 200 ms. Remaining folders fill during
//! idle account rounds, as Geary does.

use std::collections::{HashMap, HashSet, hash_map::Entry};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use hyperbox_core::contract::model::{AccountId, MessageBody};
use hyperbox_core::contract::source::MailSource;
use hyperbox_core::contract::{Error, Result};

use crate::account::Worker;
use crate::db::Db;
use crate::invitations::Mail;
use crate::{AccountState, Event};
use hyperbox_core::debug_fetch::{self, Tag};
use tokio::sync::{broadcast::error::RecvError, watch};
use tokio::time::Instant;

/// Server errors in a row that end a run of background downloads.
const SERVER_ERRORS: u32 = 3;

/// Bodies the reader downloads at once.
pub const AT_ONCE: usize = 4;
/// The longest a person waits for the bodies they opened; then the reader offers Retry
///. A transfer that is still running ends with it.
pub const READER_BUDGET: Duration = Duration::from_secs(30);
/// Bytes of bodies per background chunk; a larger body goes alone.
const CHUNK_BYTES: u64 = 512 * 1024;
/// The pause after each background chunk, so the loop and the provider get air.
const PAUSE: Duration = Duration::from_millis(200);
/// Messages asked from the store for one chunk.
const BATCH: u32 = 50;

type BodyClaims = HashMap<(AccountId, String), watch::Sender<()>>;

/// The bodies being downloaded now, so the reader and the background never fetch one twice.
#[derive(Clone, Default)]
pub struct InFlight(Arc<Mutex<BodyClaims>>);

/// A claim on one body; it ends when dropped, also when the task is stopped.
struct Claim {
    set: InFlight,
    key: (AccountId, String),
}

impl Drop for Claim {
    fn drop(&mut self) {
        self.set.lock().remove(&self.key);
    }
}

impl InFlight {
    fn lock(&self) -> std::sync::MutexGuard<'_, BodyClaims> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn claim(
        &self,
        account: AccountId,
        remote_id: &str,
    ) -> std::result::Result<Claim, watch::Receiver<()>> {
        let key = (account, remote_id.to_owned());
        match self.lock().entry(key.clone()) {
            Entry::Occupied(entry) => Err(entry.get().subscribe()),
            Entry::Vacant(entry) => {
                entry.insert(watch::channel(()).0);
                Ok(Claim {
                    set: self.clone(),
                    key,
                })
            }
        }
    }
}

/// What became of one body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fetched {
    Saved,
    /// Another request saved it, or the local row is already gone.
    Complete,
    /// The Message is gone from the server or from the store: the next sync removes it.
    Gone,
    /// Another task downloads it now.
    Busy,
}

/// Which request should spend the provider's next quota units.
pub enum Priority {
    Reader,
    Background,
}

/// Downloads one body, parses it and saves it with its attachments. A body that does not parse
/// is saved empty, so it is not downloaded again (the reader shows "cannot show").
pub async fn fetch(
    db: &Db,
    source: &dyn MailSource,
    in_flight: &InFlight,
    account: AccountId,
    remote_id: String,
    priority: Priority,
) -> Result<Fetched> {
    let reader = matches!(priority, Priority::Reader);
    let tag = Tag::of(&remote_id);
    let asked = Instant::now();
    let mut retry_delay = PAUSE;
    let (claim, raw) = loop {
        let claim = match in_flight.claim(account, &remote_id) {
            Ok(claim) => claim,
            Err(mut prior) if reader => {
                // The owner wakes every reader when it saves, defers or cancels. A background
                // owner holds the claim only while it transfers: a source answers None at
                // once when it cannot start now (Gmail's quota, the IMAP connection).
                let _ = prior.changed().await;
                continue;
            }
            Err(_) => return Ok(Fetched::Busy),
        };
        if reader {
            debug_fetch::stage(tag, "engine: claim wait", Some(asked.elapsed()));
        }
        // A reader may have saved this body while the prefetch waited for capacity.
        let id = remote_id.clone();
        if !db.call(move |s| s.store.body_missing(account, &id)).await? {
            return Ok(Fetched::Complete);
        }
        let sent = Instant::now();
        let response = match priority {
            Priority::Reader => source.body(&remote_id).await.map(Some),
            Priority::Background => source.try_prefetch_body(&remote_id).await,
        };
        if reader {
            debug_fetch::stage(tag, "engine: source answered", Some(sent.elapsed()));
        }
        match response {
            Ok(Some(raw)) => break (claim, raw),
            Ok(None) => {
                // No transfer started. A reader can take the claim as soon as it opens.
                drop(claim);
                tokio::time::sleep(retry_delay).await;
                retry_delay = (retry_delay * 2).min(Duration::from_secs(2));
            }
            Err(Error::NotFound(_)) => return Ok(Fetched::Gone),
            Err(error) => return Err(error),
        }
    };
    let parsed = Instant::now();
    let id = remote_id.clone();
    let (attachments, body, invitation) =
        tokio::task::spawn_blocking(
            move || match hyperbox_mime::parse(&raw, account, &id, None) {
                Ok((meta, body)) => {
                    let message_id = meta.message_id.as_deref();
                    let invitation = Mail::of(&raw, message_id, &meta.from.email, &id);
                    (meta.attachments, body, invitation)
                }
                Err(e) => {
                    log::warn!("account {}: a body did not parse: {e}", account.0);
                    (Vec::new(), MessageBody::default(), None)
                }
            },
        )
        .await
        .map_err(|e| Error::Storage(format!("a parse task stopped: {e}")))?;
    let saved = db
        .call(move |s| {
            // If the async owner is canceled here, keep the claim on the blocking
            // worker until the write is durable. A waiter then reads that result.
            let _claim = claim;
            s.store.set_body(account, &remote_id, &attachments, &body)?;
            // The body is saved: an invitation that cannot be stored does not undo it.
            if let Some(mail) = invitation {
                // A calendar change it queues goes with the next send of the calendar loop.
                let taken = crate::local::account(s.store.as_ref(), account).and_then(|a| {
                    let trusted = crate::invitations::trusted_server(&a);
                    let now = crate::invitations::wall_ms();
                    crate::invitations::receive(s, account, &a.address, trusted, &mail, now)
                });
                if let Err(e) = taken {
                    log::warn!("account {}: an invitation was not stored: {e}", account.0);
                }
            }
            Ok(())
        })
        .await;
    if reader {
        debug_fetch::stage(tag, "engine: parse and store write", Some(parsed.elapsed()));
    }
    match saved {
        Ok(()) => Ok(Fetched::Saved),
        Err(Error::NotFound(_)) => Ok(Fetched::Gone),
        Err(e) => Err(e),
    }
}

impl Worker {
    /// A selected folder can start filling its bodies while the rest of the account still
    /// syncs. A folder switch or account-state transition cancels the current request.
    pub(crate) async fn prefetch_during_sync(&self) {
        let mut folder = self.signals.folder_changes();
        let mut events = self.events.subscribe();
        loop {
            let selected = folder.borrow_and_update().clone();
            let fetch = async {
                if let Some((id, at)) =
                    selected.filter(|_| self.state() == Some(AccountState::Syncing))
                {
                    tokio::time::sleep_until(at + Duration::from_secs(1)).await;
                    self.download_missing(Some(id), false).await;
                }
            };
            tokio::pin!(fetch);
            // New headers can arrive during a query. Coalesce notifications and check once
            // more when this pass ends, then sleep until another event arrives.
            let mut done = false;
            let mut changed = false;
            loop {
                tokio::select! {
                    biased;
                    result = folder.changed() => {
                        if result.is_err() { return }
                        break;
                    }
                    result = events.recv() => match result {
                        Ok(Event::Account { account, .. }) if account == self.account => break,
                        Ok(Event::ThreadsChanged { account }) if account == self.account => {
                            if done { break }
                            changed = true;
                        }
                        Err(RecvError::Lagged(_)) => break,
                        Err(RecvError::Closed) => return,
                        _ => {}
                    },
                    () = &mut fetch, if !done => {
                        if changed { break }
                        done = true;
                    }
                }
            }
        }
    }

    /// New mail gets its bodies at once, as a person's open does. A push starts a sync that
    /// holds the account's background connection for seconds, and a person often opens new mail
    /// at once (from a notification or the top row): without this, the open downloads it.
    pub(crate) async fn fetch_arrivals(&self) {
        let mut events = self.events.subscribe();
        loop {
            let mut messages = match events.recv().await {
                Ok(Event::NewMail { account, messages }) if account == self.account => messages,
                Err(RecvError::Closed) => return,
                _ => continue,
            };
            // A burst after a long time offline: the newest few now, the rest in the background.
            messages.sort_by_key(|&(id, _)| std::cmp::Reverse(id.0));
            messages.truncate(AT_ONCE);
            for (id, _) in messages {
                let missing = self
                    .db
                    .call(move |s| {
                        let (_, meta, body) = s.store.message(id)?;
                        Ok(body.missing.then_some(meta.remote_id))
                    })
                    .await;
                let remote_id = match missing {
                    Ok(Some(remote_id)) => remote_id,
                    Ok(None) | Err(Error::NotFound(_)) => continue,
                    Err(e) => {
                        log::warn!("account {}: new mail bodies: {e}", self.account.0);
                        break;
                    }
                };
                let account = self.account;
                let source = self.source.as_ref();
                match fetch(
                    &self.db,
                    source,
                    &self.in_flight,
                    account,
                    remote_id,
                    Priority::Reader,
                )
                .await
                {
                    Ok(Fetched::Saved) => self.emit(Event::ThreadsChanged { account }),
                    Ok(Fetched::Gone | Fetched::Busy | Fetched::Complete) => {}
                    // The background download tries again later.
                    Err(e) => {
                        log::info!("account {}: a new mail body waits: {e}", account.0);
                        break;
                    }
                }
            }
        }
    }

    /// During an idle account round, fill the selected folder first, then other folders.
    /// A selection kick during a failed round must leave the offline account alone.
    pub(crate) async fn backfill(&self) {
        if self.state() != Some(AccountState::Idle) {
            return;
        }
        let selected = self.signals.active_folder();
        if let Some((_, at)) = &selected {
            tokio::time::sleep_until(*at + Duration::from_secs(1)).await;
        }
        self.download_missing(selected.map(|(id, _)| id), true)
            .await;
    }

    async fn download_missing(&self, mut folder: Option<String>, include_other_folders: bool) {
        let account = self.account;
        // Gone, busy and refused bodies are not asked again in this run.
        let mut skip: HashSet<String> = HashSet::new();
        let mut errors_in_a_row = 0;
        loop {
            let limit = BATCH.saturating_add(u32::try_from(skip.len()).unwrap_or(u32::MAX));
            let scope = folder.clone();
            let missing = match self
                .db
                .call(move |s| match scope {
                    Some(id) => s.store.missing_folder_bodies(account, &id, limit),
                    None => s.store.missing_bodies(account, limit),
                })
                .await
            {
                Ok(missing) => missing,
                Err(e) => {
                    log::warn!("account {}: bodies: {e}", account.0);
                    return;
                }
            };
            let mut bytes: u64 = 0;
            let chunk: Vec<String> = missing
                .into_iter()
                .filter(|(id, _)| !skip.contains(id))
                .take_while(|&(_, size)| {
                    let fits = bytes == 0 || bytes.saturating_add(size) <= CHUNK_BYTES;
                    bytes = bytes.saturating_add(size.max(1));
                    fits
                })
                .map(|(id, _)| id)
                .collect();
            if chunk.is_empty() {
                if include_other_folders && folder.take().is_some() {
                    continue;
                }
                return;
            }
            for id in chunk {
                match fetch(
                    &self.db,
                    self.source.as_ref(),
                    &self.in_flight,
                    account,
                    id.clone(),
                    Priority::Background,
                )
                .await
                {
                    Ok(Fetched::Saved) => self.emit(Event::ThreadsChanged { account }),
                    Ok(Fetched::Gone | Fetched::Busy | Fetched::Complete) => drop(skip.insert(id)),
                    // A refused body stays refused: the next pass asks again, this one goes on.
                    Err(Error::Rejected(_)) => {
                        log::info!("account {}: the server refused a body", account.0);
                        skip.insert(id);
                    }
                    // One broken message, or a server that is down: the next ones tell.
                    Err(Error::Server {
                        retry_after: None, ..
                    }) if errors_in_a_row + 1 < SERVER_ERRORS => {
                        log::info!("account {}: the server failed on a body", account.0);
                        errors_in_a_row += 1;
                        skip.insert(id);
                        continue;
                    }
                    Err(e) => {
                        log::info!("account {}: bodies wait: {e}", account.0);
                        return;
                    }
                }
                errors_in_a_row = 0;
            }
            tokio::time::sleep(PAUSE).await;
        }
    }
}
