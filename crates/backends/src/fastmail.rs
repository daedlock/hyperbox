//! Fastmail with OAuth (HB-233, contract v16e): the client that this device registered, and
//! the only servers that a Fastmail bearer token goes to. One access token opens IMAP, SMTP
//! (OAUTHBEARER) and CalDAV.

use hyperbox_auth::{Endpoints, FASTMAIL, OAuth, OAuthClient};
use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::Account;
use hyperbox_imap::ImapSettings;
use url::Url;

use crate::ClientUnavailable;
use crate::microsoft::profile_settings;

/// The CalDAV host that a Fastmail token may go to (`FASTMAIL_CALENDAR`).
pub const CALDAV_HOST: &str = "caldav.fastmail.com";

/// Where Fastmail sign-in is.
#[derive(Clone)]
pub struct Fastmail {
    pub endpoints: Endpoints,
    /// Where a device registers its client.
    pub registration: Url,
}

impl Fastmail {
    /// Fastmail itself.
    pub fn issuer() -> Self {
        Self {
            endpoints: FASTMAIL.endpoints(),
            registration: FASTMAIL
                .registration()
                .expect("Fastmail registers each device"),
        }
    }

    /// The Account's client: the one this device registered at sign-in, from its mail
    /// service's `discovered`. A refresh never registers: without it, the person signs in again.
    pub(crate) fn oauth(&self, account: &Account) -> std::result::Result<OAuth, ClientUnavailable> {
        let client = OAuthClient::saved(&FASTMAIL, &self.registration, &account.mail.discovered)
            .ok_or_else(|| {
                ClientUnavailable::Failed(Error::Auth(
                    "Sign in to Fastmail again: this device's client is not saved.".into(),
                ))
            })?;
        OAuth::new(client, self.endpoints.clone()).map_err(ClientUnavailable::Failed)
    }
}

/// Fastmail's IMAP and SMTP servers, from the profile, never from a record.
pub fn fastmail_settings(address: &str) -> ImapSettings {
    profile_settings(&hyperbox_providers::FASTMAIL, address)
}
