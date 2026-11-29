//! [`Tokens`]: the access tokens that one refresh token gives, one per resource.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex as SyncMutex};

use hyperbox_core::contract::model::AccountId;
use hyperbox_core::contract::source::TokenSource;
use hyperbox_core::contract::{BoxFuture, Error, Result};
use tokio::sync::Mutex;
use zeroize::Zeroizing;

use crate::issuers::Resource;
use crate::oauth::{AccessToken, Grant, OAuth};
use crate::secrets::{SecretKind, Secrets};

/// The access tokens of one refresh token: one keyring secret, found by its [`SecretKind`].
///
/// - Each resource of the profile has its own cached access token, refreshed when it is within
///   30 seconds of its expiry. Google has one resource; Microsoft has two
///   ([`MICROSOFT_MAIL`](crate::MICROSOFT_MAIL), [`MICROSOFT_GRAPH`](crate::MICROSOFT_GRAPH)),
///   each a [`Tokens::token_source`]. `Tokens` itself is the source of the first resource.
/// - Refresh is single-flight per refresh token: one request at a time, for any resource.
///   Callers that come while a refresh of their resource runs wait for it and share its
///   outcome: one request, also when it fails.
/// - When the issuer gives a new refresh token (Microsoft does at every refresh), it is used
///   from then on and saved to the keyring that [`Tokens::saving`] names before the next
///   refresh can start and before the new access token is used.
/// - A revoked or expired grant is [`Error::Auth`] for every resource from then on, without
///   more requests: the app asks the person to sign in once and makes a new `Tokens`.
/// - A failure that can pass (offline, the issuer busy) is not kept: the next caller tries
///   again.
/// - [`TokenSource::invalidate`] drops a resource's cached token when it is the one the server
///   refused, so the next call refreshes.
pub struct Tokens {
    oauth: OAuth,
    /// Where a new refresh token goes.
    keyring: Option<(Arc<dyn Secrets>, AccountId, SecretKind)>,
    /// The cached access token of each resource. Apart from `state`, which a refresh holds
    /// across its request, so `invalidate` (synchronous) never waits for the network.
    access: SyncMutex<Vec<Option<AccessToken>>>,
    /// Finished refreshes per resource. Read before waiting for `state`, it tells a caller
    /// whether a refresh of its resource finished while it waited, so it shares that outcome
    /// and does not ask again.
    refreshes: Vec<AtomicU64>,
    state: Mutex<State>,
    /// A personal Microsoft account, by the `tid` of the last `id_token` (HB-265): the sign-in
    /// gives one, and so does each refresh, which asks for `openid`.
    personal: SyncMutex<Option<bool>>,
}

struct State {
    refresh_token: Zeroizing<String>,
    retired: bool,
    /// The outcome of the last refresh of each resource, when it failed. An [`Error::Auth`]
    /// is the refresh token's, so it is every resource's.
    failures: Vec<Option<Error>>,
}

/// The source of one resource of a [`Tokens`].
struct ResourceTokens {
    tokens: Arc<Tokens>,
    index: usize,
}

impl Tokens {
    /// For an Account whose refresh token is in the keyring. The first call refreshes.
    pub fn new(oauth: OAuth, refresh_token: String) -> Self {
        Self::with(oauth, Zeroizing::new(refresh_token), None)
    }

    /// Right after a sign-in: the first calls for the first resource use the access token it
    /// gave.
    pub fn from_grant(oauth: OAuth, grant: Grant) -> Self {
        let (refresh_token, access, personal) = grant.into_parts();
        let tokens = Self::with(oauth, refresh_token, Some(access));
        *tokens.lock_personal() = personal;
        tokens
    }

    /// Whether the account is a personal Microsoft account, by the `tid` of the newest
    /// `id_token`; `None` until a sign-in or refresh gave one with a `tid`.
    pub fn personal(&self) -> Option<bool> {
        *self.lock_personal()
    }

    /// Saves a refresh token that the issuer changes to `secrets` as the Account's `kind`, so
    /// the next start uses it.
    pub fn saving(
        mut self,
        secrets: Arc<dyn Secrets>,
        account: AccountId,
        kind: SecretKind,
    ) -> Self {
        self.keyring = Some((secrets, account, kind));
        self
    }

    /// [`Tokens::saving`] as [`SecretKind::RefreshToken`]: the mail grant.
    pub fn saving_to(self, secrets: Arc<dyn Secrets>, account: AccountId) -> Self {
        self.saving(secrets, account, SecretKind::RefreshToken)
    }

    /// Saves a rotated calendar grant separately from mail credentials.
    pub fn saving_calendar_to(self, secrets: Arc<dyn Secrets>, account: AccountId) -> Self {
        self.saving(secrets, account, SecretKind::CalendarRefreshToken)
    }

    /// Keeps rotated event-write grants separate from read access.
    pub fn saving_calendar_writes_to(self, secrets: Arc<dyn Secrets>, account: AccountId) -> Self {
        self.saving(secrets, account, SecretKind::CalendarWriteRefreshToken)
    }

    fn with(oauth: OAuth, refresh_token: Zeroizing<String>, first: Option<AccessToken>) -> Self {
        let resources = oauth.profile().resources.len();
        let mut access: Vec<Option<AccessToken>> = (0..resources).map(|_| None).collect();
        access[0] = first;
        Self {
            oauth,
            keyring: None,
            access: SyncMutex::new(access),
            refreshes: (0..resources).map(|_| AtomicU64::new(0)).collect(),
            state: Mutex::new(State {
                refresh_token,
                retired: false,
                failures: vec![None; resources],
            }),
            personal: SyncMutex::new(None),
        }
    }

    /// The access tokens for `resource`, from this refresh token. A resource that the
    /// profile does not have is [`Error::Invalid`].
    pub fn token_source(self: &Arc<Self>, resource: &Resource) -> Result<Arc<dyn TokenSource>> {
        let index = self
            .oauth
            .profile()
            .resource_index(resource)
            .ok_or_else(|| {
                Error::Invalid(format!(
                    "This {} sign-in gives no access to that service.",
                    self.oauth.profile().name
                ))
            })?;
        Ok(Arc::new(ResourceTokens {
            tokens: Arc::clone(self),
            index,
        }))
    }

    /// Finish any in-flight refresh before replacing or removing this grant in the keyring.
    pub async fn retire(&self) {
        let mut state = self.state.lock().await;
        state.retired = true;
        self.lock_access().iter_mut().for_each(|a| *a = None);
    }

    async fn current(&self, index: usize) -> Result<String> {
        let seen = self.refreshes[index].load(Ordering::Acquire);
        if let Some(token) = self.cached(index) {
            return Ok(token);
        }
        let mut state = self.state.lock().await;
        if state.retired {
            return Err(Error::Auth(format!(
                "This {} connection was replaced.",
                self.oauth.profile().name
            )));
        }
        // A refresh may have finished while this caller waited.
        if let Some(token) = self.cached(index) {
            return Ok(token);
        }
        if let Some(failure) = &state.failures[index]
            && (matches!(failure, Error::Auth(_))
                || self.refreshes[index].load(Ordering::Acquire) != seen)
        {
            return Err(failure.clone());
        }
        let resource = self.oauth.profile().resources[index];
        let outcome = self.oauth.refresh(&state.refresh_token, resource).await;
        self.refreshes[index].fetch_add(1, Ordering::Release);
        match outcome {
            Ok(answer) => {
                // Before the save: a caller that waited and sees the new count must not get an
                // old failure back when this caller is cancelled during the save.
                state.failures[index] = None;
                if let Some(personal) = answer
                    .id_token
                    .as_deref()
                    .and_then(|t| self.oauth.personal(t))
                {
                    *self.lock_personal() = Some(personal);
                }
                if let Some(refresh_token) = answer.refresh_token
                    && *refresh_token != *state.refresh_token
                {
                    // Memory first: a caller that gives up during the save leaves this
                    // `Tokens` with the token the issuer now expects.
                    state.refresh_token = refresh_token;
                    self.save(&state.refresh_token).await;
                }
                let token = answer.access.token.clone();
                self.lock_access()[index] = Some(answer.access);
                Ok(token)
            }
            Err(e) => {
                if matches!(e, Error::Auth(_)) {
                    state.failures.fill(Some(e.clone()));
                } else {
                    state.failures[index] = Some(e.clone());
                }
                Err(e)
            }
        }
    }

    /// Best effort: the new token works in memory either way; when the save fails, the next
    /// start uses the old one, and the issuer may still accept it.
    async fn save(&self, refresh_token: &str) {
        let Some((secrets, account, kind)) = &self.keyring else {
            return;
        };
        if let Err(e) = secrets.store(*account, *kind, refresh_token).await {
            eprintln!(
                "hyperbox: account {}: cannot save the new refresh token: {e}",
                account.0
            );
        }
    }

    /// The cached access token of a resource, when it is not near its expiry.
    fn cached(&self, index: usize) -> Option<String> {
        self.lock_access()[index]
            .as_ref()
            .filter(|a| a.is_fresh())
            .map(|a| a.token.clone())
    }

    fn invalidate_at(&self, index: usize, token: &str) {
        let mut access = self.lock_access();
        if access[index].as_ref().is_some_and(|a| a.token == token) {
            access[index] = None;
        }
    }

    fn lock_personal(&self) -> std::sync::MutexGuard<'_, Option<bool>> {
        self.personal.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// No code panics while it holds the lock, so a poisoned lock still holds a whole value.
    fn lock_access(&self) -> std::sync::MutexGuard<'_, Vec<Option<AccessToken>>> {
        self.access.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl TokenSource for Tokens {
    fn access_token(&self) -> BoxFuture<'_, Result<String>> {
        Box::pin(self.current(0))
    }

    fn invalidate(&self, token: &str) {
        self.invalidate_at(0, token);
    }
}

impl TokenSource for ResourceTokens {
    fn access_token(&self) -> BoxFuture<'_, Result<String>> {
        Box::pin(self.tokens.current(self.index))
    }

    fn invalidate(&self, token: &str) {
        self.tokens.invalidate_at(self.index, token);
    }
}
