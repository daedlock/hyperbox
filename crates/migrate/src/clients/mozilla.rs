//! What Thunderbird, Betterbird and SeaMonkey share: `profiles.ini`, each profile's `prefs.js`
//! and `user.js`, and `compatibility.ini`, which names the app that opened a profile last. The
//! passwords (`logins.json`, `key4.db`) are never read.

use super::{kind_for, port_or, sign_in};
use crate::client::{Files, Profile};
use crate::config::ini::Ini;
use crate::config::prefs::Prefs;
use crate::found::{AccountKind, FoundAccount, Server};
use hyperbox_core::contract::model::Security;
use std::path::{Path, PathBuf};

/// Thunderbird's `authMethod` values (`nsMsgAuthMethod`).
const AUTH_PASSWORD_CLEAR: i64 = 3;
const AUTH_PASSWORD_ENCRYPTED: i64 = 4;
const AUTH_OAUTH2: i64 = 10;

/// `socketType` values.
const SOCKET_STARTTLS: i64 = 2;
const SOCKET_TLS: i64 = 3;

/// The profiles of a `profiles.ini`: the one that opens first, then the others.
pub(super) fn profiles(base: &Path, files: &mut Files) -> Vec<Profile> {
    let Some(bytes) = files.read_small(&base.join("profiles.ini")) else {
        return Vec::new();
    };
    let ini = Ini::parse(&bytes);
    let resolve = |path: &str, relative: bool| {
        if relative {
            base.join(path)
        } else {
            PathBuf::from(path)
        }
    };
    // Each install's `[Install…]` section names the profile that it opens; they win over
    // `Default=1`. Thunderbird and Betterbird share one `profiles.ini` with a section each, in
    // any order, so every section counts: the split by app then puts each app's own first.
    let installed: Vec<PathBuf> = ini
        .groups()
        .filter(|g| g.starts_with("Install"))
        .filter_map(|g| ini.text(g, "Default"))
        .map(|p| resolve(p, !Path::new(p).is_absolute()))
        .collect();
    let mut list: Vec<(bool, String, PathBuf)> = Vec::new();
    for group in ini.groups().filter(|g| g.starts_with("Profile")) {
        let Some(path) = ini.text(group, "Path") else {
            continue;
        };
        let relative = ini.int(group, "IsRelative").unwrap_or(1) != 0;
        let dir = resolve(path, relative);
        let first = if installed.is_empty() {
            ini.int(group, "Default") == Some(1)
        } else {
            installed.contains(&dir)
        };
        let name = ini.text(group, "Name").unwrap_or(path).to_owned();
        list.push((first, name, dir));
    }
    list.sort_by_key(|(first, _, _)| !*first);
    list.into_iter()
        .map(|(_, name, dir)| Profile { dir, name })
        .collect()
}

/// The install folder of the app that opened the profile last (`LastAppDir`), in ASCII lower
/// case: `/usr/lib/thunderbird`, `/opt/betterbird`. `None` for a profile that no app opened.
pub(super) fn last_app_dir(profile: &Profile, files: &mut Files) -> Option<String> {
    let bytes = files.read_small(&profile.dir.join("compatibility.ini"))?;
    Ini::parse(&bytes)
        .text("Compatibility", "LastAppDir")
        .map(str::to_ascii_lowercase)
}

/// The mail accounts of a profile: `prefs.js`, with `user.js` over it.
pub(super) fn accounts(profile: &Profile, files: &mut Files) -> Vec<FoundAccount> {
    let mut prefs = Prefs::default();
    for name in ["prefs.js", "user.js"] {
        if let Some(bytes) = files.read(&profile.dir.join(name)) {
            prefs.add(&bytes);
        }
    }
    let mut accounts = Vec::new();
    for account in prefs.list("mail.accountmanager.accounts") {
        let Some(server) = prefs.str(&format!("mail.account.{account}.server")) else {
            continue;
        };
        let identities = prefs.list(&format!("mail.account.{account}.identities"));
        let kind = prefs
            .str(&format!("mail.server.{server}.type"))
            .unwrap_or("");
        // "none" is Local Folders, "nntp" a news server, "rss" feeds: no mail account.
        if matches!(kind, "imap" | "pop3" | "ews" | "owl")
            && let Some(account) = account_of(&prefs, server, kind, &identities)
        {
            accounts.push(account);
        }
    }
    accounts
}

fn account_of(
    prefs: &Prefs,
    server: &str,
    kind: &str,
    identities: &[String],
) -> Option<FoundAccount> {
    let key = |name: &str| format!("mail.server.{server}.{name}");
    let addresses: Vec<(String, Option<String>)> = identities
        .iter()
        .filter_map(|id| {
            let address = prefs.str(&format!("mail.identity.{id}.useremail"))?;
            let name = prefs
                .str(&format!("mail.identity.{id}.fullName"))
                .map(String::from);
            Some((address.to_owned(), name))
        })
        .collect();
    let (address, display_name) = addresses.first().cloned()?;
    // A server name or login changed in Account Settings goes in `realhostname` and
    // `realuserName`; the old value stays, as the folder paths use it.
    let real = |name: &str, old: &str| prefs.str(&key(name)).or_else(|| prefs.str(&key(old)));
    let host = real("realhostname", "hostname").unwrap_or("").to_owned();
    let label = prefs.str(&key("name")).unwrap_or(&address).to_owned();
    let auth = prefs.int(&key("authMethod")).unwrap_or(AUTH_PASSWORD_CLEAR);
    let kind = match kind {
        "pop3" => AccountKind::Pop,
        "ews" | "owl" => {
            if !super::is_microsoft(&host.to_ascii_lowercase()) {
                return None;
            }
            AccountKind::Microsoft
        }
        _ => {
            let socket = prefs.int(&key("socketType"));
            let port = prefs.int(&key("port"));
            let security = match socket {
                Some(SOCKET_TLS) => Some(Security::Tls),
                Some(SOCKET_STARTTLS) => Some(Security::StartTls),
                None if port == Some(993) => Some(Security::Tls),
                _ => None,
            };
            let imap = Server {
                host,
                port: port_or(port, security, 993, 143),
                security,
                user: real("realuserName", "userName")
                    .unwrap_or(&address)
                    .to_owned(),
            };
            let smtp_id = identities
                .first()
                .and_then(|id| prefs.str(&format!("mail.identity.{id}.smtpServer")))
                .map(String::from)
                .or_else(|| prefs.str("mail.smtp.defaultserver").map(String::from))
                .or_else(|| prefs.first("mail.smtpservers").map(String::from));
            kind_for(imap, smtp_id.and_then(|id| smtp(prefs, &id)))
        }
    };
    let oauth = auth == AUTH_OAUTH2;
    Some(FoundAccount {
        address,
        display_name,
        label,
        kind,
        sign_in: sign_in(
            oauth,
            matches!(auth, AUTH_PASSWORD_CLEAR | AUTH_PASSWORD_ENCRYPTED),
        ),
        other_addresses: addresses.into_iter().skip(1).map(|(a, _)| a).collect(),
    })
}

fn smtp(prefs: &Prefs, id: &str) -> Option<Server> {
    let key = |name: &str| format!("mail.smtpserver.{id}.{name}");
    let host = prefs.str(&key("hostname"))?.to_owned();
    let security = match prefs.int(&key("try_ssl")) {
        Some(SOCKET_TLS) => Some(Security::Tls),
        Some(SOCKET_STARTTLS) => Some(Security::StartTls),
        _ => None,
    };
    Some(Server {
        host,
        port: port_or(prefs.int(&key("port")), security, 465, 587),
        security,
        user: prefs.str(&key("username")).unwrap_or("").to_owned(),
    })
}
