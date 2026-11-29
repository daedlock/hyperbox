//! Schema 15 (P-14c): one cursor per calendar replaces the per-range tokens, and items get a
//! stable id. A store of schema 14 keeps every row and every queued action.
use super::read_model::{dump, snapshot};
use super::*;
use crate::calendar_queue::{ActionEnd, NextAction};
use rusqlite::Connection;
use std::path::Path;

/// A schema-14 store at `path`: one calendar with a synced event, a series occurrence, an
/// edited event, two events whose delete is queued, a gap in the rowids, per-range tokens and a
/// staged refresh of the old shape; then `sql`.
fn schema_14(path: &Path, sql: &str) {
    let mut conn = Connection::open(path).unwrap();
    crate::schema::migrate_to(&mut conn, 14).unwrap();
    let event = |title: &str, start: i64, etag: &str| {
        serde_json::json!({
            "title": title,
            "when": When::Timed { start, end: start + 10, timezone: "UTC".into() },
            "details": Details { etag: etag.into(), ..Details::default() },
        })
        .to_string()
    };
    let action = |id: i64, uid: &str, change: &str| {
        format!(
            r#"INSERT INTO calendar_actions(id, request, calendar, uid, etag, action) VALUES({id},
                'r{id}', 7, '{uid}', 'v1', '{{"request":"r{id}","calendar":"primary",
                "uid":"{uid}","etag":"v1","series":null,"scope":"this","change":{change}}}');"#
        )
    };
    let edit =
        r#"{"edit":{"title":"Mine","when":null,"guests":[],"removedGuests":[],"addMeet":false}}"#;
    conn.execute_batch(&format!(
        r#"
        INSERT INTO accounts(id, provider, address, name, tone, settings, calendar_requested,
            calendar_applied) VALUES(1, 'gmail', 'me1@example.com', 'Account 1', 1, '{{}}', 4, 4);
        INSERT INTO calendars(id, account, remote_id, name, shade, writable, is_primary, color)
            VALUES(7, 1, 'primary', 'Personal', 2, 1, 1, '#0b8043');
        INSERT INTO calendar_objects(calendar, uid, revision, handle) VALUES
            (7, 'lunch', 'v1', 'lunch'), (7, 'standup', NULL, 'standup'),
            (7, 'review', 'v1', 'review'), (7, 'gone', 'v1', 'gone'),
            (7, 'gone2', 'v1', 'gone2');
        INSERT INTO calendar_items(rowid, calendar, uid, recurrence_id, kind, instance, event,
            starts_ms, ends_ms, seen_generation, state) VALUES
            (1, 7, 'lunch', '', 'single', 'lunch', '{lunch}', 110, 120, 4, 'synced'),
            (3, 7, 'standup', '20261118T093005Z', 'server_instance', 'standup_1', '{standup}',
                130, 140, 4, 'synced'),
            (4, 7, 'review', '', 'single', 'review', '{mine}', 150, 160, 4, 'modified'),
            (5, 7, 'gone', '', 'single', 'gone', '{gone}', 170, 180, 4, 'deleted'),
            (9, 7, 'gone2', '', 'single', 'gone2', '{gone2}', 190, 200, 4, 'deleted');
        INSERT INTO calendar_sync_tokens VALUES(7, 100, 200, '2026-11-09', '2026-11-16', 'tok');
        INSERT INTO calendar_checkpoints(account, generation, revision, state)
            VALUES(1, 5, 2, '{{"old":"shape"}}');
        {a1}
        {a2}
        {a3}
        INSERT INTO calendar_action_rows(action, calendar, uid, before) VALUES
            (1, 7, 'review', '{review}'), (2, 7, 'gone', '{gone}'), (3, 7, 'gone2', '{gone2}');
        "#,
        lunch = event("Lunch", 110, "v1"),
        standup = event("Standup", 130, "s1"),
        mine = event("Mine", 150, "v1"),
        review = event("Review", 150, "v1"),
        gone = event("Gone", 170, "v1"),
        gone2 = event("Gone 2", 190, "v1"),
        a1 = action(1, "review", edit),
        a2 = action(2, "gone", r#""delete""#),
        a3 = action(3, "gone2", r#""delete""#),
    ))
    .unwrap();
    conn.execute_batch(sql).unwrap();
}

fn ids(conn: &Connection) -> Vec<(i64, String)> {
    conn.prepare("SELECT id, instance FROM calendar_items ORDER BY id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

/// The upgrade keeps every row of every table but the per-range tokens (their table goes) and
/// the staged refresh of the old shape; each item keeps its rowid as its id; the edit and both
/// queued deletes are still due, in order.
#[test]
fn a_schema_14_store_with_queued_actions_upgrades_with_every_row_and_id() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    schema_14(&path, "");
    let before = snapshot(&Connection::open(&path).unwrap());
    let mut store = SqliteStore::open(&path).unwrap();
    assert_eq!(
        crate::schema::version(&store.conn).unwrap(),
        crate::schema::VERSION
    );
    for (table, columns, rows) in &before {
        match table.as_str() {
            "calendar_sync_tokens" => assert_eq!(
                count(
                    &store.conn,
                    "SELECT count(*) FROM sqlite_master WHERE name = 'calendar_sync_tokens'"
                ),
                0
            ),
            "calendar_checkpoints" => assert!(dump(&store.conn, table, columns).is_empty()),
            _ => assert_eq!(&dump(&store.conn, table, columns), rows, "{table}"),
        }
    }
    assert_eq!(
        ids(&store.conn),
        [
            (1, "lunch".into()),
            (3, "standup_1".into()),
            (4, "review".into()),
            (5, "gone".into()),
            (9, "gone2".into())
        ]
    );
    assert_eq!(
        count(&store.conn, "SELECT count(*) FROM calendar_cursors"),
        0
    );
    assert!(store.calendar_checkpoint(AccountId(1)).unwrap().is_none());
    assert_eq!(
        store.calendars().unwrap()[0].color.as_deref(),
        Some("#0b8043")
    );
    // The week shows the same events, keyed by the same ids.
    let shown: Vec<_> = store
        .calendar_events(0, 1000, "2026-11-01", "2026-12-01")
        .unwrap()
        .into_iter()
        .map(|(id, e)| (id, e.title))
        .collect();
    assert_eq!(
        shown,
        [
            (1, "Lunch".into()),
            (3, "Standup".into()),
            (4, "Mine".into())
        ]
    );
    // Every queued action is still due, one at a time in queue order.
    for (id, uid) in [(1, "review"), (2, "gone"), (3, "gone2")] {
        let NextAction::Due(queued) = store.next_calendar_action(AccountId(1), 0).unwrap() else {
            panic!("action {id} is not due");
        };
        assert_eq!((queued.id, queued.action.uid.as_str()), (id, uid));
        store
            .finish_calendar_action(id, ActionEnd::Applied(None))
            .unwrap();
    }
    assert!(matches!(
        store.next_calendar_action(AccountId(1), 0).unwrap(),
        NextAction::Idle
    ));
    assert_eq!(
        ids(&store.conn),
        [
            (1, "lunch".into()),
            (3, "standup_1".into()),
            (4, "review".into())
        ]
    );
}

/// AUTOINCREMENT goes on from the highest old rowid: an id that a deleted item had is never
/// given again, so a card key never points at another event.
#[test]
fn item_ids_are_never_given_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    schema_14(&path, "");
    let mut store = SqliteStore::open(&path).unwrap();
    store
        .conn
        .execute("DELETE FROM calendar_items WHERE id = 9", [])
        .unwrap();
    let mut event = store.calendar_event(1).unwrap();
    event.uid = "new".into();
    store.save_calendar_events(&[event]).unwrap();
    let new: i64 = store
        .conn
        .query_row(
            "SELECT id FROM calendar_items WHERE instance = 'new'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(new, 10);
}

/// At schema 14 the id was the rowid, and a delete of the highest row freed its id. The
/// editor's saved draft can still name that id ("e:12"), so the upgrade starts the counter above
/// it: the draft never opens another event. A draft that names no item changes nothing.
#[test]
fn an_id_that_the_saved_draft_names_is_never_given_again() {
    for (draft, expected) in [
        (
            r#"{"version":1,"kind":"edit","calendarKey":"c:7","fields":{"occurrence":{"key":"e:12"}}}"#,
            13,
        ),
        (
            r#"{"version":1,"kind":"create","calendarKey":"c:7","fields":{}}"#,
            10,
        ),
        ("not json", 10),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mail.sqlite");
        schema_14(
            &path,
            &format!(
                "INSERT INTO calendar_objects(calendar, uid, handle) VALUES(7, 'later', 'later');
                 INSERT INTO calendar_items(rowid, calendar, uid, kind, instance, event, starts_ms,
                     ends_ms) VALUES(12, 7, 'later', 'single', 'later', '{{}}', 300, 310);
                 DELETE FROM calendar_items WHERE rowid = 12;
                 INSERT INTO calendar_workspace_draft(slot, calendar, draft) VALUES(1, 7, '{draft}');"
            ),
        );
        let mut store = SqliteStore::open(&path).unwrap();
        let mut event = store.calendar_event(1).unwrap();
        event.uid = "new".into();
        store.save_calendar_events(&[event]).unwrap();
        let new: i64 = store
            .conn
            .query_row(
                "SELECT id FROM calendar_items WHERE instance = 'new'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(new, expected, "{draft}");
    }
}

const KILL_DB: &str = "HYPERBOX_TEST_UPGRADE_15_DB";
const KILL_AT: &str = "HYPERBOX_TEST_UPGRADE_15_CUT";

/// The child dies by SIGKILL inside step 15 (with a page cache of 5 pages, so the copy has
/// spilled pages to the WAL) or at its commit: the store stays at schema 14 with its tokens,
/// its staged refresh and its items, and the next start upgrades with every queued action due.
#[test]
fn a_killed_schema_15_upgrade_keeps_schema_14_and_the_next_start_upgrades() {
    if let (Ok(path), Ok(cut)) = (std::env::var(KILL_DB), std::env::var(KILL_AT)) {
        let mut conn = Connection::open(path).unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA cache_size = 5;")
            .unwrap();
        fn kill() {
            let pid = std::process::id().to_string();
            std::process::Command::new("kill")
                .args(["-KILL", &pid])
                .status()
                .unwrap();
            std::thread::sleep(std::time::Duration::from_secs(10));
        }
        match cut.as_str() {
            "mid-copy" => {
                let mut copied = 0;
                conn.update_hook(Some(move |_, _: &str, table: &str, _| {
                    copied += u32::from(table == "calendar_items_v15");
                    if copied == 1_500 {
                        kill();
                    }
                }))
                .unwrap();
            }
            _ => conn
                .commit_hook(Some(|| {
                    kill();
                    false
                }))
                .unwrap(),
        }
        crate::schema::migrate(&mut conn).unwrap();
        panic!("the upgrade ended before the cut {cut}");
    }
    for cut in ["mid-copy", "before-commit"] {
        kill_schema_15_upgrade(cut);
    }
}

fn kill_schema_15_upgrade(cut: &str) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    // Enough items that the cut falls inside the copy.
    let rows: Vec<String> = (0..2_000)
        .map(|i| {
            format!(
                "(7, 'e{i}', 'single', 'e{i}', '{{\"title\":\"E\",\"when\":{{\"timed\":{{\"start\":{},\"end\":{},\"timezone\":\"UTC\"}}}},\"details\":{{}}}}', {}, {})",
                1_000 + i,
                1_005 + i,
                1_000 + i,
                1_005 + i
            )
        })
        .collect();
    let objects: Vec<String> = (0..2_000).map(|i| format!("(7, 'e{i}', 'e{i}')")).collect();
    schema_14(
        &path,
        &format!(
            "INSERT INTO calendar_objects(calendar, uid, handle) VALUES {};
             INSERT INTO calendar_items(calendar, uid, kind, instance, event, starts_ms, ends_ms)
                VALUES {};",
            objects.join(","),
            rows.join(",")
        ),
    );
    Connection::open(&path)
        .unwrap()
        .pragma_update(None, "journal_mode", "WAL")
        .unwrap();
    let name = format!(
        "{}::a_killed_schema_15_upgrade_keeps_schema_14_and_the_next_start_upgrades",
        module_path!().trim_start_matches("hyperbox_store::")
    );
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &name, "--nocapture", "--test-threads=1"])
        .env(KILL_DB, &path)
        .env(KILL_AT, cut)
        .output()
        .unwrap();
    use std::os::unix::process::ExitStatusExt;
    assert_eq!(
        child.status.signal(),
        Some(9),
        "{cut}: {}",
        String::from_utf8_lossy(&child.stderr)
    );
    if cut == "mid-copy" {
        let wal = std::fs::metadata(dir.path().join("mail.sqlite-wal")).unwrap();
        assert!(wal.len() > 0, "the cut copy wrote no page to the WAL");
    }
    let conn = Connection::open(&path).unwrap();
    assert_eq!(crate::schema::version(&conn).unwrap(), 14, "{cut}");
    assert_eq!(
        count(&conn, "SELECT count(*) FROM calendar_items"),
        2_005,
        "{cut}"
    );
    assert_eq!(
        count(&conn, "SELECT count(*) FROM calendar_sync_tokens"),
        1,
        "{cut}"
    );
    assert_eq!(
        count(&conn, "SELECT count(*) FROM calendar_checkpoints"),
        1,
        "{cut}"
    );
    assert_eq!(
        count(
            &conn,
            "SELECT count(*) FROM sqlite_master WHERE name LIKE 'calendar_%_v15'
                OR name = 'calendar_cursors'"
        ),
        0,
        "{cut}"
    );
    drop(conn);
    let store = SqliteStore::open(&path).unwrap();
    assert_eq!(
        crate::schema::version(&store.conn).unwrap(),
        crate::schema::VERSION
    );
    assert_eq!(
        count(&store.conn, "SELECT count(*) FROM calendar_items"),
        2_005
    );
    let NextAction::Due(queued) = store.next_calendar_action(AccountId(1), 0).unwrap() else {
        panic!("the queued edit is not due");
    };
    assert_eq!(queued.action.uid, "review");
}
