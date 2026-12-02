//! GMX. The international service (gmx.com and its country domains) and the German-language
//! one (gmx.net, gmx.de, gmx.at, gmx.ch) have their own servers. IMAP is off until the person
//! turns it on, and it turns off again after a long time without use.
//!
//! Sources (checked 2026-11-19):
//! - gmx.com servers: https://support.gmx.com/pop-imap/imap/server.html
//! - gmx.com, turning IMAP on: https://support.gmx.com/pop-imap/toggle.html
//! - gmx.com app passwords: https://support.gmx.com/security/2fa/application-specific-passwords.html
//! - gmx.net servers: https://hilfe.gmx.net/pop-imap/imap/imap-serverdaten.html
//! - gmx.net, turning IMAP on: https://hilfe.gmx.net/pop-imap/einschalten.html
//! - gmx.net app passwords: https://hilfe.gmx.net/sicherheit/2fa/anwendungsspezifisches-passwort.html
//! - gmx.com CalDAV: https://support.gmx.com/organizer/synchronizing/synchronizing-thunderbird.html
//! - gmx.net CalDAV: https://hilfe.gmx.net/kalender/synchronisieren/thunderbird.html
//! - Address domains: https://autoconfig.thunderbird.net/v1.1/gmx.com, …/gmx.net
//!
//! The SMTP server's own Sent copy is not documented: Hyperbox saves one.

use hyperbox_core::contract::model::{CredentialRef, ProfileId, Security};

use crate::{Calendar, CalendarService, FOLDERS, Help, Login, NO_LIMITS, Profile, Server};

pub const GMX_COM: Profile = Profile {
    key: "gmx",
    id: ProfileId::Generic,
    name: "GMX",
    domains: &[
        "gmx.com",
        "gmx.us",
        "gmx.co.uk",
        "gmx.es",
        "gmx.fr",
        "gmx.ca",
        "gmx.cn",
        "gmx.co.in",
        "gmx.com.br",
        "gmx.com.my",
        "gmx.hk",
        "gmx.ie",
        "gmx.ph",
        "gmx.pt",
        "gmx.ru",
        "gmx.se",
        "gmx.sg",
        "gmx.tw",
        "gmx.com.tr",
        "gmx.it",
        "gmx.li",
        "gmx.tm",
    ],
    mx_suffixes: &[],
    mail: Some(Server {
        host: "imap.gmx.com",
        port: 993,
        security: Security::Tls,
    }),
    submit: Some(Server {
        host: "mail.gmx.com",
        port: 465,
        security: Security::Tls,
    }),
    login: Login::Address,
    smtp_saves_sent: false,
    send_limit_mb: None,
    credentials: &[CredentialRef::Password],
    semantics: FOLDERS,
    imap_limits: NO_LIMITS,
    calendar: Some(Calendar {
        service: CalendarService::CalDav("https://caldav.gmx.com/"),
        credential: CredentialRef::SameAsMail,
    }),
    authserv_id: None,
    help: Help {
        app_password: Some(
            "https://support.gmx.com/security/2fa/application-specific-passwords.html",
        ),
        settings: Some("https://support.gmx.com/pop-imap/toggle.html"),
        plans: None,
    },
};

pub const GMX_NET: Profile = Profile {
    key: "gmx.net",
    id: ProfileId::Generic,
    name: "GMX",
    domains: &["gmx.net", "gmx.de", "gmx.at", "gmx.ch"],
    mx_suffixes: &[],
    mail: Some(Server {
        host: "imap.gmx.net",
        port: 993,
        security: Security::Tls,
    }),
    submit: Some(Server {
        host: "mail.gmx.net",
        port: 465,
        security: Security::Tls,
    }),
    login: Login::Address,
    smtp_saves_sent: false,
    send_limit_mb: None,
    credentials: &[CredentialRef::Password],
    semantics: FOLDERS,
    imap_limits: NO_LIMITS,
    calendar: Some(Calendar {
        service: CalendarService::CalDav("https://caldav.gmx.net/"),
        credential: CredentialRef::SameAsMail,
    }),
    authserv_id: None,
    help: Help {
        app_password: Some(
            "https://hilfe.gmx.net/sicherheit/2fa/anwendungsspezifisches-passwort.html",
        ),
        settings: Some("https://hilfe.gmx.net/pop-imap/einschalten.html"),
        plans: None,
    },
};
