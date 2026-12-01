//! AOL Mail (on Yahoo's mail platform).
//!
//! Sources (checked 2026-11-19; help.aol.com pages load their text from
//! https://help.aol.com/api/v1/articles/<name>):
//! - Servers and login: https://help.aol.com/articles/how-do-i-use-other-email-applications-to-send-and-receive-my-aol-mail
//! - App passwords: https://help.aol.com/articles/create-and-manage-app-password
//! - CalDAV: https://help.aol.com/articles/sync-or-access-your-calendar-on-multiple-devices-and-applications
//! - Address domains: https://autoconfig.thunderbird.net/v1.1/aol.com (no AOL page lists them)
//!
//! The SMTP server's own Sent copy is not documented: Hyperbox saves one. AOL's MX host
//! (mx-aol.mail.gm0.yahoodns.net) also serves verizon.net, so no MX suffix is safe.

use hyperbox_core::contract::model::{CredentialRef, ProfileId, Security};

use crate::{Calendar, CalendarService, FOLDERS, Help, Login, NO_LIMITS, Profile, Server};

pub const AOL: Profile = Profile {
    key: "aol",
    id: ProfileId::Generic,
    name: "AOL",
    domains: &[
        "aol.com",
        "aim.com",
        "netscape.net",
        "netscape.com",
        "compuserve.com",
        "cs.com",
        "wmconnect.com",
        "aol.de",
        "aol.it",
        "aol.fr",
        "aol.es",
        "aol.se",
        "aol.co.uk",
        "aol.co.nz",
        "aol.com.au",
        "aol.com.ar",
        "aol.com.br",
        "aol.com.mx",
    ],
    mx_suffixes: &[],
    mail: Some(Server {
        host: "imap.aol.com",
        port: 993,
        security: Security::Tls,
    }),
    submit: Some(Server {
        host: "smtp.aol.com",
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
        service: CalendarService::CalDav("https://caldav.aol.com/"),
        credential: CredentialRef::SameAsMail,
    }),
    authserv_id: None,
    help: Help {
        app_password: Some("https://help.aol.com/articles/create-and-manage-app-password"),
        settings: Some(
            "https://help.aol.com/articles/how-do-i-use-other-email-applications-to-send-and-receive-my-aol-mail",
        ),
        plans: None,
    },
};
