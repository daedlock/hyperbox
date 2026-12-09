//! Evolution: the `sources/*.source` key files (an account, its identity and its transport are
//! three files). The passwords are in the keyring and are never read.

use super::{kind_for, sign_in};
use crate::client::{Base, Files, Location, MailClient, Profile};
use crate::config::ini::Ini;
use crate::config::mailbox;
use crate::found::{AccountKind, App, FoundAccount, Install, Server};
use crate::roots::Platform::Linux;
use hyperbox_core::contract::model::Security;
use std::collections::BTreeMap;
use std::path::Path;

pub(super) struct Evolution;

impl MailClient for Evolution {
    fn app(&self) -> App {
        App {
            id: "evolution",
            name: "Evolution",
        }
    }

    fn locations(&self) -> &'static [Location] {
        &[
            Location {
                platform: Linux,
                install: Install::Native,
                base: Base::XdgConfig,
                path: "evolution",
            },
            Location {
                platform: Linux,
                install: Install::Flatpak("org.gnome.Evolution"),
                base: Base::XdgConfig,
                path: "evolution",
            },
        ]
    }

    /// GNOME Calendar and Contacts make `sources/` without Evolution, with the mail accounts of
    /// GNOME Online Accounts in it: only the `mail` folder that Evolution makes at its start
    /// shows that Evolution itself ran.
    fn profiles(&self, dir: &Path, _files: &mut Files) -> Vec<Profile> {
        if dir.join("mail").is_dir() {
            vec![Profile {
                dir: dir.to_path_buf(),
                name: String::new(),
            }]
        } else {
            Vec::new()
        }
    }

    fn accounts(&self, profile: &Profile, files: &mut Files) -> Vec<FoundAccount> {
        read_accounts(&sources(&profile.dir.join("sources"), files))
    }
}

/// Every `.source` file by its uid (the file name).
fn sources(dir: &Path, files: &mut Files) -> BTreeMap<String, Ini> {
    let mut out = BTreeMap::new();
    let source = |e: &std::fs::DirEntry| e.file_name().as_encoded_bytes().ends_with(b".source");
    for entry in files.entries(dir, source) {
        let name = entry.file_name().to_string_lossy().into_owned();
        let uid = name.strip_suffix(".source").unwrap_or(&name);
        if let Some(bytes) = files.read_small(&entry.path()) {
            out.insert(uid.to_owned(), Ini::parse(&bytes));
        }
    }
    out
}

fn read_accounts(sources: &BTreeMap<String, Ini>) -> Vec<FoundAccount> {
    let mut accounts = Vec::new();
    for (uid, source) in sources {
        let Some(backend) = source.text("Mail Account", "BackendName") else {
            continue;
        };
        if uid == "local"
            || uid == "vfolder"
            || !matches!(backend, "imapx" | "pop")
            || !enabled(source, sources)
        {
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
        let parent_source = source
            .text("Data Source", "Parent")
            .and_then(|p| sources.get(p));
        let parent = parent_source
            .and_then(|p| p.text("Collection", "BackendName"))
            .map(str::to_ascii_lowercase);
        let method = source.text("Authentication", "Method").unwrap_or("PLAIN");
        // An account in a collection (Evolution's own Google account) signs in as the
        // collection does. Its own `Method=none` only means "no SASL step of its own".
        let collection_method = parent_source.and_then(|p| p.text("Authentication", "Method"));
        let oauth = std::iter::once(method)
            .chain(collection_method)
            .any(is_oauth);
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
        let aliases = identity
            .text("Mail Identity", "Aliases")
            .map(|a| {
                a.split(',')
                    .filter_map(|m| mailbox(m).map(|(_, a)| a))
                    .collect()
            })
            .unwrap_or_default();
        accounts.push(FoundAccount {
            address,
            display_name: identity.text("Mail Identity", "Name").map(String::from),
            label,
            kind,
            sign_in: sign_in(oauth, !matches!(method, "GSSAPI" | "NTLM")),
            other_addresses: aliases,
        });
    }
    // Evolution's mail view lists the accounts by name, in the language's order ("dave" before
    // "Gmail"). An order that the person set by hand is in `mail/sortorder.ini`, which the scan
    // does not read.
    accounts.sort_by_cached_key(|a| (a.label.to_lowercase(), a.label.clone()));
    accounts
}

fn is_oauth(method: &str) -> bool {
    matches!(
        method.to_ascii_lowercase().as_str(),
        "xoauth2" | "oauth2" | "google" | "outlook" | "microsoft365"
    )
}

/// The most sources above an account that [`enabled`] reads. Evolution puts at most one there
/// (a collection); more is a loop of `Parent` keys.
const MAX_PARENTS: usize = 8;

/// Evolution uses an account only when it and each source above it are on, and the collection
/// above it (an online account) has its mail on.
fn enabled(source: &Ini, sources: &BTreeMap<String, Ini>) -> bool {
    let mut current = source;
    for _ in 0..MAX_PARENTS {
        if current.bool("Data Source", "Enabled") == Some(false)
            || current.bool("Collection", "MailEnabled") == Some(false)
        {
            return false;
        }
        match current
            .text("Data Source", "Parent")
            .and_then(|p| sources.get(p))
        {
            Some(parent) => current = parent,
            None => return true,
        }
    }
    true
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
