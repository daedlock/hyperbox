//! Yandex Mail. IMAP and app passwords must be on in Mail settings.
//!
//! Sources (checked 2026-11-19):
//! - Servers, login and the Sent copy: https://yandex.com/support/yandex-360/customers/mail/en/mail-clients/others
//! - App passwords: https://id.yandex.com/security/app-passwords
//! - CalDAV: https://yandex.ru/support/yandex-360/customers/calendar/web/ru/data-exchange/synchronization/sync-desktop
//! - MX of Yandex 360 domains: https://yandex.com/support/yandex-360/business/admin/en/domains/dns/mx.html
//! - Address domains: https://autoconfig.thunderbird.net/v1.1/yandex.ru

use hyperbox_core::contract::model::{CredentialRef, ProfileId, Security};

use crate::{Calendar, CalendarService, FOLDERS, Help, Login, NO_LIMITS, Profile, Server};

pub const YANDEX: Profile = Profile {
    key: "yandex",
    id: ProfileId::Generic,
    name: "Yandex",
    domains: &[
        "yandex.ru",
        "yandex.com",
        "ya.ru",
        "yandex.by",
        "yandex.kz",
        "yandex.ua",
        "narod.ru",
    ],
    mx_suffixes: &["mx.yandex.net"],
    mail: Some(Server {
        host: "imap.yandex.com",
        port: 993,
        security: Security::Tls,
    }),
    submit: Some(Server {
        host: "smtp.yandex.com",
        port: 465,
        security: Security::Tls,
    }),
    // The help says the login is the name part; a Yandex 360 domain signs in with the address.
    login: Login::LocalPartThenAddress,
    smtp_saves_sent: true,
    send_limit_mb: None,
    credentials: &[CredentialRef::Password],
    semantics: FOLDERS,
    imap_limits: NO_LIMITS,
    calendar: Some(Calendar {
        service: CalendarService::CalDav("https://caldav.yandex.ru/"),
        credential: CredentialRef::SameAsMail,
    }),
    authserv_id: None,
    help: Help {
        app_password: Some("https://id.yandex.com/security/app-passwords"),
        settings: Some(
            "https://yandex.com/support/yandex-360/customers/mail/en/mail-clients/others",
        ),
        plans: None,
    },
};
