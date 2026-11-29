//! Migration 20 as it ships, frozen: never edit it. Contract v16b (docs/adr/0016 D6):
//! the queue keeps each action with the item it names, as the engine writes whole objects. A
//! row named its event by the provider's id (`instance`) and the version the person saw; now
//! `uid` and `recurrence_id` are the item's key and `etag` is the object's revision. The action
//! JSON stays as the person asked for it.
//!
//! The key, in this order (ADR 0016 D6, the series master rule): the item whose `instance` is the id,
//! unless it is a server instance; else the occurrence of a stored master whose id starts the
//! instance id (`<master>_<RECURRENCE-ID>`); else the server-instance item with that id; else
//! the id itself (a create: the client id, which is the new object's uid). The revision of an
//! action on a whole object (a single event, a master) is the version the person saw of it; of
//! an action on an occurrence, the object's stored revision. One transaction with the version
//! step: a stop leaves schema 19 with every row as it was.
use hyperbox_core::contract::Result;
use rusqlite::{Connection, OptionalExtension, params};

use crate::Db;

pub(super) fn upgrade(db: &Connection) -> Result<()> {
    db.execute_batch(
        "ALTER TABLE calendar_actions ADD COLUMN recurrence_id TEXT NOT NULL DEFAULT '';",
    )
    .db()?;
    let rows: Vec<(i64, i64, String, String)> = db
        .prepare("SELECT id, calendar, uid, etag FROM calendar_actions ORDER BY id")
        .db()?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .db()?
        .collect::<rusqlite::Result<_>>()
        .db()?;
    for (id, calendar, instance, etag) in rows {
        let (uid, rid) = key(db, calendar, &instance)?;
        let revision = if rid.is_empty() {
            etag
        } else {
            db.query_row(
                "SELECT revision FROM calendar_objects WHERE calendar = ? AND uid = ?",
                params![calendar, uid],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()
            .db()?
            .flatten()
            .unwrap_or_default()
        };
        db.execute(
            "UPDATE calendar_actions SET uid = ?, recurrence_id = ?, etag = ? WHERE id = ?",
            params![uid, rid, revision, id],
        )
        .db()?;
    }
    Ok(())
}

/// The key of the item that the provider id `instance` names in `calendar`.
fn key(db: &Connection, calendar: i64, instance: &str) -> Result<(String, String)> {
    let item = |server_instance: bool| {
        db.query_row(
            "SELECT uid, recurrence_id FROM calendar_items
             WHERE calendar = ? AND instance = ? AND (kind = 'server_instance') = ?",
            params![calendar, instance, server_instance],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .db()
    };
    if let Some(key) = item(false)? {
        return Ok(key);
    }
    let master: Option<(String, String)> = db
        .query_row(
            "SELECT uid, coalesce(instance, uid) FROM calendar_items
             WHERE calendar = ?1 AND kind = 'master' AND recurrence_id = ''
               AND length(?2) > length(coalesce(instance, uid)) + 1
               AND substr(?2, 1, length(coalesce(instance, uid)) + 1)
                   = coalesce(instance, uid) || '_'
             ORDER BY length(coalesce(instance, uid)) DESC LIMIT 1",
            params![calendar, instance],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .db()?;
    if let Some((uid, id)) = master
        && let Some(rid) = instance.strip_prefix(&format!("{id}_"))
    {
        return Ok((uid, rid.to_owned()));
    }
    Ok(item(true)?.unwrap_or_else(|| (instance.to_owned(), String::new())))
}
