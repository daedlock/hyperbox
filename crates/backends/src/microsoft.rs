//! Microsoft (Outlook.com and Microsoft 365): the sign-in client, and the only servers that a
//! Microsoft bearer token goes to (docs/adr/0016 D7, D9).

use hyperbox_auth::{MICROSOFT, OAuth, OAuthClient};
use hyperbox_core::contract::model::{Account, CredentialRef, Issuer, ProfileId, Security};
use hyperbox_imap::{ImapSettings, Server};
use hyperbox_providers::{MICROSOFT_365, OUTLOOK, Profile, by_address};

use crate::ClientUnavailable;

/// Microsoft Graph's host, where an Account on Graph reads, sends and reads its calendar.
pub const GRAPH_HOST: &str = "graph.microsoft.com";

/// Where Microsoft sign-in is.
#[derive(Clone)]
pub struct Microsoft {
    pub oauth: OAuth,
}

impl Microsoft {
    /// Microsoft itself, with the client id from the configuration (the owner's Entra app).
    pub fn from_config() -> std::result::Result<Self, ClientUnavailable> {
        let client =
            OAuthClient::from_config_for(&MICROSOFT).map_err(ClientUnavailable::NotSetUp)?;
        Ok(Self {
            oauth: OAuth::new(client, MICROSOFT.endpoints()).map_err(ClientUnavailable::Failed)?,
        })
    }

    /// `fixed` (a fake token server in tests), else Microsoft from the configuration.
    pub(crate) fn resolve(
        fixed: &Option<Microsoft>,
    ) -> std::result::Result<Self, ClientUnavailable> {
        match fixed {
            Some(microsoft) => Ok(microsoft.clone()),
            None => Self::from_config(),
        }
    }
}

/// Whether the Account signs in with Microsoft: its mail opens with a Microsoft OAuth grant.
pub fn signs_in_with_microsoft(account: &Account) -> bool {
    matches!(account.mail.credential, CredentialRef::OAuth { .. })
        && account.profile.issuer() == Some(Issuer::Microsoft)
}

/// The Microsoft profile of the address: Outlook.com by its domain, else Microsoft 365 (a work
/// or school account on its own domain).
pub fn microsoft_profile(address: &str) -> &'static Profile {
    match by_address(address) {
        profile if profile.id == ProfileId::Microsoft => profile,
        _ => &MICROSOFT_365,
    }
}

/// The Microsoft profile of a signed-in account: Outlook.com when the sign-in's `tid` says it
/// is a personal account, Microsoft 365 when it says work or school (HB-265); by the address
/// when it does not say.
pub fn signed_in_profile(address: &str, personal: Option<bool>) -> &'static Profile {
    match personal {
        Some(true) => &OUTLOOK,
        Some(false) => &MICROSOFT_365,
        None => microsoft_profile(address),
    }
}

/// Microsoft's IMAP and SMTP servers for the address, from the profile, never from a record:
/// only Microsoft's own TLS endpoints may receive a Microsoft bearer token. The login name is
/// the address (XOAUTH2 `user=`).
pub fn microsoft_settings(address: &str) -> ImapSettings {
    profile_settings(microsoft_profile(address), address)
}

/// The IMAP and SMTP servers of `profile`, with the address as the login name.
pub(crate) fn profile_settings(profile: &Profile, address: &str) -> ImapSettings {
    let server = |s: hyperbox_providers::Server| Server {
        host: s.host.into(),
        port: s.port,
        security: match s.security {
            Security::Tls => hyperbox_imap::Security::Tls,
            Security::StartTls => hyperbox_imap::Security::StartTls,
        },
    };
    let servers = profile.mail.zip(profile.submit);
    let (imap, smtp) = servers.expect("a profile with a bearer token has servers");
    ImapSettings {
        imap: server(imap),
        smtp: server(smtp),
        user: address.to_owned(),
        sent_copy: !profile.smtp_saves_sent,
    }
}
