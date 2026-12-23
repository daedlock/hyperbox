//! Outlook for Windows, the classic app (Microsoft 365, Office 2013 and later): its mail
//! profiles are in the registry, `HKCU\Software\Microsoft\Office\<version>\Outlook\Profiles`,
//! one key for each profile, with one key for each account under the account manager's key.
//! The passwords are in the Credential Manager and are never read.
//!
//! An account's strings are UTF-16 in binary values. Outlook leaves a value out when it is the
//! default: no port, no security, no SMTP user.

use super::{kind_for, port_or};
use crate::client::{Base, Files, Location, MailClient, Profile};
use crate::config::registry::RegTree;
use crate::found::{AccountKind, App, FoundAccount, Install, Server, SignIn};
use crate::roots::Platform::Windows;
use hyperbox_core::contract::model::Security;
use std::path::Path;

pub(super) struct Outlook;

/// The key of a profile that holds its mail accounts (the account manager's).
const ACCOUNTS: &str = "9375CFF0413111d3B88A00104B2A6676";

/// The `clsid` of each kind of account (Outlook's account manager, `CLSID_OlkIMAP4Account` and
/// the others).
const POP: &str = "{ED475411-B0D6-11D2-8C3B-00104B2A6676}";
const IMAP: &str = "{ED475412-B0D6-11D2-8C3B-00104B2A6676}";
/// Exchange: Microsoft 365 and Outlook.com accounts.
const EXCHANGE: &str = "{ED475414-B0D6-11D2-8C3B-00104B2A6676}";

impl MailClient for Outlook {
    fn app(&self) -> App {
        App {
            id: "outlook",
            name: "Outlook",
        }
    }

    fn locations(&self) -> &'static [Location] {
        &[
            // Outlook 2016, 2019, 2021, 2024 and Microsoft 365.
            Location {
                platform: Windows,
                install: Install::Native,
                base: Base::Registry,
                path: "Software/Microsoft/Office/16.0/Outlook/Profiles",
            },
            // Outlook 2013.
            Location {
                platform: Windows,
                install: Install::Native,
                base: Base::Registry,
                path: "Software/Microsoft/Office/15.0/Outlook/Profiles",
            },
        ]
    }

    /// Each key under `Profiles` is a profile ("Outlook").
    fn profiles(&self, dir: &Path, files: &mut Files) -> Vec<Profile> {
        let Some(tree) = files.registry(dir) else {
            return Vec::new();
        };
        tree.keys("")
            .into_iter()
            .map(|name| Profile {
                dir: dir.join(&name),
                name,
            })
            .collect()
    }

    fn accounts(&self, profile: &Profile, files: &mut Files) -> Vec<FoundAccount> {
        let Some(tree) = files.registry(&profile.dir) else {
            return Vec::new();
        };
        tree.keys(ACCOUNTS)
            .into_iter()
            .filter_map(|key| account(&tree, &format!("{ACCOUNTS}\\{key}")))
            .collect()
    }
}

fn account(tree: &RegTree, key: &str) -> Option<FoundAccount> {
    let text = |name| tree.text(key, name).filter(|t| !t.trim().is_empty());
    let number = |name| tree.number(key, name);
    let clsid = text("clsid")?;
    let label = text("Account Name");
    // An Exchange account may name only its address, as its account name.
    let address = text("Email").or_else(|| label.clone().filter(|l| l.contains('@')))?;
    let (kind, sign_in) = if clsid.eq_ignore_ascii_case(EXCHANGE) {
        (AccountKind::Microsoft, SignIn::OAuth)
    } else if clsid.eq_ignore_ascii_case(POP) {
        (AccountKind::Pop, spa(number("POP3 Use SPA")))
    } else if clsid.eq_ignore_ascii_case(IMAP) {
        let security = security(number("IMAP Use SSL"), number("IMAP Port"), 993);
        let imap = Server {
            host: text("IMAP Server").unwrap_or_default(),
            port: port_or(number("IMAP Port").map(i64::from), security, 993, 143),
            security,
            user: text("IMAP User").unwrap_or_default(),
        };
        let smtp = smtp(tree, key, &imap.user);
        (kind_for(imap, smtp), spa(number("IMAP Use SPA")))
    } else {
        // LDAP, an old Hotmail (HTTP) account, a data file: no mail account.
        return None;
    };
    Some(FoundAccount {
        label: label.unwrap_or_else(|| address.clone()),
        display_name: text("Display Name"),
        address,
        kind,
        sign_in,
        other_addresses: Vec::new(),
    })
}

/// The SMTP server, with the incoming user unless the account logs on to SMTP with its own
/// (`SMTP Auth Method` 2).
fn smtp(tree: &RegTree, key: &str, incoming_user: &str) -> Option<Server> {
    let host = tree
        .text(key, "SMTP Server")
        .filter(|h| !h.trim().is_empty())?;
    let port = tree.number(key, "SMTP Port");
    let security = security(tree.number(key, "SMTP Secure Connection"), port, 465);
    let user = match tree.number(key, "SMTP Auth Method") {
        Some(2) => tree.text(key, "SMTP User").unwrap_or_default(),
        _ => incoming_user.to_owned(),
    };
    Some(Server {
        host,
        port: port_or(port.map(i64::from), security, 465, 25),
        security,
        user,
    })
}

/// Outlook's encryption choice: 0 none, 1 SSL/TLS, 2 STARTTLS, 3 automatic (TLS on the TLS
/// port, else STARTTLS). No value is none.
fn security(choice: Option<u32>, port: Option<u32>, tls_port: u32) -> Option<Security> {
    match choice {
        Some(1) => Some(Security::Tls),
        Some(2) => Some(Security::StartTls),
        Some(3) if port.is_none_or(|p| p == tls_port) => Some(Security::Tls),
        Some(3) => Some(Security::StartTls),
        _ => None,
    }
}

/// Secure Password Authentication (NTLM) is not a password that Hyperbox can send.
fn spa(on: Option<u32>) -> SignIn {
    if on == Some(1) {
        SignIn::Other
    } else {
        SignIn::Password
    }
}
