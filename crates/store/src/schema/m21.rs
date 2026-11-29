//! Migration 21 as it ships (P-18a), frozen: never edit it. CalDAV changes that a build
//! before contract v16b's fix (HB-195 review M1, schema 20 on `main` 1e3b4808) queued while
//! CalDAV could not write: the change kept no copy of the event before it, and its local save
//! gave the event's row an `instance` and the state `created` (a master became a single
//! event). Sent now, the edit would be a conflict with nothing on the server and the delete a
//! send of nothing, and the row cannot be given back.
//!
//! Such a change is refused: it is dropped with the later changes of its object, the object's
//! rows go, and the calendar's cursor goes, so the next refresh reads the object again from
//! the server. Its signature: the object's first queued action is not a create, it holds the
//! object's own row with no copy before it, that row has the object's uid as its `instance`
//! (a CalDAV row keeps none), and the object has iCalendar text (only CalDAV stores it). One
//! transaction with the version step.
use hyperbox_core::contract::Result;
use rusqlite::{Connection, params};

use crate::Db;

pub(super) fn upgrade(db: &Connection) -> Result<()> {
    let broken: Vec<(i64, String)> = db
        .prepare(
            "SELECT a.calendar, a.uid FROM calendar_actions a
             WHERE a.id = (SELECT min(b.id) FROM calendar_actions b
                           WHERE b.calendar = a.calendar AND b.uid = a.uid)
               AND json_valid(a.action) AND json_type(a.action, '$.change.create') IS NULL
               AND EXISTS(SELECT 1 FROM calendar_action_rows r WHERE r.action = a.id
                          AND r.uid = a.uid AND r.before IS NULL)
               AND EXISTS(SELECT 1 FROM calendar_items i WHERE i.calendar = a.calendar
                          AND i.uid = a.uid AND i.recurrence_id = '' AND i.instance = a.uid)
               AND EXISTS(SELECT 1 FROM calendar_objects o WHERE o.calendar = a.calendar
                          AND o.uid = a.uid AND o.raw IS NOT NULL)",
        )
        .db()?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .db()?
        .collect::<rusqlite::Result<_>>()
        .db()?;
    for (calendar, uid) in broken {
        let args = params![calendar, uid];
        db.execute(
            "DELETE FROM calendar_action_rows WHERE action IN
                (SELECT id FROM calendar_actions WHERE calendar = ? AND uid = ?)",
            args,
        )
        .db()?;
        db.execute(
            "DELETE FROM calendar_actions WHERE calendar = ? AND uid = ?",
            args,
        )
        .db()?;
        db.execute(
            "DELETE FROM calendar_occurrences WHERE calendar = ? AND uid = ?",
            args,
        )
        .db()?;
        db.execute(
            "DELETE FROM calendar_items WHERE calendar = ? AND uid = ?",
            args,
        )
        .db()?;
        db.execute(
            "DELETE FROM calendar_objects WHERE calendar = ? AND uid = ?",
            args,
        )
        .db()?;
        db.execute(
            "DELETE FROM calendar_cursors WHERE calendar = ?",
            [calendar],
        )
        .db()?;
    }
    Ok(())
}
