//! eM Client: `accounts.dat`, a SQLite database in WAL mode, read in memory with its WAL
//! (`config/sqlite.rs`). Its `AccountsJson` table holds one JSON object for each part of an
//! account: the mail account (address, name, aliases) and, bound to it by
//! `BindingConfigurationUID`, its IMAP or POP, SMTP, calendar and contacts parts. The passwords
//! are not in this file and are never read.
//!
//! eM Client keeps the file locked while it runs: the scan then finds a file that does not
//! read, and no account.

use super::{kind_for, port_or, sign_in};
use crate::client::{Base, Files, Location, MailClient, Profile};
use crate::config::{mailbox, sqlite};
use crate::found::{AccountKind, App, FoundAccount, Install, Server, SignIn};
use crate::roots::Platform::Windows;
use hyperbox_core::contract::model::Security;
use serde_json::Value;

pub(super) struct EmClient;

impl MailClient for EmClient {
    fn app(&self) -> App {
        App {
            id: "emclient",
            name: "eM Client",
        }
    }

    fn locations(&self) -> &'static [Location] {
        // The installer and the Microsoft Store app (eM Client 10 and later, an MSIX package
        // that writes to the real folder) keep the same folder.
        &[Location {
            platform: Windows,
            install: Install::Native,
            base: Base::AppData,
            path: "eM Client",
        }]
    }

    fn accounts(&self, profile: &Profile, files: &mut Files) -> Vec<FoundAccount> {
        let Some(main) = files.read(&profile.dir.join("accounts.dat")) else {
            return Vec::new();
        };
        let wal = files.read(&profile.dir.join("accounts.dat-wal"));
        let Some(db) = sqlite::database(&main, wal.as_deref()) else {
            return Vec::new();
        };
        let parts = parts(&db);
        let mut accounts: Vec<(i64, FoundAccount)> = parts
            .iter()
            .filter(|p| p.kind == "MailAccountConfiguration")
            .filter_map(|mail| {
                let bound: Vec<&Part> = parts.iter().filter(|p| p.binding == mail.key).collect();
                account(mail, &bound).map(|a| (mail.number("Priority").unwrap_or(i64::MAX), a))
            })
            .collect();
        accounts.sort_by_key(|(priority, _)| *priority);
        accounts.into_iter().map(|(_, a)| a).collect()
    }
}

/// One row of `AccountsJson`: its key, its kind (the .NET type's name, `ImapAccountConfiguration`)
/// and its values.
struct Part {
    key: String,
    kind: String,
    binding: String,
    values: Value,
}

impl Part {
    fn text(&self, name: &str) -> Option<&str> {
        self.values
            .get(name)?
            .as_str()
            .filter(|t| !t.trim().is_empty())
    }

    fn number(&self, name: &str) -> Option<i64> {
        self.values.get(name)?.as_i64()
    }
}

fn parts(db: &rusqlite::Connection) -> Vec<Part> {
    let Ok(mut rows) = db.prepare("SELECT key, value FROM AccountsJson") else {
        return Vec::new();
    };
    let Ok(rows) = rows.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
    else {
        return Vec::new();
    };
    rows.filter_map(Result::ok)
        .filter_map(|(key, json)| {
            let mut object: Value = serde_json::from_str(&json).ok()?;
            // "MailClient.Protocols.Imap.ImapAccountConfiguration, MailClient.Protocols.Imap"
            let kind = object
                .get("Type")?
                .as_str()?
                .split(',')
                .next()?
                .rsplit('.')
                .next()?
                .to_owned();
            let values = object.get_mut("TypeValue")?.take();
            let binding = values
                .get("BindingConfigurationUID")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            Some(Part {
                key,
                kind,
                binding,
                values,
            })
        })
        .collect()
}

fn account(mail: &Part, bound: &[&Part]) -> Option<FoundAccount> {
    let (name, address) = mailbox(mail.text("EmailAddress")?)?;
    let part = |kind: &str| bound.iter().find(|p| p.kind == kind).copied();
    let smtp = part("SmtpAccountConfiguration").and_then(|p| server(p, 465, 25));
    let (kind, sign_in) = if let Some(imap) = part("ImapAccountConfiguration") {
        let server = server(imap, 993, 143)?;
        (kind_for(server, smtp), credentials(imap))
    } else if let Some(pop) = part("Pop3AccountConfiguration") {
        (AccountKind::Pop, credentials(pop))
    } else if bound.iter().any(|p| is_microsoft(&p.kind)) {
        (AccountKind::Microsoft, SignIn::OAuth)
    } else {
        // A calendar or contacts account (CalDAV, CardDAV) has no mail.
        return None;
    };
    Some(FoundAccount {
        label: mail
            .text("AccountName")
            .map_or_else(|| address.clone(), str::to_owned),
        display_name: name,
        other_addresses: mail
            .values
            .get("Aliases")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(mailbox)
            .map(|(_, address)| address)
            .collect(),
        address,
        kind,
        sign_in,
    })
}

/// A part that reaches Microsoft's servers: Exchange Web Services, Microsoft Graph.
fn is_microsoft(kind: &str) -> bool {
    ["Exchange", "Ews", "Graph", "Office365"]
        .iter()
        .any(|k| kind.contains(k))
}

fn server(part: &Part, tls: u16, plain: u16) -> Option<Server> {
    let security = match part.text("SSL") {
        Some("UseTlsOnSpecialPort") => Some(Security::Tls),
        Some("UseTlsAlways") => Some(Security::StartTls),
        // "UseTlsIfAvailable" may send the password in plain text: the person checks it.
        _ => None,
    };
    Some(Server {
        host: part.text("Host")?.to_owned(),
        port: port_or(part.number("Port"), security, tls, plain),
        security,
        user: credential(part, "Username").unwrap_or_default().to_owned(),
    })
}

fn credential<'a>(part: &'a Part, name: &str) -> Option<&'a str> {
    part.values.get("Credentials")?.get(name)?.as_str()
}

/// The sign-in of a part: a password, OAuth, or another kind (a certificate, NTLM).
fn credentials(part: &Part) -> SignIn {
    let kind = credential(part, "Type").unwrap_or_default();
    sign_in(
        kind.to_ascii_lowercase().contains("oauth"),
        kind == "Password",
    )
}
