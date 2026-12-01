//! Apple iCloud Mail.
//!
//! Sources (checked 2026-11-19):
//! - Servers: https://support.apple.com/en-us/102525
//! - App-specific passwords: https://support.apple.com/en-us/102654
//! - MX of iCloud+ custom domains (mx01.mail.icloud.com): https://support.apple.com/en-gb/102374
//! - CalDAV: no Apple page names the host; caldav.icloud.com is from docs/adr/0016 D9 and
//!   python-caldav. It answers 403 without a login, then sends each account to its partition.
//!
//! The SMTP server's own Sent copy is not documented: Hyperbox saves one.

use hyperbox_core::contract::model::{CredentialRef, ProfileId, Security};

use crate::{Calendar, CalendarService, FOLDERS, Help, Login, NO_LIMITS, Profile, Server};

pub const ICLOUD: Profile = Profile {
    key: "icloud",
    id: ProfileId::Icloud,
    name: "iCloud",
    domains: &["icloud.com", "me.com", "mac.com"],
    mx_suffixes: &["mail.icloud.com"],
    mail: Some(Server {
        host: "imap.mail.me.com",
        port: 993,
        security: Security::Tls,
    }),
    submit: Some(Server {
        host: "smtp.mail.me.com",
        port: 587,
        security: Security::StartTls,
    }),
    // IMAP and SMTP take the name part or the address; CalDAV takes only the address, and
    // the calendar signs in with the mail login (checked 2026-11-21).
    login: Login::AddressThenLocalPart,
    smtp_saves_sent: false,
    // 20 MB per message (larger files go by Mail Drop): https://support.apple.com/102198
    send_limit_mb: Some(20),
    credentials: &[CredentialRef::Password],
    semantics: FOLDERS,
    // The CalDAV server sends each account on to its partition host (ADR 0016 D9).
    imap_limits: NO_LIMITS,
    calendar: Some(Calendar {
        service: CalendarService::CalDav("https://caldav.icloud.com/"),
        credential: CredentialRef::SameAsMail,
    }),
    authserv_id: None,
    help: Help {
        app_password: Some("https://support.apple.com/en-us/102654"),
        settings: Some("https://support.apple.com/en-us/102525"),
        plans: None,
    },
};
