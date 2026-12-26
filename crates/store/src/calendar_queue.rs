//! The event action queue (docs/adr/0011). A queued action and its local change are one
//! transaction, so the week shows the change at once. The engine sends the actions in order
//! per object; each keeps the rows it changed as they were before it, to roll back, and those
//! rows make the copy the provider has (`ObjectCopy::Sent`). An action names its item by key
//! (contract v16b) and keeps the object's revision its write is based on.
//!
//! Each transaction that writes takes the write lock first (`IMMEDIATE`). A deferred one that
//! has read cannot wait for another writer: SQLite fails it at once, with no busy timeout.
pub use hyperbox_core::contract::calendar::{ActionEnd, LocalChange, NextAction, QueuedAction};
use hyperbox_core::contract::{
    Error, Result,
    calendar::{CalendarObject, Change, EventAction, ItemKey, Scope, Written},
    model::AccountId,
    store::ObjectCopy,
};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

use crate::calendar_items::{self, EVENT_ID, EventJson, NAMED, REMOVED, Row};
use crate::{Db, SqliteStore, calendar::CalendarEvent, codec};
use crate::{calendar_conflicts, calendar_series};

impl SqliteStore {
    /// Queues `action` on the local calendar `calendar` and makes its local change, in one
    /// transaction. A request that is already queued changes nothing (a double click).
    pub fn queue_calendar_action(
        &mut self,
        calendar: i64,
        action: &EventAction,
        change: LocalChange,
    ) -> Result<()> {
        let tx = write(&mut self.conn)?;
        // The key before the local change moves anything.
        let key = match action.change {
            Change::Create(_) => ItemKey {
                uid: action.uid.clone(),
                recurrence_id: None,
            },
            _ => calendar_items::key_of(&tx, calendar, &action.uid)?,
        };
        let revision = based_on(&tx, calendar, &key, &action.etag)?;
        let id: Option<i64> = tx
            .query_row(
                "INSERT INTO calendar_actions(request, calendar, uid, recurrence_id, etag, action)
                 VALUES(?,?,?,?,?,?) ON CONFLICT(request) DO NOTHING RETURNING id",
                params![
                    action.request,
                    calendar,
                    key.uid,
                    key.recurrence_id.as_deref().unwrap_or_default(),
                    revision,
                    codec::json(action)?
                ],
                |r| r.get(0),
            )
            .optional()
            .db()?;
        let Some(id) = id else {
            return Ok(());
        };
        // A sync that started before this change cannot bring an older copy back.
        invalidate_syncs(&tx, calendar)?;
        match change {
            LocalChange::Save(events) => {
                for event in events {
                    keep_before(&tx, id, event.calendar, &event.uid)?;
                    calendar_items::save(&tx, event)?;
                }
            }
            LocalChange::Series {
                uid,
                series,
                following,
                answer,
            } => {
                for mut event in affected(&tx, calendar, uid, series, following)? {
                    keep_before(&tx, id, calendar, &event.uid)?;
                    match answer {
                        Some(answer) => {
                            event.details.response = Some(answer);
                            for guest in event.details.guests.iter_mut().filter(|g| g.is_self) {
                                guest.status = answer.into();
                            }
                            calendar_items::save(&tx, &event)?;
                        }
                        None => calendar_items::remove(&tx, calendar, &event.uid)?,
                    }
                }
            }
        }
        tx.commit().db()
    }

    /// The first queued action of each object of `account`, in queue order: the first one
    /// that is due.
    pub fn next_calendar_action(&self, account: AccountId, now_ms: i64) -> Result<NextAction> {
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT a.id, a.calendar, a.uid, a.recurrence_id, a.etag, a.action, a.attempts,
                    a.not_before_ms
                 FROM calendar_actions a JOIN calendars c ON c.id = a.calendar
                 WHERE c.account = ? AND a.id = (SELECT MIN(b.id) FROM calendar_actions b
                               WHERE b.calendar = a.calendar AND b.uid = a.uid)
                 ORDER BY a.id",
            )
            .db()?;
        let rows = stmt
            .query_map([account.0], |r| {
                let rid: String = r.get(3)?;
                let etag: String = r.get(4)?;
                Ok((
                    QueuedAction {
                        id: r.get(0)?,
                        calendar: r.get(1)?,
                        key: ItemKey {
                            uid: r.get(2)?,
                            recurrence_id: (!rid.is_empty()).then_some(rid),
                        },
                        revision: (!etag.is_empty()).then_some(etag),
                        action: r.get::<_, codec::Json<EventAction>>(5)?.0,
                        attempts: r.get(6)?,
                    },
                    r.get::<_, i64>(7)?,
                ))
            })
            .db()?;
        let mut wait = None;
        for row in rows {
            let (queued, not_before) = row.db()?;
            if not_before > now_ms {
                wait = Some(wait.map_or(not_before, |w: i64| w.min(not_before)));
                continue;
            }
            return Ok(NextAction::Due(Box::new(queued)));
        }
        Ok(wait.map_or(NextAction::Idle, NextAction::Wait))
    }

    /// The requests of every queued action of `account`, in queue order.
    pub fn queued_calendar_requests(&self, account: AccountId) -> Result<Vec<String>> {
        self.conn
            .prepare_cached(
                "SELECT a.request FROM calendar_actions a JOIN calendars c ON c.id = a.calendar
                 WHERE c.account = ? ORDER BY a.id",
            )
            .db()?
            .query_map([account.0], |r| r.get(0))
            .db()?
            .collect::<rusqlite::Result<_>>()
            .db()
    }

    /// Notes a send before it starts: after a crash, the replay knows it may have arrived.
    pub fn start_calendar_action(&mut self, id: i64) -> Result<()> {
        self.conn
            .execute(
                "UPDATE calendar_actions SET attempts = attempts + 1 WHERE id = ?",
                [id],
            )
            .db()
            .map(drop)
    }

    pub fn retry_calendar_action(&mut self, id: i64, not_before_ms: i64) -> Result<()> {
        self.conn
            .execute(
                "UPDATE calendar_actions SET not_before_ms = ? WHERE id = ?",
                params![not_before_ms, id],
            )
            .db()
            .map(drop)
    }

    /// Ends the action `id`. Returns the requests that ended with it.
    pub fn finish_calendar_action(&mut self, id: i64, end: ActionEnd) -> Result<Vec<String>> {
        match end {
            ActionEnd::Applied(written) => self.applied(id, written.as_ref()),
            ActionEnd::Rejected => self.drop_actions(id),
            ActionEnd::Conflict(copy) => self.conflict(id, copy.map(|c| *c)),
        }
    }

    /// The provider took the action. Its rows keep their local values. The object row gets the
    /// written revision and the provider's text at it (CalDAV: the next write starts from what
    /// the server holds), and the later actions on the object are based on it; each written
    /// item gets its version, also in the later actions' copies of it, and the master or the
    /// single event its room (a write that leaves a revision).
    fn applied(&mut self, id: i64, written: Option<&Written>) -> Result<Vec<String>> {
        let tx = write(&mut self.conn)?;
        let Some((calendar, uid, action)) = action_row(&tx, id)? else {
            return Ok(Vec::new());
        };
        if let Some(written) = written {
            if let Some(revision) = &written.revision {
                tx.execute(
                    "UPDATE calendar_objects SET revision = ?,
                        handle = CASE WHEN ? = '' THEN handle ELSE ? END,
                        raw = coalesce(?, raw)
                     WHERE calendar = ? AND uid = ?",
                    params![
                        revision,
                        written.handle,
                        written.handle,
                        written.raw,
                        calendar,
                        uid
                    ],
                )
                .db()?;
                tx.execute(
                    "UPDATE calendar_actions SET etag=? WHERE calendar=? AND uid=? AND id>?",
                    params![revision, calendar, uid, id],
                )
                .db()?;
            }
            for (key, etag) in &written.items {
                calendar_items::set_etag(&tx, calendar, key, etag, id)?;
            }
            // A delete leaves no revision and no room to keep.
            if written.revision.is_some() {
                calendar_items::set_room(&tx, calendar, &uid, written.conference.as_ref())?;
            }
            // Saved again, each row takes the key of the series it is in now (an occurrence
            // stored as a server instance becomes its exception).
            for row in action_rows(&tx, id)? {
                if let Some(event) = calendar_items::stored(&tx, calendar, &row)? {
                    calendar_items::save(&tx, &event)?;
                }
            }
        }
        // A series change or a new series has occurrences that only a full read reports. A
        // message from mail that deleted the object (contract v16d) has no rows to settle, and
        // an old server leaves a deletion out of its changes; a written object comes with them.
        let series = action.series.is_some() && action.scope != Scope::This
            || matches!(&action.change, Change::Create(n) if n.repeat.is_some())
            || matches!(action.change, Change::Itip { .. })
                && written.is_some_and(|w| w.revision.is_none());
        if series {
            tx.execute("DELETE FROM calendar_cursors WHERE calendar=?", [calendar])
                .db()?;
        }
        let rows = action_rows(&tx, id)?;
        tx.execute("DELETE FROM calendar_actions WHERE id=?", [id])
            .db()?;
        for row in rows {
            calendar_items::settle(&tx, calendar, &row)?;
        }
        // The provider has the person's copy of a conflict now.
        if action.change == Change::Keep {
            calendar_conflicts::resolved(&tx, calendar, &uid)?;
        }
        invalidate_syncs(&tx, calendar)?;
        tx.commit().db()?;
        Ok(vec![action.request])
    }

    /// Drops the action `id` and every later action on the same object (they build on it), and
    /// gives the object back as it was before them, at the revision they were based on: a write
    /// that starts from these values must meet a newer version as a conflict. A sync that ran
    /// meanwhile left that version out, so the next one reads the calendar in full. Returns the
    /// dropped requests.
    fn drop_actions(&mut self, id: i64) -> Result<Vec<String>> {
        let tx = write(&mut self.conn)?;
        let Some((calendar, uid, _)) = action_row(&tx, id)? else {
            return Ok(Vec::new());
        };
        // A master or a single event has its revision in its own row; an occurrence has it here.
        let based_on: String = tx
            .query_row(
                "SELECT CASE recurrence_id WHEN '' THEN '' ELSE etag END
                 FROM calendar_actions WHERE id=?",
                [id],
                |r| r.get(0),
            )
            .db()?;
        let dropped = later(&tx, calendar, &uid, id)?;
        let mut touched = std::collections::BTreeSet::new();
        // Newest first: the oldest snapshot of each row is restored last.
        for (action, _) in &dropped {
            let rows: Vec<(String, Option<codec::Json<Row>>, bool)> = tx
                .prepare(
                    "SELECT uid, before, CASE WHEN json_valid(before) THEN
                        json_extract(before, '$.noRow') END IS 1
                     FROM calendar_action_rows WHERE action=?",
                )
                .db()?
                .query_map([action], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .db()?
                .collect::<rusqlite::Result<_>>()
                .db()?;
            for (row_uid, before, no_row) in rows {
                touched.insert(row_uid.clone());
                match before {
                    Some(_) if no_row => calendar_items::drop_row(&tx, calendar, &row_uid)?,
                    Some(codec::Json(row)) => {
                        calendar_items::save(&tx, &row.event(calendar, row_uid))?
                    }
                    None => calendar_items::remove(&tx, calendar, &row_uid)?,
                }
            }
            tx.execute("DELETE FROM calendar_actions WHERE id=?", [action])
                .db()?;
        }
        for row in &touched {
            calendar_items::settle(&tx, calendar, row)?;
        }
        tx.execute(
            "UPDATE calendar_objects SET revision=?3 WHERE calendar=?1 AND uid=?2 AND ?3<>''",
            params![calendar, uid, based_on],
        )
        .db()?;
        tx.execute("DELETE FROM calendar_cursors WHERE calendar=?", [calendar])
            .db()?;
        invalidate_syncs(&tx, calendar)?;
        tx.commit().db()?;
        Ok(dropped.into_iter().rev().map(|(_, r)| r).collect())
    }

    /// The provider's copy of the object is newer than the one the action `id` was based on
    /// (`None`: it is gone). The action and every later action on the object are dropped
    /// unsent; the person's copy stays as it is, its changed rows in the state `conflict`, and
    /// `calendar_conflicts` keeps both copies until the person picks one. Nothing rolls
    /// back. Returns the dropped requests.
    fn conflict(&mut self, id: i64, remote: Option<CalendarObject>) -> Result<Vec<String>> {
        let tx = write(&mut self.conn)?;
        let Some((calendar, uid, _)) = action_row(&tx, id)? else {
            return Ok(Vec::new());
        };
        let dropped = later(&tx, calendar, &uid, id)?;
        let held: Vec<String> = tx
            .prepare(
                "SELECT DISTINCT r.uid FROM calendar_action_rows r JOIN calendar_actions a
                 ON a.id = r.action WHERE a.calendar = ? AND a.uid = ? AND a.id >= ?",
            )
            .db()?
            .query_map(params![calendar, uid, id], |r| r.get(0))
            .db()?
            .collect::<rusqlite::Result<_>>()
            .db()?;
        let local =
            calendar_items::object(&tx, calendar, &uid, ObjectCopy::Local)?.map(|(info, items)| {
                let (master, overrides) = items
                    .into_iter()
                    .partition::<Vec<_>, _>(|i| i.key.recurrence_id.is_none());
                CalendarObject {
                    uid: info.uid,
                    revision: info.revision,
                    handle: info.handle,
                    raw: info.raw,
                    master: master.into_iter().next(),
                    overrides,
                }
            });
        tx.execute(
            "DELETE FROM calendar_actions WHERE calendar=? AND uid=? AND id>=?",
            params![calendar, uid, id],
        )
        .db()?;
        if local.is_none() && remote.is_none() {
            // Deleted on both sides: nothing to choose.
            for row in &held {
                calendar_items::settle(&tx, calendar, row)?;
            }
        } else {
            tx.execute(
                "INSERT INTO calendar_conflicts(calendar, uid, local, remote) VALUES(?, ?, ?, ?)
                 ON CONFLICT(calendar, uid) DO UPDATE SET local = excluded.local,
                    remote = excluded.remote",
                params![
                    calendar,
                    uid,
                    local.as_ref().map(codec::json).transpose()?,
                    remote.as_ref().map(codec::json).transpose()?
                ],
            )
            .db()?;
            for row in &held {
                calendar_items::mark_conflict(&tx, calendar, row)?;
            }
        }
        // Other occurrences can have changed with it: the next sync reads the window in full.
        tx.execute("DELETE FROM calendar_cursors WHERE calendar=?", [calendar])
            .db()?;
        invalidate_syncs(&tx, calendar)?;
        tx.commit().db()?;
        Ok(dropped.into_iter().rev().map(|(_, r)| r).collect())
    }

    /// The remote calendar id of a local calendar.
    pub fn calendar_remote_id(&self, calendar: i64) -> Result<String> {
        self.conn
            .query_row(
                "SELECT remote_id FROM calendars WHERE id=?",
                [calendar],
                |r| r.get(0),
            )
            .optional()
            .db()?
            .ok_or_else(|| Error::NotFound("This calendar is no longer available.".into()))
    }
}

fn write(conn: &mut Connection) -> Result<Transaction<'_>> {
    conn.transaction_with_behavior(TransactionBehavior::Immediate)
        .db()
}

/// The action `id` and the later actions on the object `uid`, newest first.
fn later(db: &Connection, calendar: i64, uid: &str, id: i64) -> Result<Vec<(i64, String)>> {
    db.prepare(
        "SELECT id, request FROM calendar_actions
         WHERE calendar=? AND uid=? AND id>=? ORDER BY id DESC",
    )
    .db()?
    .query_map(params![calendar, uid, id], |r| Ok((r.get(0)?, r.get(1)?)))
    .db()?
    .collect::<rusqlite::Result<_>>()
    .db()
}

/// The object revision a new action on `key` is based on: the one of the actions queued on the
/// object before it (each result moves it on); else for the whole object the version the
/// person saw, and for an occurrence the stored revision.
fn based_on(db: &Connection, calendar: i64, key: &ItemKey, seen: &str) -> Result<String> {
    let queued: Option<String> = db
        .query_row(
            "SELECT etag FROM calendar_actions WHERE calendar=? AND uid=? ORDER BY id DESC LIMIT 1",
            params![calendar, key.uid],
            |r| r.get(0),
        )
        .optional()
        .db()?;
    if let Some(revision) = queued {
        return Ok(revision);
    }
    if key.recurrence_id.is_none() {
        return Ok(seen.to_owned());
    }
    let stored: Option<Option<String>> = db
        .query_row(
            "SELECT revision FROM calendar_objects WHERE calendar=? AND uid=?",
            params![calendar, key.uid],
            |r| r.get(0),
        )
        .optional()
        .db()?;
    Ok(stored.flatten().unwrap_or_default())
}

fn invalidate_syncs(db: &Connection, calendar: i64) -> Result<()> {
    db.execute(
        "UPDATE accounts SET calendar_applied=calendar_requested
         WHERE id=(SELECT account FROM calendars WHERE id=?)",
        [calendar],
    )
    .db()
    .map(drop)
}

fn action_row(db: &Connection, id: i64) -> Result<Option<(i64, String, EventAction)>> {
    db.query_row(
        "SELECT calendar, uid, action FROM calendar_actions WHERE id=?",
        [id],
        |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get::<_, codec::Json<EventAction>>(2)?.0,
            ))
        },
    )
    .optional()
    .db()
}

/// The events whose rows the action `action` changed.
fn action_rows(db: &Connection, action: i64) -> Result<Vec<String>> {
    db.prepare_cached("SELECT uid FROM calendar_action_rows WHERE action=?")
        .db()?
        .query_map([action], |r| r.get(0))
        .db()?
        .collect::<rusqlite::Result<_>>()
        .db()
}

/// Keeps the row as it is now (or that there is none), once per action. An occurrence that
/// only its master's rules make is kept as shown and marked `noRow`: a roll back removes the
/// row the action makes, so the occurrence follows its master again.
fn keep_before(db: &Connection, action: i64, calendar: i64, uid: &str) -> Result<()> {
    let before = calendar_items::stored_row(db, calendar, uid)?
        .map(|(event, own)| {
            codec::json(&EventJson {
                no_row: !own,
                ..EventJson::from(&event)
            })
        })
        .transpose()?;
    db.execute(
        "INSERT OR IGNORE INTO calendar_action_rows(action, calendar, uid, before) VALUES(?,?,?,?)",
        params![action, calendar, uid, before],
    )
    .db()
    .map(drop)
}

/// The event `uid`, and with `series` its occurrences (from `following` when set). For the
/// whole series that is its master, whose rules give the occurrences that have no row; from
/// `following` on, those occurrences one by one.
fn affected(
    db: &Connection,
    calendar: i64,
    uid: &str,
    series: Option<&str>,
    following: Option<i64>,
) -> Result<Vec<CalendarEvent>> {
    let mut events: Vec<CalendarEvent> = db
        .prepare_cached(&format!(
            "SELECT {EVENT_ID}, event FROM calendar_items
             WHERE calendar=?1 AND state <> 'deleted' AND NOT {REMOVED} AND ({NAMED}
              OR (?3 IS NOT NULL AND json_extract(event,'$.details.seriesId')=?3 AND
                 (?4 IS NULL OR json_extract(event,'$.details.originalStartMs') >= ?4))
              OR (?3 IS NOT NULL AND ?4 IS NULL AND kind = 'master'
                 AND (instance = ?3 OR instance IS NULL AND uid = ?3)))"
        ))
        .db()?
        .query_map(params![calendar, uid, series, following], |r| {
            Ok(r.get::<_, codec::Json<Row>>(1)?
                .0
                .event(calendar, r.get(0)?))
        })
        .db()?
        .collect::<rusqlite::Result<_>>()
        .db()?;
    if !events.iter().any(|e| e.uid == uid)
        && let Some(event) = calendar_items::stored(db, calendar, uid)?
    {
        events.push(event);
    }
    if let (Some(series), Some(from)) = (series, following)
        && let Some(master) = calendar_series::master(db, calendar, series)?
    {
        for event in calendar_series::following(db, &master, from)? {
            if !events.iter().any(|e| e.uid == event.uid) {
                events.push(event);
            }
        }
    }
    Ok(events)
}
