//! Zoho Mail, on its global (.com) data center. Zoho keeps each account in one data center
//! (.eu, .in, .com.au, .jp …) with its own hosts, and paid organization accounts use
//! `imappro`/`smtppro`: discovery finds those.
//!
//! Sources (checked 2026-11-19):
//! - IMAP, and turning IMAP on: https://www.zoho.com/mail/help/imap-access.html
//! - SMTP (saves the Sent copy): https://www.zoho.com/mail/help/zoho-smtp.html
//! - App passwords (needed with two-factor sign-in): https://help.zoho.com/portal/en/kb/accounts/manage-your-zoho-account/articles/mfa-application-specific-passwords
//! - CalDAV: https://www.zoho.com/calendar/help/setup-caldav-sync.html
//! - Address domains: https://autoconfig.thunderbird.net/v1.1/zoho.com

use hyperbox_core::contract::model::{CredentialRef, ProfileId, Security};

use crate::{Calendar, CalendarService, FOLDERS, Help, Login, NO_LIMITS, Profile, Server};

pub const ZOHO: Profile = Profile {
    key: "zoho",
    id: ProfileId::Generic,
    name: "Zoho Mail",
    domains: &["zoho.com", "zohomail.com"],
    mx_suffixes: &[],
    mail: Some(Server {
        host: "imap.zoho.com",
        port: 993,
        security: Security::Tls,
    }),
    submit: Some(Server {
        host: "smtp.zoho.com",
        port: 465,
        security: Security::Tls,
    }),
    login: Login::Address,
    smtp_saves_sent: true,
    send_limit_mb: None,
    credentials: &[CredentialRef::Password],
    semantics: FOLDERS,
    imap_limits: NO_LIMITS,
    calendar: Some(Calendar {
        service: CalendarService::CalDav("https://calendar.zoho.com/"),
        credential: CredentialRef::SameAsMail,
    }),
    authserv_id: None,
    help: Help {
        app_password: Some(
            "https://help.zoho.com/portal/en/kb/accounts/manage-your-zoho-account/articles/mfa-application-specific-passwords",
        ),
        settings: Some("https://www.zoho.com/mail/help/imap-access.html"),
        plans: None,
    },
};
