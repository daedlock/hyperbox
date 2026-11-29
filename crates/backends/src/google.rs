//! Google: the client and API root. And the token source of each Account that signs in with
//! an OAuth issuer (Google or Microsoft): it reads the refresh token from the keyring on first
//! use; a revoked or expired grant (Google's 7-day limit for apps in Testing) is `Error::Auth`,
//! so the loop reports sign-in needed. A new sign-in puts new tokens in place
//! ([`Backends::signed_in`]).
//!
//! [`Backends::signed_in`]: crate::Backends::signed_in

use std::fmt;
use std::sync::{Arc, Mutex};

use hyperbox_auth::{
    ClientError, Endpoints, GoogleClient, OAuth, Resource, SecretKind, Secrets, Tokens,
};
use hyperbox_core::contract::model::{Account, AccountId, CredentialRef, Issuer};
use hyperbox_core::contract::source::TokenSource;
use hyperbox_core::contract::{BoxFuture, Error, Result};
use hyperbox_gmail::DEFAULT_BASE_URL;

use crate::lock;

/// Where Google sign-in and the Gmail API are.
#[derive(Clone)]
pub struct Google {
    pub oauth: OAuth,
    /// The Gmail API root.
    pub api: String,
}

impl Google {
    /// Google itself, with the client from the configuration.
    pub fn from_config() -> std::result::Result<Self, ClientUnavailable> {
        let client = GoogleClient::from_config().map_err(ClientUnavailable::NotSetUp)?;
        Ok(Self {
            oauth: OAuth::new(client, Endpoints::google()).map_err(ClientUnavailable::Failed)?,
            api: DEFAULT_BASE_URL.to_owned(),
        })
    }

    /// `fixed` (fake servers in tests), else Google from the configuration.
    pub(crate) fn resolve(fixed: &Option<Google>) -> std::result::Result<Self, ClientUnavailable> {
        match fixed {
            Some(google) => Ok(google.clone()),
            None => Self::from_config(),
        }
    }
}

/// Why sign-in with an issuer (Google, Microsoft) cannot work now.
#[derive(Debug)]
pub enum ClientUnavailable {
    /// No client of the issuer, or its file is not private or not readable.
    NotSetUp(ClientError),
    Failed(Error),
}

impl fmt::Display for ClientUnavailable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotSetUp(e) => e.fmt(f),
            Self::Failed(e) => e.fmt(f),
        }
    }
}

impl From<ClientUnavailable> for Error {
    fn from(e: ClientUnavailable) -> Self {
        match e {
            ClientUnavailable::NotSetUp(e) => e.into(),
            ClientUnavailable::Failed(e) => e,
        }
    }
}

/// Whether the Account signs in with Google: its mail opens with a Google OAuth grant.
pub fn signs_in_with_google(account: &Account) -> bool {
    matches!(account.mail.credential, CredentialRef::OAuth { .. })
        && account.profile.issuer() == Some(Issuer::Google)
}

/// The tokens of one OAuth Account's loop: the refresh token from the keyring on first use,
/// replaced after a new sign-in. The access token is for the issuer's first resource: Gmail, or
/// Microsoft's IMAP and SMTP.
pub(crate) struct AccountTokens {
    account: AccountId,
    secrets: Arc<dyn Secrets>,
    /// The issuer's name, for the error when no sign-in is saved.
    issuer: &'static str,
    /// The OAuth client, or why there is none.
    oauth: std::result::Result<OAuth, String>,
    current: Mutex<Option<Arc<Tokens>>>,
    /// Held while the refresh token is read, so it is read once.
    loading: tokio::sync::Mutex<()>,
}

impl AccountTokens {
    pub(crate) fn new(
        account: AccountId,
        secrets: Arc<dyn Secrets>,
        issuer: &'static str,
        oauth: std::result::Result<OAuth, String>,
    ) -> Self {
        Self {
            account,
            secrets,
            issuer,
            oauth,
            current: Mutex::default(),
            loading: tokio::sync::Mutex::default(),
        }
    }

    async fn tokens(&self) -> Result<Arc<Tokens>> {
        if let Some(tokens) = self.current() {
            return Ok(tokens);
        }
        let _loading = self.loading.lock().await;
        if let Some(tokens) = self.current() {
            return Ok(tokens);
        }
        let oauth = self.oauth.clone().map_err(Error::Auth)?;
        let refresh_token = self
            .secrets
            .load(self.account, SecretKind::RefreshToken)
            .await?
            .ok_or_else(|| {
                Error::Auth(format!(
                    "No {} sign-in is saved for this account.",
                    self.issuer
                ))
            })?;
        let loaded = Arc::new(
            Tokens::new(oauth, refresh_token).saving_to(Arc::clone(&self.secrets), self.account),
        );
        // A sign-in that ended while the keyring answered wins.
        Ok(lock(&self.current).get_or_insert(loaded).clone())
    }

    /// Whether the account is a personal Microsoft account, by the `tid` of its newest
    /// `id_token` (HB-265); `None` before a sign-in or refresh said it.
    pub(crate) fn personal(&self) -> Option<bool> {
        self.current().and_then(|tokens| tokens.personal())
    }

    fn current(&self) -> Option<Arc<Tokens>> {
        lock(&self.current).clone()
    }

    pub(crate) fn replace(&self, tokens: Arc<Tokens>) {
        *lock(&self.current) = Some(tokens);
    }

    /// Waits for a refresh in flight, then ends the current grant: it saves no rotated refresh
    /// token from now on. Its source stays, so no load from the keyring brings the old grant
    /// back.
    pub(crate) async fn retire(&self) {
        let _loading = self.loading.lock().await;
        if let Some(tokens) = self.current() {
            tokens.retire().await;
        }
    }
}

impl TokenSource for AccountTokens {
    fn access_token(&self) -> BoxFuture<'_, Result<String>> {
        Box::pin(async move { self.tokens().await?.access_token().await })
    }

    fn invalidate(&self, token: &str) {
        if let Some(tokens) = self.current() {
            tokens.invalidate(token);
        }
    }
}

/// One OAuth Account's access token for another resource of its refresh token (Microsoft
/// Graph next to IMAP and SMTP). It follows a new sign-in, as [`AccountTokens`] does.
pub(crate) struct ResourceTokens {
    pub(crate) tokens: Arc<AccountTokens>,
    pub(crate) resource: &'static Resource,
}

impl TokenSource for ResourceTokens {
    fn access_token(&self) -> BoxFuture<'_, Result<String>> {
        Box::pin(async move {
            let tokens = self.tokens.tokens().await?;
            tokens.token_source(self.resource)?.access_token().await
        })
    }

    fn invalidate(&self, token: &str) {
        if let Some(source) = self
            .tokens
            .current()
            .and_then(|tokens| tokens.token_source(self.resource).ok())
        {
            source.invalidate(token);
        }
    }
}
