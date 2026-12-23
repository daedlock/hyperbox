//! The mail clients, one file and one struct each, and the helpers their readers share. To add
//! a client, see the crate doc.

mod betterbird;
mod claws;
mod emclient;
mod evolution;
mod geary;
mod kmail;
mod mozilla;
mod outlook;
mod seamonkey;
mod thunderbird;

use crate::client::MailClient;
use crate::found::{AccountKind, Server, SignIn};
use hyperbox_core::contract::model::Security;

/// Every client the scan looks for, in the order the scan gives them.
pub static CLIENTS: &[&dyn MailClient] = &[
    &thunderbird::Thunderbird,
    &betterbird::Betterbird,
    &seamonkey::SeaMonkey,
    &geary::Geary,
    &kmail::KMail,
    &evolution::Evolution,
    &claws::ClawsMail,
    &outlook::Outlook,
    &emclient::EmClient,
];

/// The kind of an account on this host: Gmail and Microsoft hosts get their own sign-in.
fn kind_for(imap: Server, smtp: Option<Server>) -> AccountKind {
    let host = imap.host.to_ascii_lowercase();
    if is_google(&host) {
        AccountKind::Google
    } else if is_microsoft(&host) {
        AccountKind::Microsoft
    } else {
        AccountKind::Imap { imap, smtp }
    }
}

fn is_google(host: &str) -> bool {
    host == "imap.gmail.com" || host == "imap.googlemail.com" || host.ends_with(".gmail.com")
}

fn is_microsoft(host: &str) -> bool {
    [
        "outlook.office365.com",
        "outlook.office.com",
        "imap-mail.outlook.com",
        "outlook.live.com",
        "imap.outlook.com",
    ]
    .contains(&host)
        || host.ends_with(".office365.com")
        || host.ends_with(".outlook.com")
}

/// A port, else the default port for this security. 0 and values that are no port are missing.
fn port_or(port: Option<i64>, security: Option<Security>, tls: u16, plain: u16) -> u16 {
    port.and_then(|p| u16::try_from(p).ok())
        .filter(|p| *p != 0)
        .unwrap_or(if security == Some(Security::Tls) {
            tls
        } else {
            plain
        })
}

/// A sign-in that is OAuth when `oauth`, a password when `password`, else other.
fn sign_in(oauth: bool, password: bool) -> SignIn {
    if oauth {
        SignIn::OAuth
    } else if password {
        SignIn::Password
    } else {
        SignIn::Other
    }
}
