//! KMail (Akonadi): the IMAP and POP resources' rc files, `emailidentities` and
//! `mailtransports`. The passwords are in KWallet and are never read.
//!
//! KConfig does not write a value that is equal to its default, so a missing key means the
//! default of KMail's own settings, not "unknown".

use super::{kind_for, sign_in};
use crate::client::{Base, Files, Location, MailClient, Profile};
use crate::config::ini::Ini;
use crate::found::{AccountKind, App, FoundAccount, Install, Server, SignIn};
use crate::roots::Platform::Linux;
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
/// MailTransport's default encryption is SSL/TLS. Its default port was 587 for every
/// encryption, and is 465 since KDE Gear 25.12 (kmailtransport 79d3da0); the file does not say
/// which KMail wrote it, and KMail reads an old file with its own default. A missing port is the
/// usual one for the encryption: 465 for SSL/TLS, as KMail 25.12 and later write it, and 587 for
/// STARTTLS, as KMail before 25.12 wrote it (a later one writes 587 for STARTTLS).
const SMTP_TLS_PORT: u16 = 465;
const SMTP_PORT: u16 = 587;

pub(super) struct KMail;

impl MailClient for KMail {
    fn app(&self) -> App {
        App {
            id: "kmail",
            name: "KMail",
        }
    }

    /// KMail's files are in the config folder itself.
    fn locations(&self) -> &'static [Location] {
        &[
            Location {
                platform: Linux,
                install: Install::Native,
                base: Base::XdgConfig,
                path: "",
            },
            Location {
                platform: Linux,
                install: Install::Flatpak("org.kde.kontact"),
                base: Base::XdgConfig,
                path: "",
            },
        ]
    }

    fn accounts(&self, profile: &Profile, files: &mut Files) -> Vec<FoundAccount> {
        let config = &profile.dir;
        let identities = Identities::new(
            files
                .read(&config.join("emailidentities"))
                .map(|b| Ini::parse(&b))
                .unwrap_or_default(),
        );
        let transports = files
            .read(&config.join("mailtransports"))
            .map(|b| Ini::parse(&b))
            .unwrap_or_default();
        let resource = |e: &std::fs::DirEntry| {
            e.file_name()
                .to_str()
                .is_some_and(|n| RESOURCES.iter().any(|p| n.starts_with(p)) && n.ends_with("rc"))
        };
        let resources: Vec<String> = files
            .entries(config, resource)
            .into_iter()
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        let mut accounts = Vec::new();
        for file in resources {
            let Some(bytes) = files.read(&config.join(&file)) else {
                continue;
            };
            let rc = Ini::parse(&bytes);
            let (agent, instance) = agent_of(file.trim_end_matches("rc"));
            let name = agent_name(config, agent, instance, files);
            let account = if agent.starts_with("akonadi_pop3_resource_") {
                pop_account(&rc, &identities, name)
            } else {
                imap_account(&rc, &identities, &transports, name)
            };
            accounts.extend(account);
        }
        accounts
    }
}

/// The kinds of Akonadi resources that hold a mail account, by the start of their agent ID.
const RESOURCES: [&str; 3] = [
    "akonadi_imap_resource_",
    "akonadi_gmail_resource_",
    "akonadi_pop3_resource_",
];

/// The agent ID and the Akonadi instance of a resource's rc file name (without `rc`). An
/// Akonadi that runs as a named instance (the Kontact Flatpak's `flatpak`) adds `_<instance>` to
/// the agent ID: `akonadi_imap_resource_0_flatpak`.
fn agent_of(name: &str) -> (&str, Option<&str>) {
    let number = RESOURCES
        .iter()
        .find_map(|p| name.strip_prefix(p))
        .unwrap_or("");
    let digits = number.bytes().take_while(u8::is_ascii_digit).count();
    let end = name.len() - number.len() + digits;
    match name[end..].strip_prefix('_') {
        Some(instance) if !instance.is_empty() => (&name[..end], Some(instance)),
        _ => (name, None),
    }
}

/// The name the person gave a resource: `[Agent] Name` of `akonadi/agent_config_<agent>`, or of
/// `akonadi/instance/<instance>/agent_config_<agent>` for a named instance.
fn agent_name(
    config: &Path,
    agent: &str,
    instance: Option<&str>,
    files: &mut Files,
) -> Option<String> {
    let mut folder = config.join("akonadi");
    if let Some(instance) = instance {
        folder = folder.join("instance").join(instance);
    }
    let bytes = files.read_small(&folder.join(format!("agent_config_{agent}")))?;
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
    let user = rc.text("network", "UserName").unwrap_or("").to_owned();
    // `UseDefaultIdentity` is true by default, and KConfig leaves a default out of the file:
    // an account added in KMail without a change of identity names none. A login with its own
    // identity is then that identity's account, not the default identity's.
    let use_default = rc.bool("cache", "UseDefaultIdentity").unwrap_or(true);
    let identity = match rc.text("cache", "AccountIdentity") {
        Some(uoid) if !use_default => identities.by_uoid(uoid),
        _ => None,
    }
    .or_else(|| identities.by_address(&user))
    .or_else(|| identities.default());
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
    let security = smtp_security(transports.text(group, "encryption"));
    let default = if security == Some(Security::Tls) {
        SMTP_TLS_PORT
    } else {
        SMTP_PORT
    };
    Some(Server {
        host,
        port: port(transports.int(group, "port"), default),
        security,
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
