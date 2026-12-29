//! Conflicts (contract v16b, v16c, docs/adr/0016 D6): a queued change met a newer provider
//! copy. The person's rows stay in the state `conflict` and `calendar_conflicts` keeps both
//! copies until the person picks one. "Keep mine" queues a [`Change::Keep`] that the engine
//! writes over the provider's copy; "Use the provider's" writes the provider's copy as the rows
//! at once. A sync keeps the provider's copy current (a change or a delete on another device),
//! so the choice is shown against what the provider has.
use hyperbox_core::contract::calendar::{
    CalendarItem, CalendarObject, CalendarRange, CalendarUpdate, Change, Conflict, EventAction,
    ItemKind, Recurrence, Scope,
};
use hyperbox_core::contract::{Error, Result};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::BTreeMap;

use crate::calendar_items::EVENT_ID;
use crate::{Db, SqliteStore, calendar_items, calendar_series, codec};

/// A conflict as the week shows it.
#[derive(Clone, Debug)]
pub struct StoredConflict {
    /// The local calendar.
    pub calendar: i64,
    pub uid: String,
    pub copies: Conflict,
    /// "Keep mine" is queued: the person's copy waits to be sent.
    pub keeping: bool,
}

type Copy = Option<codec::Json<CalendarObject>>;

/// Both copies of the object `uid`, or `None` when it is not a conflict.
pub(crate) fn conflict(db: &Connection, calendar: i64, uid: &str) -> Result<Option<Conflict>> {
    db.prepare_cached("SELECT local, remote FROM calendar_conflicts WHERE calendar = ? AND uid = ?")
        .db()?
        .query_row(params![calendar, uid], |r| {
            Ok(copies(r.get::<_, Copy>(0)?, r.get::<_, Copy>(1)?))
        })
        .optional()
        .db()
}

fn copies(local: Copy, remote: Copy) -> Conflict {
    Conflict {
        local: local.map(|c| c.0),
        remote: remote.map(|c| c.0),
    }
}

fn save(db: &Connection, calendar: i64, uid: &str, copies: &Conflict) -> Result<()> {
    if copies.local.is_none() && copies.remote.is_none() {
        // Deleted on both sides: nothing is left to choose.
        return resolved(db, calendar, uid);
    }
    db.prepare_cached(
        "INSERT INTO calendar_conflicts(calendar, uid, local, remote) VALUES(?, ?, ?, ?)
         ON CONFLICT(calendar, uid) DO UPDATE SET local = excluded.local, remote = excluded.remote",
    )
    .db()?
    .execute(params![
        calendar,
        uid,
        copies.local.as_ref().map(codec::json).transpose()?,
        copies.remote.as_ref().map(codec::json).transpose()?
    ])
    .db()
    .map(drop)
}

/// The person's choice reached the provider (or nothing is left to choose): the conflict goes,
/// its rows are the provider's again, and a row deleted here goes. A deleted occurrence of a
/// series stays hidden until a read confirms it.
pub(crate) fn resolved(db: &Connection, calendar: i64, uid: &str) -> Result<()> {
    db.prepare_cached("DELETE FROM calendar_conflicts WHERE calendar = ? AND uid = ?")
        .db()?
        .execute(params![calendar, uid])
        .db()?;
    db.prepare_cached(
        "UPDATE calendar_items SET state = 'synced'
         WHERE calendar = ? AND uid = ? AND state = 'conflict'",
    )
    .db()?
    .execute(params![calendar, uid])
    .db()?;
    let deleted: Vec<String> = db
        .prepare_cached(&format!(
            "DELETE FROM calendar_items WHERE calendar = ?1 AND uid = ?2 AND state = 'deleted'
             AND {EVENT_ID} NOT IN
                (SELECT uid FROM calendar_action_rows WHERE calendar = ?1)
             RETURNING recurrence_id"
        ))
        .db()?
        .query_map(params![calendar, uid], |r| r.get(0))
        .db()?
        .collect::<rusqlite::Result<_>>()
        .db()?;
    if let Some(master) = calendar_series::master(db, calendar, uid)? {
        for rid in deleted.iter().filter(|rid| !rid.is_empty()) {
            calendar_items::write_removed(db, &master, rid, None)?;
        }
    }
    calendar_items::drop_empty_objects(db, calendar)?;
    db.prepare_cached(
        "DELETE FROM calendar_occurrences WHERE calendar = ?1 AND uid = ?2 AND NOT EXISTS(
            SELECT 1 FROM calendar_items WHERE calendar = ?1 AND uid = ?2 AND kind = 'master')",
    )
    .db()?
    .execute(params![calendar, uid])
    .db()
    .map(drop)
}

/// Keeps the provider's copy of each conflict that `update` names current: a changed item
/// replaces its copy, a removed one goes (a removed master or single event: the object is gone
/// there), and the object's revision follows. The person's rows are not touched.
pub(crate) fn refresh(db: &Connection, calendar: i64, update: &CalendarUpdate) -> Result<()> {
    let mut open: BTreeMap<String, Conflict> = BTreeMap::new();
    {
        let mut statement = db
            .prepare_cached("SELECT uid, local, remote FROM calendar_conflicts WHERE calendar = ?")
            .db()?;
        let rows = statement
            .query_map([calendar], |r| {
                Ok((r.get::<_, String>(0)?, copies(r.get(1)?, r.get(2)?)))
            })
            .db()?;
        for row in rows {
            let (uid, copies) = row.db()?;
            open.insert(uid, copies);
        }
    }
    if open.is_empty() {
        return Ok(());
    }
    let mut changed = BTreeMap::new();
    for info in &update.objects {
        if let Some(copies) = open.get_mut(&info.uid)
            && let Some(remote) = &mut copies.remote
        {
            remote.revision.clone_from(&info.revision);
            remote.handle.clone_from(&info.handle);
            remote.raw.clone_from(&info.raw);
            changed.insert(info.uid.clone(), ());
        }
    }
    for item in &update.items {
        let Some(copies) = open.get_mut(&item.key.uid) else {
            continue;
        };
        let info = (update.objects.iter()).find(|o| o.uid == item.key.uid);
        let remote = copies.remote.get_or_insert_with(|| CalendarObject {
            uid: item.key.uid.clone(),
            revision: info.and_then(|i| i.revision.clone()),
            handle: info.map_or_else(|| item.key.uid.clone(), |i| i.handle.clone()),
            raw: info.and_then(|i| i.raw.clone()),
            master: None,
            overrides: Vec::new(),
        });
        put(remote, item.clone());
        changed.insert(item.key.uid.clone(), ());
    }
    for key in &update.removed {
        let Some(copies) = open.get_mut(&key.uid) else {
            continue;
        };
        match &key.recurrence_id {
            None => copies.remote = None,
            Some(rid) => {
                if let Some(remote) = &mut copies.remote {
                    take(remote, rid);
                }
            }
        }
        changed.insert(key.uid.clone(), ());
    }
    for uid in changed.keys() {
        save(db, calendar, uid, &open[uid])?;
    }
    Ok(())
}

/// The item over its place in the object.
fn put(object: &mut CalendarObject, item: CalendarItem) {
    if item.key.recurrence_id.is_none() {
        object.master = Some(item);
        return;
    }
    match (object.overrides.iter_mut()).find(|o| o.key == item.key) {
        Some(at) => *at = item,
        None => {
            object.overrides.push(item);
            (object.overrides).sort_by(|a, b| a.key.recurrence_id.cmp(&b.key.recurrence_id));
        }
    }
}

/// The occurrence `rid` goes: its override, and for a series an EXDATE. A copy with its text
/// has the EXDATEs of its own; there only the override went.
fn take(object: &mut CalendarObject, rid: &str) {
    (object.overrides).retain(|o| o.key.recurrence_id.as_deref() != Some(rid));
    if object.raw.is_none()
        && let Some(ItemKind::Master {
            recurrence: Recurrence::Rule { exdate, .. },
        }) = object.master.as_mut().map(|m| &mut m.kind)
        && !exdate.iter().any(|x| x == rid)
    {
        exdate.push(rid.to_owned());
        exdate.sort();
    }
}

/// The object's items, master first.
fn items(object: &CalendarObject) -> impl Iterator<Item = &CalendarItem> {
    object.master.iter().chain(&object.overrides)
}

/// Replaces every row of the object `uid` with `object` in `state` (`None` removes them) and
/// makes its occurrences again for `range`. The queued actions on the object go: they were
/// built on the copy that is replaced.
fn replace(
    db: &Connection,
    calendar: i64,
    uid: &str,
    object: Option<&CalendarObject>,
    state: &str,
    range: &CalendarRange,
) -> Result<()> {
    db.prepare_cached(
        "DELETE FROM calendar_action_rows WHERE action IN
            (SELECT id FROM calendar_actions WHERE calendar = ?1 AND uid = ?2)",
    )
    .db()?
    .execute(params![calendar, uid])
    .db()?;
    db.prepare_cached("DELETE FROM calendar_actions WHERE calendar = ? AND uid = ?")
        .db()?
        .execute(params![calendar, uid])
        .db()?;
    db.prepare_cached("DELETE FROM calendar_items WHERE calendar = ? AND uid = ?")
        .db()?
        .execute(params![calendar, uid])
        .db()?;
    if let Some(object) = object {
        calendar_items::save_object(
            db,
            calendar,
            &hyperbox_core::contract::calendar::ObjectInfo {
                uid: uid.to_owned(),
                revision: object.revision.clone(),
                handle: object.handle.clone(),
                raw: object.raw.clone(),
            },
        )?;
        for item in items(object) {
            calendar_items::write_copy(db, calendar, item, state)?;
        }
    }
    calendar_items::drop_empty_objects(db, calendar)?;
    calendar_series::expand(db, calendar, uid, range, true)?;
    // Other occurrences can have changed with it: the next sync reads the window in full.
    db.prepare_cached("DELETE FROM calendar_cursors WHERE calendar = ?")
        .db()?
        .execute([calendar])
        .db()?;
    db.prepare_cached(
        "UPDATE accounts SET calendar_applied = calendar_requested
         WHERE id = (SELECT account FROM calendars WHERE id = ?)",
    )
    .db()?
    .execute([calendar])
    .db()
    .map(drop)
}

fn not_open() -> Error {
    Error::NotFound("This event has no other version to choose from.".into())
}

impl SqliteStore {
    /// Every open conflict.
    pub fn calendar_conflicts(&self) -> Result<Vec<StoredConflict>> {
        self.conn
            .prepare_cached(
                "SELECT k.calendar, k.uid, k.local, k.remote, EXISTS(SELECT 1 FROM calendar_actions a
                    WHERE a.calendar = k.calendar AND a.uid = k.uid
                    AND json_extract(a.action, '$.change') = 'keep')
                 FROM calendar_conflicts k",
            )
            .db()?
            .query_map([], |r| {
                Ok(StoredConflict {
                    calendar: r.get(0)?,
                    uid: r.get(1)?,
                    copies: copies(r.get(2)?, r.get(3)?),
                    keeping: r.get(4)?,
                })
            })
            .db()?
            .collect::<rusqlite::Result<_>>()
            .db()
    }

    /// "Keep mine": queues the person's copy over the provider's (`request` is its id; a
    /// second click with the same id changes nothing). The rows stay as they are until the
    /// provider took it.
    pub fn keep_calendar_version(&mut self, calendar: i64, uid: &str, request: &str) -> Result<()> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .db()?;
        keep(&tx, calendar, uid, request)?;
        tx.commit().db()
    }

    /// "Use the provider's": the provider's copy becomes the rows at once (`range` is the
    /// window whose occurrences are made again) and the conflict goes. Returns both copies, so
    /// that an undo can open it again ([`SqliteStore::reopen_calendar_conflict`]).
    pub fn use_provider_version(
        &mut self,
        calendar: i64,
        uid: &str,
        range: &CalendarRange,
    ) -> Result<Conflict> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .db()?;
        let copies = conflict(&tx, calendar, uid)?.ok_or_else(not_open)?;
        replace(&tx, calendar, uid, copies.remote.as_ref(), "synced", range)?;
        tx.execute(
            "DELETE FROM calendar_conflicts WHERE calendar = ? AND uid = ?",
            params![calendar, uid],
        )
        .db()?;
        tx.commit().db()?;
        Ok(copies)
    }

    /// The undo of "Use the provider's", which works as "Keep mine": the person's copy shows
    /// again as the conflict it was, and `request` queues it over the provider's copy. One
    /// transaction, so a stop after it sends the person's copy at the next start.
    pub fn reopen_calendar_conflict(
        &mut self,
        calendar: i64,
        uid: &str,
        copies: &Conflict,
        request: &str,
        range: &CalendarRange,
    ) -> Result<()> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .db()?;
        // A copy deleted here keeps its key as deleted rows, as a queued delete does.
        let (rows, state) = match &copies.local {
            Some(local) => (Some(local), "conflict"),
            None => (copies.remote.as_ref(), "deleted"),
        };
        replace(&tx, calendar, uid, rows, state, range)?;
        save(&tx, calendar, uid, copies)?;
        keep(&tx, calendar, uid, request)?;
        tx.commit().db()
    }
}

/// Queues "Keep mine" for the open conflict `uid`, based on the provider's revision.
fn keep(db: &Connection, calendar: i64, uid: &str, request: &str) -> Result<()> {
    let copies = conflict(db, calendar, uid)?.ok_or_else(not_open)?;
    let remote_id: String = db
        .query_row(
            "SELECT remote_id FROM calendars WHERE id = ?",
            [calendar],
            |r| r.get(0),
        )
        .optional()
        .db()?
        .ok_or_else(|| Error::NotFound("This calendar is no longer available.".into()))?;
    let revision = (copies.remote.as_ref())
        .and_then(|r| r.revision.clone())
        .unwrap_or_default();
    let action = EventAction {
        request: request.to_owned(),
        calendar: remote_id,
        uid: uid.to_owned(),
        etag: revision.clone(),
        series: None,
        scope: Scope::All,
        change: Change::Keep,
    };
    db.execute(
        "INSERT INTO calendar_actions(request, calendar, uid, recurrence_id, etag, action)
         VALUES(?, ?, ?, '', ?, ?) ON CONFLICT(request) DO NOTHING",
        params![request, calendar, uid, revision, codec::json(&action)?],
    )
    .db()
    .map(drop)
}
