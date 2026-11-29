//! Dynamic client registration (RFC 7591) for issuers of the open public client profile
//! (draft-ietf-mailmaint-oauth-public, [`ClientKind::DynamicRegistration`]): each device
//! registers once and keeps its client id in the mail service's `discovered`, next to the other
//! facts about the server. A token endpoint that refuses the client (`invalid_client`) makes
//! the caller [`forget`] it; the next sign-in registers again.

use hyperbox_core::contract::{Error, Result};
use serde::Deserialize;
use serde_json::{Value, json};
use url::Url;

use crate::config::OAuthClient;
use crate::error;
use crate::issuers::{ClientKind, OAuthProfile};

/// The key in the mail service's `discovered`: `{"registration": <url>, "client_id": <id>}`.
const KEY: &str = "oauth_client";

/// The same for every Hyperbox on every device, so the issuer can tell its registrations apart
/// from other software (the profile's `software_id`).
const SOFTWARE_ID: &str = "8f3c1b2e-6d4a-4f5e-9b7c-2a1d0e9f8c34";

/// The redirect each registration names. The issuer ignores the port of a loopback redirect
/// (RFC 8252 7.3), so one registration serves every sign-in.
const REDIRECT_URI: &str = "http://127.0.0.1/";

impl OAuthProfile {
    /// Where a device registers, for a profile with [`ClientKind::DynamicRegistration`].
    pub fn registration(&self) -> Option<Url> {
        match self.client {
            ClientKind::DynamicRegistration { url } => {
                Some(Url::parse(url).expect("a valid constant URL"))
            }
            ClientKind::WithSecret { .. } | ClientKind::Public => None,
        }
    }
}

impl OAuthClient {
    /// The client of this device at `endpoint` (the profile's [`OAuthProfile::registration`],
    /// or a fake server in tests): the one saved in `discovered`, else a new registration that
    /// is then saved there. The other facts in `discovered` stay.
    ///
    /// A refused registration is [`Error::Rejected`]: a retry sends the same request.
    pub async fn registered(
        profile: &'static OAuthProfile,
        endpoint: &Url,
        discovered: &mut Value,
    ) -> Result<Self> {
        if let Some(client) = Self::saved(profile, endpoint, discovered) {
            return Ok(client);
        }
        let id = register(profile, endpoint).await?;
        let client = Self::new(profile, &id, None)?;
        if !discovered.is_object() {
            *discovered = Value::Object(Default::default());
        }
        discovered[KEY] = json!({ "registration": endpoint.as_str(), "client_id": id });
        Ok(client)
    }

    /// The client this device registered at `endpoint`, as `discovered` keeps it; `None`
    /// before a registration. A refresh takes it and never registers.
    pub fn saved(
        profile: &'static OAuthProfile,
        endpoint: &Url,
        discovered: &Value,
    ) -> Option<Self> {
        Self::new(profile, saved(discovered, endpoint)?, None).ok()
    }
}

/// Removes the saved client from `discovered`, after the token endpoint refused it. Its refresh
/// tokens are void with it.
pub fn forget(discovered: &mut Value) {
    if let Some(facts) = discovered.as_object_mut() {
        facts.remove(KEY);
    }
}

/// The client id saved for `endpoint`. A client of another endpoint is not this issuer's.
fn saved(discovered: &Value, endpoint: &Url) -> Option<String> {
    let client = discovered.get(KEY)?;
    (client.get("registration")?.as_str()? == endpoint.as_str())
        .then(|| client.get("client_id")?.as_str().map(str::to_owned))
        .flatten()
        .filter(|id| !id.trim().is_empty())
}

/// One POST to the registration endpoint. Its answer holds the new `client_id`.
async fn register(profile: &'static OAuthProfile, endpoint: &Url) -> Result<String> {
    #[derive(Deserialize)]
    struct Registered {
        client_id: String,
    }
    let name = profile.name;
    let request = json!({
        "client_name": "Hyperbox",
        "redirect_uris": [REDIRECT_URI],
        "token_endpoint_auth_method": "none",
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "scope": profile.sign_in_scope(),
        "software_id": SOFTWARE_ID,
        "software_version": env!("CARGO_PKG_VERSION"),
    });
    let response = crate::oauth::http_client()?
        .post(endpoint.clone())
        .json(&request)
        .send()
        .await
        .map_err(|e| error::from_reqwest(name, e))?;
    let status = response.status();
    if !status.is_success() {
        let headers = response.headers().clone();
        let body = response
            .bytes()
            .await
            .map_err(|e| error::from_reqwest(name, e))?;
        // `invalid_client_metadata` or `invalid_redirect_uri`: a new sign-in sends the same.
        return Err(match error::from_status(name, status, &headers, &body) {
            Error::Auth(m) => Error::Rejected(m),
            e => e,
        });
    }
    let registered: Registered = response
        .json()
        .await
        .map_err(|e| error::from_reqwest(name, e))?;
    if registered.client_id.trim().is_empty() {
        return Err(Error::Server {
            message: format!("{name} gave no client id"),
            retry_after: None,
        });
    }
    Ok(registered.client_id)
}
