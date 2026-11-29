//! Schema 17 (HB-205): a calendar keeps the color the person picks, on this computer only. A
//! store of schema 16 keeps every calendar with its server color and has no pick.
use super::*;
use crate::calendar::CalendarPick;
use hyperbox_core::contract::{Error, calendar::NextAction};
use rusqlite::Connection;
use std::path::Path;

/// A store of schema `version` at `path` with one account and three calendars: two with server
/// colors, one without.
fn schema(path: &Path, version: u32) {
    let mut conn = Connection::open(path).unwrap();
    // The account as schema 15 wrote it; step 16 gives it its typed record.
    crate::schema::migrate_to(&mut conn, 15).unwrap();
    conn.execute(
        "INSERT INTO accounts(id, provider, address, name, tone, settings)
            VALUES(1, 'gmail', 'me1@example.com', 'Personal', 1, '{}')",
        [],
    )
    .unwrap();
    crate::schema::migrate_to(&mut conn, version).unwrap();
    conn.execute_batch(
        "INSERT INTO calendars(id, account, remote_id, name, shade, writable, is_primary, color)
            VALUES(7, 1, 'primary', 'Personal', 1, 1, 1, '#4986e7'),
                  (8, 1, 'family', 'Family', 2, 1, 0, '#fad165'),
                  (9, 1, 'holidays', 'Holidays', 3, 0, 0, NULL);",
    )
    .unwrap();
    // The store in WAL mode, as the app opens it.
    conn.pragma_update(None, "journal_mode", "WAL").unwrap();
}

fn calendars(store: &SqliteStore) -> Vec<(i64, String, Option<String>, Option<CalendarPick>)> {
    store
        .calendars()
        .unwrap()
        .into_iter()
        .map(|c| (c.id, c.name, c.color, c.pick))
        .collect()
}

fn columns(conn: &Connection) -> Vec<String> {
    conn.prepare("SELECT name FROM pragma_table_info('calendars')")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

fn stored(
    id: i64,
    name: &str,
    color: Option<&str>,
) -> (i64, String, Option<String>, Option<CalendarPick>) {
    (id, name.into(), color.map(Into::into), None)
}

#[test]
fn a_schema_16_store_keeps_its_calendars_with_no_pick() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    schema(&path, 16);
    let store = SqliteStore::open(&path).unwrap();
    assert_eq!(
        crate::schema::version(&store.conn).unwrap(),
        crate::schema::VERSION
    );
    assert_eq!(
        calendars(&store),
        [
            stored(7, "Personal", Some("#4986e7")),
            stored(8, "Family", Some("#fad165")),
            stored(9, "Holidays", None),
        ]
    );
}

#[test]
fn a_pick_stays_when_the_server_list_changes() {
    let mut store = SqliteStore::in_memory().unwrap();
    let account = store
        .add_account(&hyperbox_core::contract::model::Account {
            address: "me@example.com".into(),
            name: "Personal".into(),
            ..gmail_account(1)
        })
        .unwrap();
    let info = |color: &str| CalendarInfo {
        remote_id: "family".into(),
        name: "Family".into(),
        color: Some(color.into()),
        ..Default::default()
    };
    let id = store.save_calendar(account, &info("#fad165"), 2).unwrap();
    let pink = CalendarPick::Color("oklch(0.6500 0.1500 335.0)".into());
    store.set_calendar_pick(id, Some(&pink)).unwrap();
    // A sync lists the calendar again with a new server color: the pick stays.
    store.save_calendar(account, &info("#16a765"), 2).unwrap();
    let saved = store.calendars().unwrap().remove(0);
    assert_eq!(
        (saved.color.as_deref(), saved.pick),
        (Some("#16a765"), Some(pink))
    );

    store
        .set_calendar_pick(id, Some(&CalendarPick::Account))
        .unwrap();
    assert_eq!(
        store.calendars().unwrap()[0].pick,
        Some(CalendarPick::Account)
    );
    store.set_calendar_pick(id, None).unwrap();
    assert_eq!(store.calendars().unwrap()[0].pick, None);

    assert!(matches!(
        store.set_calendar_pick(id + 1, None),
        Err(Error::NotFound(_))
    ));
    // Only a well-formed color in range is kept: no stored value can stop the colors from loading.
    // A refused value leaves the earlier pick as it was.
    let kept = Some(CalendarPick::Color("oklch(0.7 0.15 350)".into()));
    store.set_calendar_pick(id, kept.as_ref()).unwrap();
    for bad in [
        "oklch(0.5 1e9 10)",
        "oklch(0.5 inf 10)",
        "oklch(NaN 0.1 10)",
        "oklch(-5 -5 -5)",
        "oklch(0.5 0.1)",
        "oklch(0.5  0.1 10)",
        "oklch(0.5 0.1 10 / 0.5)",
        "oklch()",
        "#ff0000",
    ] {
        assert!(
            matches!(
                store.set_calendar_pick(id, Some(&CalendarPick::Color(bad.into()))),
                Err(Error::Invalid(_))
            ),
            "{bad}"
        );
    }
    assert_eq!(store.calendars().unwrap()[0].pick, kept);
    // The column holds only the three forms.
    assert!(
        store
            .conn
            .execute("UPDATE calendars SET picked_color = '#ff0000'", [])
            .is_err()
    );
    // A pick is local: it queues nothing for the server.
    assert!(matches!(
        store.next_calendar_action(account, i64::MAX).unwrap(),
        NextAction::Idle
    ));
}

const KILL_DB: &str = "HYPERBOX_TEST_UPGRADE_17_DB";

/// The app is killed while it upgrades (from 16, and from 15 with step 16 in the same
/// transaction): the store keeps its old schema and every calendar, and the next start upgrades.
#[test]
fn a_killed_step_17_keeps_the_old_schema_and_the_next_start_upgrades() {
    if let Ok(path) = std::env::var(KILL_DB) {
        // The child process: upgrade, and die by SIGKILL when the transaction commits.
        let mut conn = Connection::open(path).unwrap();
        conn.commit_hook(Some(|| {
            let pid = std::process::id().to_string();
            std::process::Command::new("kill")
                .args(["-KILL", &pid])
                .status()
                .unwrap();
            std::thread::sleep(std::time::Duration::from_secs(10));
            false
        }))
        .unwrap();
        crate::schema::migrate(&mut conn).unwrap();
        panic!("the upgrade ended before the cut");
    }

    for from in [16, 15] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mail.sqlite");
        schema(&path, from);
        let name = format!(
            "{}::a_killed_step_17_keeps_the_old_schema_and_the_next_start_upgrades",
            module_path!().trim_start_matches("hyperbox_store::")
        );
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &name, "--nocapture", "--test-threads=1"])
            .env(KILL_DB, &path)
            .output()
            .unwrap();
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(
            child.status.signal(),
            Some(9),
            "from {from}: {}",
            String::from_utf8_lossy(&child.stderr)
        );

        let conn = Connection::open(&path).unwrap();
        assert_eq!(crate::schema::version(&conn).unwrap(), from);
        assert!(
            !columns(&conn).contains(&"picked_color".to_owned()),
            "from {from}"
        );
        drop(conn);

        let mut store = SqliteStore::open(&path).unwrap();
        assert_eq!(
            crate::schema::version(&store.conn).unwrap(),
            crate::schema::VERSION,
            "from {from}"
        );
        assert_eq!(
            calendars(&store),
            [
                stored(7, "Personal", Some("#4986e7")),
                stored(8, "Family", Some("#fad165")),
                stored(9, "Holidays", None),
            ],
            "from {from}"
        );
        store
            .set_calendar_pick(8, Some(&CalendarPick::Account))
            .unwrap();
    }
}
