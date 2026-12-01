//! The action queue in the queue file: work for the server, in order per Message.
//!
//! A new action merges with the unsent jobs of its Message, so the server gets the net
//! change and no job names a Message by an id that an earlier job changes:
//! - flags + flags: one flag change (the later one wins per flag);
//! - move + move: the net move (nothing, when it cancels out);
//! - move + trash: only the trash (flag jobs stay in front);
//! - flags after a move or trash: done before them, while the old `remote_id` is still good.
//!
//! An IMAP move can give the Message a new `remote_id`. When the source says which, the later
//! jobs take it ([`Queue::rename`]). When it cannot (no COPYUID), they are held
//! ([`Queue::hold`]) and the engine syncs at once. At the end of that sync run, they go on only
//! with the one new Message that has the same Message-ID and is in the move's destination
//! Folder ([`Queue::release`]); with none or several, they are dropped and reported
//! ([`Queue::drop_held`]).
//!
//! A job that the server fails without a reason to wait for the whole account (an IMAP
//! `[SERVERBUG]`, a 5xx without `Retry-After`) waits on its own: each such error counts, the
//! job waits longer after each ([`wait_after`]), and after [`MAX_ATTEMPTS`] it is `failed`
//! until the person retries or discards it. Offline tries do not count.
//!
//! Order: a job waits while an earlier job of the same Message is in the queue (in any state,
//! also `failed`), because each job names the Message by the `remote_id` that the jobs before
//! it leave, and a later flag or move must not overtake an earlier one. Sent copies (no
//! Message) keep their order among themselves, so the Sent folder gets them in the order they
//! were sent. Jobs of other Messages go on: a provider applies each job to one Message, so
//! their order does not change what the server has at the end, and one Message that the server
//! cannot change does not stop the account's other changes.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use hyperbox_core::contract::model::{AccountId, Flags};
use hyperbox_core::contract::source::Action;
use hyperbox_core::contract::{Error, Result};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::delta;
use crate::queue::{Db, Queue, json, parse};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Job {
    /// A user action, already done in the store.
    Apply(Action),
    /// The Sent copy of a Message whose source keeps none (IMAP). The bytes are in the row.
    Append { folder: String, flags: Flags },
    /// The Sent copy of a Message sent while the store knew no Sent Folder. The Folder is
    /// looked up when the job goes; until one exists, each try is a server error, and after
    /// [`MAX_ATTEMPTS`] the job is `failed` and reported, never dropped in silence.
    AppendSent { flags: Flags },
    /// Never sent: the server moved the Message to `folder` and did not say its new
    /// `remote_id`. While this marker is there, the Message's jobs are held.
    Moved { folder: Option<String> },
}

/// The Message a job is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub remote_id: String,
    /// The Message-ID header, to find the Message again after a move.
    pub header: Option<String>,
}

/// A hold: the moved Message's old `remote_id`, its Message-ID header and the move's
/// destination Folder (a `remote_id`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marker {
    pub id: i64,
    pub remote_id: String,
    pub header: Option<String>,
    pub folder: Option<String>,
}

/// Server errors that a job gets before it is `failed`. With [`wait_after`], 20 to 40 minutes of
/// tries.
pub const MAX_ATTEMPTS: u32 = 10;
/// As the account's back-off (`hyperbox_net::Backoff`): a lost answer is sent again soon.
const FIRST_WAIT: Duration = Duration::from_secs(5);
const MAX_WAIT: Duration = Duration::from_secs(60 * 60);

/// The wait after a job's `attempts`-th server error: 5 s doubled per error, up to an hour.
/// Half of it is random, so the jobs that failed together do not come back together.
pub fn wait_after(attempts: u32) -> Duration {
    let wait = FIRST_WAIT
        .saturating_mul(1 << attempts.saturating_sub(1).min(16))
        .min(MAX_WAIT);
    let half = wait.as_millis() as u64 / 2;
    Duration::from_millis(half + fastrand::u64(0..=half))
}

/// A queued job that may go: no earlier job of the same Message is in the queue, and for a
/// Sent copy no earlier Sent copy (module doc). `?1` is the account.
const READY: &str = "a.account = ?1 AND a.state = 'queued' AND NOT EXISTS (
    SELECT 1 FROM actions b WHERE b.account = a.account AND b.id < a.id
        AND (b.remote_id = a.remote_id OR (a.remote_id IS NULL AND b.remote_id IS NULL)))";

/// A job that failed for good, for the person to retry or discard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedJob {
    pub id: i64,
    pub account: AccountId,
    /// `None`: the Sent copy of a sent Message.
    pub action: Option<Action>,
    pub error: Error,
}

/// A job taken for sending.
pub struct Queued {
    pub id: i64,
    pub job: Job,
    pub raw: Vec<u8>,
    pub header: Option<String>,
}

impl Queue {
    /// Adds the action for one Message (merged with its unsent jobs) and runs `then`, the local
    /// change, in one transaction of this file: when `then` fails, the queue stays as it was.
    #[cfg(test)]
    pub fn push_action(
        &mut self,
        account: AccountId,
        target: &Target,
        action: Action,
        then: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let tx = self.conn.transaction().db()?;
        add_action(&tx, account, target, action)?;
        then()?;
        tx.commit().db()
    }

    /// The Account's oldest job that may go at `now_ms` (module doc), now `sending`.
    pub fn claim_job(&mut self, account: AccountId, now_ms: i64) -> Result<Option<Queued>> {
        let row = self
            .conn
            .query_row(
                &format!(
                    "UPDATE actions SET state = 'sending' WHERE id = (
                         SELECT a.id FROM actions a WHERE {READY} AND a.next_at <= ?2
                         ORDER BY a.id LIMIT 1)
                     RETURNING id, job, raw, header"
                ),
                params![account.0, now_ms],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<Vec<u8>>>(2)?,
                        r.get::<_, Option<String>>(3)?,
                    ))
                },
            )
            .optional()
            .db()?;
        row.map(|(id, job, raw, header)| {
            Ok(Queued {
                id,
                job: parse(&job)?,
                raw: raw.unwrap_or_default(),
                header,
            })
        })
        .transpose()
    }

    /// A job that waits for the account (offline, sign-in, a server that asked to wait), not
    /// for itself: it goes again at `next_at_ms` and its count stays.
    pub fn retry_job(&self, id: i64, next_at_ms: i64, error: &Error) -> Result<()> {
        let (kind, text) = stored(error);
        self.conn
            .execute(
                "UPDATE actions SET state = 'queued', next_at = ?,
                     error_kind = coalesce(?, error_kind), error = coalesce(?, error)
                 WHERE id = ?",
                params![next_at_ms, kind, text, id],
            )
            .db()
            .map(drop)
    }

    /// The server failed this job: one more error counts. Below [`MAX_ATTEMPTS`] it waits
    /// ([`wait_after`]) and goes again; then it is `failed`. True when it is `failed` now.
    pub fn count_failure(&mut self, id: i64, now_ms: i64, error: &Error) -> Result<bool> {
        let tx = self.conn.transaction().db()?;
        let attempts: u32 = tx
            .query_row(
                "UPDATE actions SET attempts = attempts + 1 WHERE id = ? RETURNING attempts",
                [id],
                |r| r.get(0),
            )
            .db()?;
        let failed = attempts >= MAX_ATTEMPTS;
        let next_at = now_ms + wait_after(attempts).as_millis() as i64;
        let (kind, text) = stored(error);
        tx.execute(
            "UPDATE actions SET state = ?, next_at = ?, error_kind = ?, error = ? WHERE id = ?",
            params![
                if failed { "failed" } else { "queued" },
                next_at,
                kind,
                text,
                id
            ],
        )
        .db()?;
        tx.commit().db()?;
        Ok(failed)
    }

    /// When the Account's next job may go (Unix milliseconds), for the loop's wait.
    pub fn next_job_due(&self, account: AccountId) -> Result<Option<i64>> {
        self.conn
            .query_row(
                &format!("SELECT min(a.next_at) FROM actions a WHERE {READY}"),
                [account.0],
                |r| r.get(0),
            )
            .db()
    }

    /// The Account's `failed` jobs, in queue order.
    pub fn failed_jobs(&self, account: AccountId) -> Result<Vec<FailedJob>> {
        let rows: Vec<(i64, String, Option<String>, Option<String>)> = self
            .conn
            .prepare_cached(
                "SELECT id, job, error_kind, error FROM actions
                 WHERE account = ? AND state = 'failed' ORDER BY id",
            )
            .db()?
            .query_map([account.0], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })
            .db()?
            .collect::<rusqlite::Result<_>>()
            .db()?;
        rows.into_iter()
            .map(|(id, job, kind, text)| {
                Ok(FailedJob {
                    id,
                    account,
                    action: match parse(&job)? {
                        Job::Apply(action) => Some(action),
                        _ => None,
                    },
                    error: restored(kind.as_deref(), text.unwrap_or_default()),
                })
            })
            .collect()
    }

    /// The person retries a `failed` job: it goes once more at once, and a server error makes
    /// it `failed` again. Returns its Account; `NotFound` when it is not `failed`.
    pub fn retry_failed(&self, id: i64) -> Result<AccountId> {
        self.conn
            .query_row(
                "UPDATE actions SET state = 'queued', next_at = 0, attempts = ?
                 WHERE id = ? AND state = 'failed' RETURNING account",
                params![MAX_ATTEMPTS - 1, id],
                |r| r.get(0),
            )
            .optional()
            .db()?
            .map(AccountId)
            .ok_or_else(|| Error::NotFound(format!("no failed change {id}")))
    }

    /// A `failed` job, to discard it ([`Queue::settle_action`]). `NotFound` when it is not
    /// `failed`.
    pub fn failed_job(&self, id: i64) -> Result<(AccountId, Queued)> {
        let (account, job, raw, header) = self
            .conn
            .query_row(
                "SELECT account, job, raw, header FROM actions WHERE id = ? AND state = 'failed'",
                [id],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<Vec<u8>>>(2)?,
                        r.get::<_, Option<String>>(3)?,
                    ))
                },
            )
            .optional()
            .db()?
            .ok_or_else(|| Error::NotFound(format!("no failed change {id}")))?;
        Ok((
            AccountId(account),
            Queued {
                id,
                job: parse(&job)?,
                raw: raw.unwrap_or_default(),
                header,
            },
        ))
    }

    pub fn finish_job(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM actions WHERE id = ?", [id])
            .db()
            .map(drop)
    }

    /// The server gave the Message the `remote_id` `new`: its later jobs use it.
    pub fn rename(&mut self, account: AccountId, old: &str, new: &str) -> Result<()> {
        let tx = self.conn.transaction().db()?;
        for (id, job) in rows(&tx, account, old, &["queued", "held", "failed"])? {
            let job = match job {
                Job::Apply(action) => Job::Apply(with_remote_id(action, new)),
                other => other,
            };
            tx.execute(
                "UPDATE actions SET remote_id = ?, job = ? WHERE id = ?",
                params![new, json(&job)?, id],
            )
            .db()?;
        }
        crate::edits::rename_base(&tx, account, old, new)?;
        crate::edits::prune(&tx, account, new)?;
        keep_in_full_sync(&tx, account, new)?;
        tx.execute("DELETE FROM action_edits WHERE id = 1", [])
            .db()?;
        tx.commit().db()
    }

    /// A move or trash kept the Message's `remote_id` (`Applied::Unchanged`). A full sync in
    /// progress may have read the destination before the move and the origin after it, so no
    /// page gives the Message: its sweep keeps it.
    pub fn moved_in_place(&mut self, account: AccountId, remote_id: &str) -> Result<()> {
        keep_in_full_sync(&self.conn, account, remote_id)
    }

    /// An IMAP move that the source could not give a new `remote_id` for (no COPYUID). A
    /// `Moved` marker with the move's destination Folder holds the Message's later jobs, and
    /// new jobs for the old id. The engine syncs at once; the end of that sync run decides
    /// ([`Queue::markers`], [`Queue::release`], [`Queue::drop_held`]).
    pub fn hold(
        &mut self,
        account: AccountId,
        remote_id: &str,
        header: Option<&str>,
        folder: Option<String>,
    ) -> Result<()> {
        let tx = self.conn.transaction().db()?;
        tx.execute(
            "UPDATE actions SET state = 'held', header = coalesce(?, header)
             WHERE account = ? AND remote_id = ? AND state = 'queued'",
            params![header, account.0, remote_id],
        )
        .db()?;
        let marker = Target {
            remote_id: remote_id.into(),
            header: header.map(str::to_string),
        };
        insert(
            &tx,
            account,
            Some(&marker),
            &Job::Moved { folder },
            &[],
            "held",
        )?;
        tx.execute("DELETE FROM action_edits WHERE id = 1", [])
            .db()?;
        tx.commit().db()
    }

    /// The Account's holds. A sync run reads them when it starts and decides only these: a
    /// hold made during the run waits for the next one.
    pub fn markers(&self, account: AccountId) -> Result<Vec<Marker>> {
        let rows: Vec<(i64, String, Option<String>, String)> = self
            .conn
            .prepare_cached(
                "SELECT id, remote_id, header, job FROM actions
                 WHERE account = ? AND state = 'held' AND job LIKE '{\"Moved\":%'
                 ORDER BY id",
            )
            .db()?
            .query_map([account.0], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })
            .db()?
            .collect::<rusqlite::Result<_>>()
            .db()?;
        rows.into_iter()
            .map(|(id, remote_id, header, job)| match parse(&job)? {
                Job::Moved { folder } => Ok(Marker {
                    id,
                    remote_id,
                    header,
                    folder,
                }),
                other => Err(Error::Storage(format!("not a marker: {other:?}"))),
            })
            .collect()
    }

    /// The moved Message was found as `new`: its held jobs go on with that id. Returns them.
    pub fn release(
        &mut self,
        account: AccountId,
        marker: &Marker,
        new: &str,
    ) -> Result<Vec<Action>> {
        let tx = self.conn.transaction().db()?;
        tx.execute("DELETE FROM actions WHERE id = ?", [marker.id])
            .db()?;
        let mut moved = Vec::new();
        for (id, job) in rows(&tx, account, &marker.remote_id, &["held"])? {
            if let Job::Apply(action) = job {
                let action = with_remote_id(action, new);
                tx.execute(
                    "UPDATE actions SET remote_id = ?, job = ?, state = 'queued' WHERE id = ?",
                    params![new, json(&Job::Apply(action.clone()))?, id],
                )
                .db()?;
                moved.push(action);
            }
        }
        crate::edits::rename_base(&tx, account, &marker.remote_id, new)?;
        crate::edits::prune(&tx, account, new)?;
        tx.commit().db()?;
        Ok(moved)
    }

    /// The moved Message was not found for sure: its held jobs are dropped and returned.
    pub fn drop_held(&mut self, account: AccountId, marker: &Marker) -> Result<Vec<Action>> {
        let tx = self.conn.transaction().db()?;
        tx.execute("DELETE FROM actions WHERE id = ?", [marker.id])
            .db()?;
        let mut dropped = Vec::new();
        for (id, job) in rows(&tx, account, &marker.remote_id, &["held"])? {
            tx.execute("DELETE FROM actions WHERE id = ?", [id]).db()?;
            if let Job::Apply(action) = job {
                dropped.push(action);
            }
        }
        crate::edits::prune(&tx, account, &marker.remote_id)?;
        tx.commit().db()?;
        Ok(dropped)
    }

    /// The actions not yet done on the server, per Message, in order.
    pub fn pending_actions(&self, account: AccountId) -> Result<HashMap<String, Vec<Action>>> {
        let rows: Vec<(String, String)> = self
            .conn
            .prepare_cached(
                "SELECT remote_id, job FROM actions WHERE account = ? AND remote_id IS NOT NULL
                 ORDER BY id",
            )
            .db()?
            .query_map([account.0], |r| Ok((r.get(0)?, r.get(1)?)))
            .db()?
            .collect::<rusqlite::Result<_>>()
            .db()?;
        let mut pending: HashMap<String, Vec<Action>> = HashMap::new();
        for (remote_id, job) in rows {
            if let Job::Apply(action) = parse(&job)? {
                pending.entry(remote_id).or_default().push(action);
            }
        }
        Ok(pending)
    }

    /// The Messages with any job not yet done (held ones too).
    pub fn pending(&self, account: AccountId) -> Result<HashSet<String>> {
        self.conn
            .prepare_cached(
                "SELECT DISTINCT remote_id FROM actions WHERE account = ? AND remote_id IS NOT NULL",
            )
            .db()?
            .query_map([account.0], |r| r.get(0))
            .db()?
            .collect::<rusqlite::Result<_>>()
            .db()
    }
}

pub fn message_actions(
    conn: &Connection,
    account: AccountId,
    remotes: &[&str],
) -> Result<Vec<Action>> {
    let mut pending = Vec::new();
    for remote in remotes {
        pending.extend(rows(
            conn,
            account,
            remote,
            &["queued", "held", "sending", "failed"],
        )?);
    }
    pending.sort_by_key(|(id, _)| *id);
    Ok(pending
        .into_iter()
        .filter_map(|(_, job)| match job {
            Job::Apply(action) => Some(action),
            _ => None,
        })
        .collect())
}

/// Adds the action for one Message, merged with the Message's unsent jobs (module doc).
pub fn add_action(
    conn: &Connection,
    account: AccountId,
    target: &Target,
    action: Action,
) -> Result<()> {
    let all = rows(
        conn,
        account,
        &target.remote_id,
        &["queued", "held", "failed"],
    )?;
    let state = if all.iter().any(|(_, job)| matches!(job, Job::Moved { .. })) {
        "held"
    } else {
        "queued"
    };
    // A new action on the Message is the person's retry of its waiting and failed jobs: they
    // merge with it as unsent jobs, and start their count again. (The merge below also moves
    // jobs from row to row, so a count could not stay with its job.)
    conn.execute(
        "UPDATE actions SET attempts = 0, next_at = 0, error_kind = NULL, error = NULL,
             state = CASE state WHEN 'failed' THEN ? ELSE state END
         WHERE account = ? AND remote_id = ? AND state IN ('queued', 'held', 'failed')",
        params![state, account.0, target.remote_id],
    )
    .db()?;
    let unsent: Vec<(i64, Action)> = all
        .into_iter()
        .filter_map(|(id, job)| match job {
            Job::Apply(action) => Some((id, action)),
            _ => None,
        })
        .collect();
    let add = |action: Action| {
        insert(conn, account, Some(target), &Job::Apply(action), &[], state).map(drop)
    };
    match action {
        Action::Trash { .. } => {
            // Flag jobs stay: they are in front, while the old remote_id is still good.
            for (id, _) in unsent
                .iter()
                .filter(|(_, a)| !matches!(a, Action::SetFlags { .. }))
            {
                conn.execute("DELETE FROM actions WHERE id = ?", [id])
                    .db()?;
            }
            add(action)
        }
        Action::SetFlags { changes, .. } => {
            let barrier = unsent
                .iter()
                .position(|(_, a)| !matches!(a, Action::SetFlags { .. }));
            if let Some((
                id,
                Action::SetFlags {
                    changes: earlier,
                    remote_id,
                },
            )) = unsent[..barrier.unwrap_or(unsent.len())].first()
            {
                let merged = Action::SetFlags {
                    remote_id: remote_id.clone(),
                    changes: delta::merge_changes(*earlier, changes),
                };
                return update(conn, *id, &merged);
            }
            let Some(barrier) = barrier else {
                return add(action);
            };
            // Ahead of the first move or trash, which can give the Message a new remote_id:
            // the jobs from there on move one row later.
            let mut actions: Vec<Action> =
                unsent[barrier..].iter().map(|(_, a)| a.clone()).collect();
            let last = actions
                .last()
                .cloned()
                .ok_or_else(|| Error::Storage("no barrier job".into()))?;
            let new_row = insert(conn, account, Some(target), &Job::Apply(last), &[], state)?;
            actions.insert(0, action);
            let ids = unsent[barrier..].iter().map(|(id, _)| *id).chain([new_row]);
            for (id, action) in ids.zip(&actions) {
                update(conn, id, action)?;
            }
            Ok(())
        }
        Action::Move {
            add: to,
            remove: from,
            remote_id,
        } => match unsent.last() {
            Some((id, Action::Move { add, remove, .. })) => {
                let (add, remove) = delta::merge_moves((add.clone(), remove.clone()), (to, from));
                if add.is_empty() && remove.is_empty() {
                    conn.execute("DELETE FROM actions WHERE id = ?", [id])
                        .db()
                        .map(drop)
                } else {
                    update(
                        conn,
                        *id,
                        &Action::Move {
                            remote_id,
                            add,
                            remove,
                        },
                    )
                }
            }
            _ => add(Action::Move {
                remote_id,
                add: to,
                remove: from,
            }),
        },
    }
}

pub fn insert(
    conn: &Connection,
    account: AccountId,
    target: Option<&Target>,
    job: &Job,
    raw: &[u8],
    state: &str,
) -> Result<i64> {
    conn.prepare_cached(
        "INSERT INTO actions (account, remote_id, header, job, raw, state)
         VALUES (?, ?, ?, ?, ?, ?) RETURNING id",
    )
    .db()?
    .query_row(
        params![
            account.0,
            target.map(|t| &t.remote_id),
            target.and_then(|t| t.header.as_ref()),
            json(job)?,
            (!raw.is_empty()).then_some(raw),
            state
        ],
        |r| r.get(0),
    )
    .db()
}

/// A full sync in progress counts the Message as seen, so its sweep keeps it.
fn keep_in_full_sync(conn: &Connection, account: AccountId, remote_id: &str) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO seen (account, remote_id)
         SELECT account, ? FROM full_sync WHERE account = ?",
        params![remote_id, account.0],
    )
    .db()
    .map(drop)
}

fn update(conn: &Connection, id: i64, action: &Action) -> Result<()> {
    conn.execute(
        "UPDATE actions SET job = ? WHERE id = ?",
        params![json(&Job::Apply(action.clone()))?, id],
    )
    .db()
    .map(drop)
}

/// The Message's jobs in these states, in order.
fn rows(
    conn: &Connection,
    account: AccountId,
    remote_id: &str,
    states: &[&str],
) -> Result<Vec<(i64, Job)>> {
    let rows: Vec<(i64, String, String)> = conn
        .prepare_cached(
            "SELECT id, job, state FROM actions WHERE account = ? AND remote_id = ? ORDER BY id",
        )
        .db()?
        .query_map(params![account.0, remote_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .db()?
        .collect::<rusqlite::Result<_>>()
        .db()?;
    rows.into_iter()
        .filter(|(_, _, state)| states.contains(&state.as_str()))
        .map(|(id, job, _)| Ok((id, parse(&job)?)))
        .collect()
}

/// The kind and text of an error that keeps a job, as the queue saves them.
fn stored(error: &Error) -> (Option<&'static str>, Option<&str>) {
    match error {
        Error::Offline(text) => (Some("offline"), Some(text)),
        Error::Server { message, .. } => (Some("server"), Some(message)),
        _ => (None, None),
    }
}

fn restored(kind: Option<&str>, text: String) -> Error {
    match kind {
        Some("offline") => Error::Offline(text),
        _ => Error::Server {
            message: text,
            retry_after: None,
        },
    }
}

fn with_remote_id(action: Action, new: &str) -> Action {
    let remote_id = new.to_string();
    match action {
        Action::SetFlags { changes, .. } => Action::SetFlags { remote_id, changes },
        Action::Move { add, remove, .. } => Action::Move {
            remote_id,
            add,
            remove,
        },
        Action::Trash { .. } => Action::Trash { remote_id },
    }
}

#[cfg(test)]
mod tests {
    use hyperbox_core::contract::model::FlagChanges;

    use super::*;

    const A: AccountId = AccountId(1);

    fn queue() -> (tempfile::TempDir, Queue) {
        let dir = tempfile::tempdir().unwrap();
        let q = Queue::open(&dir.path().join("q.sqlite3")).unwrap();
        (dir, q)
    }

    fn target(id: &str) -> Target {
        Target {
            remote_id: id.into(),
            header: Some(format!("{id}@example.com")),
        }
    }

    fn push(q: &mut Queue, id: &str, action: Action) {
        q.push_action(A, &target(id), action, || Ok(())).unwrap();
    }

    fn flags(id: &str, seen: Option<bool>, starred: Option<bool>) -> Action {
        Action::SetFlags {
            remote_id: id.into(),
            changes: FlagChanges {
                seen,
                starred,
                answered: None,
            },
        }
    }

    fn star(id: &str, on: bool) -> Action {
        flags(id, None, Some(on))
    }

    fn seen(id: &str) -> Action {
        flags(id, Some(true), None)
    }

    fn mv(id: &str, add: &[&str], remove: &[&str]) -> Action {
        Action::Move {
            remote_id: id.into(),
            add: add.iter().map(|s| s.to_string()).collect(),
            remove: remove.iter().map(|s| s.to_string()).collect(),
        }
    }

    /// Every job, in the order the loop takes them (claimed and finished).
    fn drain(q: &mut Queue) -> Vec<Action> {
        let mut out = Vec::new();
        while let Some(job) = q.claim_job(A, 0).unwrap() {
            q.finish_job(job.id).unwrap();
            if let Job::Apply(action) = job.job {
                out.push(action);
            }
        }
        out
    }

    #[test]
    fn flag_changes_merge_and_the_later_one_wins() {
        let (_d, mut q) = queue();
        push(&mut q, "m1", star("m1", true));
        push(&mut q, "m2", star("m2", true));
        push(&mut q, "m1", seen("m1"));
        push(&mut q, "m1", star("m1", false));
        assert_eq!(
            drain(&mut q),
            vec![flags("m1", Some(true), Some(false)), star("m2", true)]
        );
    }

    #[test]
    fn moves_merge_to_the_net_move_or_to_nothing() {
        let (_d, mut q) = queue();
        push(&mut q, "m1", mv("m1", &[], &["INBOX"]));
        push(&mut q, "m1", mv("m1", &["Travel"], &[]));
        push(&mut q, "m2", mv("m2", &[], &["INBOX"]));
        push(&mut q, "m2", mv("m2", &["INBOX"], &[]));
        assert_eq!(drain(&mut q), vec![mv("m1", &["Travel"], &["INBOX"])]);
    }

    #[test]
    fn trash_replaces_the_moves_and_keeps_the_flags_in_front() {
        let (_d, mut q) = queue();
        push(&mut q, "m1", star("m1", true));
        push(&mut q, "m1", mv("m1", &["Travel"], &[]));
        let trash = Action::Trash {
            remote_id: "m1".into(),
        };
        push(&mut q, "m1", trash.clone());
        assert_eq!(drain(&mut q), vec![star("m1", true), trash]);
    }

    #[test]
    fn flags_after_a_move_go_before_it() {
        let (_d, mut q) = queue();
        push(&mut q, "m1", mv("m1", &["Archive"], &["INBOX"]));
        push(&mut q, "m2", seen("m2"));
        push(&mut q, "m1", star("m1", true));
        push(&mut q, "m1", seen("m1"));
        let order = drain(&mut q);
        let m1: Vec<&Action> = order
            .iter()
            .filter(|a| match a {
                Action::SetFlags { remote_id, .. } | Action::Move { remote_id, .. } => {
                    remote_id == "m1"
                }
                Action::Trash { .. } => false,
            })
            .collect();
        assert_eq!(
            m1,
            vec![
                &flags("m1", Some(true), Some(true)),
                &mv("m1", &["Archive"], &["INBOX"])
            ]
        );
    }

    #[test]
    fn a_job_being_sent_is_not_merged_and_comes_back_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("q.sqlite3");
        let mut q = Queue::open(&path).unwrap();
        push(&mut q, "m1", mv("m1", &[], &["INBOX"]));
        q.claim_job(A, 0).unwrap().unwrap();
        push(&mut q, "m1", mv("m1", &["INBOX"], &[]));
        drop(q);
        let mut q = Queue::open(&path).unwrap();
        assert_eq!(
            drain(&mut q),
            vec![mv("m1", &[], &["INBOX"]), mv("m1", &["INBOX"], &[])]
        );
    }

    #[test]
    fn a_failed_local_change_leaves_the_queue_as_it_was() {
        let (_d, mut q) = queue();
        push(&mut q, "m1", star("m1", true));
        let failed = q.push_action(A, &target("m1"), seen("m1"), || {
            Err(Error::Storage("disk full".into()))
        });
        assert!(failed.is_err());
        assert_eq!(drain(&mut q), vec![star("m1", true)]);
    }

    #[test]
    fn a_rename_moves_the_later_jobs_to_the_new_id() {
        let (_d, mut q) = queue();
        push(&mut q, "m1", mv("m1", &[], &["INBOX"]));
        let first = q.claim_job(A, 0).unwrap().unwrap();
        push(&mut q, "m1", star("m1", true));
        q.finish_job(first.id).unwrap();
        q.rename(A, "m1", "u9").unwrap();
        assert_eq!(drain(&mut q), vec![star("u9", true)]);
    }

    /// Moves m1 (in flight), queues a star after it, and holds the star (no new id).
    fn held_star(q: &mut Queue, header: Option<&str>) {
        push(q, "m1", mv("m1", &["Archive"], &["INBOX"]));
        let first = q.claim_job(A, 0).unwrap().unwrap();
        push(q, "m1", star("m1", true));
        q.finish_job(first.id).unwrap();
        q.hold(A, "m1", header, Some("Archive".into())).unwrap();
    }

    #[test]
    fn held_jobs_wait_and_go_on_with_the_new_id() {
        let (_d, mut q) = queue();
        held_star(&mut q, Some("m1@example.com"));
        // A new action on the old id waits too.
        push(&mut q, "m1", seen("m1"));
        push(&mut q, "m2", seen("m2"));
        assert_eq!(drain(&mut q), vec![seen("m2")]);
        assert!(q.pending(A).unwrap().contains("m1"));

        let markers = q.markers(A).unwrap();
        assert_eq!(markers.len(), 1);
        assert_eq!(markers[0].folder.as_deref(), Some("Archive"));
        let both = flags("u9", Some(true), Some(true));
        assert_eq!(q.release(A, &markers[0], "u9").unwrap(), vec![both.clone()]);
        assert_eq!(drain(&mut q), vec![both]);
        assert!(q.pending(A).unwrap().is_empty(), "the marker is gone");
    }

    fn bug() -> Error {
        Error::Server {
            message: "[SERVERBUG] internal error".into(),
            retry_after: None,
        }
    }

    /// Claims the next job at `now` and counts a server error for it.
    fn fail_next(q: &mut Queue, now: i64) -> (Action, bool) {
        let job = q.claim_job(A, now).unwrap().expect("a job may go");
        let failed = q.count_failure(job.id, now, &bug()).unwrap();
        match job.job {
            Job::Apply(action) => (action, failed),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_failing_job_waits_alone_and_the_later_jobs_of_its_message_wait_behind_it() {
        let (_d, mut q) = queue();
        push(&mut q, "m1", star("m1", true));
        push(&mut q, "m1", mv("m1", &["Archive"], &["INBOX"]));
        push(&mut q, "m2", seen("m2"));
        assert_eq!(fail_next(&mut q, 1_000), (star("m1", true), false));
        // The move of m1 does not overtake its flag change; m2 goes on.
        assert_eq!(drain(&mut q), vec![seen("m2")]);
        let due = q.next_job_due(A).unwrap().unwrap();
        assert!((1_000 + 2_500..=1_000 + 5_000).contains(&due), "{due}");
        assert!(q.claim_job(A, due - 1).unwrap().is_none());
        let job = q.claim_job(A, due).unwrap().unwrap();
        assert_eq!(job.job, Job::Apply(star("m1", true)));
        q.finish_job(job.id).unwrap();
        assert_eq!(drain(&mut q), vec![mv("m1", &["Archive"], &["INBOX"])]);
    }

    #[test]
    fn sent_copies_keep_their_order() {
        let (_d, mut q) = queue();
        for folder in ["Sent", "Sent"] {
            let job = Job::Append {
                folder: folder.into(),
                flags: Flags::default(),
            };
            insert(&q.conn, A, None, &job, b"raw", "queued").unwrap();
        }
        let first = q.claim_job(A, 0).unwrap().unwrap();
        q.count_failure(first.id, 0, &bug()).unwrap();
        assert!(
            q.claim_job(A, 0).unwrap().is_none(),
            "the second copy waits"
        );
    }

    /// The worst interrupted case: Hyperbox stops while a job waits, and while it is sent.
    #[test]
    fn the_count_and_the_wait_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("q.sqlite3");
        let mut q = Queue::open(&path).unwrap();
        push(&mut q, "m1", star("m1", true));
        let mut now = 0;
        for _ in 0..3 {
            now = q.next_job_due(A).unwrap().unwrap();
            assert!(!fail_next(&mut q, now).1);
        }
        let due = q.next_job_due(A).unwrap().unwrap();
        // Stopped while it is sent: the try did not end, so it does not count.
        q.claim_job(A, due).unwrap().unwrap();
        drop(q);
        let mut q = Queue::open(&path).unwrap();
        assert_eq!(q.next_job_due(A).unwrap(), Some(due), "the wait stays");
        assert!(q.claim_job(A, now).unwrap().is_none());
        let mut failed = false;
        for attempt in 4..=MAX_ATTEMPTS {
            assert!(!failed, "failed before attempt {attempt}");
            let due = q.next_job_due(A).unwrap().unwrap();
            failed = fail_next(&mut q, due).1;
        }
        assert!(
            failed,
            "failed at attempt {MAX_ATTEMPTS}, with the 3 before the restart"
        );
        assert!(q.claim_job(A, i64::MAX).unwrap().is_none());
        assert_eq!(q.next_job_due(A).unwrap(), None);
        assert_eq!(
            q.failed_jobs(A).unwrap(),
            vec![FailedJob {
                id: 1,
                account: A,
                action: Some(star("m1", true)),
                error: bug(),
            }]
        );
        assert!(
            q.pending(A).unwrap().contains("m1"),
            "its local change stays"
        );
    }

    fn failed_star(q: &mut Queue) -> i64 {
        push(q, "m1", star("m1", true));
        for _ in 0..MAX_ATTEMPTS {
            let due = q.next_job_due(A).unwrap().unwrap();
            fail_next(q, due);
        }
        q.failed_jobs(A).unwrap()[0].id
    }

    #[test]
    fn a_retry_of_a_failed_job_is_one_try() {
        let (_d, mut q) = queue();
        let id = failed_star(&mut q);
        assert_eq!(q.retry_failed(id).unwrap(), A);
        assert!(matches!(q.retry_failed(id), Err(Error::NotFound(_))));
        assert_eq!(fail_next(&mut q, 0), (star("m1", true), true));
        q.retry_failed(id).unwrap();
        assert_eq!(drain(&mut q), vec![star("m1", true)]);
    }

    #[test]
    fn a_new_action_on_the_message_merges_with_its_failed_job_and_retries_it() {
        let (_d, mut q) = queue();
        failed_star(&mut q);
        push(&mut q, "m1", seen("m1"));
        assert!(q.failed_jobs(A).unwrap().is_empty());
        let merged = flags("m1", Some(true), Some(true));
        assert_eq!(fail_next(&mut q, 0), (merged, false), "a new count");
    }

    #[test]
    fn the_wait_doubles_with_jitter_up_to_an_hour() {
        for (attempts, full) in [(1, 5), (2, 10), (3, 20), (10, 2560), (11, 3600), (40, 3600)] {
            let wait = wait_after(attempts);
            let full = Duration::from_secs(full);
            assert!(
                wait >= full / 2 && wait <= full,
                "{wait:?} after {attempts}"
            );
        }
    }

    #[test]
    fn dropped_held_jobs_are_returned() {
        let (_d, mut q) = queue();
        held_star(&mut q, None);
        push(&mut q, "m1", seen("m1"));
        let marker = q.markers(A).unwrap().remove(0);
        assert_eq!(
            q.drop_held(A, &marker).unwrap(),
            vec![flags("m1", Some(true), Some(true))]
        );
        assert!(drain(&mut q).is_empty());
        assert!(q.pending(A).unwrap().is_empty());
    }
}
