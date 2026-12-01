//! WEB.DE (the same company as GMX). IMAP is off until the person turns it on.
//!
//! Sources (checked 2026-11-19):
//! - Servers: https://hilfe.web.de/pop-imap/imap/imap-serverdaten.html
//! - Turning IMAP on: https://hilfe.web.de/pop-imap/einschalten.html
//! - Login with the address: https://hilfe.web.de/pop-imap/imap/thunderbird.html
//! - App passwords: https://hilfe.web.de/sicherheit/2fa/anwendungsspezifisches-passwort.html
//! - CalDAV: https://hilfe.web.de/kalender/synchronisieren/thunderbird.html
//!
//! The SMTP server's own Sent copy is not documented: Hyperbox saves one.

use hyperbox_core::contract::model::{CredentialRef, ProfileId, Security};

use crate::{Calendar, CalendarService, FOLDERS, Help, Login, NO_LIMITS, Profile, Server};

pub const WEB_DE: Profile = Profile {
    key: "web.de",
    id: ProfileId::Generic,
    name: "WEB.DE",
    domains: &["web.de"],
    mx_suffixes: &[],
    mail: Some(Server {
        host: "imap.web.de",
        port: 993,
        security: Security::Tls,
    }),
    submit: Some(Server {
        host: "smtp.web.de",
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
        service: CalendarService::CalDav("https://caldav.web.de/"),
        credential: CredentialRef::SameAsMail,
    }),
    authserv_id: None,
    help: Help {
        app_password: Some(
            "https://hilfe.web.de/sicherheit/2fa/anwendungsspezifisches-passwort.html",
        ),
        settings: Some("https://hilfe.web.de/pop-imap/einschalten.html"),
        plans: None,
    },
};
