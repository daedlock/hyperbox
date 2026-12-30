//! Reconcile local drafts in the account loop. The durable signing key and the last
//! confirmed location suffice even if the process stops after an unacknowledged APPEND.
use crate::Event;
use crate::account::Worker;
use crate::queue::{Db, Queue};
use hyperbox_core::contract::model::AccountId;
use hyperbox_core::contract::source::DraftMirror;
use hyperbox_core::contract::{Error, Result};
use rusqlite::params;

impl Queue {
    pub(crate) fn next_draft_due(&self, account: AccountId) -> Result<Option<i64>> {
        self.conn
            .query_row(
                "SELECT min(due) FROM draft_mirrors WHERE account=? AND pending=1",
                [account.0],
                |r| r.get::<_, Option<i64>>(0),
            )
            .db()
            .map(|due| due.map(|s| s.saturating_mul(1000)))
    }

    fn draft_identity(&self, account: AccountId, key: &str, revision: i64) -> Result<DraftMirror> {
        let (secret,confirmed,location,attempted):(Vec<u8>,Option<i64>,Option<String>,bool)=self.conn.query_row(
            "SELECT signing_key,location_revision,location,attempted FROM draft_mirrors WHERE account=? AND key=?",
            params![account.0,key],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))
        ).db()?;
        let secret = secret
            .try_into()
            .map_err(|_| Error::Storage("Invalid local draft signing key.".into()))?;
        let mut mirror = DraftMirror::new(key, revision, secret)?;
        mirror.confirmed = confirmed.zip(location);
        mirror.attempted = attempted;
        if !attempted {
            self.conn
                .execute(
                    "UPDATE draft_mirrors SET attempted=1 WHERE account=? AND key=?",
                    params![account.0, key],
                )
                .db()?;
        }
        Ok(mirror)
    }
}

impl Queue {
    /// A source that keeps no server copies (JMAP): no copy is due, and none will be.
    fn drop_draft_mirrors(&self, account: AccountId) -> Result<()> {
        self.conn
            .execute(
                "UPDATE draft_mirrors SET pending=0 WHERE account=? AND pending",
                [account.0],
            )
            .db()?;
        Ok(())
    }
}

impl Worker {
    /// Whether the source keeps server copies of drafts; `None` until the first connect.
    pub(crate) fn mirrors_drafts(&self) -> Option<bool> {
        self.capabilities.borrow().as_ref().map(|c| c.draft_mirror)
    }

    pub(crate) async fn flush_drafts(&self) -> Result<()> {
        let account = self.account;
        match self.mirrors_drafts() {
            // The first connect says; the round after it uploads.
            None => return Ok(()),
            Some(false) => {
                return self
                    .db
                    .call(move |s| s.queue.drop_draft_mirrors(account))
                    .await;
            }
            Some(true) => {}
        }
        for _ in 0..4 {
            let now = self.clock.now_ms() / 1000;
            let Some(pending) = self
                .db
                .call(move |s| s.queue.pending_draft(account, now))
                .await?
            else {
                return Ok(());
            };
            let key = pending.key;
            let revision = pending.revision;
            let lookup = key.clone();
            let mirror = self
                .db
                .call(move |s| s.queue.draft_identity(account, &lookup, revision))
                .await?;
            let (mirror, raw) = tokio::task::spawn_blocking(move || {
                let raw = pending
                    .draft
                    .map(|draft| {
                        let mut bytes = format!("{}: {revision}\r\n", DraftMirror::REVISION_HEADER)
                            .into_bytes();
                        bytes.extend(hyperbox_mime::build(
                            &draft,
                            pending.updated,
                            mirror.message_id(),
                        )?);
                        Ok::<_, Error>(mirror.sign(&bytes))
                    })
                    .transpose();
                (mirror, raw)
            })
            .await
            .map_err(|e| Error::Storage(format!("The draft task stopped: {e}")))?;
            let uploaded = match &raw {
                Ok(Some(bytes)) => Some((bytes.len() as i64, now)),
                _ => None,
            };
            let outcome = match raw {
                Ok(None) if !mirror.attempted => Ok(None),
                Ok(raw) => self.source.mirror_draft(&mirror, raw.as_deref()).await,
                Err(error) => Err(error),
            };
            match outcome {
                Ok(location) => {
                    let (changed, trashed) = self
                        .db
                        .call(move |s| {
                            confirm(s, account, &key, revision, location.as_deref(), uploaded)
                        })
                        .await?;
                    if changed {
                        self.emit(Event::DraftsChanged { account });
                    }
                    for changed in trashed {
                        self.emit(Event::ThreadsChanged { account: changed });
                    }
                }
                Err(error) if matches!(error, Error::Invalid(_) | Error::Rejected(_)) => {
                    log::warn!("account {}: server draft refused: {error}", account.0);
                    self.emit(Event::ActionFailed { account, error });
                    self.db
                        .call(move |s| s.queue.draft_mirrored(account, &key, revision))
                        .await?;
                }
                Err(error) => return Err(error),
            }
        }
        self.signals.kick();
        Ok(())
    }
}

/// Records the confirmed server copy of the editor `key` at `location`, clears the pending flag
/// of `revision`, and, once the copy of an imported draft exists on the server, retires the
/// other client's draft the editor was opened from. Returns whether the location changed and
/// the accounts whose mail changed by the retirement.
fn confirm(
    state: &mut crate::db::State,
    account: AccountId,
    key: &str,
    revision: i64,
    location: Option<&str>,
    uploaded: Option<(i64, i64)>,
) -> Result<(bool, Vec<AccountId>)> {
    let tx = state.queue.conn.transaction().db()?;
    if let Some((bytes, at)) = uploaded {
        tx.execute(
            "UPDATE draft_mirrors SET uploaded_bytes=?3, uploaded_at=?4 WHERE account=?1 AND key=?2",
            params![account.0, key, bytes, at],
        )
        .db()?;
    }
    // A previous revision can supply the location for the next pending edit.
    // Only the matching revision may clear its pending flag.
    let changed = tx
        .execute(
            "UPDATE draft_mirrors SET location=?1, location_revision=?2
         WHERE account=?3 AND key=?4 AND location IS NOT ?1",
            params![location, revision, account.0, key],
        )
        .db()?
        > 0;
    tx.execute(
        "UPDATE draft_mirrors SET pending=0 WHERE account=? AND key=? AND revision=?",
        params![account.0, key, revision],
    )
    .db()?;
    let import_retired = match location {
        Some(location) => crate::drafts::retire_import_on_mirror(&tx, account.0, key, location)?,
        None => false,
    };
    let retired=tx.prepare_cached(
        "SELECT location FROM draft_locations WHERE account=?1 AND key=?2 AND location IS NOT ?3"
    ).db()?.query_map(params![account.0,key,location],|r|r.get::<_,String>(0)).db()?
        .collect::<rusqlite::Result<Vec<_>>>().db()?;
    // Retired copies still present in the header cache must stay recognizable.
    if !retired.is_empty() {
        let cached: std::collections::HashSet<_> = state
            .store
            .existing_remote_ids(account, &retired)?
            .into_iter()
            .collect();
        for id in retired.into_iter().filter(|id| !cached.contains(id)) {
            tx.execute(
                "DELETE FROM draft_locations WHERE account=? AND key=? AND location=?",
                params![account.0, key, id],
            )
            .db()?;
        }
    }
    tx.commit().db()?;
    // The retired draft is moved to the Trash now, as a discard does: the store first, then the
    // account's queued job. A failure here leaves the retirement row for the account loop.
    let trashed = if import_retired {
        crate::drafts::trash_retired(state).unwrap_or_else(|e| {
            log::warn!("the edited import's server copy: {e}");
            Vec::new()
        })
    } else {
        Vec::new()
    };
    Ok((changed && location.is_some(), trashed))
}
