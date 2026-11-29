//! Schema 14 (P-14b): the events move from `calendar_events` to `calendar_items`, and the
//! week reads the items.
use super::*;
use crate::calendar_queue::{ActionEnd, NextAction};
use hyperbox_core::contract::calendar::{Occurrence, Written};
use rusqlite::Connection;
use std::path::Path;
use std::time::Instant;

/// A schema 13 database at `path` with one account and its calendar 7, then `sql`.
fn schema_13(path: &Path, sql: &str) {
    let mut conn = Connection::open(path).unwrap();
    crate::schema::migrate_to(&mut conn, 13).unwrap();
    conn.execute_batch(
        r#"
        INSERT INTO accounts(id, provider, address, name, tone, settings, calendar_requested,
            calendar_applied) VALUES(1, 'gmail', 'me1@example.com', 'Account 1', 1, '{}', 4, 4);
        INSERT INTO calendars(id, account, remote_id, name, shade, writable, is_primary)
            VALUES(7, 1, 'primary', 'Personal', 2, 1, 1);
        INSERT INTO calendar_sync_tokens VALUES(7, 100, 200, '2026-11-09', '2026-11-16', 'tok');
        "#,
    )
    .unwrap();
    conn.execute_batch(sql).unwrap();
}

/// The JSON of an event as schema 13 kept it in `calendar_events.details` and in
/// `calendar_action_rows.before` (with its title and time).
fn details(occurrence: Occurrence, series: &str, etag: &str) -> String {
    serde_json::to_string(&Details {
        occurrence,
        series_id: series.into(),
        etag: etag.into(),
        ..Details::default()
    })
    .unwrap()
}

fn before(title: &str, start: i64, etag: &str) -> String {
    serde_json::json!({
        "title": title,
        "when": When::Timed { start, end: start + 10, timezone: "UTC".into() },
        "details": Details { occurrence: Occurrence::Single, etag: etag.into(), ..Details::default() },
    })
    .to_string()
}

/// (uid, recurrence id, kind, instance, title, state) of every item.
type Item = (String, String, String, String, String, String);

fn items(conn: &Connection) -> Vec<Item> {
    conn.prepare(
        "SELECT uid, recurrence_id, kind, instance, json_extract(event, '$.title'), state
         FROM calendar_items ORDER BY instance",
    )
    .unwrap()
    .query_map([], |r| {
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

fn item(uid: &str, rid: &str, kind: &str, instance: &str, title: &str, state: &str) -> Item {
    (
        uid.into(),
        rid.into(),
        kind.into(),
        instance.into(),
        title.into(),
        state.into(),
    )
}

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

/// A queued action as schema 13 kept it. `change` is its JSON.
fn action(id: i64, uid: &str, etag: &str, change: &str) -> String {
    let json_etag = etag.replace('"', "\\\"");
    format!(
        r#"INSERT INTO calendar_actions(id, request, calendar, uid, etag, action) VALUES({id},
            'r{id}', 7, '{uid}', '{etag}', '{{"request":"r{id}","calendar":"primary","uid":"{uid}",
            "etag":"{json_etag}","series":null,"scope":"this","change":{change}}}');"#
    )
}

const EDIT: &str = r#"{"edit":{"title":"Review (mine)","when":null,"guests":[],"removedGuests":[],"addMeet":false}}"#;
const DELETE: &str = r#""delete""#;

#[test]
fn upgrade_copies_only_events_without_an_item_and_drops_the_tokens() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    let standup = "standup_20261118T093005Z";
    schema_13(
        &path,
        &[
            // Saved by a schema 12 build: no item yet.
            "INSERT INTO calendar_events(calendar, uid, title, starts_ms, ends_ms, timezone, details)
             VALUES(7, 'lunch', 'Lunch', 110, 120, 'UTC', ?lunch);
             INSERT INTO calendar_events(calendar, uid, title, starts_date, ends_date, details)
             VALUES(7, 'trip', 'Trip', '2026-11-10', '2026-11-11', '{}');",
            // Saved by HB-185 (dual write): the item has the RECURRENCE-ID key and stays as it
            // is (its title differs here, to show that the row does not overwrite it).
            "INSERT INTO calendar_events(calendar, uid, title, starts_ms, ends_ms, timezone, details)
             VALUES(7, ?standup, 'Standup', 130, 140, 'UTC', ?series);
             INSERT INTO calendar_objects(calendar, uid, handle) VALUES(7, 'standup', 'standup');
             INSERT INTO calendar_items(calendar, uid, recurrence_id, kind, instance, event,
                starts_ms, ends_ms, seen_generation)
             VALUES(7, 'standup', '20261118T093005Z', 'server_instance', ?standup,
                json_object('title', 'Standup (item)', 'when', json('{\"timed\":{\"start\":130,\"end\":140,\"timezone\":\"UTC\"}}'),
                    'details', json(?series)), 130, 140, 4);",
            // Queued offline before the upgrade: an edit, a create and a delete.
            "INSERT INTO calendar_events(calendar, uid, title, starts_ms, ends_ms, timezone, details)
             VALUES(7, 'review', 'Review (mine)', 150, 160, 'UTC', ?review),
                   (7, 'made', 'Made here', 170, 180, 'UTC', '{}');",
            &action(1, "review", "\"3\"", EDIT),
            &action(
                2,
                "made",
                "",
                r#"{"create":{"id":"made","title":"Made here","startMs":170,"endMs":180,
                    "guests":[],"addMeet":false,"repeat":null}}"#,
            ),
            &action(3, "gone", "\"9\"", DELETE),
            "INSERT INTO calendar_action_rows(action, calendar, uid, before)
             VALUES(1, 7, 'review', ?review_before), (2, 7, 'made', NULL),
                   (3, 7, 'gone', ?gone_before);",
            // A damaged row is left out, and the upgrade still ends.
            "INSERT INTO calendar_events(calendar, uid, title, starts_ms, ends_ms, timezone, details)
             VALUES(7, 'damaged', 'Damaged', 190, 195, 'UTC', 'not json');",
        ]
        .join("\n")
        .replace("?lunch", &format!("'{}'", details(Occurrence::Single, "", "\"1\"")))
        .replace("?standup", &format!("'{standup}'"))
        .replace(
            "?series",
            &format!("'{}'", details(Occurrence::Instance, "standup", "\"4\"")),
        )
        .replace("?review_before", &format!("'{}'", before("Review", 150, "\"3\"")))
        .replace("?review", &format!("'{}'", details(Occurrence::Single, "", "\"3\"")))
        .replace("?gone_before", &format!("'{}'", before("Gone", 185, "\"9\""))),
    );

    // Through schema 15 now: migration 14 is frozen, so it still copies a schema-13 store.
    let store = SqliteStore::open(&path).unwrap();
    let conn = &store.conn;
    assert_eq!(
        crate::schema::version(conn).unwrap(),
        crate::schema::VERSION
    );
    assert_eq!(
        items(conn),
        [
            item("gone", "", "single", "gone", "Gone", "deleted"),
            item("lunch", "", "single", "lunch", "Lunch", "synced"),
            item(
                "made",
                "",
                "server_instance",
                "made",
                "Made here",
                "created"
            ),
            item(
                "review",
                "",
                "single",
                "review",
                "Review (mine)",
                "modified"
            ),
            item(
                "standup",
                "20261118T093005Z",
                "server_instance",
                standup,
                "Standup (item)",
                "synced"
            ),
            item("trip", "", "server_instance", "trip", "Trip", "synced"),
        ]
    );
    let generation = count(
        conn,
        "SELECT seen_generation FROM calendar_items WHERE uid = 'standup'",
    );
    assert_eq!(generation, 4, "the dual-written item is left as it was");
    let revision: Option<String> = conn
        .query_row(
            "SELECT revision FROM calendar_objects WHERE uid = 'lunch'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(revision.as_deref(), Some("\"1\""));
    assert_eq!(count(conn, "SELECT count(*) FROM calendar_cursors"), 0);
    assert_eq!(
        count(
            conn,
            "SELECT count(*) FROM sqlite_master WHERE name = 'calendar_events'"
        ),
        0
    );
    let week: Vec<_> = store
        .calendar_events(0, 1000, "2026-11-01", "2026-12-01")
        .unwrap()
        .into_iter()
        .map(|(_, e)| e.title)
        .collect();
    assert_eq!(
        week,
        [
            "Standup (item)",
            "Lunch",
            "Trip",
            "Review (mine)",
            "Made here"
        ]
    );
}

/// Migration 14 is frozen with its JSON: it writes the names of schema 14 (`joinUrl`,
/// `googleEventUrl`, `meetPending`), whatever names the live contract has; the live reader
/// loads them.
#[test]
fn migration_14_writes_the_json_of_schema_14() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    let old = r#"{"recurringInstance":false,"etag":"\"1\"","googleEventUrl":"https://calendar.example.com/e/1","joinUrl":"https://meet.example.com/abc","meetPending":false,"meetFailed":false,"location":"","notes":"","role":"organizer","response":"","ownGuestCopy":true,"cancelled":false,"pending":false,"guests":[]}"#;
    let pending = r#"{"recurringInstance":false,"etag":"\"2\"","meetPending":true}"#;
    schema_13(
        &path,
        &format!(
            "INSERT INTO calendar_events(calendar, uid, title, starts_ms, ends_ms, timezone, details)
             VALUES(7, 'call', 'Call', 110, 120, 'UTC', '{old}'),
                   (7, 'later', 'Later', 130, 140, 'UTC', '{pending}');"
        ),
    );
    let mut conn = Connection::open(&path).unwrap();
    crate::schema::migrate_to(&mut conn, 14).unwrap();
    let details = |uid: &str| -> serde_json::Value {
        let json: String = conn
            .query_row(
                "SELECT json_extract(event, '$.details') FROM calendar_items WHERE instance = ?",
                [uid],
                |r| r.get(0),
            )
            .unwrap();
        serde_json::from_str(&json).unwrap()
    };
    let call = details("call");
    assert_eq!(call["joinUrl"], "https://meet.example.com/abc");
    assert_eq!(call["googleEventUrl"], "https://calendar.example.com/e/1");
    assert_eq!(call["meetPending"], false);
    assert_eq!(call["role"], "organizer");
    assert_eq!(call["response"], "");
    assert!(call.get("webUrl").is_none() && call.get("conference").is_none());
    let later = details("later");
    assert_eq!(
        (later["meetPending"].clone(), later["joinUrl"].clone()),
        (true.into(), "".into())
    );
    drop(conn);
    let store = SqliteStore::open(&path).unwrap();
    let call = store.calendar_event(1).unwrap();
    assert_eq!(call.details.web_url, "https://calendar.example.com/e/1");
    assert_eq!(
        call.details.conference.unwrap().url(),
        Some("https://meet.example.com/abc")
    );
}

/// The owner's store is at schema 13. One start takes it to 15 through the frozen step 14:
/// every mail and account row is the same, each event becomes an item whose id stays the
/// same, a saved draft stays, and the queued edit and both deletes are due in queue order with
/// their etags; after they are applied the ids have not changed.
#[test]
fn a_schema_13_store_upgrades_to_15_with_every_row_and_its_queue() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    let draft =
        r#"{"version":1,"kind":"edit","calendarKey":"c:7","fields":{"occurrence":{"key":"e:2"}}}"#;
    let message = |id: i64, thread: i64| {
        format!(
            "({id}, 1, {thread}, 'm{id}', '<m{id}@example.com>', '[]', 'Subject {id}',
              'a@example.com', '[]', '[]', '[]', {id}, 'Snippet', 0, 0, 0, 0, '[]', 0, 0, 10)"
        )
    };
    schema_13(
        &path,
        &[
            "INSERT INTO folders(id, account, remote_id, name, role) VALUES(1, 1, 'INBOX', 'Inbox', 'inbox');
             INSERT INTO threads(id, account, subject, count) VALUES(1, 1, 'Subject 1', 2), (2, 1, 'Subject 3', 1);",
            &format!(
                "INSERT INTO messages(id, account, thread, remote_id, message_id, refs, subject,
                    sender, reply_to, to_list, cc_list, date, snippet, seen, starred, answered,
                    draft, attachments, has_attachments, automated, size) VALUES {}, {}, {};",
                message(1, 1),
                message(2, 1),
                message(3, 2)
            ),
            "INSERT INTO bodies(message, text) VALUES(1, 'Hello'), (2, 'Again'), (3, 'Third');
             INSERT INTO message_folders(message, folder) VALUES(1, 1), (2, 1), (3, 1);",
            "INSERT INTO calendar_events(calendar, uid, title, starts_ms, ends_ms, timezone, details)
             VALUES(7, 'lunch', 'Lunch', 110, 120, 'UTC', ?lunch),
                   (7, 'review', 'Review (mine)', 150, 160, 'UTC', ?review),
                   (7, 'gone', 'Gone', 170, 180, 'UTC', ?gone),
                   (7, 'gone2', 'Gone 2', 190, 200, 'UTC', ?gone2);",
            "INSERT INTO calendar_sync_tokens VALUES(7, 300, 400, '2026-11-16', '2026-11-23', 'tok2');",
            &format!("INSERT INTO calendar_workspace_draft(slot, calendar, draft) VALUES(1, 7, '{draft}');"),
            &action(1, "review", "\"3\"", EDIT),
            &action(2, "gone", "\"9\"", DELETE),
            &action(3, "gone2", "\"8\"", DELETE),
            "INSERT INTO calendar_action_rows(action, calendar, uid, before)
             VALUES(1, 7, 'review', ?review_before), (2, 7, 'gone', ?gone_before),
                   (3, 7, 'gone2', ?gone2_before);
             DELETE FROM calendar_events WHERE uid IN ('gone', 'gone2');",
        ]
        .join("\n")
        .replace("?lunch", &format!("'{}'", details(Occurrence::Single, "", "\"1\"")))
        .replace("?review_before", &format!("'{}'", before("Review", 150, "\"3\"")))
        .replace("?review", &format!("'{}'", details(Occurrence::Single, "", "\"3\"")))
        .replace("?gone_before", &format!("'{}'", before("Gone", 170, "\"9\"")))
        .replace("?gone2_before", &format!("'{}'", before("Gone 2", 190, "\"8\"")))
        .replace("?gone2", &format!("'{}'", details(Occurrence::Single, "", "\"8\"")))
        .replace("?gone", &format!("'{}'", details(Occurrence::Single, "", "\"9\""))),
    );
    let before = super::read_model::snapshot(&Connection::open(&path).unwrap());
    let mut store = SqliteStore::open(&path).unwrap();
    assert_eq!(
        crate::schema::version(&store.conn).unwrap(),
        crate::schema::VERSION
    );
    let calendar_tables = [
        "calendar_events",
        "calendar_sync_tokens",
        "calendar_items",
        "calendar_objects",
        "calendar_checkpoints",
    ];
    for (table, columns, rows) in &before {
        if !calendar_tables.contains(&table.as_str()) {
            let now = super::read_model::dump(&store.conn, table, columns);
            assert_eq!(&now, rows, "{table}");
        }
    }
    assert_eq!(count(&store.conn, "SELECT count(*) FROM messages"), 3);
    let ids = |store: &SqliteStore| -> Vec<(i64, String, String)> {
        store
            .conn
            .prepare("SELECT id, instance, state FROM calendar_items ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    };
    let upgraded = ids(&store);
    assert_eq!(
        upgraded,
        [
            (1, "lunch".into(), "synced".into()),
            (2, "review".into(), "modified".into()),
            (3, "gone".into(), "deleted".into()),
            (4, "gone2".into(), "deleted".into()),
        ]
    );
    assert_eq!(
        count(&store.conn, "SELECT count(*) FROM calendar_cursors"),
        0
    );
    assert_eq!(
        count(
            &store.conn,
            "SELECT count(*) FROM sqlite_master WHERE name IN ('calendar_events', 'calendar_sync_tokens')"
        ),
        0
    );
    assert_eq!(store.workspace_draft().unwrap().as_deref(), Some(draft));
    for (id, uid, etag) in [
        (1, "review", "\"3\""),
        (2, "gone", "\"9\""),
        (3, "gone2", "\"8\""),
    ] {
        let NextAction::Due(queued) = store.next_calendar_action(AccountId(1), 0).unwrap() else {
            panic!("action {id} is not due");
        };
        assert_eq!(
            (
                queued.id,
                queued.action.uid.as_str(),
                queued.action.etag.as_str()
            ),
            (id, uid, etag)
        );
        store
            .finish_calendar_action(id, ActionEnd::Applied(None))
            .unwrap();
    }
    assert_eq!(
        ids(&store),
        [
            (1, "lunch".into(), "synced".into()),
            (2, "review".into(), "synced".into())
        ]
    );
}

#[test]
fn action_queued_before_schema_2_is_sent_once_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    // An edit queued offline on a schema 12 build: the row holds the local change, the action
    // the version it was based on. No item exists.
    schema_13(
        &path,
        &[
            "INSERT INTO calendar_events(calendar, uid, title, starts_ms, ends_ms, timezone, details)
             VALUES(7, 'review', 'Review (mine)', 150, 160, 'UTC', ?review);",
            &action(1, "review", "\"3\"", EDIT),
            "INSERT INTO calendar_action_rows(action, calendar, uid, before)
             VALUES(1, 7, 'review', ?review_before);",
        ]
        .join("\n")
        .replace("?review_before", &format!("'{}'", before("Review", 150, "\"3\"")))
        .replace("?review", &format!("'{}'", details(Occurrence::Single, "", "\"3\""))),
    );
    let mut store = SqliteStore::open(&path).unwrap();
    let account = AccountId(1);

    // The first full read after the upgrade brings the server's copy; the local change stays.
    let sync = store.begin_calendar_sync(account, week()).unwrap();
    let mut server = timed("review", 150, 160);
    server.title = "Review".into();
    server.details.occurrence = Occurrence::Single;
    server.details.etag = "\"3\"".into();
    assert!(
        store
            .apply_calendar_sync(&sync, &[calendar("primary", "Personal", vec![server])])
            .unwrap()
    );
    let titles = |store: &SqliteStore| -> Vec<String> {
        store
            .calendar_events(0, 1000, "2026-11-01", "2026-12-01")
            .unwrap()
            .into_iter()
            .map(|(_, e)| e.title)
            .collect()
    };
    assert_eq!(titles(&store), ["Review (mine)"]);

    // The drain sends it once; the provider's new version lands on the same event.
    let NextAction::Due(queued) = store.next_calendar_action(account, 0).unwrap() else {
        panic!("the queued edit is not due");
    };
    assert_eq!(
        (
            queued.key.uid.as_str(),
            queued.revision.as_deref(),
            queued.attempts
        ),
        ("review", Some("\"3\""), 0)
    );
    store.start_calendar_action(queued.id).unwrap();
    let applied = Written {
        revision: Some("\"5\"".into()),
        handle: "review".into(),
        conference: None,
        items: vec![(queued.key.clone(), "\"5\"".into())],
        raw: None,
    };
    assert_eq!(
        store
            .finish_calendar_action(queued.id, ActionEnd::Applied(Some(applied)))
            .unwrap(),
        ["r1"]
    );
    assert!(matches!(
        store.next_calendar_action(account, 0).unwrap(),
        NextAction::Idle
    ));
    let event = crate::calendar_items::stored(&store.conn, 7, "review")
        .unwrap()
        .unwrap();
    assert_eq!(
        (event.title.as_str(), event.details.etag.as_str()),
        ("Review (mine)", "\"5\"")
    );
    assert_eq!(
        items(&store.conn),
        [item(
            "review",
            "",
            "single",
            "review",
            "Review (mine)",
            "synced"
        )]
    );
}

const KILL_DB: &str = "HYPERBOX_TEST_UPGRADE_DB";
const KILL_AT: &str = "HYPERBOX_TEST_UPGRADE_CUT";
/// Events in the killed upgrade: enough that SQLite writes pages to the WAL before the commit.
const KILLED_EVENTS: i64 = 2_000;

#[test]
fn a_killed_upgrade_keeps_schema_13_and_the_next_start_upgrades() {
    if let (Ok(path), Ok(cut)) = (std::env::var(KILL_DB), std::env::var(KILL_AT)) {
        // The child process: upgrade, and die by SIGKILL at the cut.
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
            // In step 14, and in step 15 (its copy of the items).
            "mid-copy" | "mid-copy-15" => {
                let table = if cut == "mid-copy" {
                    "calendar_items"
                } else {
                    "calendar_items_v15"
                };
                let mut copied = 0;
                conn.update_hook(Some(move |_, _: &str, t: &str, _| {
                    copied += u32::from(t == table);
                    if copied == 500 {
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

    for cut in ["mid-copy", "mid-copy-15", "before-commit"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mail.sqlite");
        let rows: Vec<String> = (0..KILLED_EVENTS)
            .map(|i| {
                format!(
                    "(7, 'e{i}', 'Event {i}', {}, {}, 'UTC', '{{}}')",
                    100 + i * 10,
                    105 + i * 10
                )
            })
            .collect();
        schema_13(
            &path,
            &format!(
                "INSERT INTO calendar_events(calendar, uid, title, starts_ms, ends_ms, timezone,
                    details) VALUES {};
                 {}
                 INSERT INTO calendar_action_rows(action, calendar, uid, before)
                    VALUES(1, 7, 'gone', '{}');",
                rows.join(","),
                action(1, "gone", "\"9\"", DELETE),
                before("Gone", 50, "\"9\"")
            ),
        );
        // The store in WAL mode, as the app opens it.
        Connection::open(&path)
            .unwrap()
            .pragma_update(None, "journal_mode", "WAL")
            .unwrap();
        let name = format!(
            "{}::a_killed_upgrade_keeps_schema_13_and_the_next_start_upgrades",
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

        // Nothing of the cut upgrade is left.
        let conn = Connection::open(&path).unwrap();
        assert_eq!(crate::schema::version(&conn).unwrap(), 13, "{cut}");
        assert_eq!(
            count(&conn, "SELECT count(*) FROM calendar_events"),
            KILLED_EVENTS,
            "{cut}"
        );
        assert_eq!(count(&conn, "SELECT count(*) FROM calendar_items"), 0);
        assert_eq!(count(&conn, "SELECT count(*) FROM calendar_sync_tokens"), 1);
        drop(conn);

        // The next start upgrades: every event shows, and the delete is still due.
        let store = SqliteStore::open(&path).unwrap();
        assert_eq!(
            crate::schema::version(&store.conn).unwrap(),
            crate::schema::VERSION,
            "{cut}"
        );
        let shown = store
            .calendar_events(0, i64::MAX, "2026-01-01", "2027-01-01")
            .unwrap();
        assert_eq!(shown.len() as i64, KILLED_EVENTS, "{cut}");
        let NextAction::Due(queued) = store.next_calendar_action(AccountId(1), 0).unwrap() else {
            panic!("{cut}: the queued delete is not due");
        };
        assert_eq!(queued.action.uid, "gone");
        assert_eq!(
            items(&store.conn)
                .into_iter()
                .filter(|i| i.5 == "deleted")
                .count(),
            1
        );
    }
}

#[test]
fn a_week_query_over_10_000_items_takes_under_5_ms() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = SqliteStore::open(dir.path().join("mail.sqlite")).unwrap();
    let account = store.add_account(&gmail_account(1)).unwrap();
    // 10,000 events over about a year (200 a week), one in ten all day.
    const HOUR: i64 = 3_600_000;
    let base = 1_767_225_600_000; // 2026-01-01T00:00:00Z
    let events: Vec<RemoteEvent> = (0..10_000)
        .map(|i| {
            let start = base + i * 50 * 60_000;
            if i % 10 == 0 {
                let day = (start - base) / (24 * HOUR);
                full_day(&format!("e{i}"), &date(day), &date(day + 1))
            } else {
                timed(&format!("e{i}"), start, start + HOUR)
            }
        })
        .collect();
    let whole_year = CalendarRange {
        start_ms: base,
        end_ms: base + 400 * 24 * HOUR,
        start_date: "2026-01-01".into(),
        end_date: "2027-02-05".into(),
    };
    let sync = store.begin_calendar_sync(account, whole_year).unwrap();
    assert!(
        store
            .apply_calendar_sync(&sync, &[calendar("primary", "Work", events)])
            .unwrap()
    );
    assert_eq!(
        count(&store.conn, "SELECT count(*) FROM calendar_items"),
        10_000
    );
    // The week of Monday 2026-06-01.
    let (from, to) = (base + 151 * 24 * HOUR, base + 158 * 24 * HOUR);
    let mut timings = Vec::new();
    let mut shown = 0;
    for _ in 0..21 {
        let start = Instant::now();
        shown = store
            .calendar_events(from, to, "2026-06-01", "2026-06-08")
            .unwrap()
            .len();
        timings.push(start.elapsed());
    }
    timings.sort();
    eprintln!(
        "week query over 10,000 items ({shown} shown): median {:?}, p95 {:?} (n=21, file store)",
        timings[10], timings[19]
    );
    assert!((200..=210).contains(&shown), "{shown} events in the week");
    assert!(
        timings[10].as_micros() < 5_000,
        "median {:?} over 5 ms",
        timings[10]
    );
}

/// The date `day` days after 2026-01-01, in 2026.
fn date(day: i64) -> String {
    let months = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let (mut month, mut day) = (0, day);
    while day >= months[month] {
        day -= months[month];
        month += 1;
    }
    format!("2026-{:02}-{:02}", month + 1, day + 1)
}
