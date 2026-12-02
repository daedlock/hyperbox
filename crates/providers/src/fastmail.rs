//! Fastmail.
//!
//! Sources (checked 2026-11-19):
//! - Servers: https://www.fastmail.help/hc/en-us/articles/1500000278342-Server-names-and-ports
//! - App passwords: https://www.fastmail.help/hc/en-us/articles/360058752854-App-passwords
//! - Address domains: https://www.fastmail.help/hc/en-us/articles/6239365719055-What-domains-can-I-use-with-Fastmail
//!   (setup by address knows the domains below; the page lists 130)
//! - CalDAV and the scope of app passwords: the servers page above
//! - Limits (8 connections): docs/adr/0016 D2, docs/providers/fastmail-caldav.md
//! - OAuth (checked 2026-11-20): https://api.fastmail.com/.well-known/oauth-authorization-server
//!   and https://www.fastmail.com/dev/. A native client registers itself (`hyperbox_auth::FASTMAIL`)
//!   and signs in to IMAP and SMTP with OAUTHBEARER. The app password stays the credential here
//!   until the app offers the browser sign-in for Fastmail.

use hyperbox_core::contract::model::{CredentialRef, MailSemantics, ProfileId, Security};

use crate::{Calendar, CalendarService, FOLDERS, Help, Login, NO_LIMITS, Profile, Server};

pub const FASTMAIL: Profile = Profile {
    key: "fastmail",
    id: ProfileId::Fastmail,
    name: "Fastmail",
    domains: &[
        "fastmail.com",
        "fastmail.fm",
        "fastmail.net",
        "fastmail.to",
        "fastmail.us",
        "fastmail.cn",
        "fastmail.co.uk",
        "fastmail.com.au",
        "fastmail.de",
        "fastmail.es",
        "fastmail.in",
        "fastmail.jp",
        "messagingengine.com",
        "sent.com",
    ],
    mx_suffixes: &["messagingengine.com"],
    mail: Some(Server {
        host: "imap.fastmail.com",
        port: 993,
        security: Security::Tls,
    }),
    submit: Some(Server {
        host: "smtp.fastmail.com",
        port: 465,
        security: Security::Tls,
    }),
    login: Login::Address,
    smtp_saves_sent: false,
    // 70 MB per message: https://www.fastmail.help/hc/en-us/articles/360060591253
    send_limit_mb: Some(70),
    credentials: &[CredentialRef::Password],
    semantics: MailSemantics {
        max_connections: 8,
        ..FOLDERS
    },
    // An app password is scoped to one service: the calendar has its own (ADR 0016 D2).
    imap_limits: NO_LIMITS,
    calendar: Some(Calendar {
        service: CalendarService::CalDav("https://caldav.fastmail.com/"),
        credential: CredentialRef::CalendarPassword,
    }),
    authserv_id: None,
    help: Help {
        app_password: Some(
            "https://www.fastmail.help/hc/en-us/articles/360058752854-App-passwords",
        ),
        settings: Some(
            "https://www.fastmail.help/hc/en-us/articles/1500000278342-Server-names-and-ports",
        ),
        // Checked 2026-11-19.
        plans: Some("https://www.fastmail.com/pricing/"),
    },
};
