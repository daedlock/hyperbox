//! Schema 22 (contract v16e, P-22, HB-233): `oauth_grants` is made again so that `issuer` may
//! be `fastmail`. Every row and column stays byte-equal, the keys, index and foreign key stay,
//! and a cut step leaves schema 21 with every row.
use super::accounts_16::grants;
use super::accounts_18::schema_17;
use super::*;
use hyperbox_core::contract::model::CalendarBackend;
use rusqlite::Connection;
use std::path::Path;

fn endpoint(host: &str, port: u16, security: Security, user: &str) -> Endpoint {
    Endpoint {
        host: host.into(),
        port,
        security,
        user: user.into(),
    }
}

/// An Account on `profile` that signs in with OAuth on IMAP and SMTP at `domain`.
fn oauth_account(profile: ProfileId, address: &str, domain: &str) -> Account {
    let oauth = CredentialRef::OAuth {
        grant: GrantId::Mail,
    };
    Account {
        id: AccountId(0),
        address: address.into(),
        name: "OAuth".into(),
        tone: 4,
        profile,
        identities: vec![],
        mail: ServiceConfig::new(
            MailBackend::Imap(endpoint(
                &format!("imap.{domain}"),
                993,
                Security::Tls,
                address,
            )),
            oauth.clone(),
        ),
        submit: ServiceConfig::new(
            SubmitBackend::Smtp(Smtp {
                endpoint: endpoint(&format!("smtp.{domain}"), 465, Security::Tls, address),
                saves_sent: true,
            }),
            oauth,
        ),
        calendar: Some(ServiceConfig::new(
            CalendarBackend::Graph,
            CredentialRef::SameAsMail,
        )),
        semantics: MailSemantics::folders(),
        settings: serde_json::json!({}),
    }
}

/// A schema 21 store at `path`: the three accounts of D2 with their Google grants, and a
/// Microsoft account (4) with its grant. Two grants have scopes.
fn schema_21(path: &Path) {
    schema_17(path);
    let mut conn = Connection::open(path).unwrap();
    crate::schema::migrate_to(&mut conn, 21).unwrap();
    conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
    let microsoft = oauth_account(ProfileId::Microsoft, "me4@example.com", "example.com");
    conn.execute(
        "INSERT INTO accounts(id, address, name, tone, settings) VALUES (4, ?, 'OAuth', 4, '{}')",
        [&microsoft.address],
    )
    .unwrap();
    crate::accounts::save_services(&conn, AccountId(4), &microsoft).unwrap();
    conn.execute_batch(
        r#"UPDATE oauth_grants SET scopes = '["https://mail.google.com/","é"]'
            WHERE account = 2 AND "grant" = 'mail';
        UPDATE oauth_grants SET scopes = '["offline_access"]' WHERE account = 4;"#,
    )
    .unwrap();
}

/// Every row of `table` with its rowid, each value as SQLite's `quote()` writes it (type and
/// bytes).
fn rows(conn: &Connection, table: &str) -> Vec<String> {
    let columns: Vec<String> = conn
        .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let values = columns
        .iter()
        .map(|c| format!("quote(\"{c}\")"))
        .collect::<Vec<_>>()
        .join(" || ',' || ");
    conn.prepare(&format!(
        "SELECT quote(rowid) || ':' || {values} FROM {table} ORDER BY rowid"
    ))
    .unwrap()
    .query_map([], |r| r.get(0))
    .unwrap()
    .collect::<rusqlite::Result<_>>()
    .unwrap()
}

/// The keys of `oauth_grants`: its columns, index and foreign key.
fn shape(conn: &Connection) -> Vec<String> {
    let mut shape = Vec::new();
    for sql in [
        "SELECT name || ' ' || type || ' ' || \"notnull\" || ' ' || pk
         FROM pragma_table_info('oauth_grants')",
        "SELECT \"unique\" || ' ' || origin || ' ' || partial
         FROM pragma_index_list('oauth_grants')",
        "SELECT \"table\" || ' ' || \"from\" || ' ' || \"to\" || ' ' || on_delete
         FROM pragma_foreign_key_list('oauth_grants')",
        "SELECT type || ' ' || name FROM sqlite_master
         WHERE tbl_name LIKE 'oauth_grants%' AND type <> 'table'",
    ] {
        let mut stmt = conn.prepare(sql).unwrap();
        let part = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
        shape.extend(part.map(Result::unwrap));
    }
    shape
}

fn table_sql(conn: &Connection) -> Vec<String> {
    conn.prepare("SELECT sql FROM sqlite_master WHERE name LIKE 'oauth_grants%' ORDER BY name")
        .unwrap()
        .query_map([], |r| r.get::<_, Option<String>>(0))
        .unwrap()
        .map(|sql| sql.unwrap().unwrap_or_default())
        .collect()
}

fn add_grant(conn: &Connection, account: i64, issuer: &str) -> rusqlite::Result<usize> {
    conn.execute(
        r#"INSERT INTO oauth_grants(account, "grant", issuer) VALUES (?, 'calendar_write', ?)"#,
        rusqlite::params![account, issuer],
    )
}

#[test]
fn step_22_keeps_every_grant_byte_equal() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    schema_21(&path);
    let mut conn = Connection::open(&path).unwrap();
    conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
    let grants_before = rows(&conn, "oauth_grants");
    let accounts_before = rows(&conn, "accounts");
    let shape_before = shape(&conn);
    assert_eq!(grants_before.len(), 4);
    assert!(
        grants_before.iter().any(|g| g.contains("'microsoft'")),
        "{grants_before:?}"
    );

    crate::schema::migrate(&mut conn).unwrap();

    assert_eq!(
        crate::schema::version(&conn).unwrap(),
        crate::schema::VERSION
    );
    assert_eq!(rows(&conn, "oauth_grants"), grants_before);
    assert_eq!(rows(&conn, "accounts"), accounts_before);
    assert_eq!(shape(&conn), shape_before);
    let orphans: i64 = conn
        .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(orphans, 0);
    drop(conn);

    // The accounts still have their grants, and the foreign key still removes them.
    let mut store = SqliteStore::open(&path).unwrap();
    let accounts = store.accounts().unwrap();
    assert_eq!(accounts.len(), 4);
    assert_eq!(accounts[3].profile, ProfileId::Microsoft);
    let held = grants(&store.conn);
    assert_eq!(
        held.iter()
            .map(|(a, g, i, _)| (*a, g.as_str(), i.as_str()))
            .collect::<Vec<_>>(),
        [
            (1, "mail", "google"),
            (2, "calendar_read", "google"),
            (2, "mail", "google"),
            (4, "mail", "microsoft"),
        ]
    );
    store.remove_account(AccountId(4)).unwrap();
    assert_eq!(grants(&store.conn).len(), 3);
}

#[test]
fn after_step_22_a_fastmail_grant_saves_and_an_unknown_issuer_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    schema_21(&path);
    // Schema 21 refuses the issuer.
    let conn = Connection::open(&path).unwrap();
    assert!(add_grant(&conn, 3, "fastmail").is_err());
    drop(conn);

    let mut store = SqliteStore::open(&path).unwrap();
    let mut fastmail = oauth_account(ProfileId::Fastmail, "me5@example.com", "fastmail.com");
    fastmail.calendar = None;
    let id = store.add_account(&fastmail).unwrap();
    assert_eq!(
        grants(&store.conn).last(),
        Some(&(id.0, "mail".into(), "fastmail".into(), None))
    );
    drop(store);

    let store = SqliteStore::open(&path).unwrap();
    assert_eq!(
        store.accounts().unwrap().last(),
        Some(&Account { id, ..fastmail })
    );
    assert_eq!(
        grants(&store.conn).last(),
        Some(&(id.0, "mail".into(), "fastmail".into(), None))
    );
    for issuer in ["yahoo", "Fastmail", ""] {
        let refused = add_grant(&store.conn, 3, issuer).unwrap_err();
        assert!(refused.to_string().contains("CHECK"), "{issuer}: {refused}");
    }
}

/// The step stops in the middle (the old table cannot be dropped), and when a grant has no
/// account: the transaction rolls back, and the store stays at schema 21 with every row.
#[test]
fn a_stopped_step_22_keeps_schema_21_and_every_grant() {
    for cut in ["drop-table", "orphan-grant"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mail.sqlite");
        schema_21(&path);
        let mut conn = Connection::open(&path).unwrap();
        if cut == "orphan-grant" {
            // Written while foreign keys were off; they stay off for the step.
            conn.execute_batch("PRAGMA foreign_keys = OFF;").unwrap();
            add_grant(&conn, 99, "google").unwrap();
        }
        let grants_before = rows(&conn, "oauth_grants");
        let accounts_before = rows(&conn, "accounts");
        let sql_before = table_sql(&conn);
        if cut == "drop-table" {
            conn.authorizer(Some(
                |context: rusqlite::hooks::AuthContext<'_>| match context.action {
                    rusqlite::hooks::AuthAction::DropTable { .. } => {
                        rusqlite::hooks::Authorization::Deny
                    }
                    _ => rusqlite::hooks::Authorization::Allow,
                },
            ))
            .unwrap();
        }

        let stopped = crate::schema::migrate(&mut conn).unwrap_err().to_string();
        let cause = match cut {
            "drop-table" => "not authorized",
            _ => "1 OAuth grants have no account",
        };
        assert!(stopped.contains(cause), "{cut}: {stopped}");
        drop(conn);

        let mut conn = Connection::open(&path).unwrap();
        assert_eq!(crate::schema::version(&conn).unwrap(), 21, "{cut}");
        assert_eq!(rows(&conn, "oauth_grants"), grants_before, "{cut}");
        assert_eq!(rows(&conn, "accounts"), accounts_before, "{cut}");
        assert_eq!(table_sql(&conn), sql_before, "{cut}");

        // Once the cause is gone, the next start upgrades.
        conn.execute("DELETE FROM oauth_grants WHERE account = 99", [])
            .unwrap();
        crate::schema::migrate(&mut conn).unwrap();
        assert_eq!(
            crate::schema::version(&conn).unwrap(),
            crate::schema::VERSION,
            "{cut}"
        );
        assert_eq!(rows(&conn, "oauth_grants").len(), 4, "{cut}");
    }
}
