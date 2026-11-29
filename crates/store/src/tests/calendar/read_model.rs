//! The calendar read model (schema 13, the only copy of the events from schema 14, stable ids
//! from schema 15), the per-calendar cursors, and the upgrade of a v11 store.
use super::*;
use crate::calendar_queue::{ActionEnd, NextAction};
use hyperbox_core::contract::calendar::{CalendarObject, Change, Occurrence};
use rusqlite::types::Value;
use rusqlite::{Connection, params};

/// 2026-11-18T09:30:05Z.
const STANDUP_START: i64 = 1_794_994_205_000;

/// An occurrence of `series` whose original start has the RECURRENCE-ID `rid`.
fn occurrence(mut event: RemoteEvent, series: &str, rid: &str) -> RemoteEvent {
    event.details.occurrence = Occurrence::Instance;
    event.details.series_id = series.into();
    event.recurrence_id = Some(rid.into());
    event
}

fn single(uid: &str, start: i64, end: i64, etag: &str) -> RemoteEvent {
    let mut event = timed(uid, start, end);
    event.details.occurrence = Occurrence::Single;
    event.details.etag = etag.into();
    event
}

fn next_week() -> CalendarRange {
    CalendarRange {
        start_ms: 200,
        end_ms: 300,
        start_date: "2026-11-16".into(),
        end_date: "2026-11-23".into(),
    }
}

type ItemRow = (String, String, String, String, i64, String);

fn items(store: &SqliteStore) -> Vec<ItemRow> {
    let mut stmt = store
        .conn
        .prepare(
            "SELECT uid, recurrence_id, kind, instance, seen_generation, state
             FROM calendar_items ORDER BY uid, recurrence_id",
        )
        .unwrap();
    stmt.query_map([], |r| {
        Ok((
            r.get(0)?,
            r.get(1)?,
            r.get(2)?,
            r.get(3)?,
            r.get(4)?,
            r.get(5)?,
        ))
    })
    .unwrap()
    .collect::<rusqlite::Result<_>>()
    .unwrap()
}

fn item(uid: &str, rid: &str, kind: &str, instance: &str, generation: i64) -> ItemRow {
    (
        uid.into(),
        rid.into(),
        kind.into(),
        instance.into(),
        generation,
        "synced".into(),
    )
}

fn objects(store: &SqliteStore) -> Vec<(String, Option<String>, String)> {
    let mut stmt = store
        .conn
        .prepare("SELECT uid, revision, handle FROM calendar_objects ORDER BY uid")
        .unwrap();
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

/// Contract v15: one cursor row per calendar replaces the per-range tokens; every range of the
/// account reads it, and a newer cursor replaces it.
#[test]
fn two_ranges_of_one_calendar_share_one_cursor_row() {
    let mut store = SqliteStore::in_memory().unwrap();
    let account = store.add_account(&gmail_account(1)).unwrap();
    for (range, token, base) in [(week(), "c1", None), (next_week(), "c2", Some("c1"))] {
        let sync = store.begin_calendar_sync(account, range).unwrap();
        assert_eq!(sync.cursor("primary").map(|c| c.0.as_str()), base);
        let mut update = calendar("primary", "Work", vec![]);
        update.cursor = cursor(token);
        assert!(store.apply_calendar_sync(&sync, &[update]).unwrap());
    }
    let rows: Vec<String> = store
        .conn
        .prepare("SELECT cursor FROM calendar_cursors")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(rows, ["c2"]);
}

#[test]
fn a_sync_writes_each_event_as_an_item() {
    let mut store = SqliteStore::in_memory().unwrap();
    let account = store.add_account(&gmail_account(1)).unwrap();
    let standup_id = "standup_20261118T093005Z";
    let first = store.begin_calendar_sync(account, week()).unwrap();
    let mut update = calendar(
        "primary",
        "Work",
        vec![
            single("lunch", 110, 120, "\"v1\""),
            occurrence(timed(standup_id, 130, 140), "standup", "20261118T093005Z"),
            occurrence(
                full_day("trip_20261110", "2026-11-10", "2026-11-11"),
                "trip",
                "20261110",
            ),
            timed("old", 150, 160),
        ],
    );
    update.cursor = cursor("t1");
    assert!(store.apply_calendar_sync(&first, &[update]).unwrap());
    let g1 = first.generation;
    assert_eq!(
        items(&store),
        [
            item("lunch", "", "single", "lunch", g1),
            item("old", "", "server_instance", "old", g1),
            item(
                "standup",
                "20261118T093005Z",
                "server_instance",
                standup_id,
                g1
            ),
            item("trip", "20261110", "server_instance", "trip_20261110", g1),
        ]
    );
    assert_eq!(
        objects(&store),
        [
            ("lunch".into(), Some("\"v1\"".into()), "lunch".into()),
            ("old".into(), None, "old".into()),
            ("standup".into(), None, "standup".into()),
            ("trip".into(), None, "trip".into()),
        ]
    );
    let (title, when): (String, String) = store
        .conn
        .query_row(
            "SELECT json_extract(event, '$.title'), json_extract(event, '$.when.allDay.start')
             FROM calendar_items WHERE uid = 'trip'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        (title.as_str(), when.as_str()),
        ("trip_20261110", "2026-11-10")
    );

    // A delta: one cancelled, one moved out, one changed, and one whose series became known.
    let second = store.begin_calendar_sync(account, week()).unwrap();
    let mut renamed = occurrence(timed(standup_id, 130, 145), "standup", "20261118T093005Z");
    renamed.title = "Standup (moved)".into();
    let mut delta = calendar(
        "primary",
        "Work",
        vec![
            renamed,
            occurrence(timed("old", 150, 160), "weekly", "19700101T000230Z"),
        ],
    );
    delta.coverage = Some(Coverage::Delta);
    delta.removed = vec![
        key("lunch"),
        ItemKey {
            uid: "trip".into(),
            recurrence_id: Some("20261110".into()),
        },
    ];
    delta.cursor = cursor("t2");
    assert!(store.apply_calendar_sync(&second, &[delta]).unwrap());
    let g2 = second.generation;
    assert_eq!(
        items(&store),
        [
            item(
                "standup",
                "20261118T093005Z",
                "server_instance",
                standup_id,
                g2
            ),
            item("weekly", "19700101T000230Z", "server_instance", "old", g2),
        ]
    );
    assert_eq!(
        objects(&store)
            .into_iter()
            .map(|(uid, ..)| uid)
            .collect::<Vec<_>>(),
        ["standup", "weekly"]
    );
    let ends: i64 = store
        .conn
        .query_row(
            "SELECT ends_ms FROM calendar_items WHERE uid = 'standup'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(ends, 145);

    // A full read of the week removes what it no longer lists.
    let third = store.begin_calendar_sync(account, week()).unwrap();
    let mut full = calendar(
        "primary",
        "Work",
        vec![occurrence(
            timed(standup_id, 130, 145),
            "standup",
            "20261118T093005Z",
        )],
    );
    full.cursor = cursor("t3");
    assert!(store.apply_calendar_sync(&third, &[full]).unwrap());
    let id = store.calendars().unwrap()[0].id;
    let events: Vec<_> = saved_events(&store, id)
        .into_iter()
        .map(|(_, uid)| uid)
        .collect();
    assert_eq!(events, [standup_id]);
    assert_eq!(items(&store).len(), 1);
    assert_eq!(objects(&store).len(), 1);

    // A calendar the provider no longer lists goes with its objects and items.
    let fourth = store.begin_calendar_sync(account, week()).unwrap();
    assert!(store.apply_calendar_sync(&fourth, &[]).unwrap());
    assert!(items(&store).is_empty());
    assert!(objects(&store).is_empty());
}

/// Every row of `table`, in the columns it had before the upgrade.
pub(super) fn dump(conn: &Connection, table: &str, columns: &[String]) -> Vec<Vec<Value>> {
    let sql = format!(
        "SELECT {} FROM \"{table}\" ORDER BY {}",
        columns.join(", "),
        columns.join(", ")
    );
    let mut stmt = conn.prepare(&sql).unwrap();
    stmt.query_map([], |r| {
        (0..columns.len()).map(|i| r.get::<_, Value>(i)).collect()
    })
    .unwrap()
    .collect::<rusqlite::Result<_>>()
    .unwrap()
}

/// Every table with its rows, in the columns that later steps keep (step 18 drops
/// `accounts.provider`; `accounts_18` checks that step).
pub(super) fn snapshot(conn: &Connection) -> Vec<(String, Vec<String>, Vec<Vec<Value>>)> {
    let tables: Vec<String> = conn
        .prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table'
             AND name NOT LIKE 'message_fts%' AND name <> 'sqlite_sequence' ORDER BY name",
        )
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    tables
        .into_iter()
        .map(|table| {
            let columns: Vec<String> = conn
                .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
                .unwrap()
                .query_map([], |r| r.get(0))
                .unwrap()
                .collect::<rusqlite::Result<Vec<String>>>()
                .unwrap()
                .into_iter()
                .filter(|c| table != "accounts" || c != "provider")
                .collect();
            let rows = dump(conn, &table, &columns);
            (table, columns, rows)
        })
        .collect()
}

#[test]
fn a_v11_store_with_events_and_queued_deletes_upgrades_with_every_row() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    let before_gone = serde_json::json!({
        "title": "Gone",
        "when": When::Timed { start: 150, end: 160, timezone: "UTC".into() },
        "details": Details { etag: "\"9\"".into(), ..Details::default() },
    })
    .to_string();
    let standup = serde_json::to_string(&Details {
        occurrence: Occurrence::Instance,
        series_id: "standup".into(),
        original_start_ms: Some(STANDUP_START),
        etag: "\"4\"".into(),
        ..Details::default()
    })
    .unwrap();
    // The database of a v11 build, as the owner's store was: two deletes queued offline.
    let before = {
        let mut conn = Connection::open(&path).unwrap();
        crate::schema::migrate_to(&mut conn, 11).unwrap();
        conn.execute_batch(
            r#"
            INSERT INTO accounts(id, provider, address, name, tone, settings, calendar_requested,
                calendar_applied) VALUES(1, 'gmail', 'me1@example.com', 'Account 1', 1, '{}', 4, 4);
            INSERT INTO folders(account, remote_id, name, role) VALUES(1, 'INBOX', 'Inbox', 'inbox');
            INSERT INTO calendars(id, account, remote_id, name, shade, writable, is_primary)
                VALUES(7, 1, 'me1@example.com', 'Personal', 2, 1, 1);
            INSERT INTO calendar_events(calendar, uid, title, starts_ms, ends_ms, timezone, details)
                VALUES(7, 'kept', 'Kept', 110, 120, 'UTC', '{"recurringInstance":false,"etag":"\"1\""}');
            INSERT INTO calendar_events(calendar, uid, title, starts_date, ends_date, details)
                VALUES(7, 'trip', 'Trip', '2026-11-10', '2026-11-11', '{}');
            INSERT INTO calendar_sync_tokens VALUES(7, 100, 200, '2026-11-09', '2026-11-16', 'tok');
            INSERT INTO calendar_sync_tokens VALUES(7, 200, 300, '2026-11-16', '2026-11-23', 'tok2');
            INSERT INTO calendar_workspace_draft VALUES(1, 7, '{"title":"Draft"}');
            INSERT INTO calendar_actions(id, request, calendar, uid, etag, action) VALUES
                (1, 'r1', 7, 'gone', '"9"', '{"request":"r1","calendar":"me1@example.com","uid":"gone","etag":"\"9\"","series":null,"scope":"this","change":"delete"}'),
                (2, 'r2', 7, 'other', '"8"', '{"request":"r2","calendar":"me1@example.com","uid":"other","etag":"\"8\"","series":null,"scope":"this","change":"delete"}');
            "#,
        )
        .unwrap();
        conn.execute(
            "INSERT INTO calendar_events(calendar, uid, title, starts_ms, ends_ms, timezone, details)
             VALUES(7, 'standup_20261118T093005Z', 'Standup', 130, 140, 'UTC', ?)",
            [&standup],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO calendar_action_rows(action, calendar, uid, before) VALUES
                (1, 7, 'gone', ?1), (2, 7, 'other', NULL)",
            params![before_gone],
        )
        .unwrap();
        snapshot(&conn)
    };

    let mut store = SqliteStore::open(&path).unwrap();
    assert_eq!(crate::schema::version(&store.conn).unwrap(), 11 + 12);
    assert_eq!(crate::schema::VERSION, 11 + 12);
    // The events move to items (below) and the tokens go with their table; every other row
    // stays.
    for (table, columns, rows) in &before {
        match table.as_str() {
            "calendar_events" | "calendar_sync_tokens" => {}
            _ => assert_eq!(&dump(&store.conn, table, columns), rows, "{table}"),
        }
    }
    let standup_id = "standup_20261118T093005Z";
    // The queued delete keeps its event's key, from the action's `before` row.
    let deleted = |uid: &str| -> ItemRow {
        let (uid, rid, kind, instance, generation, _) = item(uid, "", "server_instance", uid, 0);
        (uid, rid, kind, instance, generation, "deleted".into())
    };
    assert_eq!(
        items(&store),
        [
            deleted("gone"),
            item("kept", "", "single", "kept", 0),
            item(standup_id, "", "server_instance", standup_id, 0),
            item("trip", "", "server_instance", "trip", 0),
        ]
    );
    let color: Option<String> = store
        .conn
        .query_row("SELECT color FROM calendars WHERE id = 7", [], |r| r.get(0))
        .unwrap();
    assert_eq!(color, None);

    // The queued delete is still sent first, with its version.
    let account = AccountId(1);
    let NextAction::Due(queued) = store.next_calendar_action(account, 0).unwrap() else {
        panic!("the queued delete is not due");
    };
    assert_eq!(
        (
            queued.id,
            queued.action.uid.as_str(),
            queued.action.etag.as_str()
        ),
        (1, "gone", "\"9\"")
    );
    assert!(matches!(queued.action.change, Change::Delete));

    // The first sync after the upgrade is a full read: it re-keys the occurrence by its
    // RECURRENCE-ID and keeps the deleted event away.
    let sync = store.begin_calendar_sync(account, week()).unwrap();
    assert_eq!(sync.cursor("me1@example.com").map(|c| c.0.as_str()), None);
    let mut full = calendar(
        "me1@example.com",
        "Personal",
        vec![
            timed("gone", 150, 160),
            single("kept", 110, 125, "\"2\""),
            occurrence(timed(standup_id, 130, 140), "standup", "20261118T093005Z"),
        ],
    );
    full.cursor = cursor("tok-next");
    assert!(store.apply_calendar_sync(&sync, &[full]).unwrap());
    let g = sync.generation;
    assert_eq!(
        items(&store),
        [
            deleted("gone"),
            item("kept", "", "single", "kept", g),
            item(
                "standup",
                "20261118T093005Z",
                "server_instance",
                standup_id,
                g
            ),
        ]
    );
    let cal = store.calendars().unwrap()[0].id;
    let shown: Vec<_> = saved_events(&store, cal)
        .into_iter()
        .map(|(_, uid)| uid)
        .collect();
    assert_eq!(shown, ["kept", standup_id]);

    // A refusal still gives the event back.
    assert_eq!(
        store
            .finish_calendar_action(1, ActionEnd::Rejected)
            .unwrap(),
        ["r1"]
    );
    let back = crate::calendar_items::stored(&store.conn, cal, "gone").unwrap();
    assert_eq!(back.unwrap().title, "Gone");
    assert_eq!(
        items(&store)[0],
        item("gone", "", "server_instance", "gone", 0)
    );
}

/// An occurrence first saved under its own id moves to its series key when the series becomes
/// known, and keeps its item id: the week's card keys and selections stay on the same event
/// (schema 15).
#[test]
fn a_re_keyed_item_keeps_its_id() {
    let mut store = SqliteStore::in_memory().unwrap();
    let account = store.add_account(&gmail_account(1)).unwrap();
    let first = store.begin_calendar_sync(account, week()).unwrap();
    let mut update = calendar(
        "primary",
        "Work",
        vec![timed("old", 150, 160), timed("filler", 170, 180)],
    );
    update.cursor = cursor("t1");
    assert!(store.apply_calendar_sync(&first, &[update]).unwrap());
    let id_of = |store: &SqliteStore, instance: &str| -> i64 {
        store
            .conn
            .query_row(
                "SELECT id FROM calendar_items WHERE instance = ?",
                [instance],
                |r| r.get(0),
            )
            .unwrap()
    };
    let before = id_of(&store, "old");
    let second = store.begin_calendar_sync(account, week()).unwrap();
    let mut delta = calendar(
        "primary",
        "Work",
        vec![occurrence(
            timed("old", 150, 160),
            "weekly",
            "19700101T000230Z",
        )],
    );
    delta.coverage = Some(Coverage::Delta);
    delta.cursor = cursor("t2");
    assert!(store.apply_calendar_sync(&second, &[delta]).unwrap());
    assert_eq!(id_of(&store, "old"), before);
    let (uid, rid): (String, String) = store
        .conn
        .query_row(
            "SELECT uid, recurrence_id FROM calendar_items WHERE id = ?",
            [before],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!((uid.as_str(), rid.as_str()), ("weekly", "19700101T000230Z"));
    let shown: Vec<_> = saved_events(&store, store.calendars().unwrap()[0].id);
    assert!(shown.contains(&(before, "old".into())));
}

#[test]
fn occurrences_keep_the_key_of_their_original_start() {
    let mut store = SqliteStore::in_memory().unwrap();
    let account = store.add_account(&gmail_account(1)).unwrap();
    // Two timed occurrences of one day, both moved to all-day; an all-day one moved to a time.
    let first = store.begin_calendar_sync(account, week()).unwrap();
    let mut update = calendar(
        "primary",
        "Work",
        vec![
            occurrence(
                full_day("s_a", "2026-11-10", "2026-11-11"),
                "s",
                "20261110T090000Z",
            ),
            occurrence(
                full_day("s_b", "2026-11-10", "2026-11-11"),
                "s",
                "20261110T150000Z",
            ),
            occurrence(timed("d_1", 130, 140), "d", "20261112"),
        ],
    );
    update.cursor = cursor("t1");
    assert!(store.apply_calendar_sync(&first, &[update]).unwrap());
    let g = first.generation;
    let expected = [
        item("d", "20261112", "server_instance", "d_1", g),
        item("s", "20261110T090000Z", "server_instance", "s_a", g),
        item("s", "20261110T150000Z", "server_instance", "s_b", g),
    ];
    assert_eq!(items(&store), expected);

    // Moved back to all-day, the occurrence stays the same item.
    let second = store.begin_calendar_sync(account, week()).unwrap();
    let mut delta = calendar(
        "primary",
        "Work",
        vec![occurrence(
            full_day("d_1", "2026-11-12", "2026-11-13"),
            "d",
            "20261112",
        )],
    );
    delta.coverage = Some(Coverage::Delta);
    delta.cursor = cursor("t2");
    assert!(store.apply_calendar_sync(&second, &[delta]).unwrap());
    let keys: Vec<_> = items(&store)
        .into_iter()
        .map(|(uid, rid, _, instance, ..)| (uid, rid, instance))
        .collect();
    assert_eq!(
        keys,
        expected.map(|(uid, rid, _, instance, ..)| (uid, rid, instance))
    );
}

mod local_writes {
    use super::*;
    use crate::calendar::CalendarEvent;
    use crate::calendar_queue::LocalChange;
    use hyperbox_core::contract::calendar::{EventAction, EventEdit, Scope};

    fn action(request: &str, uid: &str, change: Change) -> EventAction {
        EventAction {
            request: request.into(),
            calendar: "primary".into(),
            uid: uid.into(),
            etag: "\"1\"".into(),
            series: None,
            scope: Scope::This,
            change,
        }
    }

    fn rename(title: &str) -> Change {
        Change::Edit(EventEdit {
            title: Some(title.into()),
            when: None,
            guests: Vec::new(),
            removed_guests: Vec::new(),
            add_meet: false,
        })
    }

    fn delete(store: &mut SqliteStore, cal: i64, request: &str, uid: &str) {
        store
            .queue_calendar_action(
                cal,
                &action(request, uid, Change::Delete),
                LocalChange::Series {
                    uid,
                    series: None,
                    following: None,
                    answer: None,
                },
            )
            .unwrap();
    }

    fn save(store: &mut SqliteStore, request: &str, event: CalendarEvent) {
        let cal = event.calendar;
        let title = event.title.clone();
        store
            .queue_calendar_action(
                cal,
                &action(request, &event.uid, rename(&title)),
                LocalChange::Save(&[event]),
            )
            .unwrap();
    }

    fn row(store: &SqliteStore, cal: i64, uid: &str) -> CalendarEvent {
        crate::calendar_items::stored(&store.conn, cal, uid)
            .unwrap()
            .unwrap()
    }

    /// Each item as (instance, uid, recurrence id, title, state); fails when the week shows
    /// other events than the live items.
    fn in_step(store: &SqliteStore) -> Vec<(String, String, String, String, String)> {
        let rows: Vec<(String, String, String, String, String)> = store
            .conn
            .prepare(
                "SELECT instance, uid, recurrence_id, json_extract(event, '$.title'), state
                 FROM calendar_items ORDER BY instance",
            )
            .unwrap()
            .query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        let mut shown: Vec<_> = store
            .calendar_events(i64::MIN, i64::MAX, "0000-01-01", "9999-12-31")
            .unwrap()
            .into_iter()
            .map(|(_, e)| (e.uid, e.title))
            .collect();
        shown.sort();
        // A removed row waiting for its action keeps a `deleted` item that no reader shows.
        let live: Vec<_> = rows
            .iter()
            .filter(|row| row.4 != "deleted")
            .map(|row| (row.0.clone(), row.3.clone()))
            .collect();
        assert_eq!(shown, live, "the week shows the live items");
        rows
    }

    fn entry(
        instance: &str,
        uid: &str,
        rid: &str,
        title: &str,
        state: &str,
    ) -> (String, String, String, String, String) {
        (
            instance.into(),
            uid.into(),
            rid.into(),
            title.into(),
            state.into(),
        )
    }

    #[test]
    fn local_queue_writes_keep_the_item_states() {
        let mut store = SqliteStore::in_memory().unwrap();
        let account = store.add_account(&gmail_account(1)).unwrap();
        let sync = store.begin_calendar_sync(account, week()).unwrap();
        let mut update = calendar(
            "primary",
            "Work",
            vec![
                single("e1", 110, 120, "\"1\""),
                occurrence(timed("s0_0", 130, 140), "s0", "20261110T090000Z"),
            ],
        );
        update.cursor = cursor("t1");
        assert!(store.apply_calendar_sync(&sync, &[update]).unwrap());
        let cal = store.calendars().unwrap()[0].id;
        let occurrence =
            |title: &str, state: &str| entry("s0_0", "s0", "20261110T090000Z", title, state);

        // A delete queued and applied: only the other event is left.
        delete(&mut store, cal, "d1", "e1");
        assert_eq!(
            in_step(&store),
            [
                entry("e1", "e1", "", "e1", "deleted"),
                occurrence("s0_0", "synced")
            ]
        );
        let id = due_id(&store, account);
        store
            .finish_calendar_action(id, ActionEnd::Applied(None))
            .unwrap();
        assert_eq!(in_step(&store), [occurrence("s0_0", "synced")]);

        // An edit keeps the occurrence's key; a refusal gives the synced copy back.
        let mut renamed = row(&store, cal, "s0_0");
        renamed.title = "Renamed".into();
        save(&mut store, "e2", renamed);
        assert_eq!(in_step(&store), [occurrence("Renamed", "modified")]);
        let id = due_id(&store, account);
        store
            .finish_calendar_action(id, ActionEnd::Rejected)
            .unwrap();
        assert_eq!(in_step(&store), [occurrence("s0_0", "synced")]);

        // A conflict keeps the person's copy as `conflict`, also when the provider's copy is
        // gone; a later edit of it is a change like any other.
        let mut renamed = row(&store, cal, "s0_0");
        renamed.title = "Mine".into();
        save(&mut store, "e3", renamed);
        let theirs = CalendarObject {
            uid: "s0".into(),
            revision: Some("\"7\"".into()),
            handle: "s0".into(),
            raw: None,
            master: None,
            overrides: Vec::new(),
        };
        let id = due_id(&store, account);
        store
            .finish_calendar_action(id, ActionEnd::Conflict(Some(Box::new(theirs))))
            .unwrap();
        assert_eq!(in_step(&store), [occurrence("Mine", "conflict")]);
        let again = CalendarEvent {
            title: "Mine again".into(),
            ..row(&store, cal, "s0_0")
        };
        save(&mut store, "e5", again);
        assert_eq!(in_step(&store), [occurrence("Mine again", "modified")]);
        let id = due_id(&store, account);
        store
            .finish_calendar_action(id, ActionEnd::Conflict(None))
            .unwrap();
        assert_eq!(in_step(&store), [occurrence("Mine again", "conflict")]);

        // A new event is `created` until the provider takes it; the demo rows are synced.
        let mut new = row_of(cal, "new1", "Lunch");
        new.details.occurrence = Occurrence::Single;
        save(&mut store, "c6", new);
        assert_eq!(
            in_step(&store),
            [
                entry("new1", "new1", "", "Lunch", "created"),
                occurrence("Mine again", "conflict")
            ]
        );
        let id = due_id(&store, account);
        store
            .finish_calendar_action(id, ActionEnd::Applied(None))
            .unwrap();
        assert_eq!(
            in_step(&store),
            [
                entry("new1", "new1", "", "Lunch", "synced"),
                occurrence("Mine again", "conflict")
            ]
        );
        store
            .save_calendar_events(&[row_of(cal, "demo", "Demo")])
            .unwrap();
        assert_eq!(
            in_step(&store),
            [
                entry("demo", "demo", "", "Demo", "synced"),
                entry("new1", "new1", "", "Lunch", "synced"),
                occurrence("Mine again", "conflict")
            ]
        );
    }

    fn row_of(cal: i64, uid: &str, title: &str) -> CalendarEvent {
        CalendarEvent {
            calendar: cal,
            uid: uid.into(),
            title: title.into(),
            when: When::Timed {
                start: 150,
                end: 160,
                timezone: "UTC".into(),
            },
            details: Details::default(),
        }
    }

    fn due_id(store: &SqliteStore, account: AccountId) -> i64 {
        match store.next_calendar_action(account, 0).unwrap() {
            NextAction::Due(action) => action.id,
            other => panic!("expected a due action, got {other:?}"),
        }
    }
}
