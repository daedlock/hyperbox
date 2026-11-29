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

use std::collections::{HashMap, HashSet};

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

    /// The Account's oldest job that is not held, now `sending`.
    pub fn claim_job(&mut self, account: AccountId) -> Result<Option<Queued>> {
        let row = self
            .conn
            .query_row(
                "UPDATE actions SET state = 'sending' WHERE id = (
                     SELECT id FROM actions WHERE account = ? AND state = 'queued'
                     ORDER BY id LIMIT 1)
                 RETURNING id, job, raw, header",
                [account.0],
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

    /// A job that will be tried again.
    pub fn retry_job(&self, id: i64) -> Result<()> {
        self.conn
            .execute("UPDATE actions SET state = 'queued' WHERE id = ?", [id])
            .db()
            .map(drop)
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
        for (id, job) in rows(&tx, account, old, &["queued", "held"])? {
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
    /// page gives the Message: its sweep keeps it (HB-256).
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
        pending.extend(rows(conn, account, remote, &["queued", "held", "sending"])?);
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
    let all = rows(conn, account, &target.remote_id, &["queued", "held"])?;
    let state = if all.iter().any(|(_, job)| matches!(job, Job::Moved { .. })) {
        "held"
    } else {
        "queued"
    };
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
        while let Some(job) = q.claim_job(A).unwrap() {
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
        q.claim_job(A).unwrap().unwrap();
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
        let first = q.claim_job(A).unwrap().unwrap();
        push(&mut q, "m1", star("m1", true));
        q.finish_job(first.id).unwrap();
        q.rename(A, "m1", "u9").unwrap();
        assert_eq!(drain(&mut q), vec![star("u9", true)]);
    }

    /// Moves m1 (in flight), queues a star after it, and holds the star (no new id).
    fn held_star(q: &mut Queue, header: Option<&str>) {
        push(q, "m1", mv("m1", &["Archive"], &["INBOX"]));
        let first = q.claim_job(A).unwrap().unwrap();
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
