//! Evolution: the `sources/*.source` key files (an account, its identity and its transport are
//! three files), the signatures folder, and the local Maildir "On This Computer". The IMAP
//! cache in `~/.cache/evolution` is a server copy and is never read.

use super::{flatpak, kind_for, process_runs, sign_in};
use crate::config::ini::Ini;
use crate::config::{mailbox, read_small};
use crate::found::{
    AccountKind, App, FoundAccount, FoundApp, FoundSignature, Install, LocalStore, MaildirFlavor,
    Server, StoreFormat,
};
use crate::roots::Roots;
use crate::tree;
use hyperbox_core::contract::model::Security;
use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

pub(super) fn scan(roots: &Roots, out: &mut Vec<FoundApp>) {
    let sandbox = flatpak(roots, "org.gnome.Evolution");
    for (install, config, data) in [
        (
            Install::Native,
            roots.config_home.join("evolution"),
            roots.data_home.join("evolution"),
        ),
        (
            Install::Flatpak,
            sandbox.join("config/evolution"),
            sandbox.join("data/evolution"),
        ),
    ] {
        // GNOME Calendar and Contacts make `sources/` without Evolution: only these folders
        // show that Evolution itself ran.
        let local = data.join("mail/local");
        if !config.join("mail").is_dir() && !local.is_dir() {
            continue;
        }
        let mut found = FoundApp {
            app: App::Evolution,
            install,
            profile: config.clone(),
            profile_name: String::new(),
            running: process_runs(roots, &["evolution"]),
            accounts: Vec::new(),
            local: Vec::new(),
            signatures: Vec::new(),
            problems: Vec::new(),
        };
        let sources = sources(&config.join("sources"));
        read_accounts(&sources, &config.join("signatures"), &mut found);
        let folders = tree::evolution_tree(&local);
        if !folders.is_empty() {
            found.local.push(LocalStore {
                label: "On This Computer".into(),
                format: StoreFormat::Maildir {
                    flavor: MaildirFlavor::Plus,
                },
                root: local,
                folders,
            });
        }
        if !found.accounts.is_empty() || !found.local.is_empty() || !found.signatures.is_empty() {
            out.push(found);
        }
    }
}

/// Every `.source` file by its uid (the file name).
fn sources(dir: &Path) -> BTreeMap<String, Ini> {
    let mut out = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(uid) = name.strip_suffix(".source") else {
            continue;
        };
        if let Some(bytes) = read_small(&entry.path()) {
            out.insert(uid.to_owned(), Ini::parse(&bytes));
        }
    }
    out
}

pub(crate) fn read_accounts(
    sources: &BTreeMap<String, Ini>,
    signatures: &Path,
    found: &mut FoundApp,
) {
    for (uid, source) in sources {
        let Some(backend) = source.text("Mail Account", "BackendName") else {
            continue;
        };
        if uid == "local" || uid == "vfolder" || !matches!(backend, "imapx" | "pop") {
            continue;
        }
        let Some(identity) = source
            .text("Mail Account", "IdentityUid")
            .and_then(|id| sources.get(id))
        else {
            continue;
        };
        let Some(address) = identity.text("Mail Identity", "Address").map(String::from) else {
            continue;
        };
        let label = source
            .text("Data Source", "DisplayName")
            .unwrap_or(&address)
            .to_owned();
        let parent = source
            .text("Data Source", "Parent")
            .and_then(|p| sources.get(p))
            .and_then(|p| p.text("Collection", "BackendName"))
            .map(str::to_ascii_lowercase);
        let method = source.text("Authentication", "Method").unwrap_or("PLAIN");
        let oauth = matches!(
            method.to_ascii_lowercase().as_str(),
            "xoauth2" | "oauth2" | "google" | "outlook" | "microsoft365"
        );
        let kind = match (backend, parent.as_deref(), method) {
            ("pop", _, _) => AccountKind::Pop,
            (_, Some("google"), _) | (_, _, "Google") => AccountKind::Google,
            (_, Some("outlook" | "microsoft365"), _) | (_, _, "Outlook" | "Microsoft365") => {
                AccountKind::Microsoft
            }
            _ => {
                let imap = server(source, 993, 143);
                let smtp = identity
                    .text("Mail Submission", "TransportUid")
                    .and_then(|t| sources.get(t))
                    .filter(|t| t.text("Mail Transport", "BackendName") == Some("smtp"))
                    .map(|t| server(t, 465, 587));
                kind_for(imap, smtp)
            }
        };
        if let Some(signature) = signature(identity, sources, signatures, &address) {
            found.signatures.push(signature);
        }
        let aliases = identity
            .text("Mail Identity", "Aliases")
            .map(|a| {
                a.split(',')
                    .filter_map(|m| mailbox(m).map(|(_, a)| a))
                    .collect()
            })
            .unwrap_or_default();
        found.accounts.push(FoundAccount {
            address,
            display_name: identity.text("Mail Identity", "Name").map(String::from),
            label,
            kind,
            sign_in: sign_in(oauth, !matches!(method, "GSSAPI" | "NTLM")),
            other_addresses: aliases,
        });
    }
}

fn server(source: &Ini, tls: u16, plain: u16) -> Server {
    let security = match source.text("Security", "Method") {
        Some("ssl-on-alternate-port") => Some(Security::Tls),
        Some("starttls-on-standard-port") => Some(Security::StartTls),
        _ => None,
    };
    Server {
        host: source
            .text("Authentication", "Host")
            .unwrap_or("")
            .to_owned(),
        port: super::port_or(source.int("Authentication", "Port"), security, tls, plain),
        security,
        user: source
            .text("Authentication", "User")
            .unwrap_or("")
            .to_owned(),
    }
}

/// An identity's signature: a `[Mail Signature]` source and its file. A script signature is
/// a link to a program or a program file, which Hyperbox never runs.
fn signature(
    identity: &Ini,
    sources: &BTreeMap<String, Ini>,
    dir: &Path,
    address: &str,
) -> Option<FoundSignature> {
    let uid = identity.text("Mail Identity", "SignatureUid")?;
    if uid == "none" || uid.contains(['/', '\\']) || uid.starts_with('.') {
        return None;
    }
    let mime = sources
        .get(uid)?
        .text("Mail Signature", "MimeType")
        .unwrap_or("text/plain");
    let path = dir.join(uid);
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || meta.permissions().mode() & 0o111 != 0 {
        return None;
    }
    let body = super::signature_file(&path)?;
    Some(FoundSignature {
        address: address.to_owned(),
        body,
        is_html: mime.eq_ignore_ascii_case("text/html"),
    })
}

#[cfg(test)]
pub(crate) fn parse_for_fuzz(bytes: &[u8]) {
    let mut sources = BTreeMap::new();
    for (i, chunk) in bytes.split(|b| *b == 0).enumerate() {
        sources.insert(format!("s{i}"), Ini::parse(chunk));
    }
    let mut found = FoundApp {
        app: App::Evolution,
        install: Install::Native,
        profile: std::path::PathBuf::from("/"),
        profile_name: String::new(),
        running: false,
        accounts: Vec::new(),
        local: Vec::new(),
        signatures: Vec::new(),
        problems: Vec::new(),
    };
    read_accounts(&sources, Path::new("/nonexistent"), &mut found);
}
