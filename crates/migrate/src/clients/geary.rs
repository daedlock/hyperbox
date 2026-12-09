//! Geary: one `geary.ini` per account. An account from GNOME Online Accounts has its servers
//! in GOA's `accounts.conf`. The passwords are in the keyring and are never read.

use super::kind_for;
use crate::client::{Base, Files, Location, MailClient, Profile};
use crate::config::ini::Ini;
use crate::config::mailbox;
use crate::found::{AccountKind, App, FoundAccount, Install, Server, SignIn};
use crate::roots::Platform::Linux;
use hyperbox_core::contract::model::Security;

pub(super) struct Geary;

impl MailClient for Geary {
    fn app(&self) -> App {
        App {
            id: "geary",
            name: "Geary",
        }
    }

    fn locations(&self) -> &'static [Location] {
        &[
            Location {
                platform: Linux,
                install: Install::Native,
                base: Base::XdgConfig,
                path: "geary",
            },
            Location {
                platform: Linux,
                install: Install::Flatpak("org.gnome.Geary"),
                base: Base::XdgConfig,
                path: "geary",
            },
        ]
    }

    /// One folder for each account, with its `geary.ini`. GNOME Online Accounts runs outside
    /// the Flatpak: its file is in the person's own config folder for every install.
    fn accounts(&self, profile: &Profile, files: &mut Files) -> Vec<FoundAccount> {
        let goa_file = files.roots().config_home.join("goa-1.0/accounts.conf");
        let goa = files.read_small(&goa_file).map(|b| Ini::parse(&b));
        let folders = files.entries(&profile.dir, |e| e.file_type().is_ok_and(|t| t.is_dir()));
        let mut inis: Vec<Ini> = folders
            .iter()
            .filter_map(|folder| files.read(&folder.path().join("geary.ini")))
            .map(|bytes| Ini::parse(&bytes))
            .collect();
        // Geary lists its accounts by `ordinal`; a GOA account's folder name says nothing of it.
        inis.sort_by_key(|ini| ini.int("Account", "ordinal").unwrap_or(i64::MAX));
        inis.iter()
            .filter_map(|ini| read_account(ini, goa.as_ref()))
            .collect()
    }
}

fn read_account(ini: &Ini, goa: Option<&Ini>) -> Option<FoundAccount> {
    if ini.text("Metadata", "status") == Some("removed") {
        return None;
    }
    let mailboxes: Vec<(Option<String>, String)> = ini
        .list("Account", "sender_mailboxes")
        .iter()
        .filter_map(|m| mailbox(m))
        .collect();
    let (display_name, address) = mailboxes.first().cloned()?;
    let label = ini.text("Account", "label").unwrap_or(&address).to_owned();
    let goa_id = ini.text("Metadata", "goa_id");
    let (kind, sign_in) = match (ini.text("Account", "service_provider"), goa_id) {
        (Some("gmail"), _) => (AccountKind::Google, SignIn::Password),
        (Some("outlook"), _) => (AccountKind::Microsoft, SignIn::Password),
        (_, Some(id)) => from_goa(goa?, id)?,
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
    Some(FoundAccount {
        address,
        display_name,
        label,
        kind,
        sign_in,
        other_addresses: mailboxes.into_iter().skip(1).map(|(_, a)| a).collect(),
    })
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
        // GOA's Microsoft 365 is `ms_graph`; `windows_live` is only in old configs.
        "ms_graph" | "windows_live" | "exchange" => Some((AccountKind::Microsoft, SignIn::OAuth)),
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
