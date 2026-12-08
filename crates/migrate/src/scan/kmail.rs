//! KMail (Akonadi): the IMAP and POP resources' rc files, `emailidentities` and
//! `mailtransports`. The passwords are in KWallet and are never read.

use super::{flatpak, kind_for, read_noting, sign_in};
use crate::config::ini::Ini;
use crate::config::read_small;
use crate::found::{AccountKind, App, FoundAccount, FoundApp, Install, Server, SignIn};
use crate::roots::Roots;
use hyperbox_core::contract::model::Security;
use std::path::Path;

/// MailTransport's authentication values.
const AUTH_GSSAPI: i64 = 6;
const AUTH_NTLM: i64 = 5;
const AUTH_XOAUTH2: i64 = 9;

pub(super) fn scan(roots: &Roots, out: &mut Vec<FoundApp>) {
    for (install, config) in [
        (Install::Native, roots.config_home.clone()),
        (
            Install::Flatpak,
            flatpak(roots, "org.kde.kontact").join("config"),
        ),
        (
            Install::Flatpak,
            flatpak(roots, "org.kde.kmail2").join("config"),
        ),
        (
            Install::Snap,
            roots.home.join("snap/kontact/current/.config"),
        ),
    ] {
        if !config.join("emailidentities").is_file() && !config.join("akonadi/agentsrc").is_file() {
            continue;
        }
        if let Some(found) = read(install, &config) {
            out.push(found);
        }
    }
}

fn read(install: Install, config: &Path) -> Option<FoundApp> {
    let mut found = FoundApp {
        app: App::KMail,
        install,
        profile: config.to_path_buf(),
        profile_name: String::new(),
        accounts: Vec::new(),
        problems: Vec::new(),
    };
    let identities = read_noting(&config.join("emailidentities"), &mut found.problems)
        .map(|b| Ini::parse(&b))
        .unwrap_or_default();
    let transports = read_noting(&config.join("mailtransports"), &mut found.problems)
        .map(|b| Ini::parse(&b))
        .unwrap_or_default();
    let mut resources: Vec<String> = std::fs::read_dir(config)
        .ok()?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.starts_with("akonadi_") && n.ends_with("rc"))
        .collect();
    resources.sort();
    for file in resources {
        let instance = file.trim_end_matches("rc");
        let Some(bytes) = read_noting(&config.join(&file), &mut found.problems) else {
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
        } else if instance.starts_with("akonadi_pop3_resource_")
            && let Some(identity) = default_identity(&identities)
            && let Some(address) = identities.text(&identity, "Email Address")
        {
            found.accounts.push(FoundAccount {
                label: name.unwrap_or_else(|| address.to_owned()),
                display_name: identities.text(&identity, "Name").map(String::from),
                address: address.to_owned(),
                kind: AccountKind::Pop,
                sign_in: SignIn::Password,
                other_addresses: Vec::new(),
            });
        }
    }
    (!found.accounts.is_empty() || !found.problems.is_empty()).then_some(found)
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

#[cfg(test)]
pub(crate) fn parse_for_fuzz(bytes: &[u8]) {
    let ini = Ini::parse(bytes);
    let _ = imap_account(&ini, &ini, &ini, None);
    for group in ini.groups() {
        let _ = smtp(&ini, group);
    }
}
