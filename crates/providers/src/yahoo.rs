//! Yahoo Mail.
//!
//! Sources (checked 2026-11-19):
//! - Servers: https://help.yahoo.com/kb/SLN4075.html
//! - App passwords: https://help.yahoo.com/kb/SLN15241.html
//! - CalDAV: https://help.yahoo.com/kb/SLN4707.html
//!
//! The SMTP server's own Sent copy is not documented: Hyperbox saves one (a second copy is
//! better than none). Yahoo's MX hosts (yahoodns.net) also serve AOL, AT&T and Cox, so no MX
//! suffix is safe.

use hyperbox_core::contract::model::{CredentialRef, ProfileId, Security};

use crate::{Calendar, CalendarService, FOLDERS, Help, Login, NO_LIMITS, Profile, Server};

pub const YAHOO: Profile = Profile {
    key: "yahoo",
    id: ProfileId::Yahoo,
    name: "Yahoo",
    domains: &[
        "yahoo.com",
        "ymail.com",
        "rocketmail.com",
        "yahoo.co.uk",
        "yahoo.fr",
        "yahoo.de",
        "yahoo.it",
        "yahoo.es",
        "yahoo.ca",
        "yahoo.com.au",
        "yahoo.co.in",
        "yahoo.com.br",
        "yahoo.com.mx",
    ],
    mx_suffixes: &[],
    mail: Some(Server {
        host: "imap.mail.yahoo.com",
        port: 993,
        security: Security::Tls,
    }),
    submit: Some(Server {
        host: "smtp.mail.yahoo.com",
        port: 465,
        security: Security::Tls,
    }),
    login: Login::Address,
    smtp_saves_sent: false,
    // 25 MB per message: https://help.yahoo.com/kb/SLN5673.html
    send_limit_mb: Some(25),
    credentials: &[CredentialRef::Password],
    semantics: FOLDERS,
    imap_limits: NO_LIMITS,
    calendar: Some(Calendar {
        service: CalendarService::CalDav("https://caldav.calendar.yahoo.com/"),
        credential: CredentialRef::SameAsMail,
    }),
    authserv_id: None,
    help: Help {
        app_password: Some("https://help.yahoo.com/kb/SLN15241.html"),
        settings: Some("https://help.yahoo.com/kb/SLN4075.html"),
        plans: None,
    },
};
