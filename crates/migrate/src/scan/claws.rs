//! Claws Mail: `accountrc` for the accounts and signatures, `folderlist.xml` for the MH
//! mailboxes. `imapcache/` and `newscache/` are server copies and are never read.

use super::{kind_for, process_runs, sign_in, signature_file};
use crate::config::ini::Ini;
use crate::config::{expand_home, looks_like_html, read_small, xml};
use crate::found::{
    AccountKind, App, FoundAccount, FoundApp, FoundSignature, Install, LocalFolder, LocalStore,
    Server, StoreFormat,
};
use crate::roots::Roots;
use crate::tree;
use hyperbox_core::contract::model::{FolderRole, Security};
use std::path::Path;

/// `protocol` values of Claws Mail.
const PROTOCOL_POP3: i64 = 0;
const PROTOCOL_IMAP: i64 = 1;
/// `ssl_*` values.
const SSL_TUNNEL: i64 = 1;
const SSL_STARTTLS: i64 = 2;
/// OAuth2 in `imap_auth_method` and `smtp_auth_method`.
const IMAP_OAUTH2: i64 = 256;
const SMTP_OAUTH2: i64 = 32;
/// `signature_type` values.
const SIGNATURE_FILE: i64 = 0;
const SIGNATURE_TEXT: i64 = 2;
/// `oauth2_auth_provider` values that Hyperbox signs in to itself.
const OAUTH_GOOGLE: i64 = 0;
const OAUTH_OUTLOOK: i64 = 1;
const OAUTH_EXCHANGE: i64 = 2;

pub(super) fn scan(roots: &Roots, out: &mut Vec<FoundApp>) {
    // The Flatpak copy reads the same folder (it has the home folder).
    let dir = roots.home.join(".claws-mail");
    let (Some(accountrc), Some(folderlist)) = (
        read_small(&dir.join("accountrc")),
        read_small(&dir.join("folderlist.xml")),
    ) else {
        return;
    };
    let mut found = FoundApp {
        app: App::ClawsMail,
        install: Install::Native,
        profile: dir.clone(),
        profile_name: String::new(),
        running: process_runs(roots, &["claws-mail"]),
        accounts: Vec::new(),
        local: Vec::new(),
        signatures: Vec::new(),
        problems: Vec::new(),
    };
    read_accounts(&Ini::parse(&accountrc), &roots.home, &mut found);
    found.local = stores(&folderlist, &roots.home);
    if !found.accounts.is_empty() || !found.local.is_empty() || !found.signatures.is_empty() {
        out.push(found);
    }
}

pub(crate) fn read_accounts(ini: &Ini, home: &Path, found: &mut FoundApp) {
    for group in ini.groups().filter(|g| g.starts_with("Account:")) {
        let Some(address) = ini.text(group, "address").map(String::from) else {
            continue;
        };
        let protocol = ini.int(group, "protocol");
        let label = ini
            .text(group, "account_name")
            .unwrap_or(&address)
            .to_owned();
        let user = ini.text(group, "user_id").unwrap_or("").to_owned();
        let imap_auth = ini.int(group, "imap_auth_method").unwrap_or(0);
        let smtp_auth = ini.int(group, "smtp_auth_method").unwrap_or(0);
        let oauth = imap_auth == IMAP_OAUTH2 || smtp_auth == SMTP_OAUTH2;
        let kind = match protocol {
            Some(PROTOCOL_POP3) => AccountKind::Pop,
            Some(PROTOCOL_IMAP) => {
                let provider = ini.int(group, "oauth2_auth_provider");
                match (oauth, provider) {
                    (true, Some(OAUTH_GOOGLE)) => AccountKind::Google,
                    (true, Some(OAUTH_OUTLOOK | OAUTH_EXCHANGE)) => AccountKind::Microsoft,
                    _ => {
                        let imap_security = security(ini.int(group, "ssl_imap"));
                        let imap = Server {
                            host: ini.text(group, "receive_server").unwrap_or("").to_owned(),
                            port: port(ini, group, "imap", imap_security, 993, 143),
                            security: imap_security,
                            user: user.clone(),
                        };
                        let smtp = ini.text(group, "smtp_server").map(|host| {
                            let smtp_security = security(ini.int(group, "ssl_smtp"));
                            Server {
                                host: host.to_owned(),
                                port: port(ini, group, "smtp", smtp_security, 465, 25),
                                security: smtp_security,
                                user: ini.text(group, "smtp_user_id").unwrap_or(&user).to_owned(),
                            }
                        });
                        kind_for(imap, smtp)
                    }
                }
            }
            _ => continue,
        };
        if let Some(signature) = signature(ini, group, &address, home) {
            found.signatures.push(signature);
        }
        found.accounts.push(FoundAccount {
            address,
            display_name: ini.text(group, "name").map(String::from),
            label,
            kind,
            sign_in: sign_in(oauth, true),
            other_addresses: Vec::new(),
        });
    }
}

fn security(value: Option<i64>) -> Option<Security> {
    match value {
        Some(SSL_TUNNEL) => Some(Security::Tls),
        Some(SSL_STARTTLS) => Some(Security::StartTls),
        _ => None,
    }
}

/// A port is read only when `set_<name>port` is on; else the default for the security.
fn port(
    ini: &Ini,
    group: &str,
    name: &str,
    security: Option<Security>,
    tls: u16,
    plain: u16,
) -> u16 {
    let set = ini.int(group, &format!("set_{name}port")) == Some(1);
    let value = set
        .then(|| ini.int(group, &format!("{name}_port")))
        .flatten();
    super::port_or(value, security, tls, plain)
}

fn signature(ini: &Ini, group: &str, address: &str, home: &Path) -> Option<FoundSignature> {
    let value = ini.text(group, "signature_path")?;
    let body = match ini.int(group, "signature_type") {
        Some(SIGNATURE_FILE) => signature_file(&expand_home(value, home))?,
        Some(SIGNATURE_TEXT) => value.to_owned(),
        // A command signature runs a program: Hyperbox never runs it.
        _ => return None,
    };
    Some(FoundSignature {
        address: address.to_owned(),
        is_html: looks_like_html(&body),
        body,
    })
}

/// The mailboxes of `folderlist.xml`: MH mailboxes with their folders, and mbox files of the
/// mailmbox plugin.
pub(crate) fn stores(bytes: &[u8], home: &Path) -> Vec<LocalStore> {
    let Some(root) = xml::parse(bytes) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for mailbox in root.children.iter().filter(|c| c.name == "folder") {
        let (Some(kind), Some(path)) = (mailbox.attribute("type"), mailbox.attribute("path"))
        else {
            continue;
        };
        let label = mailbox.attribute("name").unwrap_or(path).to_owned();
        let location = if Path::new(path).is_absolute() {
            Path::new(path).to_path_buf()
        } else {
            home.join(path)
        };
        match kind {
            "mh" => {
                let mut folders = Vec::new();
                items(mailbox, &location, &mut Vec::new(), 0, &mut folders);
                if !folders.is_empty() {
                    out.push(LocalStore {
                        label,
                        format: StoreFormat::Mh,
                        root: location,
                        folders,
                    });
                }
            }
            "mailmbox" if location.is_file() => out.push(LocalStore {
                label: label.clone(),
                format: StoreFormat::Mbox,
                root: location.clone(),
                folders: vec![LocalFolder {
                    path: vec![label],
                    role: None,
                    bytes: std::fs::metadata(&location).map(|m| m.len()).unwrap_or(0),
                    location,
                }],
            }),
            _ => {}
        }
    }
    out
}

fn items(
    parent: &xml::Element,
    root: &Path,
    names: &mut Vec<String>,
    depth: usize,
    out: &mut Vec<LocalFolder>,
) {
    if depth > 24 {
        return;
    }
    for item in parent.children.iter().filter(|c| c.name == "folderitem") {
        let (Some(name), Some(path)) = (item.attribute("name"), item.attribute("path")) else {
            continue;
        };
        let kind = item.attribute("type").unwrap_or("normal");
        names.push(name.to_owned());
        // The queue holds mail with Claws's own send lines in front: it is not mail to keep.
        let safe = !Path::new(path)
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)));
        if kind != "queue" && safe {
            let role = match kind {
                "inbox" => Some(FolderRole::Inbox),
                "outbox" => Some(FolderRole::Sent),
                "draft" => Some(FolderRole::Drafts),
                "trash" => Some(FolderRole::Trash),
                _ => None,
            };
            let dir = root.join(path);
            if dir.is_dir() {
                out.push(tree::mh_folder(names.clone(), &dir, role));
            }
        }
        items(item, root, names, depth + 1, out);
        names.pop();
    }
}

#[cfg(test)]
pub(crate) fn parse_for_fuzz(bytes: &[u8]) {
    let mut found = FoundApp {
        app: App::ClawsMail,
        install: Install::Native,
        profile: std::path::PathBuf::from("/"),
        profile_name: String::new(),
        running: false,
        accounts: Vec::new(),
        local: Vec::new(),
        signatures: Vec::new(),
        problems: Vec::new(),
    };
    read_accounts(&Ini::parse(bytes), Path::new("/nonexistent"), &mut found);
    stores(bytes, Path::new("/nonexistent"));
}
