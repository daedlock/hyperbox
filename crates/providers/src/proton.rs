//! Proton Mail, through Proton Mail Bridge on this computer (docs/adr/0016 D9).
//!
//! Sources:
//! - Servers and ports: docs/adr/0016 D9 (Bridge's defaults: IMAP 127.0.0.1:1143 and SMTP
//!   127.0.0.1:1025, both STARTTLS). A person who changed the ports in Bridge edits them in
//!   setup.
//! - Bridge setup: https://proton.me/support/protonmail-bridge-install
//! - Client settings: https://proton.me/support/imap-smtp-and-pop3-setup
//! - Custom domains: their MX is mail.protonmail.ch and mailsec.protonmail.ch.
//!
//! The password is the one Bridge shows for the account, not the Proton password; no OAuth.
//! Bridge makes its own certificate at install: `hyperbox-imap` trusts it on the first connect
//! and pins it (module `pin`), on a loopback address only. Proton keeps every sent message in
//! Sent, so Hyperbox saves no copy (not checked on a Proton page: the support pages did not
//! load on 2026-11-19).

use hyperbox_core::contract::model::{CredentialRef, ProfileId, Security};

use crate::{FOLDERS, Help, Login, NO_LIMITS, Profile, Server};

pub const PROTON: Profile = Profile {
    key: "proton",
    id: ProfileId::Proton,
    name: "Proton Mail",
    domains: &["proton.me", "protonmail.com", "protonmail.ch", "pm.me"],
    mx_suffixes: &["mail.protonmail.ch", "mailsec.protonmail.ch"],
    mail: Some(Server {
        host: "127.0.0.1",
        port: 1143,
        security: Security::StartTls,
    }),
    submit: Some(Server {
        host: "127.0.0.1",
        port: 1025,
        security: Security::StartTls,
    }),
    login: Login::Address,
    smtp_saves_sent: true,
    // 25 MB of attachments in a sent message: https://proton.me/support/attaching-multiple-documents-to-a-message
    send_limit_mb: Some(25),
    credentials: &[CredentialRef::Password],
    semantics: FOLDERS,
    imap_limits: NO_LIMITS,
    calendar: None,
    authserv_id: None,
    help: Help {
        app_password: Some("https://proton.me/support/protonmail-bridge-install"),
        settings: Some("https://proton.me/support/imap-smtp-and-pop3-setup"),
        plans: None,
    },
};
