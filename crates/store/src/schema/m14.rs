//! Migration 14 as it shipped (P-14b), frozen: it and the functions it calls keep their
//! behaviour for a schema-13 store while the live store code changes (HB-187). Never edit it.
//! The JSON it reads and writes is frozen too: [`json`] holds the contract types of schema 14
//! with their serde, so a later contract change cannot change what this step writes.
use hyperbox_core::contract::Result;
use json::{CalendarEvent, Details, Occurrence, When};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::{Db, codec};

/// The calendar contract values of schema 14 (`hyperbox_core::contract::calendar` at P-14b),
/// with only what this step needs.
mod json {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub(super) enum When {
        Timed {
            start: i64,
            end: i64,
            timezone: String,
        },
        AllDay {
            start: String,
            end: String,
        },
    }

    #[derive(Clone, Copy, Default, Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    pub(super) enum Role {
        Organizer,
        Guest,
        #[default]
        #[serde(other)]
        Viewer,
    }

    #[derive(Clone, Copy, Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    pub(super) enum Rsvp {
        Yes,
        Maybe,
        No,
        #[serde(other)]
        Unanswered,
    }

    #[derive(Clone, Copy, Default, Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    pub(super) enum GuestStatus {
        Organizer,
        Yes,
        Maybe,
        No,
        #[default]
        #[serde(other)]
        Unanswered,
    }

    #[derive(Clone, Copy, Default, PartialEq, Eq)]
    pub(super) enum Occurrence {
        Single,
        Instance,
        #[default]
        Unknown,
    }

    impl Serialize for Occurrence {
        fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
            match self {
                Self::Single => s.serialize_bool(false),
                Self::Instance => s.serialize_bool(true),
                Self::Unknown => s.serialize_none(),
            }
        }
    }

    impl<'de> Deserialize<'de> for Occurrence {
        fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
            Ok(match Option::<bool>::deserialize(d)? {
                Some(false) => Self::Single,
                Some(true) => Self::Instance,
                None => Self::Unknown,
            })
        }
    }

    mod own_answer {
        use super::Rsvp;
        use serde::{Deserialize, Deserializer, Serialize, Serializer};

        pub fn serialize<S: Serializer>(v: &Option<Rsvp>, s: S) -> Result<S::Ok, S::Error> {
            match v {
                Some(answer) => answer.serialize(s),
                None => s.serialize_str(""),
            }
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Rsvp>, D::Error> {
            let text = Option::<String>::deserialize(d)?.unwrap_or_default();
            Ok(match text.as_str() {
                "" => None,
                "yes" => Some(Rsvp::Yes),
                "maybe" => Some(Rsvp::Maybe),
                "no" => Some(Rsvp::No),
                _ => Some(Rsvp::Unanswered),
            })
        }
    }

    #[derive(Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub(super) struct Guest {
        #[serde(default)]
        email: String,
        name: String,
        status: GuestStatus,
        is_self: bool,
    }

    #[derive(Default, Serialize, Deserialize)]
    #[serde(default, rename_all = "camelCase")]
    pub(super) struct Details {
        #[serde(rename = "recurringInstance")]
        pub occurrence: Occurrence,
        #[serde(skip_serializing_if = "String::is_empty")]
        pub series_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        original_start_ms: Option<i64>,
        own_guest_copy: bool,
        #[serde(skip_serializing_if = "String::is_empty")]
        google_event_url: String,
        pub etag: String,
        meet_pending: bool,
        meet_failed: bool,
        location: String,
        notes: String,
        join_url: String,
        role: Role,
        #[serde(with = "own_answer")]
        response: Option<Rsvp>,
        cancelled: bool,
        pending: bool,
        guests: Vec<Guest>,
    }

    pub(super) struct CalendarEvent {
        pub calendar: i64,
        pub uid: String,
        pub title: String,
        pub when: When,
        pub details: Details,
    }
}

/// Where an event goes in the read model.
struct Item {
    uid: String,
    /// RFC 5545 RECURRENCE-ID; empty for a single event.
    recurrence_id: String,
    kind: String,
    instance: String,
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
                instance: uid.into(),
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
            instance: uid.into(),
        },
    }
}

/// The item's `event` value; `calendar_action_rows.before` holds the same JSON.
#[derive(Serialize)]
struct EventJson<'a> {
    title: &'a str,
    when: &'a When,
    details: &'a Details,
}

impl<'a> From<&'a CalendarEvent> for EventJson<'a> {
    fn from(event: &'a CalendarEvent) -> Self {
        Self {
            title: &event.title,
            when: &event.when,
            details: &event.details,
        }
    }
}

/// An `event` value read back.
#[derive(Deserialize)]
struct Row {
    title: String,
    when: When,
    details: Details,
}

impl Row {
    fn event(self, calendar: i64, uid: String) -> CalendarEvent {
        CalendarEvent {
            calendar,
            uid,
            title: self.title,
            when: self.when,
            details: self.details,
        }
    }
}

/// Saves a local copy of an event (a queued change, its roll back, a demo row). The item keeps
/// its key; its state says whether a queued action still holds a local change.
fn save(db: &Connection, event: &CalendarEvent) -> Result<()> {
    let (calendar, uid) = (event.calendar, event.uid.as_str());
    let item = db
        .prepare_cached(
            "SELECT uid, recurrence_id, kind FROM calendar_items WHERE calendar = ? AND instance = ?",
        )
        .db()?
        .query_row(params![calendar, uid], |r| {
            Ok(Item {
                uid: r.get(0)?,
                recurrence_id: r.get(1)?,
                kind: r.get(2)?,
                instance: uid.into(),
            })
        })
        .optional()
        .db()?
        .unwrap_or_else(|| item(uid, None, &event.details));
    let state = queued(db, calendar, uid)?.unwrap_or("synced");
    write(db, calendar, &item, &event.into(), None, state)
}

/// Removes the event `uid`. While a queued action holds it, its item stays as `deleted`.
fn remove(db: &Connection, calendar: i64, uid: &str) -> Result<()> {
    if queued(db, calendar, uid)?.is_some() {
        db.prepare_cached(
            "UPDATE calendar_items SET state = 'deleted' WHERE calendar = ? AND instance = ?",
        )
        .db()?
        .execute(params![calendar, uid])
        .db()?;
        return Ok(());
    }
    db.prepare_cached("DELETE FROM calendar_items WHERE calendar = ? AND instance = ?")
        .db()?
        .execute(params![calendar, uid])
        .db()?;
    drop_empty_objects(db, calendar)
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

/// Upserts the object and the item. `generation` is the sync that saw it; a local write keeps
/// the one it had.
fn write(
    db: &Connection,
    calendar: i64,
    item: &Item,
    event: &EventJson,
    generation: Option<i64>,
    state: &str,
) -> Result<()> {
    // A series known only by its occurrences has no revision of its own.
    let etag = &event.details.etag;
    let revision = (item.kind == "single" && !etag.is_empty()).then_some(etag);
    db.prepare_cached(
        "INSERT INTO calendar_objects(calendar, uid, revision, handle) VALUES(?1, ?2, ?3, ?2)
         ON CONFLICT(calendar, uid) DO UPDATE SET revision = excluded.revision",
    )
    .db()?
    .execute(params![calendar, item.uid, revision])
    .db()?;
    let (from, to, from_day, to_day) = match event.when {
        When::Timed { start, end, .. } => (Some(*start), Some(*end), None, None),
        When::AllDay { start, end } => (None, None, Some(start), Some(end)),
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
fn drop_empty_objects(db: &Connection, calendar: i64) -> Result<()> {
    db.prepare_cached(
        "DELETE FROM calendar_objects WHERE calendar = ?1
         AND uid NOT IN (SELECT uid FROM calendar_items WHERE calendar = ?1)",
    )
    .db()?
    .execute([calendar])
    .db()
    .map(drop)
}

/// Schema 14 (docs/adr/0016 D10, P-14b). A `calendar_events` row that has no item yet (the
/// HB-185 dual write never saw it) gets one under the fallback key `(uid, "")`; an event that
/// a queued action removed gets a `deleted` item from that action's `before` row, so a roll
/// back finds its key. Rows whose instance or fallback key is taken are left alone: a plain
/// insert never meets the unique `instance` index. The sync tokens go, so the next full read
/// re-keys every event by its RECURRENCE-ID (contract v12c). Then `calendar_events` goes.
pub(super) fn upgrade(db: &Connection) -> Result<()> {
    const FREE: &str = "NOT EXISTS (SELECT 1 FROM calendar_items i WHERE i.calendar = r.calendar
        AND (i.instance = r.uid OR (i.uid = r.uid AND i.recurrence_id = '')))";
    let events: Vec<rusqlite::Result<CalendarEvent>> = db
        .prepare(&format!(
            "SELECT calendar, uid, title, starts_ms, ends_ms, starts_date, ends_date, timezone,
                details FROM calendar_events r WHERE {FREE} ORDER BY id"
        ))
        .db()?
        .query_map([], |r| {
            let when = match r.get::<_, Option<i64>>(3)? {
                Some(start) => When::Timed {
                    start,
                    end: r.get(4)?,
                    timezone: r.get::<_, Option<String>>(7)?.unwrap_or_default(),
                },
                None => When::AllDay {
                    start: r.get(5)?,
                    end: r.get(6)?,
                },
            };
            Ok(CalendarEvent {
                calendar: r.get(0)?,
                uid: r.get(1)?,
                title: r.get(2)?,
                when,
                details: r.get::<_, codec::Json<Details>>(8)?.0,
            })
        })
        .db()?
        .collect();
    for event in readable(events)? {
        save(db, &event)?;
    }
    // The first `before` of each event that is no longer there (SQLite takes the bare columns
    // from the row of `min`).
    let removed: Vec<rusqlite::Result<CalendarEvent>> = db
        .prepare(&format!(
            "SELECT r.calendar, r.uid, r.before, min(r.action) FROM calendar_action_rows r
             JOIN calendars c ON c.id = r.calendar
             WHERE r.before IS NOT NULL AND {FREE} GROUP BY r.calendar, r.uid"
        ))
        .db()?
        .query_map([], |r| {
            Ok(r.get::<_, codec::Json<Row>>(2)?
                .0
                .event(r.get(0)?, r.get(1)?))
        })
        .db()?
        .collect();
    for event in readable(removed)? {
        save(db, &event)?;
        remove(db, event.calendar, &event.uid)?;
    }
    db.execute_batch("DELETE FROM calendar_sync_tokens; DROP TABLE calendar_events;")
        .db()
}

/// The rows the upgrade copies. One that does not decode is left out: the full read after the
/// upgrade brings the event back.
fn readable(rows: Vec<rusqlite::Result<CalendarEvent>>) -> Result<Vec<CalendarEvent>> {
    rows.into_iter()
        .filter(|row| match row {
            Err(
                rusqlite::Error::FromSqlConversionFailure(..)
                | rusqlite::Error::InvalidColumnType(..)
                | rusqlite::Error::IntegralValueOutOfRange(..),
            ) => {
                eprintln!("hyperbox: left out an unreadable calendar event in the upgrade");
                false
            }
            _ => true,
        })
        .collect::<rusqlite::Result<_>>()
        .db()
}
