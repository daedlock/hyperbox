//! Claws Mail: `accountrc`. The passwords (`passwordstorerc`, and the `password` key of old
//! versions) are never read.

use super::{kind_for, read_noting, sign_in};
use crate::config::ini::Ini;
use crate::found::{AccountKind, App, FoundAccount, FoundApp, Install, Server};
use crate::roots::Roots;
use hyperbox_core::contract::model::Security;

/// `protocol` values of Claws Mail (`RecvProtocol` in prefs_account.h).
const PROTOCOL_POP3: i64 = 0;
const PROTOCOL_APOP: i64 = 1;
const PROTOCOL_RPOP: i64 = 2;
const PROTOCOL_IMAP: i64 = 3;
/// `ssl_*` values.
const SSL_TUNNEL: i64 = 1;
const SSL_STARTTLS: i64 = 2;
/// OAuth2 in `imap_auth_method` and `smtp_auth_method`.
const IMAP_OAUTH2: i64 = 256;
const SMTP_OAUTH2: i64 = 32;
/// `oauth2_auth_provider` values that Hyperbox signs in to itself.
const OAUTH_GOOGLE: i64 = 0;
const OAUTH_OUTLOOK: i64 = 1;
const OAUTH_EXCHANGE: i64 = 2;

pub(super) fn scan(roots: &Roots, out: &mut Vec<FoundApp>) {
    // The Flatpak copy reads the same folder (it has the home folder).
    let dir = roots.home.join(".claws-mail");
    let mut found = FoundApp {
        app: App::ClawsMail,
        install: Install::Native,
        profile: dir.clone(),
        profile_name: String::new(),
        accounts: Vec::new(),
        problems: Vec::new(),
    };
    if let Some(accountrc) = read_noting(&dir.join("accountrc"), &mut found.problems) {
        read_accounts(&Ini::parse(&accountrc), &mut found);
    }
    if !found.accounts.is_empty() || !found.problems.is_empty() {
        out.push(found);
    }
}

fn read_accounts(ini: &Ini, found: &mut FoundApp) {
    for group in ini.groups().filter(|g| g.starts_with("Account:")) {
        let Some(address) = ini.text(group, "address").map(String::from) else {
            continue;
        };
        let protocol = ini.int(group, "protocol");
        let label = ini
            .text(group, "account_name")
            .unwrap_or(&address)
            .to_owned();
        let user = ini.text(group, "user_id").unwrap_or("").to_owned();
        let imap_auth = ini.int(group, "imap_auth_method").unwrap_or(0);
        let smtp_auth = ini.int(group, "smtp_auth_method").unwrap_or(0);
        let oauth = imap_auth == IMAP_OAUTH2 || smtp_auth == SMTP_OAUTH2;
        let kind = match protocol {
            Some(PROTOCOL_POP3 | PROTOCOL_APOP | PROTOCOL_RPOP) => AccountKind::Pop,
            Some(PROTOCOL_IMAP) => {
                let provider = ini.int(group, "oauth2_auth_provider");
                match (oauth, provider) {
                    (true, Some(OAUTH_GOOGLE)) => AccountKind::Google,
                    (true, Some(OAUTH_OUTLOOK | OAUTH_EXCHANGE)) => AccountKind::Microsoft,
                    _ => {
                        let imap_security = security(ini.int(group, "ssl_imap"));
                        let imap = Server {
                            host: ini.text(group, "receive_server").unwrap_or("").to_owned(),
                            port: port(ini, group, "imap", imap_security, 993, 143),
                            security: imap_security,
                            user: user.clone(),
                        };
                        let smtp = ini.text(group, "smtp_server").map(|host| {
                            let smtp_security = security(ini.int(group, "ssl_smtp"));
                            Server {
                                host: host.to_owned(),
                                port: port(ini, group, "smtp", smtp_security, 465, 25),
                                security: smtp_security,
                                user: ini.text(group, "smtp_user_id").unwrap_or(&user).to_owned(),
                            }
                        });
                        kind_for(imap, smtp)
                    }
                }
            }
            _ => continue,
        };
        found.accounts.push(FoundAccount {
            address,
            display_name: ini.text(group, "name").map(String::from),
            label,
            kind,
            sign_in: sign_in(oauth, true),
            other_addresses: Vec::new(),
        });
    }
}

fn security(value: Option<i64>) -> Option<Security> {
    match value {
        Some(SSL_TUNNEL) => Some(Security::Tls),
        Some(SSL_STARTTLS) => Some(Security::StartTls),
        _ => None,
    }
}

/// A port is read only when `set_<name>port` is on; else the default for the security.
fn port(
    ini: &Ini,
    group: &str,
    name: &str,
    security: Option<Security>,
    tls: u16,
    plain: u16,
) -> u16 {
    let set = ini.int(group, &format!("set_{name}port")) == Some(1);
    let value = set
        .then(|| ini.int(group, &format!("{name}_port")))
        .flatten();
    super::port_or(value, security, tls, plain)
}

#[cfg(test)]
pub(crate) fn parse_for_fuzz(bytes: &[u8]) {
    let mut found = FoundApp {
        app: App::ClawsMail,
        install: Install::Native,
        profile: std::path::PathBuf::from("/"),
        profile_name: String::new(),
        accounts: Vec::new(),
        problems: Vec::new(),
    };
    read_accounts(&Ini::parse(bytes), &mut found);
}
