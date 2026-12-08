//! Thunderbird, Betterbird and SeaMonkey: `profiles.ini`, each profile's `prefs.js` (and
//! `user.js`), and the mail of Local Folders and POP accounts. `ImapMail/` is a server copy and
//! is never offered.

use super::{
    flatpak, kind_for, pid_runs, port_or, process_runs, same_place, sign_in, signature_file,
};
use crate::config::ini::Ini;
use crate::config::prefs::Prefs;
use crate::config::{looks_like_html, read_small};
use crate::found::{
    AccountKind, App, FoundAccount, FoundApp, FoundSignature, Install, LocalStore, MaildirFlavor,
    ScanProblem, Server, StoreFormat,
};
use crate::roots::{Os, Roots};
use crate::tree;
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
        for (name, dir) in profiles(&base) {
            if let Some(found) = profile(roots, app, install, &dir, name) {
                out.push(found);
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
    list.into_iter().map(|(_, name, dir)| (name, dir)).collect()
}

fn profile(
    roots: &Roots,
    app: App,
    install: Install,
    dir: &Path,
    name: String,
) -> Option<FoundApp> {
    let prefs_bytes = read_small(&dir.join("prefs.js"))?;
    let mut prefs = Prefs::default();
    prefs.add(&prefs_bytes);
    if let Some(user) = read_small(&dir.join("user.js")) {
        prefs.add(&user);
    }
    let mut found = FoundApp {
        app,
        install,
        profile: dir.to_path_buf(),
        profile_name: name,
        running: running(roots, app, install, dir),
        accounts: Vec::new(),
        local: Vec::new(),
        signatures: Vec::new(),
        problems: Vec::new(),
    };
    let mut stores_seen = Vec::new();
    for account in prefs.list("mail.accountmanager.accounts") {
        let Some(server) = prefs.str(&format!("mail.account.{account}.server")) else {
            continue;
        };
        let identities = prefs.list(&format!("mail.account.{account}.identities"));
        let kind = prefs
            .str(&format!("mail.server.{server}.type"))
            .unwrap_or("");
        match kind {
            "imap" | "pop3" | "ews" | "owl" => {
                if let Some(found_account) = account_of(&prefs, server, kind, &identities) {
                    found.accounts.push(found_account);
                }
            }
            "none" => {}
            _ => continue,
        }
        for id in &identities {
            if let Some(signature) = signature(&prefs, dir, id) {
                found.signatures.push(signature);
            }
        }
        if matches!(kind, "none" | "pop3") {
            let store_dir = server_dir(&prefs, dir, server, kind);
            if super::same_place(&mut stores_seen, &store_dir) {
                continue;
            }
            match local_store(&prefs, server, kind, &store_dir) {
                Some(store) => found.local.push(store),
                None if store_dir.exists() && std::fs::read_dir(&store_dir).is_err() => {
                    found.problems.push(ScanProblem::Unreadable {
                        path: store_dir,
                        reason: "Hyperbox cannot open this folder".into(),
                    });
                }
                None => {}
            }
        }
    }
    let has_something =
        !found.accounts.is_empty() || !found.local.is_empty() || !found.signatures.is_empty();
    has_something.then_some(found)
}

/// Thunderbird holds a lock on `.parentlock` while it runs, on Linux and macOS, also from a
/// Flatpak or Snap sandbox. Hyperbox asks the system whether another process holds it, and
/// takes no lock. Where that does not answer, the `lock` link (`<host>:+<pid>`, Linux only)
/// tells: its process id is checked for a native copy, and the process name for a sandboxed
/// one, whose id counts in the sandbox's own process space.
fn running(roots: &Roots, app: App, install: Install, dir: &Path) -> bool {
    if let Some(held) = lock_held(&dir.join(".parentlock")) {
        return held;
    }
    let Ok(target) = std::fs::read_link(dir.join("lock")) else {
        return false;
    };
    let names: &[&str] = match app {
        App::SeaMonkey => &["seamonkey"],
        App::Betterbird => &["betterbird"],
        _ => &["thunderbird"],
    };
    if install != Install::Native {
        return process_runs(roots, names);
    }
    let pid = target
        .to_string_lossy()
        .rsplit_once('+')
        .and_then(|(_, pid)| pid.parse::<u32>().ok());
    match pid.and_then(|pid| pid_runs(roots, pid)) {
        Some(true) => true,
        Some(false) => process_runs(roots, names),
        // No process list: the lock is all Hyperbox knows.
        None => roots.proc_dir.is_none(),
    }
}

/// Another process holds a POSIX lock on the file. `None` when the file is not there or the
/// system does not answer. The file is opened read-only and is not locked.
pub(crate) fn lock_held(path: &Path) -> Option<bool> {
    use rustix::process::{Flock, FlockType, fcntl_getlk};
    let file = std::fs::File::open(path).ok()?;
    let held = fcntl_getlk(&file, &Flock::from(FlockType::WriteLock)).ok()?;
    Some(held.is_some())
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
    let host = prefs.str(&key("hostname")).unwrap_or("").to_owned();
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
                user: prefs.str(&key("userName")).unwrap_or(&address).to_owned(),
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

fn signature(prefs: &Prefs, profile: &Path, id: &str) -> Option<FoundSignature> {
    let key = |name: &str| format!("mail.identity.{id}.{name}");
    let address = prefs.str(&key("useremail"))?.to_owned();
    if prefs.bool(&key("attach_signature")) == Some(true) {
        let file = prefs
            .str(&key("sig_file-rel"))
            .and_then(|rel| rel.strip_prefix("[ProfD]"))
            .map(|rel| profile.join(rel))
            .or_else(|| prefs.str(&key("sig_file")).map(PathBuf::from))?;
        let body = signature_file(&file)?;
        let ext = file.extension().map(|e| e.to_ascii_lowercase());
        let is_html = ext.is_some_and(|e| e == "htm" || e == "html");
        return Some(FoundSignature {
            address,
            body,
            is_html,
        });
    }
    let body = prefs.str(&key("htmlSigText"))?.to_owned();
    let is_html = prefs.bool(&key("htmlSigFormat")).unwrap_or(false) || looks_like_html(&body);
    Some(FoundSignature {
        address,
        body,
        is_html,
    })
}

/// The folder of a server's mail: `directory-rel`, else `directory`, else the default.
fn server_dir(prefs: &Prefs, profile: &Path, server: &str, kind: &str) -> PathBuf {
    let key = |name: &str| format!("mail.server.{server}.{name}");
    if let Some(rel) = prefs
        .str(&key("directory-rel"))
        .and_then(|r| r.strip_prefix("[ProfD]"))
    {
        return profile.join(rel);
    }
    if let Some(dir) = prefs.str(&key("directory")) {
        return PathBuf::from(dir);
    }
    let name = match kind {
        "none" => "Local Folders".to_owned(),
        _ => prefs.str(&key("hostname")).unwrap_or("pop").to_owned(),
    };
    profile.join("Mail").join(name)
}

fn local_store(prefs: &Prefs, server: &str, kind: &str, dir: &Path) -> Option<LocalStore> {
    let contract = prefs
        .str(&format!("mail.server.{server}.storeContractID"))
        .or_else(|| prefs.str("mail.serverDefaultStoreContractID"))
        .unwrap_or("");
    let (format, folders) = if contract.contains("maildir") {
        let flavor = MaildirFlavor::Thunderbird;
        (
            StoreFormat::Maildir { flavor },
            tree::maildir_tree(dir, flavor),
        )
    } else {
        (StoreFormat::Mbox, tree::mbox_tree(dir))
    };
    if folders.is_empty() {
        return None;
    }
    let label = match kind {
        "none" => "Local Folders".to_owned(),
        _ => prefs
            .str(&format!("mail.server.{server}.name"))
            .or_else(|| prefs.str(&format!("mail.server.{server}.hostname")))
            .unwrap_or("POP")
            .to_owned(),
    };
    Some(LocalStore {
        label,
        format,
        root: dir.to_path_buf(),
        folders,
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
        for id in &identities {
            let _ = signature(&prefs, Path::new("/nonexistent"), id);
        }
    }
    let dir = std::env::temp_dir().join("hyperbox-migrate-fuzz-none");
    let _ = local_store(&prefs, "server1", "pop3", &dir);
    let _ = profiles(Path::new("/nonexistent"));
}
