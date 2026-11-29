//! Migration 16 as it ships (P-05a), frozen: never edit it. Contract v13 (docs/adr/0016 D2,
//! D10): each account gets its typed services, made once from `provider` and `settings`, and
//! `oauth_grants` names the keyring secrets the accounts have today. `provider` and `settings`
//! stay as they are. The JSON it reads (the old settings) and writes ([`json`]) is frozen here,
//! so a later contract change cannot change what this step does.
use hyperbox_core::contract::Result;
use json::{Archive, Backend, Credential, Endpoint, Grant, Issuer, Profile, Semantics, Service};
use rusqlite::{Connection, params};

use crate::{Db, codec};

/// The account values of contract v13 (`hyperbox_core::contract::model` at P-05a), with only
/// what this step writes.
mod json {
    use serde::Serialize;

    #[derive(Clone, Copy, PartialEq, Serialize)]
    #[serde(rename_all = "snake_case")]
    pub(super) enum Profile {
        Google,
        Microsoft,
        Generic,
    }

    #[derive(Clone, Copy, Serialize)]
    #[serde(rename_all = "snake_case")]
    pub(super) enum Issuer {
        Google,
        Microsoft,
    }

    #[derive(Serialize)]
    pub(super) struct Service {
        pub backend: Backend,
        pub credential: Credential,
        pub discovered: serde_json::Value,
    }

    /// `MailBackend`, `SubmitBackend` and `CalendarBackend` of v13 in one: their JSON names do
    /// not overlap.
    #[derive(Serialize)]
    #[serde(rename_all = "snake_case")]
    pub(super) enum Backend {
        Imap(Endpoint),
        Smtp(Endpoint),
        GmailRest,
        GoogleApi,
    }

    #[derive(Serialize)]
    pub(super) struct Endpoint {
        pub host: String,
        pub port: u16,
        pub security: &'static str,
        pub user: String,
    }

    #[derive(Clone, Copy, PartialEq, Serialize)]
    #[serde(rename_all = "snake_case")]
    pub(super) enum Credential {
        Password,
        #[serde(rename = "oauth")]
        OAuth {
            grant: Grant,
        },
    }

    #[derive(Clone, Copy, PartialEq, Serialize)]
    #[serde(rename_all = "snake_case")]
    pub(super) enum Grant {
        Mail,
        CalendarRead,
    }

    #[derive(Serialize)]
    pub(super) struct Semantics {
        pub labels: bool,
        pub archive: Archive,
        pub max_connections: u8,
        /// Seconds.
        pub poll: u64,
    }

    #[derive(Serialize)]
    #[serde(rename_all = "snake_case")]
    pub(super) enum Archive {
        RemoveInbox,
        MoveToArchive,
    }
}

/// The typed record of one account.
struct Record {
    profile: Profile,
    mail: Service,
    submit: Service,
    calendar: Option<Service>,
    semantics: Semantics,
}

/// The rules of `Account::uses_google_oauth`, `supports_google` and `connected` (app) and
/// `ImapSettings` (imap) as they were at schema 15.
fn record(provider: &str, address: &str, settings: &serde_json::Value) -> Record {
    let auth = settings.get("auth").and_then(|a| a.as_str());
    let calendar = settings["google_calendar"].as_bool() == Some(true);
    let google_host = settings["imap"]["host"].as_str().is_some_and(|host| {
        host.eq_ignore_ascii_case("imap.gmail.com")
            || host.eq_ignore_ascii_case("imap.googlemail.com")
    });
    let oauth = Credential::OAuth { grant: Grant::Mail };
    let (profile, credential) = match (provider, auth) {
        ("gmail", _) | (_, Some("google")) => (Profile::Google, oauth),
        (_, Some("microsoft")) => (Profile::Microsoft, oauth),
        _ if google_host || calendar => (Profile::Google, Credential::Password),
        _ => (Profile::Generic, Credential::Password),
    };
    let (mail, submit) = if provider == "gmail" {
        (Backend::GmailRest, Backend::GmailRest)
    } else {
        (
            Backend::Imap(endpoint(settings, "imap", address)),
            Backend::Smtp(endpoint(settings, "smtp", address)),
        )
    };
    let service = |backend, credential| Service {
        backend,
        credential,
        discovered: serde_json::Value::Null,
    };
    let google = credential == oauth && profile == Profile::Google;
    let microsoft = credential == oauth && profile == Profile::Microsoft;
    Record {
        profile,
        mail: service(mail, credential),
        submit: service(submit, credential),
        calendar: calendar.then(|| {
            service(
                Backend::GoogleApi,
                Credential::OAuth {
                    grant: Grant::CalendarRead,
                },
            )
        }),
        semantics: Semantics {
            labels: google,
            archive: if google {
                Archive::RemoveInbox
            } else {
                Archive::MoveToArchive
            },
            max_connections: if microsoft { 3 } else { 4 },
            poll: if microsoft { 120 } else { 60 },
        },
    }
}

/// A server of the old IMAP settings. A key that is missing or of another type stays empty:
/// such an account never synced, and it loads as before.
fn endpoint(settings: &serde_json::Value, server: &str, address: &str) -> Endpoint {
    let server = &settings[server];
    Endpoint {
        host: server["host"].as_str().unwrap_or_default().to_owned(),
        port: server["port"]
            .as_u64()
            .and_then(|p| u16::try_from(p).ok())
            .unwrap_or_default(),
        security: match server["security"].as_str() {
            Some("starttls") => "starttls",
            _ => "tls",
        },
        user: settings["user"].as_str().unwrap_or(address).to_owned(),
    }
}

/// The grants a record's services use, with the profile's issuer.
fn grants(record: &Record) -> Vec<(Grant, Issuer)> {
    let issuer = match record.profile {
        Profile::Google => Issuer::Google,
        Profile::Microsoft => Issuer::Microsoft,
        Profile::Generic => return Vec::new(),
    };
    let mut grants = Vec::new();
    let services = [
        Some(&record.mail),
        Some(&record.submit),
        record.calendar.as_ref(),
    ];
    for service in services.into_iter().flatten() {
        if let Credential::OAuth { grant } = service.credential
            && !grants.contains(&grant)
        {
            grants.push(grant);
        }
    }
    grants.into_iter().map(|g| (g, issuer)).collect()
}

pub(super) fn upgrade(db: &Connection) -> Result<()> {
    db.execute_batch(
        r#"
        ALTER TABLE accounts ADD COLUMN profile TEXT;
        ALTER TABLE accounts ADD COLUMN identities TEXT;
        ALTER TABLE accounts ADD COLUMN mail TEXT;
        ALTER TABLE accounts ADD COLUMN submit TEXT;
        ALTER TABLE accounts ADD COLUMN calendar TEXT;
        ALTER TABLE accounts ADD COLUMN semantics TEXT;
        -- One OAuth refresh token of an account. Its keyring name comes from `grant`
        -- (hyperbox-auth `SecretKind::from(GrantId)`). `scopes`: a JSON list, NULL when the
        -- grant was made before Hyperbox kept it.
        CREATE TABLE oauth_grants (
            account INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
            "grant" TEXT NOT NULL CHECK ("grant" IN ('mail', 'calendar_read', 'calendar_write')),
            issuer TEXT NOT NULL CHECK (issuer IN ('google', 'microsoft')),
            scopes TEXT,
            PRIMARY KEY (account, "grant")
        );
        "#,
    )
    .db()?;
    let accounts: Vec<(i64, String, String, String)> = db
        .prepare("SELECT id, provider, address, settings FROM accounts ORDER BY id")
        .db()?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .db()?
        .collect::<rusqlite::Result<_>>()
        .db()?;
    for (id, provider, address, settings) in accounts {
        let settings = serde_json::from_str(&settings).unwrap_or(serde_json::Value::Null);
        let record = record(&provider, &address, &settings);
        db.execute(
            "UPDATE accounts SET profile = ?, identities = ?, mail = ?, submit = ?,
                calendar = ?, semantics = ? WHERE id = ?",
            params![
                codec::word(&record.profile)?,
                "[]",
                codec::json(&record.mail)?,
                codec::json(&record.submit)?,
                codec::json(&record.calendar)?,
                codec::json(&record.semantics)?,
                id,
            ],
        )
        .db()?;
        for (grant, issuer) in grants(&record) {
            db.execute(
                r#"INSERT INTO oauth_grants(account, "grant", issuer) VALUES (?, ?, ?)"#,
                params![id, codec::word(&grant)?, codec::word(&issuer)?],
            )
            .db()?;
        }
    }
    Ok(())
}
