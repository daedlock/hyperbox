//! The Outbox side of an Account's loop: sends the Messages that are due.

use hyperbox_core::contract::model::{AccountId, FlagChanges, Flags, FolderRole};
use hyperbox_core::contract::source::{Action, SentCopy};
use hyperbox_core::contract::{Error, Result};

use crate::account::Worker;
use crate::db::{Db, State};
use crate::delta;
use crate::jobs::Job;
use crate::queue::Claimed;
use crate::{Event, OutboxId, OutboxState, Service};

/// A claimed (`sending`) Outbox Message. Unless it is settled (sent, or failed for good), the
/// drop recovers it. Preparation can retry. An interrupted provider request needs review.
pub(crate) struct Claim {
    db: Db,
    id: OutboxId,
    settled: bool,
    submitting: bool,
}

impl Claim {
    pub(crate) fn new(db: Db, id: OutboxId) -> Self {
        Self {
            db,
            id,
            settled: false,
            submitting: false,
        }
    }

    fn settle(&mut self) {
        self.settled = true;
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        if self.settled {
            return;
        }
        let (db, id) = (self.db.clone(), self.id);
        let error = self.submitting.then(|| Error::SendUnconfirmed.to_string());
        // When the runtime is gone, `Queue::open` does the same at the next start.
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                let _ = db
                    .call(move |s| s.queue.set_outbox_state(id, error.as_deref()))
                    .await;
            });
        }
    }
}

impl Worker {
    fn outbox_event(&self, id: OutboxId, state: OutboxState) {
        self.emit(Event::Outbox {
            id,
            account: self.account,
            state,
        });
    }

    /// Sends the Outbox Messages that are due, oldest first. A blocked submission keeps them
    /// queued and pauses the Outbox alone (contract v14d): the mail still syncs.
    pub(crate) async fn send_due(&self) -> Result<()> {
        let account = self.account;
        loop {
            if self.is_blocked(Service::Submit) {
                return Ok(());
            }
            let now = self.clock.now_ms();
            let synced = self.synced.get(account);
            let recovery = self.db.clone();
            let (claimed, held, waiting) = self
                .db
                .call(move |s| {
                    // A scheduled reply that someone answered first never leaves, and one
                    // that watches for replies leaves only after a sync since its time.
                    let held = crate::replies::hold_replied(s, account, now)?;
                    let waiting =
                        crate::replies::waits_for_sync(&s.queue.conn, account, now, synced)?;
                    // If the worker stops while SQLite is claiming the row, dropping the
                    // undelivered result must release the claim as well.
                    let claimed = s.queue.claim_due_synced(account, now, synced)?.map(|row| {
                        let claim = Claim::new(recovery, row.id);
                        (row, claim)
                    });
                    Ok((claimed, held, waiting))
                })
                .await?;
            for replied in held {
                self.emit(Event::RepliedFirst(replied));
            }
            if let Some(at) = waiting
                && self.synced.ask(account, at)
            {
                self.signals.wake.notify_one();
            }
            let Some((claimed, mut claim)) = claimed else {
                return Ok(());
            };
            self.outbox_event(claimed.id, OutboxState::Sending);
            let (draft, message_id, date) = (
                claimed.draft.clone(),
                claimed.message_id.clone(),
                now / 1000,
            );
            let built = tokio::task::spawn_blocking(move || {
                hyperbox_mime::build(&draft, date, &message_id)
            })
            .await
            .map_err(|e| Error::Storage(format!("a build task stopped: {e}")))?;
            let result = match built {
                Ok(raw) => {
                    let id = claimed.id;
                    // Before it leaves, so the server's copy finds them in any sync after.
                    let kept = crate::sent_bodies::worth_keeping(&claimed.draft, &raw)
                        .then(|| (claimed.message_id.clone(), raw.clone()));
                    let now = self.clock.now_ms();
                    self.db
                        .call(move |s| {
                            if let Some((message_id, raw)) = kept
                                && let Err(e) = crate::sent_bodies::keep(
                                    &s.queue.conn,
                                    account,
                                    &message_id,
                                    &raw,
                                    now,
                                )
                            {
                                log::warn!("account {}: the sent body is not kept: {e}", account.0);
                            }
                            s.queue.mark_submitting(id)
                        })
                        .await?;
                    claim.submitting = true;
                    self.submit
                        .send(&raw, claimed.provider_thread.as_deref())
                        .await
                        .map(|sent| (raw, sent))
                }
                Err(e) => Err(e),
            };
            match result {
                Ok((raw, sent)) => {
                    // It left: whatever happens next, it is not sent again in this run.
                    claim.settle();
                    let done = self.after_send(&claimed, raw, sent).await;
                    self.outbox_event(claimed.id, OutboxState::Sent);
                    done?;
                }
                Err(e)
                    if e.is_transient() || matches!(e, Error::Auth(_) | Error::Blocked { .. }) =>
                {
                    let id = claimed.id;
                    self.db
                        .call(move |s| s.queue.set_outbox_state(id, None))
                        .await?;
                    claim.settle();
                    self.outbox_event(id, OutboxState::Queued);
                    if self.block(Service::Submit, &e) {
                        return Ok(());
                    }
                    return Err(e);
                }
                Err(e) => {
                    log::warn!("account {}: not sent: {e}", account.0);
                    let (id, reason) = (claimed.id, e.to_string());
                    let text = reason.clone();
                    self.db
                        .call(move |s| s.queue.set_outbox_state(id, Some(&text)))
                        .await?;
                    claim.settle();
                    self.outbox_event(id, OutboxState::Failed(reason));
                }
            }
        }
    }

    /// In one queue transaction: the Message leaves the Outbox, its Sent copy is queued when the
    /// submission says no server keeps one ([`SentCopy::AppendNeeded`]; contract v5: a failed
    /// append is retried alone and never sends again), and so is the answered flag of the
    /// Message it replies to. Then the store marks that Message answered. A store failure here
    /// does not stop the completion.
    async fn after_send(&self, claimed: &Claimed, raw: Vec<u8>, sent: SentCopy) -> Result<()> {
        let (account, id, reply) = (self.account, claimed.id, claimed.reply);
        let now = self.clock.now_ms();
        let answered = self
            .db
            .call(move |s| {
                let append = match sent {
                    SentCopy::ServerKept(_) => None,
                    SentCopy::AppendNeeded => sent_folder(s, account).map(|folder| Job::Append {
                        folder,
                        flags: Flags {
                            seen: true,
                            ..Flags::default()
                        },
                    }),
                };
                let changes = FlagChanges {
                    answered: Some(true),
                    ..FlagChanges::default()
                };
                let replied = reply.and_then(|r| match s.store.message(r) {
                    Ok((_, meta, _)) => Some(meta),
                    Err(e) => {
                        log::warn!("account {}: the replied message: {e}", account.0);
                        None
                    }
                });
                let job = replied.as_ref().map(|meta| {
                    let action = Action::SetFlags {
                        remote_id: meta.remote_id.clone(),
                        changes,
                    };
                    let flags = delta::with_changes(meta.flags, changes);
                    (
                        meta.remote_id.clone(),
                        crate::edits::Edit::new(
                            meta,
                            action,
                            crate::edits::Projection::Flags(flags),
                        )
                        .after_send(),
                    )
                });
                // A reminder of this send starts with the Thread as it is now; a reminder
                // that fired on the Thread ends, as the person answered.
                let (known, dismissed) = match reply {
                    Some(r) => (
                        crate::replies::thread_ids(s.store.as_ref(), r).unwrap_or_else(|e| {
                            log::warn!("account {}: the replied thread: {e}", account.0);
                            Vec::new()
                        }),
                        s.store.message(r).ok().map(|(thread, _, _)| thread),
                    ),
                    None => (Vec::new(), None),
                };
                s.queue
                    .complete_send(id, account, append, raw, job, now, &known)?;
                let reminded = match dismissed.map(|thread| crate::replies::dismiss(s, thread)) {
                    Some(Ok(changed)) => !changed.is_empty(),
                    Some(Err(e)) => {
                        log::warn!("account {}: a reminder of the thread: {e}", account.0);
                        false
                    }
                    None => false,
                };
                // Sending is already complete. Recovery retries the answered flag alone.
                let answered = s.queue.recover_edit(s.store.as_mut())?.is_some() || reminded;
                let trashed = crate::drafts::trash_retired(s).unwrap_or_else(|e| {
                    log::warn!("account {}: the sent draft's server copy: {e}", account.0);
                    Vec::new()
                });
                Ok((answered, trashed))
            })
            .await?;
        let (answered, trashed) = answered;
        if answered && !trashed.contains(&account) {
            self.emit(Event::ThreadsChanged { account });
        }
        for changed in trashed {
            self.emit(Event::ThreadsChanged { account: changed });
        }
        Ok(())
    }
}

/// The Account's Sent Folder, for the Sent copy.
fn sent_folder(s: &State, account: AccountId) -> Option<String> {
    match s.store.folders(account) {
        Ok(folders) => {
            let sent = folders
                .into_iter()
                .find(|f| f.role == Some(FolderRole::Sent));
            if sent.is_none() {
                log::warn!(
                    "account {}: no Sent folder, the sent copy is not kept",
                    account.0
                );
            }
            sent.map(|f| f.remote_id)
        }
        Err(e) => {
            log::warn!("account {}: folders: {e}", account.0);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use hyperbox_core::contract::model::{AccountId, Draft};
    use hyperbox_store::SqliteStore;

    use super::*;
    use crate::queue::{NewOutbox, Queue};

    #[tokio::test(start_paused = true)]
    async fn a_dropped_claim_goes_back_to_the_queue() {
        let dir = tempfile::tempdir().unwrap();
        let queue = Queue::open(&dir.path().join("q.sqlite3")).unwrap();
        let db = Db::new(Box::new(SqliteStore::in_memory().unwrap()), queue);
        let account = AccountId(1);
        let id = db
            .call(move |s| {
                s.queue.add_outbox(NewOutbox {
                    account,
                    draft: Draft::default(),
                    message_id: "x@example.com".into(),
                    provider_thread: None,
                    reply: None,
                    send_at: 0,
                    undo_window: false,
                })
            })
            .await
            .unwrap();
        let claimed = db
            .call(move |s| s.queue.claim_due(account, 1))
            .await
            .unwrap()
            .unwrap();
        let claim = Claim::new(db.clone(), claimed.id);
        drop(claim);
        tokio::time::sleep(Duration::from_millis(1)).await;
        let items = db.call(|s| s.queue.outbox(0)).await.unwrap();
        assert_eq!((items[0].id, &items[0].state), (id, &OutboxState::Queued));

        // A settled claim stays as it is.
        db.call(move |s| s.queue.claim_due(account, 1))
            .await
            .unwrap()
            .unwrap();
        let mut claim = Claim::new(db.clone(), id);
        claim.settle();
        drop(claim);
        tokio::time::sleep(Duration::from_millis(1)).await;
        let items = db.call(|s| s.queue.outbox(0)).await.unwrap();
        assert_eq!(items[0].state, OutboxState::Sending);
    }
}
