//! KMail (Akonadi): the IMAP and POP resources' rc files, `emailidentities` and
//! `mailtransports`. The passwords are in KWallet and are never read.
//!
//! KConfig does not write a value that is equal to its default, so a missing key means the
//! default of KMail's own settings, not "unknown".

use super::{flatpak, kind_for, read_noting, sign_in};
use crate::config::ini::Ini;
use crate::config::read_small;
use crate::found::{AccountKind, App, FoundAccount, FoundApp, Install, Server, SignIn};
use crate::roots::Roots;
use hyperbox_core::contract::model::Security;
use std::collections::HashMap;
use std::path::Path;

/// MailTransport's authentication values (the order of `authtype` in `mailtransport.kcfg`).
/// The IMAP resource's `Authentication` uses the same numbers.
const AUTH_GSSAPI: i64 = 4;
const AUTH_NTLM: i64 = 5;
const AUTH_XOAUTH2: i64 = 9;

/// The IMAP resource's defaults: SSL/TLS on port 993.
const IMAP_PORT: u16 = 993;
/// MailTransport's defaults: SSL/TLS, and port 587 for every encryption.
const SMTP_PORT: u16 = 587;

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
    let identities = Identities::new(
        read_noting(&config.join("emailidentities"), &mut found.problems)
            .map(|b| Ini::parse(&b))
            .unwrap_or_default(),
    );
    let transports = read_noting(&config.join("mailtransports"), &mut found.problems)
        .map(|b| Ini::parse(&b))
        .unwrap_or_default();
    let resource = |e: &std::fs::DirEntry| {
        e.file_name().to_str().is_some_and(|n| {
            [
                "akonadi_imap_resource_",
                "akonadi_gmail_resource_",
                "akonadi_pop3_resource_",
            ]
            .iter()
            .any(|p| n.starts_with(p))
                && n.ends_with("rc")
        })
    };
    let resources: Vec<String> = super::entries(config, resource)
        .into_iter()
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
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
        } else if let Some(account) = pop_account(&rc, &identities, name) {
            found.accounts.push(account);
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

/// The identities of `emailidentities`, found by uoid and by address. They are found once for
/// all the resources: a search of every group for each resource is slow when a file holds many
/// groups.
struct Identities {
    ini: Ini,
    /// The group of the default identity: the one that `[General] Default Identity` names, else
    /// the first.
    default: Option<String>,
    /// The first group of each uoid.
    by_uoid: HashMap<String, String>,
    /// The first group of each address, in ASCII lower case.
    by_address: HashMap<String, String>,
}

impl Identities {
    fn new(ini: Ini) -> Identities {
        let mut by_uoid = HashMap::new();
        let mut by_address = HashMap::new();
        let mut first = None;
        for group in ini.groups().filter(|g| g.starts_with("Identity")) {
            first.get_or_insert(group);
            if let Some(uoid) = ini.text(group, "uoid") {
                by_uoid
                    .entry(uoid.to_owned())
                    .or_insert_with(|| group.to_owned());
            }
            if let Some(address) = ini.text(group, "Email Address") {
                by_address
                    .entry(address.to_ascii_lowercase())
                    .or_insert_with(|| group.to_owned());
            }
        }
        let default = ini
            .text("General", "Default Identity")
            .and_then(|uoid| by_uoid.get(uoid).cloned())
            .or_else(|| first.map(String::from));
        Identities {
            ini,
            default,
            by_uoid,
            by_address,
        }
    }

    fn default(&self) -> Option<&str> {
        self.default.as_deref()
    }

    fn by_uoid(&self, uoid: &str) -> Option<&str> {
        self.by_uoid.get(uoid).map(String::as_str)
    }

    fn by_address(&self, address: &str) -> Option<&str> {
        self.by_address
            .get(&address.to_ascii_lowercase())
            .map(String::as_str)
    }

    /// A value of an identity.
    fn text(&self, identity: Option<&str>, key: &str) -> Option<&str> {
        self.ini.text(identity?, key)
    }
}

/// A POP3 resource has no identity key: KMail picks the identity for each message. The
/// identity with the login's address is the account's; with none, the login is the address,
/// and a login that is not an address gives the default identity, as in KMail.
fn pop_account(rc: &Ini, identities: &Identities, name: Option<String>) -> Option<FoundAccount> {
    let login = rc.text("General", "login").unwrap_or("");
    let identity = identities
        .by_address(login)
        .or_else(|| identities.default().filter(|_| !login.contains('@')));
    let address = identities.text(identity, "Email Address").unwrap_or(login);
    if !address.contains('@') {
        return None;
    }
    Some(FoundAccount {
        label: name.unwrap_or_else(|| address.to_owned()),
        display_name: identities.text(identity, "Name").map(String::from),
        address: address.to_owned(),
        kind: AccountKind::Pop,
        sign_in: SignIn::Password,
        other_addresses: Vec::new(),
    })
}

fn imap_account(
    rc: &Ini,
    identities: &Identities,
    transports: &Ini,
    name: Option<String>,
) -> Option<FoundAccount> {
    let use_default = rc.bool("cache", "UseDefaultIdentity").unwrap_or(true);
    let identity = match rc.text("cache", "AccountIdentity") {
        Some(uoid) if !use_default => identities.by_uoid(uoid),
        _ => None,
    }
    .or_else(|| identities.default());
    let user = rc.text("network", "UserName").unwrap_or("").to_owned();
    let address = identities
        .text(identity, "Email Address")
        .map(String::from)
        .or_else(|| user.contains('@').then(|| user.clone()))?;
    // The resource connects without encryption for any other `Safety` value.
    let security = match rc.text("network", "Safety").unwrap_or("SSL") {
        "SSL" => Some(Security::Tls),
        "STARTTLS" => Some(Security::StartTls),
        _ => None,
    };
    let imap = Server {
        host: rc.text("network", "ImapServer").unwrap_or("").to_owned(),
        port: port(rc.int("network", "ImapPort"), IMAP_PORT),
        security,
        user,
    };
    let transport = identities
        .text(identity, "Transport")
        .or_else(|| transports.text("General", "default-transport"))
        .map(|id| format!("Transport {id}"));
    let smtp = transport
        .as_deref()
        .and_then(|group| smtp(transports, group));
    let auth = rc.int("network", "Authentication").unwrap_or(1);
    // KConfig writes an enum as its name or as its number.
    let smtp_oauth = transport.as_deref().is_some_and(|g| {
        transports.bool(g, "auth") == Some(true)
            && transports
                .text(g, "authtype")
                .is_some_and(|t| t.eq_ignore_ascii_case("XOAUTH2") || t.parse() == Ok(AUTH_XOAUTH2))
    });
    let aliases = identities
        .text(identity, "Email Aliases")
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
        display_name: identities.text(identity, "Name").map(String::from),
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
    Some(Server {
        host,
        port: port(transports.int(group, "port"), SMTP_PORT),
        security: smtp_security(transports.text(group, "encryption")),
        user: transports.text(group, "user").unwrap_or("").to_owned(),
    })
}

/// MailTransport's `encryption`, read as KConfig reads an enum: the name in any case, or its
/// number; no value or a value that is not a number is the default, SSL. "TLS" is STARTTLS.
fn smtp_security(value: Option<&str>) -> Option<Security> {
    let value = value.map(str::to_ascii_lowercase);
    match value.as_deref() {
        Some("none" | "0") => None,
        Some("tls" | "2") => Some(Security::StartTls),
        // A number that is no choice: KMail sends without encryption.
        Some(v) if v != "1" && v.parse::<i64>().is_ok() => None,
        _ => Some(Security::Tls),
    }
}

/// A port, or the app's default when the key is missing or not a port.
fn port(value: Option<i64>, default: u16) -> u16 {
    value
        .and_then(|p| u16::try_from(p).ok())
        .filter(|p| *p != 0)
        .unwrap_or(default)
}

#[cfg(test)]
pub(crate) fn parse_for_fuzz(bytes: &[u8]) {
    let ini = Ini::parse(bytes);
    let identities = Identities::new(Ini::parse(bytes));
    let _ = imap_account(&ini, &identities, &ini, None);
    let _ = pop_account(&ini, &identities, None);
    for group in ini.groups() {
        let _ = smtp(&ini, group);
    }
}
