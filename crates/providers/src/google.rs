//! Google: Gmail and Google Workspace.
//!
//! Sources (checked 2026-11-19):
//! - IMAP and SMTP: https://developers.google.com/workspace/gmail/imap/imap-smtp,
//!   https://support.google.com/mail/answer/7126229
//! - SMTP saves the Sent copy: https://support.google.com/mail/answer/78892
//! - App passwords: https://support.google.com/accounts/answer/185833
//! - MX of Workspace domains (smtp.google.com, older aspmx.l.google.com):
//!   https://knowledge.workspace.google.com/admin/domains/set-up-mx-records-for-google-workspace

use hyperbox_core::contract::model::{
    ArchiveMode, CredentialRef, GrantId, MailSemantics, ProfileId, Security,
};

use crate::{Calendar, CalendarService, FOLDERS, Help, Login, NO_LIMITS, Profile, Server};

pub const GOOGLE: Profile = Profile {
    key: "google",
    id: ProfileId::Google,
    name: "Gmail",
    domains: &["gmail.com", "googlemail.com"],
    mx_suffixes: &["google.com"],
    mail: Some(Server {
        host: "imap.gmail.com",
        port: 993,
        security: Security::Tls,
    }),
    submit: Some(Server {
        host: "smtp.gmail.com",
        port: 465,
        security: Security::Tls,
    }),
    login: Login::Address,
    smtp_saves_sent: true,
    // Gmail: 25 MB per message: https://support.google.com/mail/answer/6584
    send_limit_mb: Some(25),
    // A Google sign-in; an app password still opens IMAP and SMTP.
    credentials: &[
        CredentialRef::OAuth {
            grant: GrantId::Mail,
        },
        CredentialRef::Password,
    ],
    semantics: MailSemantics {
        labels: true,
        archive: ArchiveMode::RemoveInbox,
        ..FOLDERS
    },
    // One consent for mail and calendar (ADR 0016 D7).
    imap_limits: NO_LIMITS,
    calendar: Some(Calendar {
        service: CalendarService::GoogleApi,
        credential: CredentialRef::SameAsMail,
    }),
    // Gmail's receiving server writes its results as "Authentication-Results: mx.google.com":
    // https://support.google.com/a/answer/11612790 (Troubleshoot DKIM issues).
    authserv_id: Some("mx.google.com"),
    help: Help {
        app_password: Some("https://myaccount.google.com/apppasswords"),
        settings: Some("https://support.google.com/mail/answer/7126229"),
        plans: None,
    },
};
