//! What a scan found, as `Migrate.apps` gives it to QML (the module doc of `migrate.rs` has the
//! shape). Each account found carries the `request` that `AccountSetup.check` and `save` and
//! `AddAccount.fill()` take, so the setup step opens with the other app's settings.

use std::collections::HashMap;
use std::os::unix::ffi::OsStrExt;

use hyperbox_core::contract::model::{Account, ProfileId, Security as Encryption};
use hyperbox_imap::{ImapSettings, Security, Server};
use hyperbox_migrate::{
    AccountKind, App, FoundAccount, FoundApp, FoundSignature, Install, LocalStore, ScanProblem,
    SignIn, StoreFormat,
};
use serde_json::{Value, json};

/// The id of an app's profile in `apps`: the same for the same profile in every scan.
pub(crate) fn app_id(app: &FoundApp) -> String {
    format!(
        "{}:{}:{}",
        app_key(app.app),
        install_key(app.install),
        app.profile.display()
    )
}

/// The key of a local store in its app's `local` list: from its folder, so the same store has
/// the same key in every scan, and a new scan between a choice and Start never changes what a
/// key names.
pub(crate) fn local_key(store: &LocalStore) -> String {
    format!("local-{:016x}", fnv(&[store.root.as_os_str().as_bytes()]))
}

/// The key of a signature in its app's `signatures` list: from its address and text, the same in
/// every scan.
pub(crate) fn signature_key(signature: &FoundSignature) -> String {
    format!(
        "signature-{:016x}",
        fnv(&[signature.address.as_bytes(), signature.body.as_bytes()])
    )
}

/// FNV-1a of the parts, each ended by a 0 byte: the same in every build.
fn fnv(parts: &[&[u8]]) -> u64 {
    parts
        .iter()
        .flat_map(|part| part.iter().chain(std::iter::once(&0)))
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
        })
}

/// The messages of each local store that `count` counted, by app id and store key.
pub(crate) type Counted = HashMap<(String, String), u64>;

/// `apps`: every app the scan found. `counted` holds the messages of each local store that
/// `count` counted; a store not counted yet has `messages: -1`.
pub(crate) fn apps_json(apps: &[FoundApp], accounts: &[Account], counted: &Counted) -> Value {
    Value::Array(
        apps.iter()
            .map(|app| app_json(app, accounts, counted))
            .collect(),
    )
}

fn app_json(app: &FoundApp, accounts: &[Account], counted: &Counted) -> Value {
    let id = app_id(app);
    let access = app.problems.iter().find_map(|p| match p {
        ScanProblem::NeedsAccess { path } => Some(path.display().to_string()),
        ScanProblem::Unreadable { .. } => None,
    });
    let found: Vec<Value> = app
        .accounts
        .iter()
        .enumerate()
        .map(|(i, a)| account_json(i, a, accounts))
        .collect();
    let local: Vec<Value> = app
        .local
        .iter()
        .map(|store| {
            let key = local_key(store);
            let messages = counted.get(&(id.clone(), key.clone())).map_or(-1, |n| *n as i64);
            json!({
                "key": key,
                "label": store.label,
                "format": format_key(store.format),
                "folders": store.folders.len(),
                "messages": messages,
                "bytes": store_bytes(store),
            })
        })
        .collect();
    let signatures: Vec<Value> = app
        .signatures
        .iter()
        .map(|s| json!({ "key": signature_key(s), "address": s.address, "isHtml": s.is_html }))
        .collect();
    json!({
        "id": id,
        "app": app_key(app.app),
        "name": app.app.name(),
        "install": install_key(app.install),
        "running": app.running,
        "profile": app.profile_name,
        "accounts": found,
        "local": local,
        "signatures": signatures,
        "needsAccess": access.is_some(),
        "accessPath": access.unwrap_or_default(),
    })
}

/// The bytes of a store on disk: the sum of its folders.
pub(crate) fn store_bytes(store: &LocalStore) -> u64 {
    store.folders.iter().map(|f| f.bytes).sum()
}

fn account_json(index: usize, found: &FoundAccount, accounts: &[Account]) -> Value {
    let already = accounts
        .iter()
        .any(|a| !a.is_local() && a.address.trim().eq_ignore_ascii_case(found.address.trim()));
    let (kind, request) = match &found.kind {
        AccountKind::Imap { .. } => ("imap", request(found)),
        AccountKind::Google => ("google", request(found)),
        AccountKind::Microsoft => ("microsoft", request(found)),
        AccountKind::Pop => ("pop", None),
    };
    json!({
        "key": format!("account-{index}"),
        "address": found.address,
        "label": found.label,
        "kind": kind,
        "signIn": match found.sign_in {
            SignIn::Password => "password",
            SignIn::OAuth => "oauth",
            SignIn::Other => "other",
        },
        "needsCheck": found.needs_check(),
        "alreadyAdded": already,
        "request": request,
    })
}

/// What `AccountSetup.check` and `save` take for the account: `{address, name, settings,
/// profile}`. `None` for a POP account, which Hyperbox does not add. An IMAP account keeps the
/// other app's servers; a server with no encryption gets TLS on its standard port, as Hyperbox
/// has no plain-text option (the account's `needsCheck` says the person must check it). Google
/// and Microsoft accounts get their provider's servers.
pub(crate) fn request(found: &FoundAccount) -> Option<Value> {
    let address = found.address.trim();
    let (profile, settings) = match &found.kind {
        AccountKind::Pop => return None,
        AccountKind::Google => provider(ProfileId::Google, address),
        AccountKind::Microsoft => provider(ProfileId::Microsoft, address),
        AccountKind::Imap { imap, smtp } => {
            let profile = hyperbox_providers::by_address(address);
            let user = if imap.user.trim().is_empty() {
                address.to_owned()
            } else {
                imap.user.clone()
            };
            let smtp = match smtp {
                Some(smtp) => server(smtp, 465),
                None => Server {
                    host: suggested_host("smtp", address),
                    port: 465,
                    security: Security::Tls,
                },
            };
            let settings = ImapSettings {
                imap: server(imap, 993),
                smtp,
                user,
                sent_copy: !profile.smtp_saves_sent,
            };
            (profile.id, settings)
        }
    };
    Some(json!({
        "address": address,
        "name": found.display_name.as_deref().map(str::trim).unwrap_or_default(),
        "settings": settings,
        "profile": profile,
    }))
}

/// The servers of a provider that signs in with its own page: the settings are kept with the
/// account but the sign-in does not use a password.
fn provider(id: ProfileId, address: &str) -> (ProfileId, ImapSettings) {
    let profile = hyperbox_providers::by_id(id);
    let to = |s: Option<hyperbox_providers::Server>, port: u16| match s {
        Some(s) => Server {
            host: s.host.to_owned(),
            port: s.port,
            security: security(s.security),
        },
        None => Server {
            host: String::new(),
            port,
            security: Security::Tls,
        },
    };
    let settings = ImapSettings {
        imap: to(profile.mail, 993),
        smtp: to(profile.submit, 465),
        user: address.to_owned(),
        sent_copy: !profile.smtp_saves_sent,
    };
    (id, settings)
}

/// A server of another app as setup takes it. No encryption becomes TLS on `tls_port`.
fn server(found: &hyperbox_migrate::Server, tls_port: u16) -> Server {
    match found.security {
        Some(s) => Server {
            host: found.host.trim().to_owned(),
            port: found.port,
            security: security(s),
        },
        None => Server {
            host: found.host.trim().to_owned(),
            port: tls_port,
            security: Security::Tls,
        },
    }
}

fn security(s: Encryption) -> Security {
    match s {
        Encryption::Tls => Security::Tls,
        Encryption::StartTls => Security::StartTls,
    }
}

/// `smtp.example.com` for `ana@example.com`, as setup suggests when it knows nothing.
fn suggested_host(service: &str, address: &str) -> String {
    let domain = address
        .rsplit_once('@')
        .map_or("", |(_, d)| d)
        .to_lowercase();
    if domain.is_empty() || service.len() + 1 + domain.len() > 253 {
        String::new()
    } else {
        format!("{service}.{domain}")
    }
}

fn app_key(app: App) -> &'static str {
    match app {
        App::Thunderbird => "thunderbird",
        App::Betterbird => "betterbird",
        App::SeaMonkey => "seamonkey",
        App::Geary => "geary",
        App::KMail => "kmail",
        App::Evolution => "evolution",
        App::ClawsMail => "claws",
        App::AppleMail => "applemail",
    }
}

fn install_key(install: Install) -> &'static str {
    match install {
        Install::Native => "native",
        Install::Flatpak => "flatpak",
        Install::Snap => "snap",
    }
}

pub(crate) fn format_key(format: StoreFormat) -> &'static str {
    match format {
        StoreFormat::Mbox => "mbox",
        StoreFormat::Maildir { .. } => "maildir",
        StoreFormat::Mh => "mh",
        StoreFormat::Emlx => "emlx",
        StoreFormat::Eml => "eml",
    }
}
