//! Thunderbird, Betterbird and SeaMonkey: `profiles.ini` and each profile's `prefs.js` (and
//! `user.js`, and `compatibility.ini` to tell Betterbird from Thunderbird). The passwords
//! (`logins.json`, `key4.db`) are never read.

use super::{flatpak, kind_for, port_or, read_noting, same_place, sign_in};
use crate::config::ini::Ini;
use crate::config::prefs::Prefs;
use crate::config::read_small;
use crate::found::{AccountKind, App, FoundAccount, FoundApp, Install, Server};
use crate::roots::{Os, Roots};
use hyperbox_core::contract::model::Security;
use std::path::{Path, PathBuf};

/// Thunderbird's `authMethod` values (`nsMsgAuthMethod`).
const AUTH_PASSWORD_CLEAR: i64 = 3;
const AUTH_PASSWORD_ENCRYPTED: i64 = 4;
const AUTH_OAUTH2: i64 = 10;

/// `socketType` values.
const SOCKET_STARTTLS: i64 = 2;
const SOCKET_TLS: i64 = 3;

pub(super) fn scan(roots: &Roots, out: &mut Vec<FoundApp>) {
    let mut seen = Vec::new();
    for (app, install, base) in bases(roots) {
        if !base.join("profiles.ini").is_file() || same_place(&mut seen, &base) {
            continue;
        }
        let first = out.len();
        for (name, dir) in profiles(&base) {
            if let Some(found) = profile(app, install, &dir, name) {
                out.push(found);
            }
        }
        // A name shows only when it tells the found profiles apart. Thunderbird makes an empty
        // profile at its first start, so most homes list two profiles but show one.
        if out.len() - first < 2 {
            for found in &mut out[first..] {
                found.profile_name.clear();
            }
        }
    }
}

/// The folders that hold a `profiles.ini`, for each app and install.
fn bases(roots: &Roots) -> Vec<(App, Install, PathBuf)> {
    let home = &roots.home;
    match roots.os {
        Os::Linux => vec![
            (App::Thunderbird, Install::Native, home.join(".thunderbird")),
            (
                App::Thunderbird,
                Install::Native,
                roots.config_home.join("thunderbird"),
            ),
            (
                App::Thunderbird,
                Install::Flatpak,
                flatpak(roots, "org.mozilla.Thunderbird").join(".thunderbird"),
            ),
            (
                App::Thunderbird,
                Install::Snap,
                home.join("snap/thunderbird/common/.thunderbird"),
            ),
            (
                App::Betterbird,
                Install::Flatpak,
                flatpak(roots, "eu.betterbird.Betterbird").join(".thunderbird"),
            ),
            (
                App::SeaMonkey,
                Install::Native,
                home.join(".mozilla/seamonkey"),
            ),
        ],
        Os::MacOs => vec![
            (
                App::Thunderbird,
                Install::Native,
                home.join("Library/Thunderbird"),
            ),
            (
                App::Betterbird,
                Install::Native,
                home.join("Library/Betterbird"),
            ),
            (
                App::SeaMonkey,
                Install::Native,
                home.join("Library/Application Support/SeaMonkey"),
            ),
        ],
    }
}

/// The profiles of a `profiles.ini`: the one that opens first, then the others.
fn profiles(base: &Path) -> Vec<(String, PathBuf)> {
    let Some(bytes) = read_small(&base.join("profiles.ini")) else {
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
    // The `[Install…]` section names the profile that opens; it wins over `Default=1`.
    let installed: Option<PathBuf> = ini
        .groups()
        .filter(|g| g.starts_with("Install"))
        .find_map(|g| ini.text(g, "Default"))
        .map(|p| resolve(p, !Path::new(p).is_absolute()));
    let mut list: Vec<(bool, String, PathBuf)> = Vec::new();
    for group in ini.groups().filter(|g| g.starts_with("Profile")) {
        let Some(path) = ini.text(group, "Path") else {
            continue;
        };
        let relative = ini.int(group, "IsRelative").unwrap_or(1) != 0;
        let dir = resolve(path, relative);
        let first = match &installed {
            Some(installed) => *installed == dir,
            None => ini.int(group, "Default") == Some(1),
        };
        let name = ini.text(group, "Name").unwrap_or(path).to_owned();
        list.push((first, name, dir));
    }
    list.sort_by_key(|(first, _, _)| !*first);
    list.into_iter()
        .take(super::MAX_PROFILES)
        .map(|(_, name, dir)| (name, dir))
        .collect()
}

fn profile(app: App, install: Install, dir: &Path, name: String) -> Option<FoundApp> {
    let mut found = FoundApp {
        app: app_of(app, dir),
        install,
        profile: dir.to_path_buf(),
        profile_name: name,
        accounts: Vec::new(),
        problems: Vec::new(),
    };
    let mut prefs = Prefs::default();
    if let Some(bytes) = read_noting(&dir.join("prefs.js"), &mut found.problems) {
        prefs.add(&bytes);
    }
    if let Some(user) = read_noting(&dir.join("user.js"), &mut found.problems) {
        prefs.add(&user);
    }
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
            found.accounts.push(account);
        }
    }
    (!found.accounts.is_empty() || !found.problems.is_empty()).then_some(found)
}

/// Betterbird keeps its profiles in Thunderbird's folders (`~/.thunderbird`, and
/// `~/.config/thunderbird` since Betterbird 153), so only the profile can tell the two apart.
/// Its `compatibility.ini` names the install folder of the app that opened it last.
fn app_of(app: App, dir: &Path) -> App {
    if app != App::Thunderbird {
        return app;
    }
    let Some(bytes) = read_small(&dir.join("compatibility.ini")) else {
        return app;
    };
    let ini = Ini::parse(&bytes);
    match ini.text("Compatibility", "LastAppDir") {
        Some(last) if last.to_ascii_lowercase().contains("betterbird") => App::Betterbird,
        _ => app,
    }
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
                .or_else(|| prefs.list("mail.smtpservers").into_iter().next());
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

#[cfg(test)]
pub(crate) fn parse_for_fuzz(bytes: &[u8]) {
    let mut prefs = Prefs::default();
    prefs.add(bytes);
    for account in prefs.list("mail.accountmanager.accounts") {
        let server = prefs
            .str(&format!("mail.account.{account}.server"))
            .unwrap_or("");
        let identities = prefs.list(&format!("mail.account.{account}.identities"));
        for kind in ["imap", "pop3", "ews"] {
            let _ = account_of(&prefs, server, kind, &identities);
        }
    }
    let _ = profiles(Path::new("/nonexistent"));
}
