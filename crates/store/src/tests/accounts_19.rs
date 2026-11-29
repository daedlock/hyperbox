//! Schema 19 (contract v14a, P-08a): `sent_copy` leaves the settings and becomes
//! `saves_sent` (the opposite value) in the SMTP submit service. Only the JSON `false` meant
//! "the server keeps the copy"; nothing else changes.
use super::accounts_16::{counts, d2_grants, d2_records, grants};
use super::accounts_18::{schema_17, typed_columns};
use super::*;
use rusqlite::Connection;
use std::path::Path;

/// A schema 18 store at `path` with the three accounts of D2 and their mail.
fn schema_18(path: &Path) {
    schema_17(path);
    let mut conn = Connection::open(path).unwrap();
    crate::schema::migrate_to(&mut conn, 18).unwrap();
}

/// `settings` and `submit` of every account, as stored.
fn settings_and_submit(conn: &Connection) -> Vec<(String, String)> {
    conn.prepare("SELECT settings, submit FROM accounts ORDER BY id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

/// The typed columns that step 19 does not touch: all but `submit`.
fn other_typed(conn: &Connection) -> Vec<[String; 5]> {
    typed_columns(conn)
        .into_iter()
        .map(|[profile, identities, mail, _, calendar, semantics]| {
            [profile, identities, mail, calendar, semantics]
        })
        .collect()
}

fn json(text: &str) -> serde_json::Value {
    serde_json::from_str(text).unwrap()
}

#[test]
fn step_19_moves_sent_copy_into_the_submit_service() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    schema_18(&path);
    let mut conn = Connection::open(&path).unwrap();
    // A preference next to `sent_copy` stays.
    conn.execute(
        "UPDATE accounts SET settings = json_set(settings, '$.sync_days', 30) WHERE id = 3",
        [],
    )
    .unwrap();
    let before = counts(&conn);
    let others = other_typed(&conn);
    let old = settings_and_submit(&conn);

    crate::schema::migrate(&mut conn).unwrap();

    assert_eq!(
        crate::schema::version(&conn).unwrap(),
        crate::schema::VERSION
    );
    assert_eq!(counts(&conn), before);
    assert_eq!(other_typed(&conn), others, "the other typed columns stay");
    let new = settings_and_submit(&conn);
    // Gmail over the API: no SMTP service, nothing to move.
    assert_eq!(new[0], old[0]);
    assert_eq!(json(&new[1].0), json("{}"));
    assert_eq!(json(&new[2].0), json(r#"{"sync_days":30}"#));
    for (id, saves_sent) in [(1, true), (2, false)] {
        let mut submit = json(&old[id].1);
        submit["backend"]["smtp"]["saves_sent"] = saves_sent.into();
        assert_eq!(json(&new[id].1), submit, "account {}", id + 1);
    }
    drop(conn);

    let store = SqliteStore::open(&path).unwrap();
    let mut expected = d2_records();
    expected[2].settings = json(r#"{"sync_days":30}"#);
    assert_eq!(store.accounts().unwrap(), expected);
}

/// The sync engine kept the copy out of Sent only for the JSON `false`. Each other value, a
/// missing key and settings that are not an object still append a copy after the step.
#[test]
fn step_19_keeps_the_meaning_of_every_sent_copy_value() {
    for (settings, saves_sent, left) in [
        (r#"{"sent_copy":false}"#, true, "{}"),
        (r#"{"sent_copy":true}"#, false, "{}"),
        (r#"{"sync_days":7}"#, false, r#"{"sync_days":7}"#),
        (r#"{"sent_copy":"false"}"#, false, "{}"),
        (r#"{"sent_copy":0}"#, false, "{}"),
        (r#"{"sent_copy":null}"#, false, "{}"),
        ("[]", false, "[]"),
        ("not json", false, "not json"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mail.sqlite");
        schema_18(&path);
        let mut conn = Connection::open(&path).unwrap();
        conn.execute("UPDATE accounts SET settings = ?1 WHERE id = 3", [settings])
            .unwrap();

        crate::schema::migrate(&mut conn).unwrap();

        let (kept, submit) = settings_and_submit(&conn).remove(2);
        assert_eq!(kept, left, "{settings}");
        assert_eq!(
            json(&submit)["backend"]["smtp"]["saves_sent"],
            saves_sent,
            "{settings}"
        );
    }
}

/// A submit service that is not a whole object would get no `saves_sent`, and the account would
/// not load: the step stops and the store stays at schema 18 with `sent_copy`.
#[test]
fn step_19_stops_on_an_account_without_its_submit_service() {
    for broken in ["'null'", "'{}'", "'\"smtp\"'", "'not json'", "NULL"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mail.sqlite");
        schema_18(&path);
        let mut conn = Connection::open(&path).unwrap();
        conn.execute(
            &format!("UPDATE accounts SET submit = {broken} WHERE id = 3"),
            [],
        )
        .unwrap();
        let before = counts(&conn);
        let old = conn
            .prepare("SELECT settings, submit FROM accounts ORDER BY id")
            .unwrap()
            .query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
            })
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();

        assert!(
            matches!(
                crate::schema::migrate(&mut conn),
                Err(hyperbox_core::contract::Error::Storage(_))
            ),
            "{broken}"
        );

        assert_eq!(crate::schema::version(&conn).unwrap(), 18, "{broken}");
        assert_eq!(counts(&conn), before, "{broken}");
        let now = conn
            .prepare("SELECT settings, submit FROM accounts ORDER BY id")
            .unwrap()
            .query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
            })
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert_eq!(now, old, "{broken}");
    }
}

const KILL_DB: &str = "HYPERBOX_TEST_UPGRADE_19_DB";
const KILL_AT: &str = "HYPERBOX_TEST_UPGRADE_19_CUT";

/// The step killed (SIGKILL) at each row it writes (two submit services, then three settings)
/// and before its commit: the store stays at schema 18 with `sent_copy` and the old submit
/// services, and the next start upgrades with nothing lost.
#[test]
fn a_killed_step_19_keeps_schema_18_and_the_next_start_upgrades() {
    if let (Ok(path), Ok(cut)) = (std::env::var(KILL_DB), std::env::var(KILL_AT)) {
        // The child process: upgrade, and die by SIGKILL at the cut.
        let mut conn = Connection::open(path).unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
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
                seen += u32::from(table == "accounts");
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
        schema_18(&path);
        let conn = Connection::open(&path).unwrap();
        let before = counts(&conn);
        let typed = typed_columns(&conn);
        let old = settings_and_submit(&conn);
        drop(conn);
        let name = format!(
            "{}::a_killed_step_19_keeps_schema_18_and_the_next_start_upgrades",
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

        // Nothing of the cut step is left: schema 18, `sent_copy`, the old submit services.
        let conn = Connection::open(&path).unwrap();
        assert_eq!(crate::schema::version(&conn).unwrap(), 18, "{cut}");
        assert_eq!(settings_and_submit(&conn), old, "{cut}");
        assert_eq!(typed_columns(&conn), typed, "{cut}");
        assert_eq!(counts(&conn), before, "{cut}");
        drop(conn);

        // The next start upgrades with nothing lost.
        let store = SqliteStore::open(&path).unwrap();
        assert_eq!(
            crate::schema::version(&store.conn).unwrap(),
            crate::schema::VERSION,
            "{cut}"
        );
        assert_eq!(store.accounts().unwrap(), d2_records(), "{cut}");
        assert_eq!(grants(&store.conn), d2_grants(), "{cut}");
        assert_eq!(counts(&store.conn), before, "{cut}");
    }
}
