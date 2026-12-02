//! Any other provider: discovery finds its servers (ADR 0016 D8), and the person can enter
//! them.

use hyperbox_core::contract::model::{CredentialRef, ProfileId};

use crate::{FOLDERS, Help, Login, NO_LIMITS, Profile};

pub const GENERIC: Profile = Profile {
    key: "generic",
    id: ProfileId::Generic,
    name: "",
    domains: &[],
    mx_suffixes: &[],
    mail: None,
    submit: None,
    login: Login::Address,
    smtp_saves_sent: false,
    send_limit_mb: None,
    credentials: &[CredentialRef::Password],
    semantics: FOLDERS,
    imap_limits: NO_LIMITS,
    calendar: None,
    authserv_id: None,
    help: Help {
        app_password: None,
        settings: None,
        plans: None,
    },
};
