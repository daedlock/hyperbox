//! The calendar read model (docs/adr/0016 D5, D10): `calendar_objects` holds one iCalendar
//! resource with its revision, `calendar_items` one uid and recurrence id. The items are the
//! only copy of the events (schema 14).
//!
//! A sync saves the items of a page by their key (contract v15). An item's `instance` is the
//! provider's event id: the `uid` of a [`CalendarEvent`] and the key of the action queue. Its
//! `id` never changes, also when the item moves to another key (schema 15): the week view keys
//! its cards by it. An item that a queued action removed stays as `deleted`, to keep its key for
//! a roll back; no reader sees it.
//!
//! A series is a `master` item and its `exception` items; its occurrences are in
//! `calendar_series`. A deleted occurrence is an exception marked `removed`, so the master's
//! expansion keeps it hidden.
use hyperbox_core::contract::calendar::{
    CalendarEvent, CalendarItem, ConferenceState, Details, Event, ItemKey, ItemKind, ObjectInfo,
    Occurrence, Recurrence, When,
};
use hyperbox_core::contract::store::ObjectCopy;
use hyperbox_core::contract::{Error, Result};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::calendar_series::{self, Master};
use crate::{Db, codec};

/// Where an event goes in the read model.
#[derive(Clone)]
struct Item {
    uid: String,
    /// RFC 5545 RECURRENCE-ID; empty for a single event.
    recurrence_id: String,
    kind: String,
    instance: Option<String>,
}

/// The item of the event `uid`. An occurrence of a known series is keyed by the series and
/// the RECURRENCE-ID of its original start (contract v12c), never by its current `when`.
fn item(uid: &str, recurrence_id: Option<&str>, details: &Details) -> Item {
    match recurrence_id {
        Some(rid)
            if details.occurrence == Occurrence::Instance && !details.series_id.is_empty() =>
        {
            Item {
                uid: details.series_id.clone(),
                recurrence_id: rid.into(),
                kind: "server_instance".into(),
                instance: Some(uid.into()),
            }
        }
        // An occurrence of an unknown series, or an old row: keyed by its own id, never
        // expanded, and a master that comes later replaces it (D5).
        _ => Item {
            uid: uid.into(),
            recurrence_id: String::new(),
            kind: if details.occurrence == Occurrence::Single {
                "single"
            } else {
                "server_instance"
            }
            .into(),
            instance: Some(uid.into()),
        },
    }
}

/// The item's `event` value; `calendar_action_rows.before` holds the same JSON.
#[derive(Serialize)]
pub(crate) struct EventJson<'a> {
    pub title: &'a str,
    pub when: &'a When,
    pub details: &'a Details,
    /// A master's repeat rule.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recurrence: Option<&'a Recurrence>,
    /// An exception that deletes its occurrence. No reader shows it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub removed: bool,
    /// In `calendar_action_rows.before`: the event was an occurrence of its master, with no row
    /// of its own; a roll back removes the row the action made.
    #[serde(rename = "noRow", skip_serializing_if = "std::ops::Not::not")]
    pub no_row: bool,
}

impl<'a> From<&'a CalendarEvent> for EventJson<'a> {
    fn from(event: &'a CalendarEvent) -> Self {
        Self {
            title: &event.title,
            when: &event.when,
            details: &event.details,
            recurrence: None,
            removed: false,
            no_row: false,
        }
    }
}

/// An item that deletes an occurrence. A damaged `event` value is not one (the readers skip
/// its row on their own).
pub(crate) const REMOVED: &str =
    "(CASE WHEN json_valid(event) THEN json_extract(event, '$.removed') END) IS 1";

/// An `event` value read back.
#[derive(Deserialize)]
pub(crate) struct Row {
    pub title: String,
    pub when: When,
    pub details: Details,
}

impl Row {
    pub(crate) fn event(self, calendar: i64, uid: String) -> CalendarEvent {
        CalendarEvent {
            calendar,
            uid,
            title: self.title,
            when: self.when,
            details: self.details,
        }
    }
}

/// The event id of a row: the uid the week shows and the queue keeps. It is the row's
/// `instance`; a row without one (CalDAV) is named by its uid, and an exception of it by
/// `<uid>_<RECURRENCE-ID>`, the id of the occurrence it replaces.
pub(crate) const EVENT_ID: &str = "coalesce(instance,
    uid || CASE WHEN recurrence_id = '' THEN '' ELSE '_' || recurrence_id END)";

/// A row that a sync may change: no queued action holds it.
const SYNCED: &str = "state = 'synced' AND coalesce(instance,
    uid || CASE WHEN recurrence_id = '' THEN '' ELSE '_' || recurrence_id END)
    NOT IN (SELECT uid FROM calendar_action_rows WHERE calendar = ?1)";

/// The row of the event id `?2` (see [`EVENT_ID`]): the row whose `instance` it is, else a row
/// without one that the id names. A row's `instance` wins, so one id names one row.
pub(crate) const NAMED: &str = "(instance = ?2 OR (instance IS NULL
    AND ?2 = uid || CASE WHEN recurrence_id = '' THEN '' ELSE '_' || recurrence_id END
    AND NOT EXISTS(SELECT 1 FROM calendar_items n WHERE n.calendar = ?1 AND n.instance = ?2)))";

/// The event id of a row without an `instance` (see [`EVENT_ID`]).
pub(crate) fn event_id(uid: &str, recurrence_id: Option<&str>) -> String {
    match recurrence_id {
        Some(rid) if !rid.is_empty() => format!("{uid}_{rid}"),
        _ => uid.to_owned(),
    }
}

/// Saves one object of a page: its revision, handle and text.
pub(crate) fn save_object(db: &Connection, calendar: i64, object: &ObjectInfo) -> Result<()> {
    db.prepare_cached(
        "INSERT INTO calendar_objects(calendar, uid, revision, handle, raw) VALUES(?, ?, ?, ?, ?)
         ON CONFLICT(calendar, uid) DO UPDATE SET revision = excluded.revision,
            handle = excluded.handle, raw = excluded.raw",
    )
    .db()?
    .execute(params![
        calendar,
        object.uid,
        object.revision,
        object.handle,
        object.raw
    ])
    .db()
    .map(drop)
}

/// Saves a provider item as synced and seen in `generation`. An item whose `instance` is
/// stored under another key (its series became known) moves to the new key in place, so it
/// keeps its id. A row that holds the new key with local state wins: the item waits for the
/// next sync. So does the person's copy in a conflict (contract v16b), until they pick one.
pub(crate) fn save_item(
    db: &Connection,
    calendar: i64,
    item: &CalendarItem,
    generation: i64,
) -> Result<()> {
    let key = provider_item(item);
    // A page names each item's object; an item of a backend that did not is still kept.
    db.prepare_cached(
        "INSERT INTO calendar_objects(calendar, uid, handle) VALUES(?1, ?2, ?2)
         ON CONFLICT(calendar, uid) DO NOTHING",
    )
    .db()?
    .execute(params![calendar, key.uid])
    .db()?;
    let local: bool = db
        .prepare_cached(&format!(
            "SELECT EXISTS(SELECT 1 FROM calendar_items WHERE calendar = ?1 AND uid = ?2
             AND recurrence_id = ?3 AND NOT ({SYNCED})
             AND (instance IS NOT ?4 OR state IN ('conflict', 'deleted')))"
        ))
        .db()?
        .query_row(
            params![calendar, key.uid, key.recurrence_id, key.instance],
            |r| r.get(0),
        )
        .db()?;
    if local {
        return Ok(());
    }
    if let Some(instance) = &key.instance {
        let moved: Option<i64> = db
            .prepare_cached(
                "SELECT id FROM calendar_items WHERE calendar = ?1 AND instance = ?2
                 AND NOT (uid = ?3 AND recurrence_id = ?4)",
            )
            .db()?
            .query_row(
                params![calendar, instance, key.uid, key.recurrence_id],
                |r| r.get(0),
            )
            .optional()
            .db()?;
        if let Some(id) = moved {
            db.prepare_cached(
                "DELETE FROM calendar_items WHERE calendar = ? AND uid = ? AND recurrence_id = ?",
            )
            .db()?
            .execute(params![calendar, key.uid, key.recurrence_id])
            .db()?;
            db.prepare_cached("UPDATE calendar_items SET uid = ?, recurrence_id = ? WHERE id = ?")
                .db()?
                .execute(params![key.uid, key.recurrence_id, id])
                .db()?;
        }
    }
    write_item(
        db,
        calendar,
        &key,
        &provider_json(item),
        Some(generation),
        "synced",
    )
}

/// Where a provider item goes: its own key and instance.
fn provider_item(item: &CalendarItem) -> Item {
    Item {
        uid: item.key.uid.clone(),
        recurrence_id: item.key.recurrence_id.clone().unwrap_or_default(),
        kind: match item.kind {
            ItemKind::Single => "single",
            ItemKind::Master { .. } => "master",
            ItemKind::Exception => "exception",
            ItemKind::ServerInstance => "server_instance",
        }
        .into(),
        instance: item.instance.clone(),
    }
}

fn provider_json(item: &CalendarItem) -> EventJson<'_> {
    EventJson {
        title: &item.event.title,
        when: &item.event.when,
        details: &item.event.details,
        recurrence: match &item.kind {
            ItemKind::Master { recurrence } => Some(recurrence),
            _ => None,
        },
        removed: false,
        no_row: false,
    }
}

/// Writes one item of a copy that the person picked in a conflict, in `state`; its object
/// exists.
pub(crate) fn write_copy(
    db: &Connection,
    calendar: i64,
    item: &CalendarItem,
    state: &str,
) -> Result<()> {
    write_item(
        db,
        calendar,
        &provider_item(item),
        &provider_json(item),
        None,
        state,
    )
}

/// Whether a row with local state holds the key.
fn local_at(db: &Connection, calendar: i64, uid: &str, rid: &str) -> Result<bool> {
    db.prepare_cached(&format!(
        "SELECT EXISTS(SELECT 1 FROM calendar_items WHERE calendar = ?1 AND uid = ?2
         AND recurrence_id = ?3 AND NOT ({SYNCED}))"
    ))
    .db()?
    .query_row(params![calendar, uid, rid], |r| r.get(0))
    .db()
}

/// Keeps the occurrence `rid` of `master` deleted: a synced exception marked `removed`, at the
/// occurrence's original time so that a snapshot of its window sweeps it like any item. A row
/// with local state at the key stays.
pub(crate) fn write_removed(
    db: &Connection,
    master: &Master,
    rid: &str,
    generation: Option<i64>,
) -> Result<()> {
    let calendar = master.calendar;
    if local_at(db, calendar, &master.uid, rid)? {
        return Ok(());
    }
    let Some(when) = calendar_series::when_at(master, rid) else {
        // Not an occurrence of the series: nothing to hide.
        return db
            .prepare_cached(
                "DELETE FROM calendar_items WHERE calendar = ? AND uid = ? AND recurrence_id = ?",
            )
            .db()?
            .execute(params![calendar, master.uid, rid])
            .db()
            .map(drop);
    };
    let item = Item {
        uid: master.uid.clone(),
        recurrence_id: rid.into(),
        kind: "exception".into(),
        instance: None,
    };
    let event = EventJson {
        title: "",
        when: &when,
        details: &Details::default(),
        recurrence: None,
        removed: true,
        no_row: false,
    };
    write_item(db, calendar, &item, &event, generation, "synced")
}

/// Removes the synced items of `calendar` that the sync `generation` did not see and that
/// overlap the window (`None`: the whole calendar). Rows with local state stay. `masters`: the
/// read is the engine's window, so a master it did not hold is gone. A week read never sweeps a
/// master: Google's answer for a range need not hold a series without an occurrence in it, and
/// a master row spans its whole series. A swept master takes its exceptions with it. Returns
/// the uids of the removed items.
pub(crate) fn sweep(
    db: &Connection,
    calendar: i64,
    generation: i64,
    window: Option<&hyperbox_core::contract::calendar::CalendarRange>,
    masters: bool,
) -> Result<Vec<String>> {
    let overlap = "((ends_ms > ?3 AND starts_ms < ?4) OR (ends_date > ?5 AND starts_date < ?6))";
    let sql = format!(
        "DELETE FROM calendar_items WHERE calendar = ?1 AND seen_generation <> ?2 AND {SYNCED}{}{}
         RETURNING uid, kind = 'master'",
        if window.is_some() {
            format!(" AND {overlap}")
        } else {
            String::new()
        },
        if masters { "" } else { " AND kind <> 'master'" }
    );
    let mut stmt = db.prepare_cached(&sql).db()?;
    let rows = match window {
        Some(w) => stmt.query(params![
            calendar,
            generation,
            w.start_ms,
            w.end_ms,
            w.start_date,
            w.end_date
        ]),
        None => stmt.query(params![calendar, generation]),
    }
    .db()?;
    let swept: Vec<(String, bool)> = rows
        .mapped(|r| Ok((r.get(0)?, r.get(1)?)))
        .collect::<rusqlite::Result<_>>()
        .db()?;
    drop(stmt);
    let mut uids = Vec::with_capacity(swept.len());
    for (uid, master) in swept {
        if master {
            uids.extend(drop_series(db, calendar, &uid, generation)?);
        }
        uids.push(uid);
    }
    Ok(uids)
}

/// Removes the synced rows of the series `uid` whose master is gone: its exceptions (removed
/// occurrences too) and the server instances of older reads, keyed by the series or by their
/// own id. A row with local state stays until its action ends; a row that the same update
/// (`generation`) saved stays too. Returns their uids.
fn drop_series(db: &Connection, calendar: i64, uid: &str, generation: i64) -> Result<Vec<String>> {
    db.prepare_cached(&format!(
        "DELETE FROM calendar_items WHERE calendar = ?1 AND {SYNCED}
         AND seen_generation IS NOT ?3 AND (
            (uid = ?2 AND recurrence_id <> '' AND kind IN ('exception', 'server_instance'))
            OR (kind = 'server_instance' AND json_valid(event)
                AND json_extract(event, '$.details.seriesId') = ?2))
         RETURNING uid"
    ))
    .db()?
    .query_map(params![calendar, uid, generation], |r| r.get(0))
    .db()?
    .collect::<rusqlite::Result<_>>()
    .db()
}

/// Removes the synced item `key` of `calendar`; an unknown key changes nothing. A removed
/// occurrence of a stored master stays as a `removed` exception seen in `generation`; a removed
/// master takes its series' synced rows with it. An object with its text (CalDAV) names its
/// deleted occurrences itself, in EXDATE: there a removed key is an override that went, and the
/// occurrence follows the series again.
pub(crate) fn remove_key(
    db: &Connection,
    calendar: i64,
    key: &ItemKey,
    generation: i64,
) -> Result<()> {
    if let Some(rid) = &key.recurrence_id
        && !has_text(db, calendar, &key.uid)?
        && let Some(master) = calendar_series::master(db, calendar, &key.uid)?
    {
        return write_removed(db, &master, rid, Some(generation));
    }
    let master: Option<bool> = db
        .prepare_cached(&format!(
            "DELETE FROM calendar_items WHERE calendar = ?1 AND uid = ?2 AND recurrence_id = ?3
             AND {SYNCED} RETURNING kind = 'master'"
        ))
        .db()?
        .query_row(
            params![
                calendar,
                key.uid,
                key.recurrence_id.as_deref().unwrap_or_default()
            ],
            |r| r.get(0),
        )
        .optional()
        .db()?;
    if master == Some(true) {
        drop_series(db, calendar, &key.uid, generation)?;
    }
    Ok(())
}

/// The object `uid` is stored with its iCalendar text.
fn has_text(db: &Connection, calendar: i64, uid: &str) -> Result<bool> {
    db.prepare_cached(
        "SELECT EXISTS(SELECT 1 FROM calendar_objects
         WHERE calendar = ? AND uid = ? AND raw IS NOT NULL)",
    )
    .db()?
    .query_row(params![calendar, uid], |r| r.get(0))
    .db()
}

/// Forgets which occurrences of the object `uid` were deleted here: the text that came for it
/// names every one that still is.
pub(crate) fn forget_removed(db: &Connection, calendar: i64, uid: &str) -> Result<()> {
    db.prepare_cached(&format!(
        "DELETE FROM calendar_items WHERE calendar = ?1 AND uid = ?2 AND {SYNCED} AND {REMOVED}"
    ))
    .db()?
    .execute(params![calendar, uid])
    .db()
    .map(drop)
}

/// The event whose `instance` is `uid`, unless a queued action removed it; else the
/// occurrence of a stored master that the week shows under that uid.
pub(crate) fn stored(db: &Connection, calendar: i64, uid: &str) -> Result<Option<CalendarEvent>> {
    Ok(stored_row(db, calendar, uid)?.map(|(event, _)| event))
}

/// [`stored`], and whether the event has a row of its own (else it is an occurrence that only
/// its master's rules make).
pub(crate) fn stored_row(
    db: &Connection,
    calendar: i64,
    uid: &str,
) -> Result<Option<(CalendarEvent, bool)>> {
    let row = db
        .prepare_cached(&format!(
            "SELECT event FROM calendar_items
             WHERE calendar = ?1 AND {NAMED} AND state <> 'deleted' AND NOT {REMOVED}"
        ))
        .db()?
        .query_row(params![calendar, uid], |r| {
            Ok(r.get::<_, codec::Json<Row>>(0)?
                .0
                .event(calendar, uid.into()))
        })
        .optional()
        .db()?;
    match row {
        Some(event) => Ok(Some((event, true))),
        None => Ok(
            calendar_series::by_instance(db, calendar, uid)?.map(|(_, _, event)| (event, false))
        ),
    }
}

/// Removes the row of the event `uid` in any state: the roll back of an occurrence that had
/// none, so its master's rules show it again.
pub(crate) fn drop_row(db: &Connection, calendar: i64, uid: &str) -> Result<()> {
    db.prepare_cached(&format!(
        "DELETE FROM calendar_items WHERE calendar = ?1 AND {NAMED}"
    ))
    .db()?
    .execute(params![calendar, uid])
    .db()
    .map(drop)
}

/// The stored item of the event `uid`, and its master when it is an occurrence of a stored
/// series. An occurrence is keyed by the series and its RECURRENCE-ID (an exception), also
/// when an older read keyed it by its own id or as a server instance: a queued action that
/// names an occurrence by its instance id resolves to exactly one key.
fn resolve(db: &Connection, event: &CalendarEvent) -> Result<(Item, Option<Master>)> {
    let (calendar, uid) = (event.calendar, event.uid.as_str());
    let row = db
        .prepare_cached(&format!(
            "SELECT uid, recurrence_id, kind, instance FROM calendar_items
             WHERE calendar = ?1 AND {NAMED}"
        ))
        .db()?
        .query_row(params![calendar, uid], |r| {
            Ok(Item {
                uid: r.get(0)?,
                recurrence_id: r.get(1)?,
                kind: r.get(2)?,
                // A row without one keeps none: the provider keys it by its uid.
                instance: r.get(3)?,
            })
        })
        .optional()
        .db()?;
    if let Some(row) = &row
        && row.kind != "server_instance"
    {
        let master = match row.kind.as_str() {
            "exception" => calendar_series::master(db, calendar, &row.uid)?,
            _ => None,
        };
        return Ok((row.clone(), master));
    }
    let series = &event.details.series_id;
    let master = if series.is_empty() {
        None
    } else {
        calendar_series::master(db, calendar, series)?
    };
    if let Some(master) = master {
        let rid = match &row {
            Some(row) if !row.recurrence_id.is_empty() => Some(row.recurrence_id.clone()),
            _ => event.details.original_start_ms.and_then(|ms| {
                calendar_series::rid_of(ms, matches!(master.row.when, When::AllDay { .. }))
            }),
        };
        if let Some(rid) = rid {
            let item = Item {
                uid: master.uid.clone(),
                recurrence_id: rid,
                kind: "exception".into(),
                instance: Some(uid.into()),
            };
            if let Some(row) = &row
                && (row.uid != item.uid || row.recurrence_id != item.recurrence_id)
            {
                // The row moves to the series' key in place, so it keeps its id.
                db.prepare_cached(
                    "DELETE FROM calendar_items
                     WHERE calendar = ? AND uid = ? AND recurrence_id = ?",
                )
                .db()?
                .execute(params![calendar, item.uid, item.recurrence_id])
                .db()?;
                db.prepare_cached(
                    "UPDATE calendar_items SET uid = ?3, recurrence_id = ?4
                     WHERE calendar = ?1 AND instance = ?2",
                )
                .db()?
                .execute(params![calendar, uid, item.uid, item.recurrence_id])
                .db()?;
            }
            return Ok((item, Some(master)));
        }
    }
    if let Some(row) = row {
        return Ok((row, None));
    }
    if let Some((master, rid, _)) = calendar_series::by_instance(db, calendar, uid)? {
        let item = Item {
            uid: master.uid.clone(),
            recurrence_id: rid,
            kind: "exception".into(),
            instance: Some(uid.into()),
        };
        return Ok((item, Some(master)));
    }
    Ok((item(uid, None, &event.details), None))
}

/// The key of the event `uid` (its `instance`) as [`save`] keys it; an event that is not
/// stored keeps its own id.
pub(crate) fn key_of(db: &Connection, calendar: i64, uid: &str) -> Result<ItemKey> {
    let item = match stored(db, calendar, uid)? {
        Some(event) => resolve(db, &event)?.0,
        None => item(uid, None, &Details::default()),
    };
    Ok(ItemKey {
        uid: item.uid,
        recurrence_id: (!item.recurrence_id.is_empty()).then_some(item.recurrence_id),
    })
}

/// The provider's new version `etag` of the item `key` after the action `action`: on its row,
/// and on the copies of it that later actions keep (their write is based on it).
pub(crate) fn set_etag(
    db: &Connection,
    calendar: i64,
    key: &ItemKey,
    etag: &str,
    action: i64,
) -> Result<()> {
    let instance: Option<String> = db
        .prepare_cached(&format!(
            "UPDATE calendar_items SET event = json_set(event, '$.details.etag', ?1)
             WHERE calendar = ?2 AND uid = ?3 AND recurrence_id = ?4 AND json_valid(event)
             RETURNING {EVENT_ID}"
        ))
        .db()?
        .query_row(
            params![
                etag,
                calendar,
                key.uid,
                key.recurrence_id.as_deref().unwrap_or_default()
            ],
            |r| r.get(0),
        )
        .optional()
        .db()?;
    if let Some(instance) = instance {
        db.prepare_cached(
            "UPDATE calendar_action_rows SET before = json_set(before, '$.details.etag', ?1)
             WHERE calendar = ?2 AND uid = ?3 AND action > ?4 AND json_valid(before)",
        )
        .db()?
        .execute(params![etag, calendar, instance, action])
        .db()?;
    }
    Ok(())
}

/// The video room of the object's whole event (its master or single event) after a write.
pub(crate) fn set_room(
    db: &Connection,
    calendar: i64,
    uid: &str,
    room: Option<&ConferenceState>,
) -> Result<()> {
    let room = room.map(codec::json).transpose()?;
    db.prepare_cached(
        "UPDATE calendar_items SET event = CASE WHEN ?1 IS NULL
            THEN json_remove(event, '$.details.conference')
            ELSE json_set(event, '$.details.conference', json(?1)) END
         WHERE calendar = ?2 AND uid = ?3 AND recurrence_id = '' AND json_valid(event)",
    )
    .db()?
    .execute(params![room, calendar, uid])
    .db()
    .map(drop)
}

/// The local change of the event `uid` met a newer provider copy: it stays, as a conflict. A
/// deleted item stays deleted.
pub(crate) fn mark_conflict(db: &Connection, calendar: i64, uid: &str) -> Result<()> {
    db.prepare_cached(&format!(
        "UPDATE calendar_items SET state = 'conflict'
         WHERE calendar = ?1 AND {NAMED} AND state IN ('created', 'modified')"
    ))
    .db()?
    .execute(params![calendar, uid])
    .db()
    .map(drop)
}

/// Saves a local copy of an event (a queued change, its roll back, a demo row). The item keeps
/// its key; its state says whether a queued action still holds a local change. A master keeps
/// its rules.
pub(crate) fn save(db: &Connection, event: &CalendarEvent) -> Result<()> {
    let calendar = event.calendar;
    let (item, _) = resolve(db, event)?;
    let state = queued(db, calendar, &event.uid)?.unwrap_or("synced");
    let rules = match item.kind.as_str() {
        "master" => {
            calendar_series::master(db, calendar, &item.uid)?.and_then(|m| m.row.recurrence)
        }
        _ => None,
    };
    let json = EventJson {
        recurrence: rules.as_ref(),
        ..event.into()
    };
    write(db, calendar, &item, &json, state)
}

/// Removes the event `uid`. While a queued action holds it, its item stays as `deleted`: an
/// occurrence of a stored series gets an exception in that state, which hides it.
pub(crate) fn remove(db: &Connection, calendar: i64, uid: &str) -> Result<()> {
    if queued(db, calendar, uid)?.is_some() {
        let changed = db
            .prepare_cached(&format!(
                "UPDATE calendar_items SET state = 'deleted' WHERE calendar = ?1 AND {NAMED}"
            ))
            .db()?
            .execute(params![calendar, uid])
            .db()?;
        if changed == 0
            && let Some(event) = stored(db, calendar, uid)?
        {
            let (item, _) = resolve(db, &event)?;
            write(db, calendar, &item, &(&event).into(), "deleted")?;
        }
        return Ok(());
    }
    db.prepare_cached(&format!(
        "DELETE FROM calendar_items WHERE calendar = ?1 AND {NAMED}"
    ))
    .db()?
    .execute(params![calendar, uid])
    .db()?;
    drop_empty_objects(db, calendar)
}

/// Brings the item of `uid` up to date after its queued actions changed: a `deleted` item
/// with no action left goes; a live one is `synced` again when none is left.
pub(crate) fn settle(db: &Connection, calendar: i64, uid: &str) -> Result<()> {
    let deleted: Option<bool> = db
        .prepare_cached(&format!(
            "SELECT state = 'deleted' FROM calendar_items WHERE calendar = ?1 AND {NAMED}"
        ))
        .db()?
        .query_row(params![calendar, uid], |r| r.get(0))
        .optional()
        .db()?;
    match deleted {
        None => Ok(()),
        Some(true) if queued(db, calendar, uid)?.is_none() => {
            // The provider deleted an occurrence: it stays hidden until a read confirms it.
            let series: Option<(String, String)> = db
                .prepare_cached(&format!(
                    "SELECT uid, recurrence_id FROM calendar_items WHERE calendar = ?1
                     AND {NAMED} AND kind = 'exception' AND recurrence_id <> ''"
                ))
                .db()?
                .query_row(params![calendar, uid], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()
                .db()?;
            if let Some((series, rid)) = series
                && let Some(master) = calendar_series::master(db, calendar, &series)?
            {
                // Its row is the provider's again, so that a read can bring the occurrence back.
                remove(db, calendar, uid)?;
                return write_removed(db, &master, &rid, None);
            }
            remove(db, calendar, uid)
        }
        Some(true) => Ok(()),
        Some(false) => {
            let state = queued(db, calendar, uid)?.unwrap_or("synced");
            db.prepare_cached(&format!(
                "UPDATE calendar_items SET state = ?3 WHERE calendar = ?1 AND {NAMED}"
            ))
            .db()?
            .execute(params![calendar, uid, state])
            .db()
            .map(drop)
        }
    }
}

/// The state of a live item that queued actions changed: `created` when the first one made
/// the event, else `modified`. `None` when no action holds it.
fn queued(db: &Connection, calendar: i64, uid: &str) -> Result<Option<&'static str>> {
    db.prepare_cached(
        "SELECT before IS NULL FROM calendar_action_rows WHERE calendar = ? AND uid = ?
         ORDER BY action LIMIT 1",
    )
    .db()?
    .query_row(params![calendar, uid], |r| r.get::<_, bool>(0))
    .optional()
    .db()
    .map(|created| created.map(|c| if c { "created" } else { "modified" }))
}

/// Upserts the object and the item of a local write. The revision of a single event's or a
/// master's object is its etag; an occurrence's write leaves its series' revision.
fn write(
    db: &Connection,
    calendar: i64,
    item: &Item,
    event: &EventJson,
    state: &str,
) -> Result<()> {
    let etag = &event.details.etag;
    let own = matches!(item.kind.as_str(), "single" | "master");
    let revision = (own && !etag.is_empty()).then_some(etag);
    db.prepare_cached(
        "INSERT INTO calendar_objects(calendar, uid, revision, handle) VALUES(?1, ?2, ?3, ?2)
         ON CONFLICT(calendar, uid) DO UPDATE SET
            revision = CASE WHEN ?4 THEN excluded.revision ELSE revision END",
    )
    .db()?
    .execute(params![calendar, item.uid, revision, own])
    .db()?;
    write_item(db, calendar, item, event, None, state)
}

/// Upserts the item; its object exists. `generation` is the sync that saw it; a local write
/// keeps the one it had.
fn write_item(
    db: &Connection,
    calendar: i64,
    item: &Item,
    event: &EventJson,
    generation: Option<i64>,
    state: &str,
) -> Result<()> {
    // A master overlaps the windows its series does.
    let span = event
        .recurrence
        .map(|rules| calendar_series::span(&item.uid, event.when, rules));
    let (from, to, from_day, to_day) = match span.as_ref().unwrap_or(event.when) {
        // An event that ends when it starts needs a nonempty interval in the overlap index; its
        // value keeps the times the provider gave. An end before the start stays an error.
        When::Timed { start, end, .. } if start == end => {
            (Some(*start), Some(start + 1), None, None)
        }
        When::Timed { start, end, .. } => (Some(*start), Some(*end), None, None),
        When::AllDay { start, end } => (None, None, Some(start.clone()), Some(end.clone())),
    };
    let json = codec::json(event)?;
    db.prepare_cached(
        "INSERT INTO calendar_items(calendar, uid, recurrence_id, kind, instance, event,
            starts_ms, ends_ms, starts_date, ends_date, seen_generation, state)
         VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, coalesce(?11, 0), ?12)
         ON CONFLICT(calendar, uid, recurrence_id) DO UPDATE SET kind = excluded.kind,
            instance = excluded.instance, event = excluded.event, starts_ms = excluded.starts_ms,
            ends_ms = excluded.ends_ms, starts_date = excluded.starts_date,
            ends_date = excluded.ends_date, seen_generation = coalesce(?11, seen_generation),
            state = excluded.state",
    )
    .db()?
    .execute(params![
        calendar,
        item.uid,
        item.recurrence_id,
        item.kind,
        item.instance,
        json,
        from,
        to,
        from_day,
        to_day,
        generation,
        state
    ])
    .db()?;
    Ok(())
}

/// Removes the objects of `calendar` that have no item left.
pub(crate) fn drop_empty_objects(db: &Connection, calendar: i64) -> Result<()> {
    db.prepare_cached(
        "DELETE FROM calendar_objects WHERE calendar = ?1
         AND uid NOT IN (SELECT uid FROM calendar_items WHERE calendar = ?1)",
    )
    .db()?
    .execute([calendar])
    .db()
    .map(drop)
}

/// The row `instance` as it was before the first queued action that holds it: `None` when no
/// action holds it, `Some(None)` when that action made it.
fn first_before(db: &Connection, calendar: i64, instance: &str) -> Result<Option<Option<Before>>> {
    let before: Option<Option<String>> = db
        .prepare_cached(
            "SELECT before FROM calendar_action_rows WHERE calendar = ? AND uid = ?
             ORDER BY action LIMIT 1",
        )
        .db()?
        .query_row(params![calendar, instance], |r| r.get(0))
        .optional()
        .db()?;
    before
        .map(|before| {
            before
                .map(|json| serde_json::from_str(&json))
                .transpose()
                .map_err(|_| Error::Storage("A stored event of this series is damaged.".into()))
        })
        .transpose()
}

/// A row in `calendar_action_rows.before`.
#[derive(Deserialize)]
struct Before {
    #[serde(flatten)]
    row: ObjectRow,
    #[serde(default, rename = "noRow")]
    no_row: bool,
}

/// One row of an object, as [`object`] reads it.
#[derive(Deserialize)]
struct ObjectRow {
    title: String,
    when: When,
    details: Details,
    #[serde(default)]
    recurrence: Option<Recurrence>,
    #[serde(default)]
    removed: bool,
}

/// The object `uid` and its items (contract v16b), for an edit of the whole object.
/// `Local`: as a reader sees them. `Sent`: each row that a queued action holds as it was
/// before the first of them (a row that action made, or an occurrence that had no row of its
/// own, is left out), with the revision that action is based on (the stored one when it was
/// queued before the object had one). A deleted occurrence of the
/// master (an exception marked `removed`, or one that a queued action deleted) is an EXDATE of
/// the master, not an item. `None` when the object is not stored, or its master or single
/// event is deleted in that copy. A row whose values do not decode is `Storage`: an object
/// written without it would lose that event.
pub(crate) fn object(
    db: &Connection,
    calendar: i64,
    uid: &str,
    copy: ObjectCopy,
) -> Result<Option<(ObjectInfo, Vec<CalendarItem>)>> {
    let info = db
        .prepare_cached(
            "SELECT revision, handle, raw FROM calendar_objects WHERE calendar = ? AND uid = ?",
        )
        .db()?
        .query_row(params![calendar, uid], |r| {
            Ok(ObjectInfo {
                uid: uid.into(),
                revision: r.get(0)?,
                handle: r.get(1)?,
                raw: r.get(2)?,
            })
        })
        .optional()
        .db()?;
    let Some(mut info) = info else {
        return Ok(None);
    };
    let sent = copy == ObjectCopy::Sent;
    if sent && let Some(revision) = db
        .prepare_cached(
            "SELECT etag FROM calendar_actions WHERE calendar = ? AND uid = ? ORDER BY id LIMIT 1",
        )
        .db()?
        .query_row(params![calendar, uid], |r| r.get::<_, String>(0))
        .optional()
        .db()? && !revision.is_empty()
    {
        info.revision = Some(revision);
    }
    let mut statement = db
        .prepare_cached(
            "SELECT recurrence_id, kind, instance, event, state = 'deleted' FROM calendar_items
             WHERE calendar = ? AND uid = ? ORDER BY recurrence_id",
        )
        .db()?;
    let rows = statement
        .query_map(params![calendar, uid], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, bool>(4)?,
            ))
        })
        .db()?
        .collect::<rusqlite::Result<Vec<_>>>()
        .db()?;
    let damaged = || Error::Storage("A stored event of this series is damaged.".into());
    let mut items = Vec::new();
    let mut gone = Vec::new();
    for (rid, kind, instance, event, mut deleted) in rows {
        let mut row: ObjectRow = serde_json::from_str(&event).map_err(|_| damaged())?;
        // The event id the queue holds the row by (see [`EVENT_ID`]).
        let named = instance
            .clone()
            .unwrap_or_else(|| event_id(uid, Some(&rid)));
        let held = match sent {
            true => first_before(db, calendar, &named)?,
            false => None,
        };
        if let Some(before) = held {
            // Made by a queued action, or an occurrence that followed its master: the
            // provider has no item for it.
            let Some(before) = before.filter(|b| !b.no_row) else {
                continue;
            };
            row = ObjectRow {
                recurrence: row.recurrence,
                ..before.row
            };
            deleted = false;
        }
        let recurrence_id = (!rid.is_empty()).then_some(rid);
        let kind = match (kind.as_str(), row.recurrence) {
            ("master", Some(recurrence)) => ItemKind::Master { recurrence },
            ("single", _) => ItemKind::Single,
            ("exception", _) => ItemKind::Exception,
            ("server_instance", _) => ItemKind::ServerInstance,
            _ => return Err(damaged()),
        };
        let whole = matches!(kind, ItemKind::Master { .. } | ItemKind::Single);
        if deleted && whole {
            return Ok(None);
        }
        if deleted || row.removed {
            if kind == ItemKind::Exception {
                gone.extend(recurrence_id);
            }
            continue;
        }
        items.push(CalendarItem {
            key: ItemKey {
                uid: uid.into(),
                recurrence_id,
            },
            kind,
            instance,
            event: Event {
                title: row.title,
                when: row.when,
                details: row.details,
            },
        });
    }
    let master = items.iter_mut().find_map(|item| match &mut item.kind {
        ItemKind::Master {
            recurrence: Recurrence::Rule { exdate, .. },
        } => Some(exdate),
        _ => None,
    });
    if let Some(exdate) = master {
        for rid in gone {
            if !exdate.contains(&rid) {
                exdate.push(rid);
            }
        }
    }
    Ok(Some((info, items)))
}
