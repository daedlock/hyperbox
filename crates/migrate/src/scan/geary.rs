//! Geary: one `geary.ini` per account (accounts and signatures only: `geary.db` is a server
//! copy). An account from GNOME Online Accounts has its servers in GOA's `accounts.conf`.

use super::{flatpak, kind_for, process_runs};
use crate::config::ini::Ini;
use crate::config::{looks_like_html, mailbox, read_small};
use crate::found::{
    AccountKind, App, FoundAccount, FoundApp, FoundSignature, Install, Server, SignIn,
};
use crate::roots::Roots;
use hyperbox_core::contract::model::Security;

pub(super) fn scan(roots: &Roots, out: &mut Vec<FoundApp>) {
    let goa = read_small(&roots.config_home.join("goa-1.0/accounts.conf")).map(|b| Ini::parse(&b));
    for (install, dir) in [
        (Install::Native, roots.config_home.join("geary")),
        (
            Install::Flatpak,
            flatpak(roots, "org.gnome.Geary").join("config/geary"),
        ),
    ] {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut names: Vec<_> = entries
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.path())
            .collect();
        names.sort();
        let mut found = FoundApp {
            app: App::Geary,
            install,
            profile: dir.clone(),
            profile_name: String::new(),
            running: process_runs(roots, &["geary"]),
            accounts: Vec::new(),
            local: Vec::new(),
            signatures: Vec::new(),
            problems: Vec::new(),
        };
        for account_dir in names {
            let Some(bytes) = read_small(&account_dir.join("geary.ini")) else {
                continue;
            };
            let ini = Ini::parse(&bytes);
            read_account(&ini, goa.as_ref(), &mut found);
        }
        if !found.accounts.is_empty() {
            out.push(found);
        }
    }
}

fn read_account(ini: &Ini, goa: Option<&Ini>, found: &mut FoundApp) {
    if ini.text("Metadata", "status") == Some("removed") {
        return;
    }
    let mailboxes: Vec<(Option<String>, String)> = ini
        .list("Account", "sender_mailboxes")
        .iter()
        .filter_map(|m| mailbox(m))
        .collect();
    let Some((display_name, address)) = mailboxes.first().cloned() else {
        return;
    };
    let label = ini.text("Account", "label").unwrap_or(&address).to_owned();
    let goa_id = ini.text("Metadata", "goa_id");
    let (kind, sign_in) = match (ini.text("Account", "service_provider"), goa_id) {
        (Some("gmail"), _) => (AccountKind::Google, SignIn::Password),
        (Some("outlook"), _) => (AccountKind::Microsoft, SignIn::Password),
        (_, Some(id)) => match goa.and_then(|goa| from_goa(goa, id)) {
            Some(found) => found,
            None => return,
        },
        _ => {
            let imap = server(ini, "Incoming", &address, 993, 143);
            let mut smtp = server(ini, "Outgoing", &address, 465, 587);
            if ini
                .text("Outgoing", "credentials")
                .is_some_and(|c| c.eq_ignore_ascii_case("use-incoming"))
            {
                smtp.user = imap.user.clone();
            }
            (kind_for(imap, Some(smtp)), SignIn::Password)
        }
    };
    if ini.bool("Account", "use_signature") == Some(true)
        && let Some(body) = ini.text("Account", "signature")
    {
        found.signatures.push(FoundSignature {
            address: address.clone(),
            body: body.to_owned(),
            is_html: looks_like_html(body),
        });
    }
    found.accounts.push(FoundAccount {
        address,
        display_name,
        label,
        kind,
        sign_in,
        other_addresses: mailboxes.into_iter().skip(1).map(|(_, a)| a).collect(),
    });
}

/// `[Incoming]` or `[Outgoing]` of a manual account.
fn server(ini: &Ini, group: &str, address: &str, tls: u16, plain: u16) -> Server {
    let security = match ini
        .text(group, "transport_security")
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("transport") => Some(Security::Tls),
        Some("start-tls" | "starttls") => Some(Security::StartTls),
        _ => None,
    };
    Server {
        host: ini.text(group, "host").unwrap_or("").to_owned(),
        port: super::port_or(ini.int(group, "port"), security, tls, plain),
        security,
        user: ini.text(group, "login").unwrap_or(address).to_owned(),
    }
}

/// A GOA account: Google and Microsoft by their provider, IMAP from GOA's server values.
fn from_goa(goa: &Ini, id: &str) -> Option<(AccountKind, SignIn)> {
    let group = format!("Account {id}");
    let provider = goa.text(&group, "Provider")?;
    match provider {
        "google" => Some((AccountKind::Google, SignIn::OAuth)),
        "ms365" | "windows_live" | "exchange" => Some((AccountKind::Microsoft, SignIn::OAuth)),
        "imap_smtp" => {
            let goa_server = |prefix: &str, tls: u16, plain: u16| {
                let security = if goa.bool(&group, &format!("{prefix}UseSsl")) == Some(true) {
                    Some(Security::Tls)
                } else if goa.bool(&group, &format!("{prefix}UseTls")) == Some(true) {
                    Some(Security::StartTls)
                } else {
                    None
                };
                let (host, port) = split_host(goa.text(&group, &format!("{prefix}Host"))?);
                Some(Server {
                    host,
                    port: super::port_or(port, security, tls, plain),
                    security,
                    user: goa
                        .text(&group, &format!("{prefix}UserName"))
                        .unwrap_or("")
                        .to_owned(),
                })
            };
            let imap = goa_server("Imap", 993, 143)?;
            let smtp = goa_server("Smtp", 465, 587);
            Some((kind_for(imap, smtp), SignIn::Password))
        }
        _ => None,
    }
}

/// GOA writes a port after the host when it is not the default (`mail.example.com:1993`).
fn split_host(text: &str) -> (String, Option<i64>) {
    match text.rsplit_once(':') {
        Some((host, port)) if port.bytes().all(|b| b.is_ascii_digit()) && !port.is_empty() => {
            (host.to_owned(), port.parse().ok())
        }
        _ => (text.to_owned(), None),
    }
}

#[cfg(test)]
pub(crate) fn parse_for_fuzz(bytes: &[u8]) {
    let ini = Ini::parse(bytes);
    let mut found = FoundApp {
        app: App::Geary,
        install: Install::Native,
        profile: std::path::PathBuf::from("/"),
        profile_name: String::new(),
        running: false,
        accounts: Vec::new(),
        local: Vec::new(),
        signatures: Vec::new(),
        problems: Vec::new(),
    };
    read_account(&ini, Some(&ini), &mut found);
}
