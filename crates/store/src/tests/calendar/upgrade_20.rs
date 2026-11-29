//! Schema 20 (contract v16b, P-16c): each queued calendar action names its item by key, and
//! its `etag` is the object's revision. A store of schema 19 keeps the provider id of the event
//! the person acted on and the version they saw.
use super::*;
use rusqlite::Connection;
use std::path::Path;

/// A store of schema 19 at `path`: a single event, a series with one exception, and five
/// queued actions as schema 19 kept them.
fn schema_19(path: &Path) {
    let mut conn = Connection::open(path).unwrap();
    crate::schema::migrate_to(&mut conn, 15).unwrap();
    conn.execute(
        "INSERT INTO accounts(id, provider, address, name, tone, settings)
            VALUES(1, 'gmail', 'me@example.com', 'Personal', 1, '{}')",
        [],
    )
    .unwrap();
    crate::schema::migrate_to(&mut conn, 19).unwrap();
    conn.execute_batch(
        r#"
        INSERT INTO calendars(id, account, remote_id, name, shade, writable, is_primary)
            VALUES(7, 1, 'primary', 'Personal', 1, 1, 1);
        INSERT INTO calendar_objects(calendar, uid, revision, handle) VALUES
            (7, 'review', '"3"', 'review'), (7, 'weekly', '"m1"', 'weekly');
        INSERT INTO calendar_items(calendar, uid, recurrence_id, kind, instance, event,
            starts_ms, ends_ms) VALUES
            (7, 'review', '', 'single', 'review', '{}', 100, 200),
            (7, 'weekly', '', 'master', 'weekly', '{}', 100, 200),
            (7, 'weekly', '20261124T090000Z', 'exception', 'weekly_20261124T090000Z', '{}',
                100, 200);
        INSERT INTO calendar_actions(id, request, calendar, uid, etag, action) VALUES
            (1, 'e1', 7, 'review', '"3"', '{}'),
            (2, 'e2', 7, 'weekly_20261124T090000Z', '"x1"', '{}'),
            (3, 'd3', 7, 'weekly_20261201T090000Z', '"m1"', '{}'),
            (4, 'c4', 7, 'new1', '', '{}'),
            (5, 'e5', 7, 'gone', '"9"', '{}');
        "#,
    )
    .unwrap();
    conn.pragma_update(None, "journal_mode", "WAL").unwrap();
}

/// The queue as schema 20 keeps it: `(id, uid, recurrence_id, etag)`.
fn converted() -> Vec<(i64, String, String, String)> {
    [
        // The single event: the version the person saw.
        (1, "review", "", "\"3\""),
        // The exception by its instance; an occurrence with no row by its master's id: the
        // series' key and revision.
        (2, "weekly", "20261124T090000Z", "\"m1\""),
        (3, "weekly", "20261201T090000Z", "\"m1\""),
        // A create keeps its client id; an event that is not stored keeps its own id.
        (4, "new1", "", ""),
        (5, "gone", "", "\"9\""),
    ]
    .into_iter()
    .map(|(id, uid, rid, etag)| (id, uid.into(), rid.into(), etag.into()))
    .collect()
}

fn queue(conn: &Connection) -> Vec<(i64, String, String, String)> {
    conn.prepare("SELECT id, uid, recurrence_id, etag FROM calendar_actions ORDER BY id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

/// The queue as schema 19 keeps it: `(id, uid, etag)`, and whether it has `recurrence_id`.
fn old_queue(conn: &Connection) -> (Vec<(i64, String, String)>, bool) {
    let rows = conn
        .prepare("SELECT id, uid, etag FROM calendar_actions ORDER BY id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let column: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('calendar_actions')
             WHERE name = 'recurrence_id')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    (rows, column)
}

#[test]
fn a_schema_19_queue_names_each_item_by_key_with_the_objects_revision() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    schema_19(&path);
    let store = SqliteStore::open(&path).unwrap();
    assert_eq!(
        crate::schema::version(&store.conn).unwrap(),
        crate::schema::VERSION
    );
    assert_eq!(queue(&store.conn), converted());
}

const KILL_DB: &str = "HYPERBOX_TEST_UPGRADE_20_DB";
const KILL_AT: &str = "HYPERBOX_TEST_UPGRADE_20_CUT";

/// The step killed (SIGKILL) at each action it rewrites and before its commit: the store stays
/// at schema 19 with the queue as it was, and the next start upgrades every action.
#[test]
fn a_killed_step_20_keeps_schema_19_and_the_next_start_upgrades() {
    if let (Ok(path), Ok(cut)) = (std::env::var(KILL_DB), std::env::var(KILL_AT)) {
        // The child process: upgrade, and die by SIGKILL at the cut.
        let mut conn = Connection::open(path).unwrap();
        fn kill() {
            let pid = std::process::id().to_string();
            std::process::Command::new("kill")
                .args(["-KILL", &pid])
                .status()
                .unwrap();
            std::thread::sleep(std::time::Duration::from_secs(10));
        }
        let at: u32 = cut.parse().unwrap_or(0);
        if at > 0 {
            let mut seen = 0;
            conn.update_hook(Some(move |_, _: &str, table: &str, _| {
                seen += u32::from(table == "calendar_actions");
                if seen == at {
                    kill();
                }
            }))
            .unwrap();
        } else {
            conn.commit_hook(Some(|| {
                kill();
                false
            }))
            .unwrap();
        }
        crate::schema::migrate(&mut conn).unwrap();
        panic!("the upgrade ended before the cut {cut}");
    }

    for cut in ["1", "2", "3", "4", "5", "before-commit"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mail.sqlite");
        schema_19(&path);
        let old = old_queue(&Connection::open(&path).unwrap());
        assert!(!old.1);
        let name = format!(
            "{}::a_killed_step_20_keeps_schema_19_and_the_next_start_upgrades",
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

        let conn = Connection::open(&path).unwrap();
        assert_eq!(crate::schema::version(&conn).unwrap(), 19, "{cut}");
        assert_eq!(old_queue(&conn), old, "{cut}");
        drop(conn);

        let store = SqliteStore::open(&path).unwrap();
        assert_eq!(
            crate::schema::version(&store.conn).unwrap(),
            crate::schema::VERSION,
            "{cut}"
        );
        assert_eq!(queue(&store.conn), converted(), "{cut}");
    }
}
