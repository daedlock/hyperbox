//! What a scan found, as `Migrate.scanned` gives it to QML (the module doc of `migrate.rs` has
//! the shape). Each account that Hyperbox can add carries `found`: the answer that
//! `AccountSetup.found` gives for a typed address, made by the same code
//! (`account_setup::found_json`), with the other app's servers in it.

use hyperbox_core::contract::model::{Account, CredentialRef, Endpoint, ProfileId, Security};
use hyperbox_migrate::{AccountKind, Check, FoundAccount, FoundApp, Install, Server, SignIn};
use hyperbox_providers::discovery::{self, Candidate, Found, Step};
use hyperbox_providers::{GENERIC, GOOGLE, MICROSOFT_365, PROTON, Profile};
use serde_json::{Value, json};
use std::path::Path;

use crate::account_setup::found_json;
use crate::compose::sender;

/// The answer of a scan: every app profile with an account, with `added` from `accounts`.
/// `home` is the home folder that was scanned, for the profiles' places.
pub(crate) fn apps_json(apps: &[FoundApp], home: Option<&Path>, accounts: &[Account]) -> Value {
    Value::Array(
        apps.iter()
            .filter(|app| !app.accounts.is_empty())
            .map(|app| {
                json!({
                    "app": app.app.id,
                    "name": app.app.name,
                    "install": match app.install {
                        Install::Native => "",
                        Install::Flatpak(_) => "flatpak",
                        Install::Snap(_) => "snap",
                        Install::Store(_) => "store",
                    },
                    "place": place(&app.profile, home),
                    "profile_name": app.profile_name,
                    "accounts": app
                        .accounts
                        .iter()
                        .map(|a| account_json(a, accounts))
                        .collect::<Vec<_>>(),
                })
            })
            .collect(),
    )
}

/// Where a profile is, for a person: from `~` when it is in the home folder.
fn place(profile: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| profile.strip_prefix(home).ok()) {
        Some(inside) => format!("~{}{}", std::path::MAIN_SEPARATOR, inside.display()),
        None => profile.display().to_string(),
    }
}

pub(crate) fn account_json(found: &FoundAccount, accounts: &[Account]) -> Value {
    let address = found.address.trim();
    json!({
        "address": address,
        "name": found.display_name.as_deref().map_or("", str::trim),
        "label": found.label,
        "kind": match found.kind {
            AccountKind::Imap { .. } => "imap",
            AccountKind::Google => "google",
            AccountKind::Microsoft => "microsoft",
            AccountKind::Pop => "pop",
        },
        "sign_in": match found.sign_in {
            SignIn::Password => "password",
            SignIn::OAuth => "oauth",
            SignIn::Other => "other",
        },
        "needs_check": check(found).is_some(),
        "check": match check(found) {
            Some(Check::Missing) => "missing",
            Some(Check::Security) => "security",
            None => "",
        },
        "added": added(address, accounts),
        "found": setup_found(found),
    })
}

/// The address is an account of Hyperbox, or another address of one, in any case.
pub(crate) fn added(address: &str, accounts: &[Account]) -> bool {
    accounts.iter().any(|account| {
        std::iter::once(account.address.as_str())
            .chain(account.identities.iter().map(|i| i.address.email.as_str()))
            .any(|own| own.trim().eq_ignore_ascii_case(address))
    })
}

/// What a saved Account takes from the other app: its label as the Account's name, and the
/// person's name as the name people see with the address; `None` keeps the Account's own. A
/// label that is only the address is not a name, and a sender name that is already set (by
/// the person, or from Gmail) stays. The values come from another app's files: control
/// characters go, spaces collapse, and a name longer than [`MAX_NAME`] characters is not taken.
///
/// No two accounts share a name: when one of `taken` (the other accounts' names) is the label,
/// or the name Hyperbox gave the Account (its domain, so two accounts on one domain got the
/// same one), the Account takes its address.
pub(crate) fn kept_names(
    account: &Account,
    taken: &[String],
    label: &str,
    name: &str,
) -> (Option<String>, Option<String>) {
    let wanted = kept_label(&account.address, label).unwrap_or_else(|| account.name.clone());
    let unique = if taken.iter().any(|t| same_name(t, &wanted)) {
        account.address.trim().to_owned()
    } else {
        wanted
    };
    let label = Some(unique).filter(|l| *l != account.name);
    let sender = clean(name).filter(|_| sender::sender_name(account).is_none());
    (label, sender)
}

fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// The other app's label as an account name: cleaned, and not when it is only the address.
pub(crate) fn kept_label(address: &str, label: &str) -> Option<String> {
    clean(label).filter(|l| !l.eq_ignore_ascii_case(address.trim()))
}

/// The longest name the import takes, in characters.
const MAX_NAME: usize = 80;

fn clean(text: &str) -> Option<String> {
    let text = text
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    (!text.is_empty() && text.chars().count() <= MAX_NAME).then_some(text)
}

/// What `AccountSetup.found` gives for the account's address, with the other app's servers.
/// `Value::Null` for a POP account, which Hyperbox does not add.
pub(crate) fn setup_found(account: &FoundAccount) -> Value {
    let address = account.address.trim();
    let by_domain = hyperbox_providers::by_address(address);
    let known = by_domain.key != GENERIC.key;
    let found = match &account.kind {
        AccountKind::Pop => return Value::Null,
        AccountKind::Google => provider(by_domain, &GOOGLE, ProfileId::Google, address),
        AccountKind::Microsoft => {
            // A Microsoft address on its own domain is a work or school account.
            provider(by_domain, &MICROSOFT_365, ProfileId::Microsoft, address)
        }
        AccountKind::Imap { imap, smtp } => {
            let profile = imap_profile(address, imap);
            if is_proton(profile) && account.check().is_some() {
                // Bridge with no encryption or a missing value: Bridge's own servers, which
                // its steps then check with its certificate.
                discovery::with_profile(&PROTON, address).ok()
            } else {
                Some(servers(profile, address, imap, smtp.as_ref()))
            }
        }
    };
    let mut json = found_json(address, found);
    // The servers came from the other app, not from Hyperbox's list of providers.
    if !known {
        json["from"] = json!("app");
    }
    json
}

/// The provider Hyperbox knows for an IMAP account: by its address's domain, else by its IMAP
/// server.
fn imap_profile(address: &str, imap: &Server) -> Option<&'static Profile> {
    let by_domain = hyperbox_providers::by_address(address);
    if by_domain.key != GENERIC.key {
        Some(by_domain)
    } else {
        discovery::by_server(imap.host.trim())
    }
}

fn is_proton(profile: Option<&Profile>) -> bool {
    profile.is_some_and(|p| p.id == ProfileId::Proton)
}

/// [`FoundAccount::check`], except that no SMTP server is not a missing value when Hyperbox
/// knows the provider's SMTP server: [`servers`] takes it, and the form has nothing to fill in.
/// A Proton Mail account needs no check: Bridge's own steps check it (`setup_found`).
fn check(found: &FoundAccount) -> Option<Check> {
    if let AccountKind::Imap { imap, .. } = &found.kind
        && is_proton(imap_profile(found.address.trim(), imap))
    {
        return None;
    }
    match (&found.kind, found.check()) {
        (AccountKind::Imap { imap, smtp: None }, Some(Check::Missing))
            if !imap.host.trim().is_empty()
                && imap.port != 0
                && imap_profile(found.address.trim(), imap)
                    .and_then(|p| p.submit)
                    .is_some() =>
        {
            imap.security.is_none().then_some(Check::Security)
        }
        (_, check) => check,
    }
}

/// The settings of a Google or Microsoft account: the profile of the address's domain when it
/// is that provider's (gmail.com, outlook.com), else `fallback`.
fn provider(
    by_domain: &'static Profile,
    fallback: &'static Profile,
    id: ProfileId,
    address: &str,
) -> Option<Found> {
    let profile = if by_domain.id == id {
        by_domain
    } else {
        fallback
    };
    discovery::with_profile(profile, address).ok()
}

/// The other app's IMAP and SMTP servers as discovery's answer. They are verified: the person
/// uses them already. A server with no encryption gets TLS on its standard port and is not
/// verified (Hyperbox has no plain-text option; `needs_check` sends the person to the server
/// settings). With no SMTP server, the profile's is used, else `smtp.<domain>`, not verified.
fn servers(
    profile: Option<&'static Profile>,
    address: &str,
    imap: &Server,
    smtp: Option<&Server>,
) -> Found {
    let mail = endpoint(imap, address, 993);
    let submit = match smtp {
        Some(smtp) => endpoint(smtp, &mail.value.user, 465),
        None => {
            let (host, port, security, verified) = match profile.and_then(|p| p.submit) {
                Some(s) => (s.host.to_owned(), s.port, s.security, true),
                None => (smtp_host(address), 465, Security::Tls, false),
            };
            Candidate {
                value: Endpoint {
                    host,
                    port,
                    security,
                    user: mail.value.user.clone(),
                },
                verified,
            }
        }
    };
    let verified = mail.verified && submit.verified;
    Found {
        profile,
        mail: vec![mail],
        submit: vec![submit],
        calendar: Vec::new(),
        jmap: Vec::new(),
        auth: profile.map_or_else(|| vec![CredentialRef::Password], |p| p.credentials.to_vec()),
        from: Step::Profile,
        verified,
    }
}

/// One server of the other app. An empty login is `fallback_user` (SMTP takes the IMAP login,
/// IMAP the address).
fn endpoint(server: &Server, fallback_user: &str, tls_port: u16) -> Candidate<Endpoint> {
    let user = match server.user.trim() {
        "" => fallback_user.to_owned(),
        user => user.to_owned(),
    };
    let (port, security) = match server.security {
        Some(security) => (server.port, security),
        None => (tls_port, Security::Tls),
    };
    Candidate {
        value: Endpoint {
            host: server.host.trim().to_owned(),
            port,
            security,
            user,
        },
        verified: server.security.is_some() && !server.host.trim().is_empty() && port != 0,
    }
}

/// `smtp.example.com` for `ana@example.com`, as setup suggests when it knows nothing.
fn smtp_host(address: &str) -> String {
    let domain = hyperbox_providers::domain_of(address).unwrap_or_default();
    if domain.is_empty() || domain.len() + 5 > 253 {
        String::new()
    } else {
        format!("smtp.{domain}")
    }
}
