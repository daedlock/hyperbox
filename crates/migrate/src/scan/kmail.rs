//! KMail (Akonadi): the IMAP and POP resources' rc files, `emailidentities`, `mailtransports`,
//! and the local Maildir of each Maildir resource (KDE's `.Name.directory` folders). The
//! Akonadi database is a server copy and is never read.

use super::{flatpak, kind_for, process_runs, sign_in, signature_file};
use crate::config::ini::Ini;
use crate::config::{expand_home, looks_like_html, read_small};
use crate::found::{
    AccountKind, App, FoundAccount, FoundApp, FoundSignature, Install, LocalStore, MaildirFlavor,
    Server, StoreFormat,
};
use crate::roots::Roots;
use crate::tree;
use hyperbox_core::contract::model::Security;
use std::path::Path;

/// MailTransport's authentication values.
const AUTH_GSSAPI: i64 = 4;
const AUTH_NTLM: i64 = 5;
const AUTH_XOAUTH2: i64 = 9;

pub(super) fn scan(roots: &Roots, out: &mut Vec<FoundApp>) {
    let kontact = flatpak(roots, "org.kde.kontact");
    let snap = roots.home.join("snap/kontact/current");
    for (install, config, data) in [
        (
            Install::Native,
            roots.config_home.clone(),
            roots.data_home.clone(),
        ),
        (
            Install::Flatpak,
            kontact.join("config"),
            kontact.join("data"),
        ),
        (
            Install::Snap,
            snap.join(".config"),
            snap.join(".local/share"),
        ),
    ] {
        if !config.join("emailidentities").is_file() && !config.join("akonadi/agentsrc").is_file() {
            continue;
        }
        if let Some(found) = read(roots, install, &config, &data) {
            out.push(found);
        }
    }
}

fn read(roots: &Roots, install: Install, config: &Path, data: &Path) -> Option<FoundApp> {
    let identities = read_small(&config.join("emailidentities"))
        .map(|b| Ini::parse(&b))
        .unwrap_or_default();
    let transports = read_small(&config.join("mailtransports"))
        .map(|b| Ini::parse(&b))
        .unwrap_or_default();
    let mut found = FoundApp {
        app: App::KMail,
        install,
        profile: config.to_path_buf(),
        profile_name: String::new(),
        running: process_runs(roots, &["kmail", "kontact"]),
        accounts: Vec::new(),
        local: Vec::new(),
        signatures: Vec::new(),
        problems: Vec::new(),
    };
    let mut resources: Vec<String> = std::fs::read_dir(config)
        .ok()?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.starts_with("akonadi_") && n.ends_with("rc"))
        .collect();
    resources.sort();
    let mut maildirs = 0;
    for file in resources {
        let instance = file.trim_end_matches("rc");
        let Some(bytes) = read_small(&config.join(&file)) else {
            continue;
        };
        let rc = Ini::parse(&bytes);
        let name = agent_name(config, instance);
        if instance.starts_with("akonadi_imap_resource_")
            || instance.starts_with("akonadi_gmail_resource_")
        {
            if let Some(account) = imap_account(&rc, &identities, &transports, name) {
                found.accounts.push(account);
            }
        } else if instance.starts_with("akonadi_pop3_resource_") {
            if let Some(identity) = default_identity(&identities) {
                let address = identities
                    .text(&identity, "Email Address")
                    .unwrap_or("")
                    .to_owned();
                if !address.is_empty() {
                    found.accounts.push(FoundAccount {
                        label: name.unwrap_or_else(|| address.clone()),
                        display_name: identities.text(&identity, "Name").map(String::from),
                        address,
                        kind: AccountKind::Pop,
                        sign_in: crate::found::SignIn::Password,
                        other_addresses: Vec::new(),
                    });
                }
            }
        } else if instance.starts_with("akonadi_maildir_resource_") {
            maildirs += 1;
            let path = rc
                .text("General", "Path")
                .map(|p| expand_home(p.trim_start_matches("file://"), &roots.home))
                .unwrap_or_else(|| data.join("local-mail"));
            if let Some(store) = store(&path, name.unwrap_or_else(|| "Local Folders".into())) {
                found.local.push(store);
            }
        }
    }
    if maildirs == 0
        && let Some(store) = store(&data.join("local-mail"), "Local Folders".into())
    {
        found.local.push(store);
    }
    for group in identities.groups().filter(|g| g.starts_with("Identity")) {
        if let Some(signature) = signature(&identities, group, &roots.home) {
            found.signatures.push(signature);
        }
    }
    let has_something =
        !found.accounts.is_empty() || !found.local.is_empty() || !found.signatures.is_empty();
    has_something.then_some(found)
}

/// The name the person gave a resource: `akonadi/agent_config_<instance>`, `[Agent] Name`.
fn agent_name(config: &Path, instance: &str) -> Option<String> {
    let bytes = read_small(
        &config
            .join("akonadi")
            .join(format!("agent_config_{instance}")),
    )?;
    Ini::parse(&bytes).text("Agent", "Name").map(String::from)
}

fn store(path: &Path, label: String) -> Option<LocalStore> {
    let flavor = MaildirFlavor::Kde;
    let folders = tree::maildir_tree(path, flavor);
    (!folders.is_empty()).then(|| LocalStore {
        label,
        format: StoreFormat::Maildir { flavor },
        root: path.to_path_buf(),
        folders,
    })
}

/// The group of the default identity.
fn default_identity(identities: &Ini) -> Option<String> {
    let uoid = identities.text("General", "Default Identity");
    let groups: Vec<&str> = identities
        .groups()
        .filter(|g| g.starts_with("Identity"))
        .collect();
    uoid.and_then(|uoid| {
        groups
            .iter()
            .find(|g| identities.text(g, "uoid") == Some(uoid))
            .map(|g| g.to_string())
    })
    .or_else(|| groups.first().map(|g| g.to_string()))
}

fn identity_by_uoid(identities: &Ini, uoid: &str) -> Option<String> {
    identities
        .groups()
        .filter(|g| g.starts_with("Identity"))
        .find(|g| identities.text(g, "uoid") == Some(uoid))
        .map(String::from)
}

fn imap_account(
    rc: &Ini,
    identities: &Ini,
    transports: &Ini,
    name: Option<String>,
) -> Option<FoundAccount> {
    let use_default = rc.bool("cache", "UseDefaultIdentity").unwrap_or(true);
    let identity = match rc.text("cache", "AccountIdentity") {
        Some(uoid) if !use_default => identity_by_uoid(identities, uoid),
        _ => None,
    }
    .or_else(|| default_identity(identities));
    let user = rc.text("network", "UserName").unwrap_or("").to_owned();
    let address = identity
        .as_deref()
        .and_then(|g| identities.text(g, "Email Address"))
        .map(String::from)
        .or_else(|| user.contains('@').then(|| user.clone()))?;
    let port = rc.int("network", "ImapPort");
    let security = match rc.text("network", "Safety") {
        Some("SSL") => Some(Security::Tls),
        Some("STARTTLS") => Some(Security::StartTls),
        None if port.is_none() || port == Some(993) => Some(Security::Tls),
        _ => None,
    };
    let imap = Server {
        host: rc.text("network", "ImapServer").unwrap_or("").to_owned(),
        port: super::port_or(port, security, 993, 143),
        security,
        user,
    };
    let transport = identity
        .as_deref()
        .and_then(|g| identities.text(g, "Transport"))
        .or_else(|| transports.text("General", "default-transport"))
        .map(|id| format!("Transport {id}"));
    let smtp = transport
        .as_deref()
        .and_then(|group| smtp(transports, group));
    let auth = rc.int("network", "Authentication").unwrap_or(1);
    let smtp_oauth = transport
        .as_deref()
        .and_then(|g| transports.text(g, "authtype"))
        .is_some_and(|t| t.eq_ignore_ascii_case("XOAUTH2"));
    let aliases = identity
        .as_deref()
        .and_then(|g| identities.text(g, "Email Aliases"))
        .map(|a| {
            a.split(',')
                .map(str::trim)
                .filter(|a| a.contains('@'))
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    Some(FoundAccount {
        label: name.unwrap_or_else(|| address.clone()),
        display_name: identity
            .as_deref()
            .and_then(|g| identities.text(g, "Name"))
            .map(String::from),
        address,
        kind: kind_for(imap, smtp),
        sign_in: sign_in(
            auth == AUTH_XOAUTH2 || smtp_oauth,
            !matches!(auth, AUTH_GSSAPI | AUTH_NTLM),
        ),
        other_addresses: aliases,
    })
}

fn smtp(transports: &Ini, group: &str) -> Option<Server> {
    let host = transports.text(group, "host")?.to_owned();
    let security = match transports.text(group, "encryption") {
        Some("SSL") => Some(Security::Tls),
        Some("TLS") => Some(Security::StartTls),
        _ => None,
    };
    Some(Server {
        host,
        port: super::port_or(transports.int(group, "port"), security, 465, 587),
        security,
        user: transports.text(group, "user").unwrap_or("").to_owned(),
    })
}

fn signature(identities: &Ini, group: &str, home: &Path) -> Option<FoundSignature> {
    let address = identities.text(group, "Email Address")?.to_owned();
    if identities.bool(group, "Signature Enabled") == Some(false) {
        return None;
    }
    let html = identities.bool(group, "Inlined Html").unwrap_or(false);
    match identities.text(group, "Signature Type")? {
        "inline" => {
            let body = identities.text(group, "Inline Signature")?.to_owned();
            Some(FoundSignature {
                address,
                is_html: html || looks_like_html(&body),
                body,
            })
        }
        "file" => {
            let path = expand_home(identities.text(group, "Signature File")?, home);
            let body = signature_file(&path)?;
            Some(FoundSignature {
                address,
                is_html: looks_like_html(&body),
                body,
            })
        }
        // A command signature runs a program: Hyperbox never runs it.
        _ => None,
    }
}

#[cfg(test)]
pub(crate) fn parse_for_fuzz(bytes: &[u8]) {
    let ini = Ini::parse(bytes);
    let _ = imap_account(&ini, &ini, &ini, None);
    for group in ini.groups() {
        let _ = signature(&ini, group, Path::new("/nonexistent"));
        let _ = smtp(&ini, group);
    }
}
