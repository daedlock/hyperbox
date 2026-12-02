//! The one move of an Account's mail to Microsoft Graph: an existing IMAP Microsoft Account is
//! re-keyed to Graph's immutable ids (docs/adr/0016, owner decision 2026-11-19). Nothing is
//! lost, nothing is downloaded again that the store has, and nothing is sent twice:
//!
//! 1. List ([`Engine::list_for_move`]) while the Account syncs on IMAP: every Graph Message by
//!    its id, Message-ID and Folder, page by page into the queue file with the next page's
//!    link. A cut, a restart or an offline page goes on from the last saved page.
//! 2. Switch ([`Engine::switch_to_graph`]), local only, in one step for the app: the loop
//!    stops, and the switch waits (`Switched::Waits`) while IMAP still has work for the
//!    Account (queued actions, a send, draft copies), so no job is translated. The plan (each
//!    stored Message by its IMAP id: its Graph id, or none, and its Graph Folders) is saved in
//!    one queue transaction with the first full sync on Graph. Then the store steps, each one
//!    safe to do again: the Graph Folders, the renames (the row keeps its body, attachments
//!    and local id), the Folders, and last the Account record. [`Engine::open`] finishes a
//!    switch that a stop cut.
//! 3. After the switch the first Graph sync is a full sync. A row that matched no Graph
//!    Message ("left") is re-keyed when the sync brings a Message with its Message-ID
//!    ([`rekey_left`]), before the save, so its body stays. The sweep at the end of the full
//!    sync removes only the rows that it did not see: a failed match alone removes nothing.

use std::collections::{HashMap, HashSet};

use hyperbox_core::contract::model::{
    AccountId, Folder, FolderId, FolderRole, MailBackend, ServiceConfig, SubmitBackend,
};
use hyperbox_core::contract::source::RemoteFolder;
use hyperbox_core::contract::{BoxFuture, Error, Result};
use rusqlite::{OptionalExtension, params};

use crate::db::State;
use crate::queue::{Db, Queue, json, parse};
use crate::{Engine, Event};

/// Version 10 of the queue file.
pub(crate) const SCHEMA: &str = "
-- 'listing': `cursor` is the next page (NULL: the first); 'listed': `folders` holds the Graph
-- Folders; 'switching': the plan is saved and the store steps may not all be done.
CREATE TABLE moves (
    account INTEGER PRIMARY KEY,
    state TEXT NOT NULL CHECK (state IN ('listing', 'listed', 'switching')),
    cursor TEXT,
    folders TEXT
);
CREATE TABLE move_keys (
    account INTEGER NOT NULL,
    remote_id TEXT NOT NULL,
    message_id TEXT,
    folder TEXT NOT NULL,
    PRIMARY KEY (account, remote_id)
) WITHOUT ROWID;
-- Each stored Message by its IMAP id: its Graph id (NULL: it matched none, a 'left' row) and
-- its Graph Folders. Left rows stay until the first full sync on Graph ends.
CREATE TABLE move_plan (
    account INTEGER NOT NULL,
    old TEXT NOT NULL,
    new TEXT,
    message_id TEXT,
    folders TEXT NOT NULL,
    PRIMARY KEY (account, old)
) WITHOUT ROWID;
CREATE INDEX move_left ON move_plan (account, message_id) WHERE new IS NULL;
";

/// A Graph Message as the move lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageKey {
    pub remote_id: String,
    /// The Message-ID header, without angle brackets.
    pub message_id: Option<String>,
    /// The remote id of its Folder.
    pub folder: String,
}

/// One page of the listing. `next`: the link of the next page; `None` after the last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyPage {
    pub keys: Vec<MessageKey>,
    pub next: Option<String>,
}

/// The new source's side of the move: its Folders and every Message's key.
pub trait KeyListing: Send + Sync {
    fn folders(&self) -> BoxFuture<'_, Result<Vec<RemoteFolder>>>;
    /// The page at `from` (`None`: the first page).
    fn keys<'a>(&'a self, from: Option<&'a str>) -> BoxFuture<'a, Result<KeyPage>>;
}

/// What [`Engine::switch_to_graph`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Switched {
    /// The Account is on Graph: start its Graph session.
    Done,
    /// IMAP still has this work for the Account; the loop is stopped: start its IMAP session
    /// again and try later.
    Waits(&'static str),
}

/// Where a move is.
enum Stage {
    Listing(Option<String>),
    Listed,
    Switching,
}

impl Engine {
    /// Lists the Account's Graph Messages from the last saved page to the end. Returns at once
    /// when the listing is done. An error stops it; the next call goes on from the same page.
    pub async fn list_for_move(&self, account: AccountId, listing: &dyn KeyListing) -> Result<()> {
        let db = &self.inner.db;
        loop {
            let from = match db.call(move |s| stage(&mut s.queue, account, true)).await? {
                Some(Stage::Listing(from)) => from,
                _ => return Ok(()),
            };
            let page = listing.keys(from.as_deref()).await?;
            if page.next.is_some() && page.next == from {
                return Err(Error::Server {
                    message: "Microsoft repeated a page of the mail list. Retrying later.".into(),
                    retry_after: None,
                });
            }
            let folders = match page.next {
                Some(_) => None,
                None => Some(listing.folders().await?),
            };
            let done = folders.is_some();
            db.call(move |s| save_keys(&mut s.queue, account, &page, folders.as_deref()))
                .await?;
            if done {
                return Ok(());
            }
        }
    }

    /// Moves the listed Account to Graph (module docs). `Error::Invalid` before the listing is
    /// done. On `Waits` and on an error the Account stays on IMAP, and its loop runs as before.
    pub async fn switch_to_graph(&self, account: AccountId) -> Result<Switched> {
        let db = &self.inner.db;
        if let Some(waits) = db.call(move |s| ready(s, account)).await? {
            return Ok(Switched::Waits(waits));
        }
        let started = self.stop_loop(account).await;
        let switched = db
            .call(move |s| {
                // Work queued while the loop stopped.
                if let Some(waits) = ready(s, account)? {
                    return Ok(Switched::Waits(waits));
                }
                plan(s, account)?;
                finish(s, account)?;
                Ok(Switched::Done)
            })
            .await;
        match switched {
            Ok(Switched::Done) => {
                self.emit(Event::ThreadsChanged { account });
                self.emit(Event::DraftsChanged { account });
            }
            // A stop of a cut switch is finished by `Engine::open`: the IMAP loop must not
            // start on a half-moved store.
            Err(_) if switching(db, account).await => {}
            _ => {
                if let Some((session, poll)) = started {
                    self.start(account, session, poll)?;
                }
            }
        }
        switched
    }
}

/// Whether the Account's switch is saved and its store steps are not all done.
async fn switching(db: &crate::db::Db, account: AccountId) -> bool {
    db.call(move |s| {
        Ok(matches!(
            stage_of(&s.queue, account)?,
            Some(Stage::Switching)
        ))
    })
    .await
    .unwrap_or(true)
}

/// Finishes every switch that a stop cut, before any loop starts.
pub(crate) fn resume(s: &mut State) -> Result<()> {
    let accounts: Vec<i64> = s
        .queue
        .conn
        .prepare("SELECT account FROM moves WHERE state = 'switching'")
        .db()?
        .query_map([], |r| r.get(0))
        .db()?
        .collect::<rusqlite::Result<_>>()
        .db()?;
    for account in accounts {
        finish(s, AccountId(account))?;
    }
    Ok(())
}

/// The move's stage; with `start`, a move that has none starts listing.
fn stage(queue: &mut Queue, account: AccountId, start: bool) -> Result<Option<Stage>> {
    if start {
        queue
            .conn
            .execute(
                "INSERT OR IGNORE INTO moves (account, state) VALUES (?, 'listing')",
                [account.0],
            )
            .db()?;
    }
    let row = queue
        .conn
        .query_row(
            "SELECT state, cursor FROM moves WHERE account = ?",
            [account.0],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)),
        )
        .optional()
        .db()?;
    Ok(row.map(|(state, cursor)| match state.as_str() {
        "listing" => Stage::Listing(cursor),
        "listed" => Stage::Listed,
        _ => Stage::Switching,
    }))
}

/// Saves a page and the link after it, in one transaction; with `folders`, the listing is done.
fn save_keys(
    queue: &mut Queue,
    account: AccountId,
    page: &KeyPage,
    folders: Option<&[RemoteFolder]>,
) -> Result<()> {
    let tx = queue.conn.transaction().db()?;
    {
        let mut insert = tx
            .prepare_cached(
                "INSERT OR REPLACE INTO move_keys (account, remote_id, message_id, folder)
                 VALUES (?, ?, ?, ?)",
            )
            .db()?;
        for key in &page.keys {
            insert
                .execute(params![
                    account.0,
                    key.remote_id,
                    key.message_id,
                    key.folder
                ])
                .db()?;
        }
    }
    let folders = folders.map(|f| json(&f)).transpose()?;
    let (state, cursor) = match &folders {
        Some(_) => ("listed", None),
        None => ("listing", page.next.as_deref()),
    };
    let changed = tx
        .execute(
            "UPDATE moves SET state = ?, cursor = ?, folders = ? WHERE account = ? AND state = 'listing'",
            params![state, cursor, folders, account.0],
        )
        .db()?;
    // The Account was removed during the page: nothing of it stays.
    if changed == 0 {
        return Ok(());
    }
    tx.commit().db()
}

/// `None` when the Account can switch now; else the IMAP work it waits for.
fn ready(s: &State, account: AccountId) -> Result<Option<&'static str>> {
    match stage_of(&s.queue, account)? {
        Some(Stage::Listed) => {}
        Some(Stage::Switching) => return Ok(None),
        _ => {
            return Err(Error::Invalid(
                "The mail list for the move is not complete.".into(),
            ));
        }
    }
    let has = |sql: &str| -> Result<bool> {
        s.queue
            .conn
            .query_row(sql, [account.0], |r| r.get::<_, bool>(0))
            .db()
    };
    Ok(
        if has("SELECT EXISTS(SELECT 1 FROM actions WHERE account = ?)")?
            || has("SELECT EXISTS(SELECT 1 FROM action_reconcile WHERE account = ?)")?
        {
            Some("queued actions")
        } else if has(
            "SELECT EXISTS(SELECT 1 FROM outbox WHERE account = ? AND state = 'sending')",
        )? {
            Some("a send")
        } else if has("SELECT EXISTS(SELECT 1 FROM draft_mirrors WHERE account = ? AND pending)")? {
            Some("draft copies")
        } else {
            None
        },
    )
}

fn stage_of(queue: &Queue, account: AccountId) -> Result<Option<Stage>> {
    queue
        .conn
        .query_row(
            "SELECT state, cursor FROM moves WHERE account = ?",
            [account.0],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)),
        )
        .optional()
        .db()
        .map(|row| {
            row.map(|(state, cursor)| match state.as_str() {
                "listing" => Stage::Listing(cursor),
                "listed" => Stage::Listed,
                _ => Stage::Switching,
            })
        })
}

/// A stored Message as the plan reads it.
#[derive(Debug, Clone)]
struct Local {
    remote_id: String,
    message_id: Option<String>,
    /// IMAP Folder remote ids.
    folders: Vec<String>,
}

/// One stored Message's row of the plan.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Planned {
    old: String,
    new: Option<String>,
    message_id: Option<String>,
    /// Graph Folder remote ids.
    folders: Vec<String>,
}

/// Saves the plan and starts the full sync on Graph, in one queue transaction.
fn plan(s: &mut State, account: AccountId) -> Result<()> {
    if matches!(stage_of(&s.queue, account)?, Some(Stage::Switching)) {
        return Ok(());
    }
    let graph: Vec<RemoteFolder> = s
        .queue
        .conn
        .query_row(
            "SELECT folders FROM moves WHERE account = ?",
            [account.0],
            |r| r.get::<_, String>(0),
        )
        .db()
        .and_then(|f| parse(&f))?;
    let keys = keys(&s.queue, account)?;
    let imap = s.store.folders(account)?;
    let locals = locals(s, account, &imap)?;
    let planned = pair(&locals, &imap, &graph, &keys);

    let tx = s.queue.conn.transaction().db()?;
    for p in &planned {
        tx.execute(
            "INSERT OR REPLACE INTO move_plan (account, old, new, message_id, folders)
             VALUES (?, ?, ?, ?, ?)",
            params![account.0, p.old, p.new, p.message_id, json(&p.folders)?],
        )
        .db()?;
        if let Some(new) = &p.new {
            rekey_drafts(&tx, account, &p.old, new)?;
        }
    }
    tx.execute_batch(&format!(
        "DELETE FROM older WHERE account = {a};
         DELETE FROM seen WHERE account = {a};
         INSERT OR REPLACE INTO full_sync (account, messages, cursor) VALUES ({a}, 0, NULL);
         DELETE FROM move_keys WHERE account = {a};
         UPDATE moves SET state = 'switching' WHERE account = {a};",
        a = account.0
    ))
    .db()?;
    tx.commit().db()
}

/// The store steps of a saved plan. Each one is safe to do again after a stop.
fn finish(s: &mut State, account: AccountId) -> Result<()> {
    let folders: Vec<RemoteFolder> = s
        .queue
        .conn
        .query_row(
            "SELECT folders FROM moves WHERE account = ? AND state = 'switching'",
            [account.0],
            |r| r.get::<_, String>(0),
        )
        .db()
        .and_then(|f| parse(&f))?;
    let ids: HashMap<String, FolderId> = s
        .store
        .set_folders(account, &folders)?
        .into_iter()
        .map(|f| (f.remote_id, f.id))
        .collect();
    let mut done = 0;
    stepped(&mut done)?;
    let rows: Vec<(String, Option<String>, String)> = s
        .queue
        .conn
        .prepare("SELECT old, new, folders FROM move_plan WHERE account = ?")
        .db()?
        .query_map([account.0], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .db()?
        .collect::<rusqlite::Result<_>>()
        .db()?;
    for (old, new, on) in rows {
        let on: Vec<String> = parse(&on)?;
        let on: Vec<FolderId> = on.iter().filter_map(|f| ids.get(f).copied()).collect();
        let id = match &new {
            Some(new) => {
                found(s.store.rename_message(account, &old, new))?;
                stepped(&mut done)?;
                new
            }
            None => &old,
        };
        found(s.store.set_message_folders(account, id, &on))?;
        stepped(&mut done)?;
    }
    let mut record = crate::local::account(s.store.as_ref(), account)?;
    let credential = record.mail.credential.clone();
    record.mail = ServiceConfig::new(MailBackend::Graph, credential.clone());
    record.submit = ServiceConfig::new(SubmitBackend::Graph, credential);
    s.store.update_account(&record)?;
    stepped(&mut done)?;
    let tx = s.queue.conn.transaction().db()?;
    tx.execute("DELETE FROM moves WHERE account = ?", [account.0])
        .db()?;
    tx.execute(
        "DELETE FROM move_plan WHERE account = ? AND new IS NOT NULL",
        [account.0],
    )
    .db()?;
    tx.commit().db()
}

/// Counts a store step of [`finish`]; a test cuts the switch after one (`tests.rs`).
fn stepped(done: &mut usize) -> Result<()> {
    *done += 1;
    #[cfg(test)]
    if tests::CUT.get() == Some(*done) {
        return Err(Error::Storage("cut".into()));
    }
    Ok(())
}

/// A step on a Message that a sync removed in the meantime is done.
fn found(result: Result<()>) -> Result<()> {
    match result {
        Err(Error::NotFound(_)) => Ok(()),
        other => other,
    }
}

fn keys(queue: &Queue, account: AccountId) -> Result<Vec<MessageKey>> {
    queue
        .conn
        .prepare(
            "SELECT remote_id, message_id, folder FROM move_keys WHERE account = ?
             ORDER BY remote_id",
        )
        .db()?
        .query_map([account.0], |r| {
            Ok(MessageKey {
                remote_id: r.get(0)?,
                message_id: r.get(1)?,
                folder: r.get(2)?,
            })
        })
        .db()?
        .collect::<rusqlite::Result<_>>()
        .db()
}

/// Every stored Message of the Account with its Message-ID and IMAP Folders.
fn locals(s: &State, account: AccountId, folders: &[Folder]) -> Result<Vec<Local>> {
    let names: HashMap<FolderId, &str> = folders
        .iter()
        .map(|f| (f.id, f.remote_id.as_str()))
        .collect();
    let ids = s.store.remote_ids(account)?;
    let mut out = Vec::with_capacity(ids.len());
    for thread in s.store.threads_for_remote(account, &ids)? {
        for (meta, _) in s.store.thread(thread)? {
            if meta.account != account {
                continue;
            }
            out.push(Local {
                folders: meta
                    .folders
                    .iter()
                    .filter_map(|f| names.get(f).map(|n| (*n).to_owned()))
                    .collect(),
                remote_id: meta.remote_id,
                message_id: meta.message_id,
            });
        }
    }
    out.sort_by(|a, b| a.remote_id.cmp(&b.remote_id));
    out.dedup_by(|a, b| a.remote_id == b.remote_id);
    Ok(out)
}

/// Pairs each stored Message with a Graph Message of the same Message-ID, the one in its
/// Folder first. A Message-ID that several Messages share pairs one to one, in id order; the
/// ones left over on either side pair with nothing: a stored one stays as it is (left), a
/// Graph one comes with the full sync. A stored Message without a Message-ID is left.
fn pair(
    locals: &[Local],
    imap: &[Folder],
    graph: &[RemoteFolder],
    keys: &[MessageKey],
) -> Vec<Planned> {
    let map = folder_map(locals, imap, graph, keys);
    let mut by_header: HashMap<&str, Vec<&MessageKey>> = HashMap::new();
    for key in keys {
        if let Some(id) = key.message_id.as_deref() {
            by_header.entry(id).or_default().push(key);
        }
    }
    let mut used: HashSet<&str> = HashSet::new();
    let mapped = |l: &Local| -> Vec<String> {
        let mut on: Vec<String> = l
            .folders
            .iter()
            .filter_map(|f| map.get(f.as_str()).cloned())
            .collect();
        on.dedup();
        on
    };
    // The ones in their own Folder first, so a shared Message-ID pairs by Folder.
    let mut new: HashMap<&str, &MessageKey> = HashMap::new();
    for exact in [true, false] {
        for l in locals {
            let Some(header) = l.message_id.as_deref() else {
                continue;
            };
            if new.contains_key(l.remote_id.as_str()) {
                continue;
            }
            let on = mapped(l);
            let candidates = by_header.get(header).map_or(&[][..], Vec::as_slice);
            if let Some(key) = candidates.iter().copied().find(|k| {
                !used.contains(k.remote_id.as_str()) && (!exact || on.contains(&k.folder))
            }) {
                used.insert(key.remote_id.as_str());
                new.insert(l.remote_id.as_str(), key);
            }
        }
    }
    locals
        .iter()
        .map(|l| {
            let key = new.get(l.remote_id.as_str());
            let mut folders = mapped(l);
            if let Some(key) = key {
                // The Graph copies of the same Message-ID in other Folders come as their own
                // Messages: this row keeps only the Folders that no other copy holds.
                let others: HashSet<&str> = by_header
                    .get(l.message_id.as_deref().unwrap_or_default())
                    .into_iter()
                    .flatten()
                    .filter(|k| k.remote_id != key.remote_id)
                    .map(|k| k.folder.as_str())
                    .collect();
                folders.retain(|f| !others.contains(f.as_str()) || *f == key.folder);
                if folders.is_empty() {
                    folders.push(key.folder.clone());
                }
            }
            Planned {
                old: l.remote_id.clone(),
                new: key.map(|k| k.remote_id.clone()),
                message_id: l.message_id.clone(),
                folders,
            }
        })
        .collect()
}

/// IMAP Folder remote id → Graph Folder remote id: by role, then by the Messages that are
/// alone with their Message-ID on both sides, then by a name that only one Folder has on each
/// side.
fn folder_map(
    locals: &[Local],
    imap: &[Folder],
    graph: &[RemoteFolder],
    keys: &[MessageKey],
) -> HashMap<String, String> {
    let mut map: HashMap<String, String> = HashMap::new();
    let mut taken: HashSet<String> = HashSet::new();
    for role in [
        FolderRole::Inbox,
        FolderRole::Sent,
        FolderRole::Drafts,
        FolderRole::Trash,
        FolderRole::Spam,
        FolderRole::Archive,
        FolderRole::All,
    ] {
        let one = |n: usize| n == 1;
        let i: Vec<_> = imap.iter().filter(|f| f.role == Some(role)).collect();
        let g: Vec<_> = graph.iter().filter(|f| f.role == Some(role)).collect();
        if one(i.len()) && one(g.len()) {
            map.insert(i[0].remote_id.clone(), g[0].remote_id.clone());
            taken.insert(g[0].remote_id.clone());
        }
    }
    let mut keys_by_header: HashMap<&str, Vec<&MessageKey>> = HashMap::new();
    for key in keys {
        if let Some(id) = key.message_id.as_deref() {
            keys_by_header.entry(id).or_default().push(key);
        }
    }
    let mut locals_by_header: HashMap<&str, usize> = HashMap::new();
    for l in locals {
        if let Some(id) = l.message_id.as_deref() {
            *locals_by_header.entry(id).or_default() += 1;
        }
    }
    let mut votes: HashMap<(&str, &str), usize> = HashMap::new();
    for l in locals {
        let Some(id) = l.message_id.as_deref() else {
            continue;
        };
        if let ([folder], Some([key]), Some(1)) = (
            l.folders.as_slice(),
            keys_by_header.get(id).map(Vec::as_slice),
            locals_by_header.get(id),
        ) {
            *votes
                .entry((folder.as_str(), key.folder.as_str()))
                .or_default() += 1;
        }
    }
    let mut votes: Vec<((&str, &str), usize)> = votes.into_iter().collect();
    votes.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    for ((from, to), _) in votes {
        if !map.contains_key(from) && !taken.contains(to) {
            map.insert(from.to_owned(), to.to_owned());
            taken.insert(to.to_owned());
        }
    }
    let unmapped: Vec<&Folder> = imap
        .iter()
        .filter(|f| !map.contains_key(&f.remote_id))
        .collect();
    for f in unmapped {
        if !unique(&f.name, imap.iter().map(|f| f.name.as_str())) {
            continue;
        }
        if let Some(g) = graph.iter().find(|g| {
            g.name.eq_ignore_ascii_case(&f.name)
                && !taken.contains(&g.remote_id)
                && unique(&g.name, graph.iter().map(|g| g.name.as_str()))
        }) {
            map.insert(f.remote_id.clone(), g.remote_id.clone());
            taken.insert(g.remote_id.clone());
        }
    }
    map
}

/// Whether only one of `names` is `name` (in any case).
fn unique<'a>(name: &str, names: impl Iterator<Item = &'a str>) -> bool {
    names.filter(|n| n.eq_ignore_ascii_case(name)).count() == 1
}

/// The draft copies a stored Message held by its IMAP id now name its Graph id.
fn rekey_drafts(tx: &rusqlite::Connection, account: AccountId, old: &str, new: &str) -> Result<()> {
    for sql in [
        "UPDATE OR REPLACE draft_imports SET remote = ?3 WHERE account = ?1 AND remote = ?2",
        "UPDATE OR REPLACE draft_retirements SET remote = ?3 WHERE account = ?1 AND remote = ?2",
        "UPDATE draft_mirrors SET location = ?3 WHERE account = ?1 AND location = ?2",
        "UPDATE OR REPLACE draft_locations SET location = ?3 WHERE account = ?1 AND location = ?2",
    ] {
        tx.execute(sql, params![account.0, old, new]).db()?;
    }
    Ok(())
}

/// Before a sync saves `messages` (their Graph id, Message-ID and local Folders), each left row
/// with the same Message-ID that the store does not have under the Graph id yet takes the Graph
/// id: the row keeps its body. A left row in one of the Message's Folders goes first, over the whole page (as in
/// `pair`); only then any left row with the Message-ID.
pub(crate) fn rekey_left(
    s: &mut State,
    account: AccountId,
    messages: &[(&str, &str, &[FolderId])],
) -> Result<bool> {
    let any: bool = s
        .queue
        .conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM move_plan WHERE account = ? AND new IS NULL)",
            [account.0],
            |r| r.get(0),
        )
        .db()?;
    if !any || messages.is_empty() {
        return Ok(false);
    }
    let ids: Vec<String> = messages.iter().map(|m| m.0.to_owned()).collect();
    let stored: HashSet<String> = s
        .store
        .existing_remote_ids(account, &ids)?
        .into_iter()
        .collect();
    let folders: HashMap<String, FolderId> = s
        .store
        .folders(account)?
        .into_iter()
        .map(|f| (f.remote_id, f.id))
        .collect();
    let mut left: Vec<&(&str, &str, &[FolderId])> =
        messages.iter().filter(|m| !stored.contains(m.0)).collect();
    let mut changed = false;
    for same_folder in [true, false] {
        let mut rest = Vec::new();
        for m in left {
            let (new, header, on) = *m;
            let candidates: Vec<(String, Vec<String>)> = s
                .queue
                .conn
                .prepare_cached(
                    "SELECT old, folders FROM move_plan
                     WHERE account = ? AND new IS NULL AND message_id = ? ORDER BY old",
                )
                .db()?
                .query_map(params![account.0, header], |r| Ok((r.get(0)?, r.get(1)?)))
                .db()?
                .map(|row| {
                    let (old, on): (String, String) = row.db()?;
                    Ok((old, parse(&on)?))
                })
                .collect::<Result<_>>()?;
            let in_folder = |c: &&(String, Vec<String>)| {
                c.1.iter()
                    .any(|f| folders.get(f).is_some_and(|id| on.contains(id)))
            };
            let pick = if same_folder {
                candidates.iter().find(in_folder)
            } else {
                candidates.first()
            };
            let Some((old, _)) = pick else {
                rest.push(m);
                continue;
            };
            found(s.store.rename_message(account, old, new))?;
            s.queue.rename(account, old, new)?;
            let tx = s.queue.conn.transaction().db()?;
            tx.execute(
                "UPDATE move_plan SET new = ? WHERE account = ? AND old = ?",
                params![new, account.0, old],
            )
            .db()?;
            rekey_drafts(&tx, account, old, new)?;
            tx.commit().db()?;
            changed = true;
        }
        left = rest;
    }
    Ok(changed)
}

#[cfg(test)]
mod tests;
