//! Schema 16 (contract v13): the typed Account record. The step fills `profile`,
//! `identities`, `mail`, `submit`, `calendar` and `semantics` from `provider` + `settings`, and
//! `oauth_grants` names the keyring secrets the accounts have. Nothing else changes. Step 18
//! (`accounts_18`) then drops `provider` and the settings keys the record holds, and
//! step 19 (`accounts_19`) moves `sent_copy` into the submit service.
use super::*;
use hyperbox_auth::{MemorySecrets, SecretKind, Secrets};
use hyperbox_core::contract::model::{
    ArchiveMode, CalendarBackend, CredentialRef, Endpoint, GrantId, MailBackend, MailSemantics,
    ProfileId, Security, ServiceConfig, Smtp, SubmitBackend,
};
use rusqlite::Connection;
use std::path::Path;
use std::time::Duration;

pub(super) const GMAIL: &str = r#"{"sync_days":30}"#;
pub(super) const GOOGLE_IMAP: &str = r#"{"imap":{"host":"imap.gmail.com","port":993,"security":"tls"},"smtp":{"host":"smtp.gmail.com","port":465,"security":"tls"},"user":"me2@example.com","sent_copy":false,"auth":"google","google_calendar":true}"#;
pub(super) const IMAP: &str = r#"{"imap":{"host":"imap.example.com","port":993,"security":"tls"},"smtp":{"host":"smtp.example.com","port":587,"security":"starttls"},"user":"me3","sent_copy":true}"#;

/// The three accounts of an old store: Gmail over the API, Gmail over IMAP with a Google
/// sign-in and its calendar, and a password IMAP account.
pub(super) fn three_accounts() -> String {
    format!(
        "INSERT INTO accounts(id, provider, address, name, tone, settings) VALUES
            (1, 'gmail', 'me1@example.com', 'Personal', 1, '{GMAIL}'),
            (2, 'imap', 'me2@example.com', 'Work', 2, '{GOOGLE_IMAP}'),
            (3, 'imap', 'me3@example.com', 'Club', 3, '{IMAP}');"
    )
}

/// A database of schema `version` at `path`, then `sql`.
pub(super) fn schema(path: &Path, version: u32, sql: &str) {
    let mut conn = Connection::open(path).unwrap();
    crate::schema::migrate_to(&mut conn, version).unwrap();
    conn.execute_batch(sql).unwrap();
}

fn endpoint(host: &str, port: u16, security: Security, user: &str) -> Endpoint {
    Endpoint {
        host: host.into(),
        port,
        security,
        user: user.into(),
    }
}

fn semantics(labels: bool) -> MailSemantics {
    MailSemantics {
        labels,
        archive: if labels {
            ArchiveMode::RemoveInbox
        } else {
            ArchiveMode::MoveToArchive
        },
        max_connections: 4,
        poll: Duration::from_secs(60),
    }
}

/// The three records of docs/adr/0016 D2, written out by hand, as step 19 leaves them: the
/// preferences in the settings, and `sent_copy` as `saves_sent`.
pub(super) fn d2_records() -> Vec<Account> {
    let oauth = |grant| CredentialRef::OAuth { grant };
    let json = |s: &str| serde_json::from_str::<serde_json::Value>(s).unwrap();
    vec![
        Account {
            id: AccountId(1),
            address: "me1@example.com".into(),
            name: "Personal".into(),
            tone: 1,
            profile: ProfileId::Google,
            identities: vec![],
            mail: ServiceConfig::new(MailBackend::GmailRest, oauth(GrantId::Mail)),
            submit: ServiceConfig::new(SubmitBackend::GmailRest, oauth(GrantId::Mail)),
            calendar: None,
            semantics: semantics(true),
            settings: json(GMAIL),
        },
        Account {
            id: AccountId(2),
            address: "me2@example.com".into(),
            name: "Work".into(),
            tone: 2,
            profile: ProfileId::Google,
            identities: vec![],
            mail: ServiceConfig::new(
                MailBackend::Imap(endpoint(
                    "imap.gmail.com",
                    993,
                    Security::Tls,
                    "me2@example.com",
                )),
                oauth(GrantId::Mail),
            ),
            submit: ServiceConfig::new(
                SubmitBackend::Smtp(Smtp {
                    endpoint: endpoint("smtp.gmail.com", 465, Security::Tls, "me2@example.com"),
                    saves_sent: true,
                }),
                oauth(GrantId::Mail),
            ),
            calendar: Some(ServiceConfig::new(
                CalendarBackend::GoogleApi,
                oauth(GrantId::CalendarRead),
            )),
            semantics: semantics(true),
            settings: json("{}"),
        },
        Account {
            id: AccountId(3),
            address: "me3@example.com".into(),
            name: "Club".into(),
            tone: 3,
            profile: ProfileId::Generic,
            identities: vec![],
            mail: ServiceConfig::new(
                MailBackend::Imap(endpoint("imap.example.com", 993, Security::Tls, "me3")),
                CredentialRef::Password,
            ),
            submit: ServiceConfig::new(
                SubmitBackend::Smtp(Smtp {
                    endpoint: endpoint("smtp.example.com", 587, Security::StartTls, "me3"),
                    saves_sent: false,
                }),
                CredentialRef::Password,
            ),
            calendar: None,
            semantics: semantics(false),
            settings: json("{}"),
        },
    ]
}

pub(super) fn grants(conn: &Connection) -> Vec<(i64, String, String, Option<String>)> {
    let mut stmt = conn
        .prepare("SELECT account, \"grant\", issuer, scopes FROM oauth_grants ORDER BY account, \"grant\"")
        .unwrap();
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

pub(super) fn d2_grants() -> Vec<(i64, String, String, Option<String>)> {
    [(1, "mail"), (2, "calendar_read"), (2, "mail")]
        .into_iter()
        .map(|(a, g)| (a, g.into(), "google".into(), None))
        .collect()
}

/// `provider` and `settings` of every account, as stored before step 18.
pub(super) fn old_columns(conn: &Connection) -> Vec<(i64, String, String)> {
    let mut stmt = conn
        .prepare("SELECT id, provider, settings FROM accounts ORDER BY id")
        .unwrap();
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn a_schema_15_store_migrates_gmail_google_imap_and_imap_to_the_d2_records() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    schema(&path, 15, &three_accounts());
    let before = old_columns(&Connection::open(&path).unwrap());
    let mut conn = Connection::open(&path).unwrap();
    crate::schema::migrate_to(&mut conn, 17).unwrap();
    assert_eq!(old_columns(&conn), before, "provider and settings stay");
    drop(conn);

    let store = SqliteStore::open(&path).unwrap();

    assert_eq!(store.accounts().unwrap(), d2_records());
    assert_eq!(grants(&store.conn), d2_grants());
}

/// The record `Account::from_settings` made at contract v13 from `provider` and
/// `settings`, before schema 18 removed it: the rules a migrated account must keep.
fn v13_record(
    id: AccountId,
    provider: &str,
    address: &str,
    settings: &serde_json::Value,
) -> Account {
    let auth = settings.get("auth").and_then(|a| a.as_str());
    let calendar = settings["google_calendar"].as_bool() == Some(true);
    let google_host = settings["imap"]["host"].as_str().is_some_and(|host| {
        host.eq_ignore_ascii_case("imap.gmail.com")
            || host.eq_ignore_ascii_case("imap.googlemail.com")
    });
    let oauth = CredentialRef::OAuth {
        grant: GrantId::Mail,
    };
    let (profile, credential) = match (provider, auth) {
        ("gmail", _) | (_, Some("google")) => (ProfileId::Google, oauth.clone()),
        (_, Some("microsoft")) => (ProfileId::Microsoft, oauth.clone()),
        _ if google_host || calendar => (ProfileId::Google, CredentialRef::Password),
        _ => (ProfileId::Generic, CredentialRef::Password),
    };
    let endpoint = |server: &str| {
        let server = &settings[server];
        Endpoint {
            host: server["host"].as_str().unwrap_or_default().to_owned(),
            port: server["port"]
                .as_u64()
                .and_then(|p| u16::try_from(p).ok())
                .unwrap_or_default(),
            security: match server["security"].as_str() {
                Some("starttls") => Security::StartTls,
                _ => Security::Tls,
            },
            user: settings["user"].as_str().unwrap_or(address).to_owned(),
        }
    };
    let (mail, submit) = if provider == "gmail" {
        (MailBackend::GmailRest, SubmitBackend::GmailRest)
    } else {
        (
            MailBackend::Imap(endpoint("imap")),
            // Step 19: only the JSON `false` said that the server keeps the Sent copy.
            SubmitBackend::Smtp(Smtp {
                endpoint: endpoint("smtp"),
                saves_sent: settings["sent_copy"] == false,
            }),
        )
    };
    let microsoft = credential == oauth && profile == ProfileId::Microsoft;
    let mut semantics = semantics(credential == oauth && profile == ProfileId::Google);
    if microsoft {
        semantics.max_connections = 3;
        semantics.poll = Duration::from_secs(120);
    }
    Account {
        id,
        address: address.into(),
        name: "A".into(),
        tone: 1,
        profile,
        identities: vec![],
        mail: ServiceConfig::new(mail, credential.clone()),
        submit: ServiceConfig::new(submit, credential),
        calendar: calendar.then(ServiceConfig::google_calendar),
        semantics,
        settings: settings.clone(),
    }
}

/// Each settings shape an older Hyperbox wrote loads with the record of the contract v13 rules.
/// Steps 18 and 19 then keep only the keys that are not in the record.
#[test]
fn old_settings_json_loads() {
    let imap_with = |extra: &str| format!("{},{extra}}}", &IMAP[..IMAP.len() - 1]);
    let shapes: Vec<(&str, String)> = vec![
        ("gmail", GMAIL.into()),
        ("gmail", "{}".into()),
        ("gmail", "null".into()),
        ("gmail", r#"{"demo":true}"#.into()),
        ("imap", GOOGLE_IMAP.into()),
        ("imap", IMAP.into()),
        // Being added (`adding::pending`), with the sync window.
        ("imap", imap_with(r#""adding":true,"sync_days":90"#)),
        // Gmail over IMAP with an app password, and that account with its Google calendar.
        ("imap", IMAP.replace("imap.example.com", "imap.gmail.com")),
        (
            "imap",
            imap_with(r#""google_calendar":true"#)
                .replace("imap.example.com", "imap.googlemail.com"),
        ),
        // The Microsoft account of the Graph probe, made by hand.
        ("imap", r#"{"auth":"microsoft"}"#.into()),
        // Settings that never parsed as IMAP settings: the account never synced.
        ("imap", r#"{"imap":1,"smtp":"x","user":7}"#.into()),
        (
            "imap",
            r#"{"imap":{"host":"h.example.com","port":70000,"security":"starttls"}}"#.into(),
        ),
        ("imap", "[]".into()),
    ];
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    let rows: Vec<String> = shapes
        .iter()
        .enumerate()
        .map(|(i, (p, s))| format!("({}, '{p}', 'me{i}@example.com', 'A', 1, '{s}')", i + 1))
        .collect();
    schema(
        &path,
        15,
        &format!(
            "INSERT INTO accounts(id, provider, address, name, tone, settings) VALUES {};",
            rows.join(",")
        ),
    );

    let store = SqliteStore::open(&path).unwrap();
    let loaded = store.accounts().unwrap();

    assert_eq!(loaded.len(), shapes.len());
    for (account, (provider, settings)) in loaded.iter().zip(&shapes) {
        let mut settings: serde_json::Value = serde_json::from_str(settings).unwrap();
        let expected = v13_record(account.id, provider, &account.address, &settings);
        if let Some(settings) = settings.as_object_mut() {
            for key in [
                "imap",
                "smtp",
                "user",
                "auth",
                "google_calendar",
                "sent_copy",
            ] {
                settings.remove(key);
            }
        }
        assert_eq!(
            account,
            &Account {
                settings,
                ..expected
            },
            "{provider} {:?}",
            shapes
        );
    }
    let microsoft = &loaded[9];
    assert_eq!(microsoft.profile, ProfileId::Microsoft);
    assert_eq!(microsoft.semantics.max_connections, 3);
    assert_eq!(microsoft.semantics.poll, Duration::from_secs(120));
    let app_password = &loaded[7];
    assert_eq!(app_password.profile, ProfileId::Google);
    assert_eq!(app_password.mail.credential, CredentialRef::Password);
    assert!(!app_password.semantics.labels, "as before: no Gmail labels");
    assert_eq!(
        grants(&store.conn)
            .into_iter()
            .filter(|g| g.0 == 9 || g.0 == 10)
            .collect::<Vec<_>>(),
        vec![
            (9, "calendar_read".into(), "google".into(), None),
            (10, "mail".into(), "microsoft".into(), None),
        ]
    );
}

/// The JSON that step 16 writes is fixed: later code must read exactly this.
#[test]
fn migration_16_writes_the_json_of_schema_16() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    schema(&path, 15, &three_accounts());
    let mut conn = Connection::open(&path).unwrap();
    crate::schema::migrate_to(&mut conn, 16).unwrap();

    let mut stmt = conn
        .prepare(
            "SELECT profile, identities, mail, submit, calendar, semantics FROM accounts
             ORDER BY id",
        )
        .unwrap();
    let rows: Vec<[String; 6]> = stmt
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
        .unwrap();
    let oauth_mail = r#"{"oauth":{"grant":"mail"}}"#;
    let gmail_semantics =
        r#"{"labels":true,"archive":"remove_inbox","max_connections":4,"poll":60}"#;
    assert_eq!(
        rows,
        [
            [
                "google".to_string(),
                "[]".into(),
                format!(r#"{{"backend":"gmail_rest","credential":{oauth_mail},"discovered":null}}"#),
                format!(r#"{{"backend":"gmail_rest","credential":{oauth_mail},"discovered":null}}"#),
                "null".into(),
                gmail_semantics.into(),
            ],
            [
                "google".into(),
                "[]".into(),
                format!(
                    r#"{{"backend":{{"imap":{{"host":"imap.gmail.com","port":993,"security":"tls","user":"me2@example.com"}}}},"credential":{oauth_mail},"discovered":null}}"#
                ),
                format!(
                    r#"{{"backend":{{"smtp":{{"host":"smtp.gmail.com","port":465,"security":"tls","user":"me2@example.com"}}}},"credential":{oauth_mail},"discovered":null}}"#
                ),
                r#"{"backend":"google_api","credential":{"oauth":{"grant":"calendar_read"}},"discovered":null}"#.into(),
                gmail_semantics.into(),
            ],
            [
                "generic".into(),
                "[]".into(),
                r#"{"backend":{"imap":{"host":"imap.example.com","port":993,"security":"tls","user":"me3"}},"credential":"password","discovered":null}"#.into(),
                r#"{"backend":{"smtp":{"host":"smtp.example.com","port":587,"security":"starttls","user":"me3"}},"credential":"password","discovered":null}"#.into(),
                "null".into(),
                r#"{"labels":false,"archive":"move_to_archive","max_connections":4,"poll":60}"#.into(),
            ],
        ]
    );
}

/// Rows of every mail table, by table.
pub(super) fn counts(conn: &Connection) -> Vec<(&'static str, i64)> {
    [
        "accounts",
        "folders",
        "threads",
        "messages",
        "bodies",
        "message_refs",
        "message_folders",
        "calendars",
    ]
    .into_iter()
    .map(|t| {
        let n = conn
            .query_row(&format!("SELECT count(*) FROM {t}"), [], |r| r.get(0))
            .unwrap();
        (t, n)
    })
    .collect()
}

/// Mail of each account: a folder, a thread with two messages (one body, one reference), and
/// a calendar.
pub(super) fn mail_rows() -> String {
    (1..=3)
        .map(|a| {
            format!(
                "INSERT INTO folders(id, account, remote_id, name, role)
                    VALUES({a}, {a}, 'INBOX', 'Inbox', 'inbox');
                 INSERT INTO threads(id, account, date, subject, count)
                    VALUES({a}, {a}, 100, 'Hello', 2);
                 INSERT INTO messages(id, account, thread, remote_id, message_id, refs, subject,
                    sender, reply_to, to_list, cc_list, date, snippet, seen, starred, answered,
                    draft, attachments, has_attachments, automated, size)
                    VALUES({m1}, {a}, {a}, 'r{m1}', 'm{m1}@example.com', '[]', 'Hello', '{{}}',
                        '[]', '[]', '[]', 100, '', 0, 0, 0, 0, '[]', 0, 0, 10),
                        ({m2}, {a}, {a}, 'r{m2}', 'm{m2}@example.com', '[\"m{m1}@example.com\"]',
                        'Re: Hello', '{{}}', '[]', '[]', '[]', 101, '', 1, 0, 0, 0, '[]', 0, 0, 10);
                 INSERT INTO bodies(message, text) VALUES({m1}, 'Hi');
                 INSERT INTO message_refs(message, ref) VALUES({m2}, 'm{m1}@example.com');
                 INSERT INTO message_folders(message, folder) VALUES({m1}, {a}), ({m2}, {a});
                 INSERT INTO calendars(id, account, remote_id, name) VALUES({a}, {a}, 'primary', 'Cal');",
                m1 = a * 10,
                m2 = a * 10 + 1,
            )
        })
        .collect()
}

/// The keyring secret a credential names (`SameAsMail`: the mail service's).
fn secret(account: &Account, credential: &CredentialRef) -> SecretKind {
    match credential {
        CredentialRef::Password => SecretKind::Password,
        CredentialRef::CalendarPassword => SecretKind::CalendarPassword,
        CredentialRef::OAuth { grant } => SecretKind::from(*grant),
        CredentialRef::SameAsMail => secret(account, &account.mail.credential),
        CredentialRef::NoSecret => unreachable!("the migrated accounts all have a secret"),
    }
}

fn load(secrets: &MemorySecrets, account: AccountId, kind: SecretKind) -> Option<String> {
    let mut future = secrets.load(account, kind);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    match future.as_mut().poll(&mut context) {
        std::task::Poll::Ready(secret) => secret.unwrap(),
        std::task::Poll::Pending => panic!("memory secrets are ready at once"),
    }
}

#[test]
fn a_schema_13_store_upgrades_with_every_account_secret_and_row() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    // An event in each calendar, in the table of schema 13.
    let events = "INSERT INTO calendar_events(calendar, uid, title, starts_ms, ends_ms, timezone)
        VALUES(1, 'e1', 'Event', 100, 200, 'UTC'), (2, 'e2', 'Event', 100, 200, 'UTC'),
            (3, 'e3', 'Event', 100, 200, 'UTC');";
    schema(
        &path,
        13,
        &format!("{}{}{events}", three_accounts(), mail_rows()),
    );
    let before = counts(&Connection::open(&path).unwrap());
    // The keyring as the old app filled it, by account id and kind.
    let secrets = MemorySecrets::new();
    let old = [
        (1, SecretKind::RefreshToken),
        (2, SecretKind::RefreshToken),
        (2, SecretKind::CalendarRefreshToken),
        (3, SecretKind::Password),
    ];
    for (id, kind) in old {
        let mut stored = secrets.store(AccountId(id), kind, "s");
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(stored.as_mut().poll(&mut context).is_ready());
    }

    let store = SqliteStore::open(&path).unwrap();

    assert_eq!(
        crate::schema::version(&store.conn).unwrap(),
        crate::schema::VERSION
    );
    assert_eq!(counts(&store.conn), before);
    assert_eq!(store.accounts().unwrap(), d2_records());
    let events = store
        .calendar_events(0, i64::MAX, "2000-01-01", "2100-01-01")
        .unwrap();
    assert_eq!(events.len(), 3);
    for account in store.accounts().unwrap() {
        let mut credentials = vec![&account.mail.credential, &account.submit.credential];
        credentials.extend(account.calendar.as_ref().map(|c| &c.credential));
        for credential in credentials {
            let kind = secret(&account, credential);
            assert_eq!(
                load(&secrets, account.id, kind).as_deref(),
                Some("s"),
                "account {} finds its {kind:?}",
                account.id.0
            );
        }
    }
    for (account, grant, _, _) in grants(&store.conn) {
        let grant: GrantId = serde_json::from_value(grant.into()).unwrap();
        assert!(load(&secrets, AccountId(account), SecretKind::from(grant)).is_some());
    }
}

const KILL_DB: &str = "HYPERBOX_TEST_UPGRADE_16_DB";
const KILL_AT: &str = "HYPERBOX_TEST_UPGRADE_16_CUT";

#[test]
fn a_killed_step_16_keeps_schema_15_and_the_next_start_upgrades() {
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
        let (table, at) = match cut.as_str() {
            "first-account" => ("accounts", 1),
            "second-account" => ("accounts", 2),
            "first-grant" => ("oauth_grants", 1),
            _ => ("", 0),
        };
        if at > 0 {
            let mut seen = 0;
            conn.update_hook(Some(move |_, _: &str, t: &str, _| {
                seen += u32::from(t == table);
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
        "first-account",
        "second-account",
        "first-grant",
        "before-commit",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mail.sqlite");
        schema(&path, 15, &format!("{}{}", three_accounts(), mail_rows()));
        // The store in WAL mode, as the app opens it.
        Connection::open(&path)
            .unwrap()
            .pragma_update(None, "journal_mode", "WAL")
            .unwrap();
        let before = counts(&Connection::open(&path).unwrap());
        let old = old_columns(&Connection::open(&path).unwrap());
        let name = format!(
            "{}::a_killed_step_16_keeps_schema_15_and_the_next_start_upgrades",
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

        // Nothing of the cut step is left: schema 15, its columns, every row.
        let conn = Connection::open(&path).unwrap();
        assert_eq!(crate::schema::version(&conn).unwrap(), 15, "{cut}");
        let columns: Vec<String> = conn
            .prepare("SELECT name FROM pragma_table_info('accounts')")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert!(
            !columns.iter().any(|c| c == "profile"),
            "{cut}: {columns:?}"
        );
        let grants_table: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_schema WHERE name = 'oauth_grants'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(grants_table, 0, "{cut}");
        assert_eq!(counts(&conn), before, "{cut}");
        assert_eq!(old_columns(&conn), old, "{cut}");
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

#[test]
fn a_new_account_saves_its_services_and_grants() {
    let mut store = SqliteStore::in_memory().unwrap();
    let mut work = d2_records().remove(1);
    work.calendar = None;
    let id = store.add_account(&work).unwrap();
    assert_eq!(
        store.accounts().unwrap(),
        vec![Account { id, ..work.clone() }]
    );
    assert_eq!(
        grants(&store.conn),
        vec![(id.0, "mail".into(), "google".into(), None)]
    );

    // Connecting the calendar adds its grant; nothing else moves.
    let connected = Account {
        id,
        calendar: Some(ServiceConfig::google_calendar()),
        ..work
    };
    store.update_account(&connected).unwrap();
    assert_eq!(store.accounts().unwrap(), vec![connected.clone()]);
    assert_eq!(
        grants(&store.conn),
        vec![
            (id.0, "calendar_read".into(), "google".into(), None),
            (id.0, "mail".into(), "google".into(), None),
        ]
    );

    // An OAuth credential needs a profile with an issuer.
    let no_issuer = Account {
        profile: ProfileId::Generic,
        ..connected.clone()
    };
    assert!(matches!(
        store.update_account(&no_issuer),
        Err(hyperbox_core::contract::Error::Invalid(_))
    ));
    assert!(matches!(
        store.add_account(&no_issuer),
        Err(hyperbox_core::contract::Error::Invalid(_))
    ));
    assert_eq!(store.accounts().unwrap(), vec![connected]);

    // Removing the account removes its grants.
    store.remove_account(id).unwrap();
    assert_eq!(grants(&store.conn), vec![]);
}
