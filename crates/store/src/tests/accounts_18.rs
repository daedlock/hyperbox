//! Schema 18 (contract v13, P-05c): `provider` and the settings keys that the typed record holds
//! (`imap`, `smtp`, `user`, `auth`, `google_calendar`) go. Every value they held is in the typed
//! columns of step 16; nothing else changes. The checks read the columns at schema 18, and the
//! records after step 19 (`accounts_19`), as the app reads them.
use super::accounts_16::{
    GMAIL, GOOGLE_IMAP, IMAP, counts, d2_grants, d2_records, grants, mail_rows, old_columns,
    schema, three_accounts,
};
use super::*;
use hyperbox_core::contract::model::{
    CalendarBackend, CredentialRef, MailBackend, ProfileId, Security, SubmitBackend,
};
use rusqlite::Connection;
use std::path::Path;

/// The typed columns of every account, as stored.
pub(super) fn typed_columns(conn: &Connection) -> Vec<[String; 6]> {
    conn.prepare(
        "SELECT profile, identities, mail, submit, calendar, semantics FROM accounts ORDER BY id",
    )
    .unwrap()
    .query_map([], |r| {
        Ok([
            r.get(0)?,
            r.get(1)?,
            r.get(2)?,
            r.get(3)?,
            r.get(4)?,
            r.get(5)?,
        ])
    })
    .unwrap()
    .collect::<rusqlite::Result<_>>()
    .unwrap()
}

pub(super) fn columns(conn: &Connection) -> Vec<String> {
    conn.prepare("SELECT name FROM pragma_table_info('accounts')")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

/// A schema 17 store at `path` with the three accounts of D2 and their mail, in WAL mode as
/// the app opens it.
pub(super) fn schema_17(path: &Path) {
    schema(path, 15, &format!("{}{}", three_accounts(), mail_rows()));
    let mut conn = Connection::open(path).unwrap();
    crate::schema::migrate_to(&mut conn, 17).unwrap();
    conn.pragma_update(None, "journal_mode", "WAL").unwrap();
}

/// Each value of a removed column or key is in the typed record of `account`.
fn holds(account: &Account, provider: &str, settings: &serde_json::Value) {
    let what = &account.address;
    match (provider, &account.mail.backend, &account.submit.backend) {
        ("gmail", MailBackend::GmailRest, SubmitBackend::GmailRest) => {}
        ("imap", MailBackend::Imap(imap), SubmitBackend::Smtp(smtp)) => {
            for (key, endpoint) in [("imap", imap), ("smtp", &smtp.endpoint)] {
                let server = &settings[key];
                assert_eq!(server["host"], endpoint.host.as_str(), "{what} {key}");
                assert_eq!(server["port"], endpoint.port, "{what} {key}");
                let security = match endpoint.security {
                    Security::Tls => "tls",
                    Security::StartTls => "starttls",
                };
                assert_eq!(server["security"], security, "{what} {key}");
                assert_eq!(settings["user"], endpoint.user.as_str(), "{what} {key}");
            }
            assert_eq!(
                smtp.saves_sent,
                settings["sent_copy"] == false,
                "{what} sent_copy (step 19)"
            );
        }
        other => panic!("{what}: provider {provider} is not the record's {other:?}"),
    }
    let oauth = matches!(account.mail.credential, CredentialRef::OAuth { .. });
    let google = account.profile == ProfileId::Google && oauth;
    assert_eq!(
        provider == "gmail" || settings["auth"] == "google",
        google,
        "{what} auth"
    );
    assert_eq!(
        settings["google_calendar"] == true,
        account.calendar.as_ref().map(|c| &c.backend) == Some(&CalendarBackend::GoogleApi),
        "{what} calendar"
    );
}

/// The no-data-lost check of the step for a Gmail API, a Google IMAP and a plain IMAP account:
/// every row of every table stays, the typed columns stay byte for byte, each removed value is
/// in them, and the settings keep their other keys.
#[test]
fn step_18_keeps_every_value_of_gmail_google_imap_and_imap() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    schema_17(&path);
    let conn = Connection::open(&path).unwrap();
    let before = counts(&conn);
    let typed = typed_columns(&conn);
    let old = old_columns(&conn);
    let old_grants = grants(&conn);
    drop(conn);
    assert_eq!(
        old,
        [
            (1, "gmail", GMAIL),
            (2, "imap", GOOGLE_IMAP),
            (3, "imap", IMAP)
        ]
        .map(|(id, p, s)| (id, p.to_owned(), s.to_owned()))
    );

    let mut conn = Connection::open(&path).unwrap();
    crate::schema::migrate_to(&mut conn, 18).unwrap();

    assert_eq!(crate::schema::version(&conn).unwrap(), 18);
    assert!(!columns(&conn).contains(&"provider".to_owned()));
    assert_eq!(counts(&conn), before);
    assert_eq!(typed_columns(&conn), typed, "the typed columns stay");
    assert_eq!(grants(&conn), old_grants);
    let kept: Vec<serde_json::Value> = conn
        .prepare("SELECT settings FROM accounts ORDER BY id")
        .unwrap()
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .map(|s| serde_json::from_str(&s.unwrap()).unwrap())
        .collect();
    for (settings, (_, _, old)) in kept.iter().zip(&old) {
        let mut old: serde_json::Value = serde_json::from_str(old).unwrap();
        old.as_object_mut().unwrap().retain(|key, _| {
            !["imap", "smtp", "user", "auth", "google_calendar"].contains(&&**key)
        });
        assert_eq!(settings, &old);
    }
    drop(conn);

    let store = SqliteStore::open(&path).unwrap();
    let accounts = store.accounts().unwrap();
    assert_eq!(accounts, d2_records());
    for (account, (_, provider, settings)) in accounts.iter().zip(&old) {
        let settings: serde_json::Value = serde_json::from_str(settings).unwrap();
        holds(account, provider, &settings);
    }
}

/// A row without its whole typed record would lose where it connects: the step stops and the
/// store stays at schema 17 with every row and column. A service that is `null` or an empty
/// object, and a profile this step does not know, are not whole records (HB-214 review L1).
#[test]
fn step_18_stops_on_an_account_without_its_record() {
    for broken in [
        "mail = NULL",
        "mail = 'null'",
        "mail = '{}'",
        "submit = '\"smtp\"'",
        "calendar = '{}'",
        "identities = '{}'",
        "semantics = '[]'",
        "profile = 'proton'",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mail.sqlite");
        schema_17(&path);
        let mut conn = Connection::open(&path).unwrap();
        conn.execute(&format!("UPDATE accounts SET {broken} WHERE id = 3"), [])
            .unwrap();
        let before = counts(&conn);
        let old = old_columns(&conn);
        let typed = typed_columns_or_null(&conn);

        assert!(
            matches!(
                crate::schema::migrate(&mut conn),
                Err(hyperbox_core::contract::Error::Storage(_))
            ),
            "{broken}"
        );

        assert_eq!(crate::schema::version(&conn).unwrap(), 17, "{broken}");
        assert!(columns(&conn).contains(&"provider".to_owned()), "{broken}");
        assert_eq!(counts(&conn), before, "{broken}");
        assert_eq!(old_columns(&conn), old, "{broken}");
        assert_eq!(typed_columns_or_null(&conn), typed, "{broken}");
    }
}

/// [`typed_columns`] with SQL NULL read as `None`.
fn typed_columns_or_null(conn: &Connection) -> Vec<Vec<Option<String>>> {
    conn.prepare(
        "SELECT profile, identities, mail, submit, calendar, semantics FROM accounts ORDER BY id",
    )
    .unwrap()
    .query_map([], |r| (0..6).map(|i| r.get(i)).collect())
    .unwrap()
    .collect::<rusqlite::Result<_>>()
    .unwrap()
}

const KILL_DB: &str = "HYPERBOX_TEST_UPGRADE_18_DB";
const KILL_AT: &str = "HYPERBOX_TEST_UPGRADE_18_CUT";

/// The step killed (SIGKILL) at each write of its one transaction and at the column drop: the store stays at schema
/// 17 with `provider` and the full settings, and the next start upgrades with nothing lost.
#[test]
fn a_killed_step_18_keeps_schema_17_and_the_next_start_upgrades() {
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
        let at = match cut.as_str() {
            "first-settings" => 1,
            "second-settings" => 2,
            "third-settings" => 3,
            _ => 0,
        };
        if cut == "drop-column" {
            conn.authorizer(Some(|context: rusqlite::hooks::AuthContext<'_>| {
                if matches!(
                    context.action,
                    rusqlite::hooks::AuthAction::AlterTable { .. }
                ) {
                    kill();
                }
                rusqlite::hooks::Authorization::Allow
            }))
            .unwrap();
        } else if at > 0 {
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

    for cut in [
        "first-settings",
        "second-settings",
        "third-settings",
        "drop-column",
        "before-commit",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mail.sqlite");
        schema_17(&path);
        let conn = Connection::open(&path).unwrap();
        let before = counts(&conn);
        let old = old_columns(&conn);
        let typed = typed_columns(&conn);
        drop(conn);
        let name = format!(
            "{}::a_killed_step_18_keeps_schema_17_and_the_next_start_upgrades",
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

        // Nothing of the cut step is left: schema 17, `provider`, the full settings, every row.
        let conn = Connection::open(&path).unwrap();
        assert_eq!(crate::schema::version(&conn).unwrap(), 17, "{cut}");
        assert!(columns(&conn).contains(&"provider".to_owned()), "{cut}");
        assert_eq!(old_columns(&conn), old, "{cut}");
        assert_eq!(typed_columns(&conn), typed, "{cut}");
        assert_eq!(counts(&conn), before, "{cut}");
        drop(conn);

        // The next start upgrades with nothing lost.
        let mut conn = Connection::open(&path).unwrap();
        crate::schema::migrate_to(&mut conn, 18).unwrap();
        assert_eq!(typed_columns(&conn), typed, "{cut}");
        drop(conn);
        let store = SqliteStore::open(&path).unwrap();
        assert_eq!(store.accounts().unwrap(), d2_records(), "{cut}");
        assert_eq!(grants(&store.conn), d2_grants(), "{cut}");
        assert_eq!(counts(&store.conn), before, "{cut}");
    }
}
