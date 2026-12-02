//! Microsoft: Outlook.com (personal) and Microsoft 365 (work and school). Both sign in with
//! Microsoft only: the IMAP servers refuse passwords.
//!
//! Accounts added since the move to Graph read, send and read the calendar on Microsoft Graph (owner
//! decision 2026-11-19); the IMAP and SMTP servers here are for the accounts added before.
//!
//! Sources (checked 2026-11-19):
//! - Outlook.com: https://support.microsoft.com/office/pop-imap-and-smtp-settings-for-outlook-com-d088b986-291d-42b8-9564-9c414e2aa040
//!   (IMAP is off until the person turns it on; passwords stopped on 2024-09-16)
//! - Microsoft 365 IMAP: https://learn.microsoft.com/exchange/clients-and-mobile-in-exchange-online/pop3-and-imap4/pop3-and-imap4
//! - Microsoft 365 SMTP (587 or 25, no 465; saves the Sent copy):
//!   https://learn.microsoft.com/exchange/mail-flow-best-practices/how-to-set-up-a-multifunction-device-or-application-to-send-email-using-microsoft-365-or-office-365
//! - OAuth for IMAP and SMTP: https://learn.microsoft.com/exchange/client-developer/legacy-protocols/how-to-authenticate-an-imap-pop-smtp-application-by-using-oauth
//! - MX of Microsoft 365 domains: https://learn.microsoft.com/exchange/security-and-compliance/how-dane-secures-email
//! - Limits (3 connections, a poll of 120 s): docs/adr/0016 D2, docs/providers/microsoft.md
//! - IMAP bytes (checked 2026-11-19): Microsoft publishes no IMAP read limit. The Exchange Online
//!   limits page (https://learn.microsoft.com/office365/servicedescriptions/exchange-online-service-description/exchange-online-limits,
//!   updated 2026-11-11) has none, and a Microsoft answer says there is no public article
//!   (https://learn.microsoft.com/answers/questions/486209/imap-request-limits). 150 MB per
//!   5 minutes per mailbox is Exchange Online's ingestion rate that migration tools report; we
//!   keep reads under it too. No command count is published, so commands have no budget.

use std::time::Duration;

use hyperbox_core::contract::model::{CredentialRef, GrantId, MailSemantics, ProfileId, Security};

use crate::{Calendar, CalendarService, FOLDERS, Help, ImapLimits, Login, Profile, Rate, Server};

const IMAP: Server = Server {
    host: "outlook.office365.com",
    port: 993,
    security: Security::Tls,
};
const CREDENTIALS: &[CredentialRef] = &[CredentialRef::OAuth {
    grant: GrantId::Mail,
}];
const SEMANTICS: MailSemantics = MailSemantics {
    max_connections: 3,
    poll: Duration::from_secs(120),
    ..FOLDERS
};
/// 150 MB in any 5 minutes: a burst of 30 MB, then 400 kB/s (120 MB per 5 minutes).
const LIMITS: ImapLimits = ImapLimits {
    bytes: Some(Rate {
        per_second: 400_000,
        burst: 30_000_000,
    }),
    commands: None,
};
// One refresh token for mail and calendar (ADR 0016 D2).
const CALENDAR: Calendar = Calendar {
    service: CalendarService::Graph,
    credential: CredentialRef::SameAsMail,
};

pub const OUTLOOK: Profile = Profile {
    key: "outlook",
    id: ProfileId::Microsoft,
    name: "Outlook",
    domains: &[
        "outlook.com",
        "hotmail.com",
        "live.com",
        "msn.com",
        "outlook.de",
        "outlook.fr",
        "hotmail.co.uk",
        "hotmail.fr",
        "hotmail.de",
        "hotmail.it",
        "hotmail.es",
        "live.co.uk",
        "live.fr",
    ],
    mx_suffixes: &[],
    mail: Some(IMAP),
    submit: Some(Server {
        host: "smtp-mail.outlook.com",
        port: 587,
        security: Security::StartTls,
    }),
    login: Login::Address,
    // Not documented for Outlook.com: Hyperbox saves one (a second copy is better than none).
    smtp_saves_sent: false,
    // Graph takes 150 MB through an upload session, but Outlook and Exchange Online take 35 MB
    // by default: https://learn.microsoft.com/office365/servicedescriptions/exchange-online-service-description/exchange-online-limits
    send_limit_mb: Some(35),
    credentials: CREDENTIALS,
    semantics: SEMANTICS,
    imap_limits: LIMITS,
    calendar: Some(CALENDAR),
    authserv_id: None,
    help: Help {
        app_password: None,
        settings: Some(
            "https://support.microsoft.com/office/pop-imap-and-smtp-settings-for-outlook-com-d088b986-291d-42b8-9564-9c414e2aa040",
        ),
        plans: None,
    },
};

/// Work and school accounts are on custom domains: found by MX (or by the tenant lookup).
pub const MICROSOFT_365: Profile = Profile {
    key: "microsoft365",
    id: ProfileId::Microsoft,
    name: "Microsoft 365",
    domains: &[],
    mx_suffixes: &[
        "mail.protection.outlook.com",
        "mail.eo.outlook.com",
        "mail.protection.outlook.de",
        "mx.microsoft",
    ],
    mail: Some(IMAP),
    submit: Some(Server {
        host: "smtp.office365.com",
        port: 587,
        security: Security::StartTls,
    }),
    login: Login::Address,
    smtp_saves_sent: true,
    // Graph takes 150 MB through an upload session, but Outlook and Exchange Online take 35 MB
    // by default: https://learn.microsoft.com/office365/servicedescriptions/exchange-online-service-description/exchange-online-limits
    send_limit_mb: Some(35),
    credentials: CREDENTIALS,
    semantics: SEMANTICS,
    imap_limits: LIMITS,
    calendar: Some(CALENDAR),
    authserv_id: None,
    help: Help {
        app_password: None,
        settings: Some(
            "https://learn.microsoft.com/exchange/clients-and-mobile-in-exchange-online/pop3-and-imap4/pop3-and-imap4",
        ),
        plans: None,
    },
};
