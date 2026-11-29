//! The queue and the mail store have separate transactions. Journal the local projection
//! first, then commit its remote job only after the projection is durable. On rejection,
//! reconstruct that projection from the last known server values and the surviving jobs.

use std::collections::HashMap;

use hyperbox_core::contract::model::{AccountId, Flags, FolderId, FolderRole, MessageMeta};
use hyperbox_core::contract::source::Action;
use hyperbox_core::contract::store::Store;
use hyperbox_core::contract::{Error, Result};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::delta;
use crate::jobs::{self, Job, Queued, Target};
use crate::queue::{Db, Queue, json, parse};

pub const SCHEMA: &str = "
CREATE TABLE action_edits (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    account INTEGER NOT NULL, remote_id TEXT NOT NULL, edit TEXT NOT NULL
);
CREATE TABLE action_bases (
    account INTEGER NOT NULL, remote_id TEXT NOT NULL, flags TEXT, folders TEXT,
    PRIMARY KEY (account, remote_id)
) WITHOUT ROWID;
-- Pre-upgrade jobs have no trustworthy local before-image.
INSERT INTO action_bases(account,remote_id)
SELECT DISTINCT account,remote_id FROM actions WHERE remote_id IS NOT NULL;
CREATE TABLE action_reconcile (
    account INTEGER NOT NULL, remote_id TEXT NOT NULL, kind TEXT NOT NULL, scanned INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (account,remote_id,kind)
) WITHOUT ROWID;
";

#[derive(Serialize, Deserialize)]
pub enum Projection {
    Flags(Flags),
    Folders(Vec<FolderId>),
    Moved(AfterMove),
}

#[derive(Serialize, Deserialize)]
pub enum AfterMove {
    Rename {
        new: String,
        target: Option<(Flags, Vec<FolderId>)>,
    },
    Hold {
        header: Option<String>,
        folder: Option<String>,
    },
}

pub enum Resolution {
    Accepted(Option<AfterMove>),
    Rejected,
}

impl Projection {
    fn write(&self, store: &mut dyn Store, account: AccountId, remote: &str) -> Result<()> {
        match self {
            Self::Flags(flags) => store.set_flags(account, remote, *flags),
            Self::Folders(folders) => store.set_message_folders(account, remote, folders),
            Self::Moved(AfterMove::Rename { new, target }) => {
                match store.rename_message(account, remote, new) {
                    Ok(()) | Err(Error::NotFound(_)) => {}
                    Err(e) => return Err(e),
                }
                if let Some((flags, folders)) = target {
                    store.set_flags(account, new, *flags)?;
                    store.set_message_folders(account, new, folders)?;
                }
                Ok(())
            }
            Self::Moved(AfterMove::Hold { .. }) => Ok(()),
        }
    }
}

/// The local write is repeated safely. Publishing the merged job and removing the intent
/// share one transaction, including when the merge cancels an earlier move.
#[derive(Serialize, Deserialize)]
pub struct Edit {
    projection: Projection,
    submit: Option<Submit>,
    #[serde(default)]
    after_send: bool,
}

#[derive(Serialize, Deserialize)]
struct Submit {
    header: Option<String>,
    action: Action,
    flags: Flags,
    folders: Vec<FolderId>,
}

impl Edit {
    pub fn new(meta: &MessageMeta, action: Action, projection: Projection) -> Self {
        Self {
            projection,
            after_send: false,
            submit: Some(Submit {
                header: meta.message_id.clone(),
                action,
                flags: meta.flags,
                folders: meta.folders.clone(),
            }),
        }
    }

    pub fn after_send(mut self) -> Self {
        self.after_send = true;
        self
    }

    pub fn prepare(&self, conn: &Connection, account: AccountId, remote: &str) -> Result<()> {
        conn.execute(
            "INSERT INTO action_edits VALUES (1, ?, ?, ?)",
            params![account.0, remote, json(self)?],
        )
        .db()?;
        Ok(())
    }
}

impl Queue {
    pub fn edit(
        &mut self,
        store: &mut dyn Store,
        meta: &MessageMeta,
        action: Action,
        projection: Projection,
    ) -> Result<()> {
        let edit = Edit::new(meta, action, projection);
        edit.prepare(&self.conn, meta.account, &meta.remote_id)?;
        self.edit_pending = true;
        if let Err(error) = edit.projection.write(store, meta.account, &meta.remote_id) {
            // The store refused the initial write. Keep earlier jobs exactly as they were.
            self.conn
                .execute("DELETE FROM action_edits WHERE id = 1", [])
                .db()?;
            self.edit_pending = false;
            return Err(error);
        }
        self.finish_edit(meta.account, &meta.remote_id, edit)
    }

    pub fn recover_edit(&mut self, store: &mut dyn Store) -> Result<Option<AccountId>> {
        if !self.edit_pending {
            return Ok(None);
        }
        let row: Option<(i64, String, String)> = self
            .conn
            .query_row(
                "SELECT account, remote_id, edit FROM action_edits WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .db()?;
        let Some((id, remote, value)) = row else {
            self.edit_pending = false;
            return Ok(None);
        };
        let account = AccountId(id);
        let edit: Edit = parse(&value)?;
        match edit.projection.write(store, account, &remote) {
            Ok(()) | Err(Error::NotFound(_)) => {}
            Err(error) if edit.after_send => {
                // SMTP has committed the reply. The answered job must reach the provider
                // even when the local flag write fails. A restart retries only this job.
                log::warn!("account {}: answered flag: {error}", account.0);
                self.finish_edit(account, &remote, edit)?;
                return Ok(None);
            }
            Err(e) => return Err(e),
        }
        match edit.projection {
            Projection::Moved(AfterMove::Rename { new, .. }) => {
                self.rename(account, &remote, &new)?
            }
            Projection::Moved(AfterMove::Hold { header, folder }) => {
                self.hold(account, &remote, header.as_deref(), folder)?;
            }
            _ => self.finish_edit(account, &remote, edit)?,
        }
        self.edit_pending = false;
        Ok(Some(account))
    }

    fn finish_edit(&mut self, account: AccountId, remote: &str, edit: Edit) -> Result<()> {
        let tx = self.conn.transaction().db()?;
        if let Some(submit) = edit.submit {
            tx.execute(
                "INSERT OR IGNORE INTO action_bases VALUES (?, ?, ?, ?)",
                params![
                    account.0,
                    remote,
                    json(&submit.flags)?,
                    json(&submit.folders)?
                ],
            )
            .db()?;
            let target = Target {
                remote_id: remote.into(),
                header: submit.header,
            };
            jobs::add_action(&tx, account, &target, submit.action)?;
            prune(&tx, account, remote)?;
        }
        tx.execute("DELETE FROM action_edits WHERE id = 1", [])
            .db()?;
        tx.commit().db()?;
        self.edit_pending = false;
        Ok(())
    }

    pub fn rechecks(&self, account: AccountId) -> Result<Vec<String>> {
        self.conn
            .prepare_cached("SELECT DISTINCT remote_id FROM action_reconcile WHERE account = ?")
            .db()?
            .query_map([account.0], |r| r.get(0))
            .db()?
            .collect::<rusqlite::Result<_>>()
            .db()
    }

    pub fn observed(&self, account: AccountId, remote: &str, kind: Option<&str>) -> Result<()> {
        self.conn
            .execute(
                "DELETE FROM action_reconcile WHERE account = ?1 AND remote_id = ?2
            AND (?3 IS NULL OR kind = ?3)",
                params![account.0, remote, kind],
            )
            .db()?;
        prune(&self.conn, account, remote)
    }

    /// A provider may have lost the old UID. Reconcile its normal window once and keep
    /// the exact ID until a trustworthy update also covers older cached mail.
    pub fn start_reconciliation(&mut self, account: AccountId) -> Result<()> {
        let needed: bool = self
            .conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM action_reconcile
            WHERE account = ? AND scanned = 0)",
                [account.0],
                |r| r.get(0),
            )
            .db()?;
        if needed {
            self.begin_full_sync(account)?;
            self.conn
                .execute(
                    "UPDATE action_reconcile SET scanned = 1 WHERE account = ?",
                    [account.0],
                )
                .db()?;
        }
        Ok(())
    }

    /// Keep the unmodified provider values underneath the optimistic overlay.
    pub fn observe_flags(&self, account: AccountId, remote: &str, flags: Flags) -> Result<()> {
        self.conn
            .execute(
                "UPDATE action_bases SET flags = ? WHERE account = ? AND remote_id = ?",
                params![json(&flags)?, account.0, remote],
            )
            .db()?;
        Ok(())
    }

    pub fn observe_folders(
        &self,
        account: AccountId,
        remote: &str,
        folders: &[FolderId],
    ) -> Result<()> {
        self.conn
            .execute(
                "UPDATE action_bases SET folders = ? WHERE account = ? AND remote_id = ?",
                params![json(&folders)?, account.0, remote],
            )
            .db()?;
        Ok(())
    }

    /// On success advance the base by this job. On failure remove this job and journal
    /// the recalculated local value before writing it to the store.
    pub fn settle_action(
        &mut self,
        store: &mut dyn Store,
        account: AccountId,
        job: &Queued,
        resolution: Resolution,
    ) -> Result<bool> {
        let Job::Apply(action) = &job.job else {
            self.finish_job(job.id)?;
            return Ok(false);
        };
        let remote = match action {
            Action::SetFlags { remote_id, .. }
            | Action::Move { remote_id, .. }
            | Action::Trash { remote_id } => remote_id,
        };
        let tx = self.conn.transaction().db()?;
        tx.execute("DELETE FROM actions WHERE id = ?", [job.id])
            .db()?;
        let accepted = matches!(resolution, Resolution::Accepted(_));
        let others = if accepted {
            vec![action.clone()]
        } else {
            jobs::message_actions(&tx, account, &[remote])?
        };
        let base: Option<(Option<String>, Option<String>)> = tx
            .query_row(
                "SELECT flags, folders FROM action_bases WHERE account = ? AND remote_id = ?",
                params![account.0, remote],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .db()?;
        let (flags, folders) = base.unwrap_or_default();
        let projection = match action {
            Action::SetFlags { .. } => flags
                .map(|v| Result::Ok(Projection::Flags(delta::flags_after(parse(&v)?, &others))))
                .transpose()?,
            _ => match folders {
                None => None,
                Some(v) => {
                    let list = store.folders(account)?;
                    let trash = list
                        .iter()
                        .find(|f| f.role == Some(FolderRole::Trash))
                        .map(|f| f.id);
                    let ids: HashMap<_, _> =
                        list.into_iter().map(|f| (f.remote_id, f.id)).collect();
                    let mut base: Vec<FolderId> = parse(&v)?;
                    base.retain(|id| ids.values().any(|known| known == id));
                    Some(Projection::Folders(delta::folders_after(
                        base, &others, &ids, trash,
                    )))
                }
            },
        };
        let reconcile = !accepted && projection.is_none();
        if accepted {
            match projection {
                Some(Projection::Flags(flags)) => {
                    tx.execute(
                        "UPDATE action_bases SET flags = ? WHERE account = ? AND remote_id = ?",
                        params![json(&flags)?, account.0, remote],
                    )
                    .db()?;
                }
                Some(Projection::Folders(folders)) => {
                    tx.execute(
                        "UPDATE action_bases SET folders = ? WHERE account = ? AND remote_id = ?",
                        params![json(&folders)?, account.0, remote],
                    )
                    .db()?;
                }
                Some(Projection::Moved(_)) => unreachable!("only message state was projected"),
                None => {}
            }
        } else if let Some(projection) = projection {
            Edit {
                projection,
                submit: None,
                after_send: false,
            }
            .prepare(&tx, account, remote)?;
        } else {
            let kind = if matches!(action, Action::SetFlags { .. }) {
                "flags"
            } else {
                "folders"
            };
            tx.execute(
                "INSERT OR IGNORE INTO action_reconcile(account,remote_id,kind) VALUES (?, ?, ?)",
                params![account.0, remote, kind],
            )
            .db()?;
        }
        let remaps = matches!(resolution, Resolution::Accepted(Some(_)));
        if let Resolution::Accepted(Some(mut effect)) = resolution {
            if let AfterMove::Rename { new, target } = &mut effect
                && let Some((flags, folders)) = store.message_state(account, new)?
            {
                let new = new.as_str();
                // A folder read may have inserted the returned UID before COPYUID arrived.
                // Its provider state survives deduplication. Put edits for either UID on top.
                tx.execute(
                    "INSERT OR IGNORE INTO action_bases VALUES (?, ?, ?, ?)",
                    params![account.0, new, json(&flags)?, json(&folders)?],
                )
                .db()?;
                let (known_flags, known_folders): (Option<String>, Option<String>) = tx
                    .query_row(
                        "SELECT flags, folders FROM action_bases WHERE account=? AND remote_id=?",
                        params![account.0, new],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .db()?;
                let pending = jobs::message_actions(&tx, account, &[remote, new])?;
                if !pending.is_empty() {
                    let base_flags = known_flags
                        .as_deref()
                        .map(parse)
                        .transpose()?
                        .unwrap_or(flags);
                    let base_folders = known_folders
                        .as_deref()
                        .map(parse)
                        .transpose()?
                        .unwrap_or(folders);
                    let list = store.folders(account)?;
                    let trash = list
                        .iter()
                        .find(|f| f.role == Some(FolderRole::Trash))
                        .map(|f| f.id);
                    let ids = list.into_iter().map(|f| (f.remote_id, f.id)).collect();
                    *target = Some((
                        delta::flags_after(base_flags, &pending),
                        delta::folders_after(base_folders, &pending, &ids, trash),
                    ));
                }
            }
            Edit {
                projection: Projection::Moved(effect),
                submit: None,
                after_send: false,
            }
            .prepare(&tx, account, remote)?;
        }
        prune(&tx, account, remote)?;
        tx.commit().db()?;
        if !accepted || remaps {
            self.edit_pending = true;
            self.recover_edit(store)?;
        }
        Ok(reconcile)
    }
}

pub fn prune(conn: &Connection, account: AccountId, remote: &str) -> Result<()> {
    conn.execute(
        "DELETE FROM action_bases WHERE account = ?1 AND remote_id = ?2
        AND NOT EXISTS (SELECT 1 FROM actions WHERE account = ?1 AND remote_id = ?2)
        AND NOT EXISTS (SELECT 1 FROM action_reconcile WHERE account = ?1 AND remote_id = ?2)",
        params![account.0, remote],
    )
    .db()?;
    Ok(())
}

/// Held/renamed jobs now describe the new remote ID. Existing server observations for
/// the new ID take precedence if sync already observed that copy separately.
pub fn rename_base(conn: &Connection, account: AccountId, old: &str, new: &str) -> Result<()> {
    if old == new {
        return Ok(());
    }
    conn.execute(
        "INSERT OR IGNORE INTO action_reconcile SELECT account, ?3, kind, scanned FROM
        action_reconcile WHERE account=?1 AND remote_id=?2",
        params![account.0, old, new],
    )
    .db()?;
    conn.execute(
        "DELETE FROM action_reconcile WHERE account=? AND remote_id=?",
        params![account.0, old],
    )
    .db()?;
    conn.execute(
        "INSERT OR IGNORE INTO action_bases
        SELECT account, ?3, flags, folders FROM action_bases WHERE account=?1 AND remote_id=?2",
        params![account.0, old, new],
    )
    .db()?;
    conn.execute(
        "DELETE FROM action_bases WHERE account=? AND remote_id=?",
        params![account.0, old],
    )
    .db()?;
    Ok(())
}
