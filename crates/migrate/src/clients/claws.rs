//! Claws Mail: `accountrc`. The passwords (`passwordstorerc`, and the `password` key of old
//! versions) are never read.

use super::{kind_for, sign_in};
use crate::client::{Base, Files, Location, MailClient, Profile};
use crate::config::ini::Ini;
use crate::found::{AccountKind, App, FoundAccount, Install, Server};
use crate::roots::Platform::{Linux, MacOs};
use hyperbox_core::contract::model::Security;

/// `protocol` values of Claws Mail 3.14 and later (`RecvProtocol` in prefs_account.h). APOP is
/// not a protocol of its own: it is `use_apop_auth` on a POP3 account. News, local and SMTP-only
/// accounts are not mail accounts that Hyperbox can add.
const PROTOCOL_POP3: i64 = 0;
const PROTOCOL_IMAP: i64 = 1;
/// Before 3.14, Claws numbered the protocols as Sylpheed does (0 POP3, 1 APOP, 2 RPOP, 3 IMAP)
/// and wrote no `config_version` (or 0). Claws moves such an account to the new numbers only at
/// its next start, so a file of a Claws that was not started since then still has them. A -1 is
/// written by 3.14 and later only, for an account made in that session: it has the new numbers.
const OLD_APOP: i64 = 1;
const OLD_RPOP: i64 = 2;
const OLD_IMAP: i64 = 3;
/// `ssl_*` values (`SSLType`). Claws writes 0 for no TLS; for SMTP, 0 still uses STARTTLS when
/// the server offers it, but nothing makes it do so.
const SSL_TUNNEL: i64 = 1;
const SSL_STARTTLS: i64 = 2;
/// OAuth2 in `imap_auth_method` and `smtp_auth_method`.
const IMAP_OAUTH2: i64 = 256;
const SMTP_OAUTH2: i64 = 32;
/// `oauth2_auth_provider` values (`Oauth2Service` in oauth2.h) that Hyperbox signs in to itself.
/// 0 is "Select" (no provider); the Microsoft government cloud and Yahoo are not here.
const OAUTH_GOOGLE: i64 = 1;
const OAUTH_OUTLOOK: i64 = 2;
const OAUTH_EXCHANGE: i64 = 3;

pub(super) struct ClawsMail;

impl MailClient for ClawsMail {
    fn app(&self) -> App {
        App {
            id: "claws",
            name: "Claws Mail",
        }
    }

    fn locations(&self) -> &'static [Location] {
        &[
            Location {
                platform: Linux,
                install: Install::Native,
                base: Base::Home,
                path: ".claws-mail",
            },
            // The Flatpak may use the home folder, and keeps its config where the native app
            // does: the scan finds it as the native app's.
            Location {
                platform: Linux,
                install: Install::Flatpak("org.claws_mail.Claws-Mail"),
                base: Base::Home,
                path: ".claws-mail",
            },
            Location {
                platform: MacOs,
                install: Install::Native,
                base: Base::Home,
                path: ".claws-mail",
            },
        ]
    }

    fn accounts(&self, profile: &Profile, files: &mut Files) -> Vec<FoundAccount> {
        files
            .read(&profile.dir.join("accountrc"))
            .map(|bytes| read_accounts(&Ini::parse(&bytes)))
            .unwrap_or_default()
    }
}

fn read_accounts(ini: &Ini) -> Vec<FoundAccount> {
    let mut accounts = Vec::new();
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
        let old_numbers = matches!(ini.int(group, "config_version"), None | Some(0));
        let is_imap = match (protocol, old_numbers) {
            // Claws reads a missing protocol as POP3.
            (Some(PROTOCOL_POP3) | None, _) | (Some(OLD_APOP | OLD_RPOP), true) => false,
            (Some(PROTOCOL_IMAP), false) | (Some(OLD_IMAP), true) => true,
            _ => continue,
        };
        let kind = match is_imap {
            false => AccountKind::Pop,
            true => {
                let provider = ini.int(group, "oauth2_auth_provider");
                match (oauth, provider) {
                    (true, Some(OAUTH_GOOGLE)) => AccountKind::Google,
                    (true, Some(OAUTH_OUTLOOK | OAUTH_EXCHANGE)) => AccountKind::Microsoft,
                    _ => {
                        let imap_security = security(ini, group, "ssl_imap");
                        let imap = Server {
                            host: ini.text(group, "receive_server").unwrap_or("").to_owned(),
                            port: port(ini, group, "imap", imap_security, 993, 143),
                            security: imap_security,
                            user: user.clone(),
                        };
                        let smtp = ini.text(group, "smtp_server").map(|host| {
                            let smtp_security = security(ini, group, "ssl_smtp");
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
        };
        accounts.push(FoundAccount {
            address,
            display_name: ini.text(group, "name").map(String::from),
            label,
            kind,
            sign_in: sign_in(oauth, true),
            other_addresses: Vec::new(),
        });
    }
    accounts
}

/// A missing key is TLS, as in Claws (its default for each `ssl_*` key is 1).
fn security(ini: &Ini, group: &str, key: &str) -> Option<Security> {
    match ini.int(group, key).unwrap_or(SSL_TUNNEL) {
        SSL_TUNNEL => Some(Security::Tls),
        SSL_STARTTLS => Some(Security::StartTls),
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
