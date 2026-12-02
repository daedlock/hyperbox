//! OAuth 2 for installed apps, for every issuer in [`crate::issuers`]: the sign-in (the
//! authorization code flow with PKCE and a loopback redirect) and the refresh of access tokens.

use std::fmt;
use std::time::{Duration, SystemTime};

use hyperbox_core::contract::{Error, Result};
use reqwest::Client;
use reqwest::redirect::Policy;
use serde::Deserialize;
use url::Url;
use zeroize::Zeroizing;

use crate::config::{
    CALENDAR_EVENTS_SCOPE, CALENDAR_READONLY_SCOPE, Endpoints, GMAIL_SCOPE, OAuthClient,
};
use crate::error;
use crate::id_token;
use crate::issuers::{ClientKind, IdentityClaim, IssuerId, OAuthProfile, Resource};
use crate::loopback::{Loopback, Page};
use crate::pkce;

const LEGACY_REST_SCOPE: &str = "https://www.googleapis.com/auth/gmail.modify";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// The token endpoint answers with a few hundred bytes.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// An access token this close to its expiry is refreshed before use, so a request that starts
/// with it does not fail half-way (Thunderbird's grace time).
const REFRESH_MARGIN: Duration = Duration::from_secs(30);
/// Access tokens live about an hour. A longer `expires_in` is not trusted past a day.
const MAX_LIFETIME: Duration = Duration::from_secs(24 * 60 * 60);

/// What a sign-in asks for. Only Google has the legacy and calendar permissions: they exist
/// for Google accounts made before one consent (ADR 0016 D7). A calendar grant belongs to an
/// existing account selected in Hyperbox (its address is the [`SignIn::expecting`] one); a mail
/// sign-in can also add a new account.
enum Permission {
    Mail,
    LegacyMail,
    Calendar { scope: &'static str },
}

impl Permission {
    /// Whether the scopes of a token answer hold this permission.
    fn granted_by(&self, profile: &OAuthProfile, answer: &str) -> bool {
        let has = |scope: &str| {
            answer
                .split_whitespace()
                .any(|s| s.eq_ignore_ascii_case(scope))
        };
        match self {
            Self::Mail => profile.resources[0].scopes.iter().all(|s| has(s)),
            Self::LegacyMail => has(LEGACY_REST_SCOPE) || has(GMAIL_SCOPE),
            Self::Calendar { scope, .. } => has(scope),
        }
    }
}

/// The HTTP client for an issuer's endpoints.
pub(crate) fn http_client() -> Result<Client> {
    Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        // The endpoints never redirect; a redirect must not carry the form elsewhere.
        .redirect(Policy::none())
        .user_agent(format!("hyperbox/{}", hyperbox_core::version()))
        .build()
        .map_err(|e| Error::Invalid(format!("cannot start the HTTP client: {e}")))
}

/// The OAuth client of one issuer and its HTTP connection. Cheap to clone.
#[derive(Debug, Clone)]
pub struct OAuth {
    client: OAuthClient,
    endpoints: Endpoints,
    http: Client,
}

impl OAuth {
    /// `endpoints` is the profile's ([`OAuthProfile::endpoints`]), or a fake server in tests.
    pub fn new(client: OAuthClient, endpoints: Endpoints) -> Result<Self> {
        Ok(Self {
            client,
            endpoints,
            http: http_client()?,
        })
    }

    pub fn profile(&self) -> &'static OAuthProfile {
        self.client.profile
    }

    /// The client id (public: it is in every consent URL). A grant works only with the client
    /// that issued it.
    pub fn client_id(&self) -> &str {
        &self.client.id
    }

    /// The page where a work account's admin allows Hyperbox for the organization, when the
    /// issuer has one.
    pub fn admin_consent_url(&self) -> Option<Url> {
        let mut url = Url::parse(self.profile().admin_consent?).ok()?;
        url.query_pairs_mut()
            .append_pair("client_id", &self.client.id);
        Some(url)
    }

    /// Whether `id_token` (for this client) is of a personal Microsoft account.
    pub(crate) fn personal(&self, id_token: &str) -> Option<bool> {
        id_token::personal(id_token, &self.client.id)
    }

    /// A `Blocked` with the page that fixes it.
    fn with_help(&self, error: Error) -> Error {
        match error {
            Error::Blocked { reason, help: None } => Error::Blocked {
                reason,
                help: self.admin_consent_url().map(String::from),
            },
            e => e,
        }
    }

    /// Starts a sign-in: listens on the loopback address and makes the consent page URL. The
    /// app opens [`SignIn::url`] in the browser, then awaits [`SignIn::finish`]. The person
    /// picks the account and allows every resource of the profile in one consent.
    pub async fn sign_in(&self) -> Result<SignIn> {
        self.sign_in_with_scope(Permission::Mail).await
    }

    /// Existing REST accounts keep their original mail permission on reconnect.
    pub async fn sign_in_for_legacy_gmail(&self) -> Result<SignIn> {
        self.sign_in_with_scope(Permission::LegacyMail).await
    }

    /// Asks for a separate read-only grant. Google desktop clients cannot use incremental
    /// authorization. The account's mail grant stays in its own keyring entry.
    pub async fn sign_in_for_calendar(&self, address: &str) -> Result<SignIn> {
        self.calendar_permission(address, CALENDAR_READONLY_SCOPE)
            .await
    }

    /// Requests permission to write events only when the person saves their first event.
    pub async fn sign_in_for_calendar_events(&self, address: &str) -> Result<SignIn> {
        self.calendar_permission(address, CALENDAR_EVENTS_SCOPE)
            .await
    }

    async fn calendar_permission(&self, address: &str, scope: &'static str) -> Result<SignIn> {
        let address = address.trim();
        if address.is_empty() {
            return Err(Error::Invalid(
                "Choose an account to connect its calendar.".into(),
            ));
        }
        let sign_in = self
            .sign_in_with_scope(Permission::Calendar { scope })
            .await?;
        Ok(sign_in.hint(address).expecting(address))
    }

    async fn sign_in_with_scope(&self, permission: Permission) -> Result<SignIn> {
        let profile = self.profile();
        let scope = match &permission {
            Permission::Mail => profile.sign_in_scope(),
            _ if profile.issuer != IssuerId::Google => {
                return Err(Error::Invalid(format!(
                    "{} accounts have no separate Google permissions.",
                    profile.name
                )));
            }
            Permission::LegacyMail => format!("openid email {LEGACY_REST_SCOPE}"),
            Permission::Calendar { scope, .. } => format!("openid email {scope}"),
        };
        let loopback = Loopback::bind(profile.name).await?;
        // A registered client names `http://127.0.0.1/`: the same path, on this port.
        let redirect_uri = match profile.client {
            ClientKind::DynamicRegistration { .. } => format!("{}/", loopback.redirect_uri()),
            ClientKind::WithSecret { .. } | ClientKind::Public => loopback.redirect_uri().into(),
        };
        let verifier = Zeroizing::new(pkce::random_token()?);
        let state = pkce::random_token()?;
        let mut url = self.endpoints.authorize.clone();
        url.query_pairs_mut()
            .append_pair("client_id", &self.client.id)
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("scope", &scope)
            .append_pair("code_challenge", &pkce::challenge(&verifier))
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", &state)
            .extend_pairs(profile.authorize_params);
        match &permission {
            Permission::Calendar { .. } => {
                url.query_pairs_mut().append_pair("prompt", "consent");
            }
            _ if !profile.prompt.is_empty() => {
                url.query_pairs_mut().append_pair("prompt", profile.prompt);
            }
            _ => {}
        }
        Ok(SignIn {
            oauth: self.clone(),
            permission,
            expected: None,
            loopback,
            redirect_uri,
            verifier,
            state,
            url,
        })
    }

    /// The verified address of the account that gave `grant`: from the userinfo endpoint
    /// (Google), or from the `id_token` of the sign-in (Microsoft).
    pub async fn verified_email(&self, grant: &Grant) -> Result<String> {
        let name = self.profile().name;
        // The `id_token`'s address, or the one the sign-in checked already.
        if let Some(email) = &grant.email {
            return Ok(email.clone());
        }
        if self.profile().identity == IdentityClaim::IdTokenEmail {
            return Err(Error::Rejected(format!(
                "{name} did not return an email address."
            )));
        }
        #[derive(Deserialize)]
        struct UserInfo {
            email: String,
            email_verified: bool,
        }
        let response = self
            .http
            .get(self.endpoints.userinfo.clone())
            .bearer_auth(&grant.access.token)
            .send()
            .await
            .map_err(|e| error::from_reqwest(name, e))?;
        if !response.status().is_success() {
            let status = response.status();
            let headers = response.headers().clone();
            let body = response
                .bytes()
                .await
                .map_err(|e| error::from_reqwest(name, e))?;
            return Err(error::from_status(name, status, &headers, &body));
        }
        let info: UserInfo = response
            .json()
            .await
            .map_err(|e| error::from_reqwest(name, e))?;
        if !info.email_verified || info.email.trim().is_empty() {
            return Err(Error::Rejected(format!(
                "{name} did not return a verified email address."
            )));
        }
        Ok(info.email)
    }

    /// A new access token for `resource` from `refresh_token`. A revoked or expired grant, or
    /// a refused client, is [`Error::Auth`]: the Account asks to sign in again.
    pub(crate) async fn refresh(
        &self,
        refresh_token: &str,
        resource: &Resource,
    ) -> Result<TokenAnswer> {
        let scope = self.scope_for(resource);
        let mut params = vec![
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
        ];
        if let Some(scope) = &scope {
            params.push(("scope", scope));
        }
        self.token(&params).await.map_err(|failure| match failure {
            SignInFailure::Refused(m) | SignInFailure::BadClient(m) => Error::Auth(m),
            other => other.into(),
        })
    }

    /// The `scope` of a token request for `resource`, when the issuer gives one access token
    /// per resource: the identity scopes (they keep the refresh token coming) and the
    /// resource's scopes.
    fn scope_for(&self, resource: &Resource) -> Option<String> {
        let profile = self.profile();
        profile.token_per_resource.then(|| {
            let scopes: Vec<&str> = profile
                .identity_scopes
                .iter()
                .chain(resource.scopes)
                .copied()
                .collect();
            scopes.join(" ")
        })
    }

    /// A POST to the token endpoint, with the client id and, for a client with a secret, the
    /// secret. A refused client is [`SignInFailure::BadClient`]; the rest is
    /// [`SignInFailure::Other`].
    async fn token(
        &self,
        params: &[(&str, &str)],
    ) -> std::result::Result<TokenAnswer, SignInFailure> {
        let name = self.profile().name;
        let mut form = vec![("client_id", self.client.id.as_str())];
        if let Some(secret) = &self.client.secret {
            form.push(("client_secret", secret));
        }
        form.extend_from_slice(params);
        let asked = SystemTime::now();
        let response = self
            .http
            .post(self.endpoints.token.clone())
            .form(&form)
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
            return Err(match error::from_status(name, status, &headers, &body) {
                Error::Auth(m) if error::refuses_client(status, &body) => {
                    SignInFailure::BadClient(m)
                }
                e => SignInFailure::Other(self.with_help(e)),
            });
        }
        let answer: Answer = response
            .json()
            .await
            .map_err(|e| error::from_reqwest(name, e))?;
        Ok(TokenAnswer {
            access: AccessToken::new(answer.access_token, asked, answer.expires_in),
            refresh_token: answer.refresh_token.map(Zeroizing::new),
            refresh_expires: answer
                .refresh_token_expires_in
                .and_then(|s| asked.checked_add(Duration::from_secs(s))),
            scope: answer.scope,
            id_token: answer.id_token,
        })
    }
}

/// A sign-in in progress. Drop it (or the `finish` future) to cancel: the listener closes.
pub struct SignIn {
    oauth: OAuth,
    permission: Permission,
    /// The address the grant must be for, when the sign-in is for an account in Hyperbox.
    expected: Option<String>,
    loopback: Loopback,
    redirect_uri: String,
    verifier: Zeroizing<String>,
    state: String,
    url: Url,
}

impl SignIn {
    /// The consent page, for the browser.
    pub fn url(&self) -> &str {
        self.url.as_str()
    }

    /// The issuer's page offers `address` first (`login_hint`). The person may still choose
    /// another account; without [`SignIn::expecting`], the grant is for the one they chose.
    pub fn hint(mut self, address: &str) -> Self {
        let address = address.trim();
        if !address.is_empty() {
            self.url
                .query_pairs_mut()
                .append_pair("login_hint", address);
        }
        self
    }

    /// The grant must be for `address` (an account in Hyperbox signs in again, or allows its
    /// calendar): [`SignIn::finish`] checks the verified address, and the browser page says
    /// when the person chose another account.
    pub fn expecting(mut self, address: &str) -> Self {
        self.expected = Some(address.trim().to_owned());
        self
    }

    /// Waits until the browser comes back to the loopback address, checks `state`, and trades
    /// the code for tokens. A refusal at the issuer gives [`SignInFailure::Refused`], a consent
    /// without a required permission [`SignInFailure::NotGranted`], an account
    /// other than the [`SignIn::expecting`] one [`SignInFailure::WrongAccount`], a refused
    /// client [`SignInFailure::BadClient`]. The browser waits for its page until this outcome
    /// is known.
    pub async fn finish(self) -> std::result::Result<Grant, SignInFailure> {
        let (code, reply) = self.loopback.code(&self.state).await.map_err(|e| match e {
            Error::Auth(m) => SignInFailure::Refused(m),
            // "Need admin approval": the admin-consent page fixes it.
            e => SignInFailure::Other(self.oauth.with_help(e)),
        })?;
        let outcome = exchange(
            &self.oauth,
            &self.permission,
            self.expected.as_deref(),
            &code,
            &self.verifier,
            &self.redirect_uri,
        )
        .await;
        reply.send(match &outcome {
            Ok(_) => Page::SignedIn,
            Err(SignInFailure::Refused(_) | SignInFailure::NotGranted(_)) => Page::Refused,
            Err(SignInFailure::WrongAccount { expected, got }) => Page::WrongAccount {
                expected: expected.clone(),
                got: got.clone(),
            },
            Err(SignInFailure::BadClient(_) | SignInFailure::Other(_)) => Page::Failed,
        });
        outcome
    }
}

/// Trades `code` for a [`Grant`] and checks what it holds: the permission and, when `expected`
/// is set, the verified address.
async fn exchange(
    oauth: &OAuth,
    permission: &Permission,
    expected: Option<&str>,
    code: &str,
    verifier: &str,
    redirect_uri: &str,
) -> std::result::Result<Grant, SignInFailure> {
    let profile = oauth.profile();
    // The first access token is for the first resource.
    let scope = oauth.scope_for(profile.resources[0]);
    let mut params = vec![
        ("grant_type", "authorization_code"),
        ("code", code),
        ("code_verifier", verifier),
        ("redirect_uri", redirect_uri),
    ];
    if let Some(scope) = &scope {
        params.push(("scope", scope));
    }
    let tokens = oauth.token(&params).await?;
    if let Some(scope) = &tokens.scope {
        if !permission.granted_by(profile, scope) {
            let message = match permission {
                Permission::Calendar {
                    scope: CALENDAR_EVENTS_SCOPE,
                } => "Allow Hyperbox to save events in Google Calendar.".into(),
                Permission::Calendar { .. } => {
                    "Allow calendar access to see your events in Hyperbox.".into()
                }
                _ if profile.issuer == IssuerId::Google => {
                    "Hyperbox needs access to Gmail: sign in again and allow it".into()
                }
                _ => format!(
                    "Hyperbox needs access to your {} mail: sign in again and allow it",
                    profile.name
                ),
            };
            return Err(SignInFailure::NotGranted(message));
        }
        if profile.identity == IdentityClaim::Userinfo
            && !scope.split_whitespace().any(|s| {
                matches!(
                    s,
                    "email" | "https://www.googleapis.com/auth/userinfo.email"
                )
            })
        {
            return Err(SignInFailure::NotGranted(format!(
                "Hyperbox needs your verified {} email address.",
                profile.name
            )));
        }
    }
    let email = match profile.identity {
        IdentityClaim::Userinfo => None,
        IdentityClaim::IdTokenEmail => Some(
            tokens
                .id_token
                .as_deref()
                .and_then(|t| id_token::email(t, &oauth.client.id))
                .ok_or_else(|| {
                    SignInFailure::Refused(format!(
                        "Hyperbox needs the email address of your {} account.",
                        profile.name
                    ))
                })?,
        ),
    };
    // The issuers always send one for this flow; an answer without one is not the
    // documented answer (the table in `error.rs`).
    let refresh_token = tokens
        .refresh_token
        .filter(|t| !t.is_empty())
        .ok_or_else(|| Error::Server {
            message: format!("{} gave no refresh token", profile.name),
            retry_after: None,
        })?;
    let personal = tokens.id_token.as_deref().and_then(|t| oauth.personal(t));
    let mut grant = Grant {
        refresh_token,
        refresh_expires: tokens.refresh_expires,
        access: tokens.access,
        email,
        personal,
    };
    if let Some(expected) = expected {
        let got = oauth.verified_email(&grant).await?;
        if !got.eq_ignore_ascii_case(expected) {
            return Err(SignInFailure::WrongAccount {
                expected: expected.to_owned(),
                got,
            });
        }
        grant.email = Some(got);
    }
    Ok(grant)
}

/// Why a sign-in gave no [`Grant`], sorted by what fixes it.
#[derive(Debug)]
pub enum SignInFailure {
    /// The issuer sent the browser back with an error: the person declined, or the issuer or an
    /// admin refused the app. The message names the OAuth error code
    /// ([`refusal_code`](crate::refusal_code)).
    Refused(String),
    /// The person went through the consent but did not allow a required permission (Google's
    /// unchecked Gmail box) or the email address.
    NotGranted(String),
    /// The person chose `got` on the issuer's page; the sign-in was for `expected`. A new
    /// sign-in with the other account fixes it.
    WrongAccount { expected: String, got: String },
    /// The token endpoint refused the client (a wrong client id or secret, a deleted client).
    /// Only a fixed client configuration fixes it; a new sign-in does not.
    BadClient(String),
    /// Anything else: offline, a server error, an answer that cannot be read.
    Other(Error),
}

impl From<Error> for SignInFailure {
    fn from(e: Error) -> Self {
        SignInFailure::Other(e)
    }
}

/// The contract kind, for callers that need only that: a refusal or another account is `Auth`
/// (sign in again), a refused client is `Rejected` (a retry never helps). The message has no
/// address: it can reach a log.
impl From<SignInFailure> for Error {
    fn from(failure: SignInFailure) -> Self {
        match failure {
            SignInFailure::Refused(m) | SignInFailure::NotGranted(m) => Error::Auth(m),
            SignInFailure::WrongAccount { .. } => {
                Error::Auth("The sign-in chose a different account.".into())
            }
            SignInFailure::BadClient(m) => Error::Rejected(m),
            SignInFailure::Other(e) => e,
        }
    }
}

/// What a sign-in gives: the refresh token to keep in a keyring entry, a first access token
/// for the profile's first resource, and the verified address when the sign-in has it: from
/// the `id_token` when the issuer proves the address that way, or the one it checked.
pub struct Grant {
    refresh_token: Zeroizing<String>,
    /// When the issuer ends the refresh token (`refresh_token_expires_in`): Google sends it for
    /// a grant that lasts a limited time. `None`: no end given.
    refresh_expires: Option<SystemTime>,
    access: AccessToken,
    email: Option<String>,
    /// A personal Microsoft account, by the `id_token`'s `tid`; `None` when it has none.
    personal: Option<bool>,
}

impl Grant {
    pub fn refresh_token(&self) -> &str {
        &self.refresh_token
    }

    /// When the issuer ends this grant, when it said so (`refresh_token_expires_in`).
    pub fn refresh_expires(&self) -> Option<SystemTime> {
        self.refresh_expires
    }

    /// Whether the account is a personal Microsoft account (the `tid` of the sign-in's
    /// `id_token`); `None` for an issuer that does not say.
    pub fn personal(&self) -> Option<bool> {
        self.personal
    }

    pub(crate) fn into_parts(self) -> (Zeroizing<String>, AccessToken, Option<bool>) {
        (self.refresh_token, self.access, self.personal)
    }
}

impl fmt::Debug for Grant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Grant { … }")
    }
}

/// The token endpoint's answer (RFC 6749 5.1, OpenID Connect Core 3.1.3.3).
#[derive(Deserialize)]
struct Answer {
    access_token: String,
    expires_in: u64,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    refresh_token_expires_in: Option<u64>,
    #[serde(default)]
    scope: Option<String>,
    #[serde(default)]
    id_token: Option<String>,
}

pub(crate) struct TokenAnswer {
    pub access: AccessToken,
    /// Set when the issuer gives a new refresh token: always on sign-in; on refresh, rarely
    /// at Google and every time at Microsoft.
    pub refresh_token: Option<Zeroizing<String>>,
    /// `refresh_token_expires_in` after the request time.
    pub refresh_expires: Option<SystemTime>,
    pub scope: Option<String>,
    pub id_token: Option<String>,
}

/// The expiry is wall-clock time: `Instant` stops while the computer sleeps, so a token would
/// look fresh after a resume.
pub(crate) struct AccessToken {
    pub token: String,
    expires_at: SystemTime,
}

impl AccessToken {
    /// A token the issuer gave `expires_in` seconds of life at `asked`, at most [`MAX_LIFETIME`].
    fn new(token: String, asked: SystemTime, expires_in: u64) -> Self {
        let life = Duration::from_secs(expires_in).min(MAX_LIFETIME);
        Self {
            token,
            expires_at: asked.checked_add(life).unwrap_or(asked),
        }
    }

    /// Not within [`REFRESH_MARGIN`] of its expiry.
    pub fn is_fresh(&self) -> bool {
        SystemTime::now()
            .checked_add(REFRESH_MARGIN)
            .is_some_and(|t| t < self.expires_at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: Duration = Duration::from_secs(3600);

    #[test]
    fn a_token_asked_before_a_long_sleep_is_not_fresh() {
        // Asked two hours ago by the wall clock, as after a suspend and a resume.
        let asked = SystemTime::now() - 2 * HOUR;
        assert!(!AccessToken::new("t".into(), asked, 3599).is_fresh());
        assert!(AccessToken::new("t".into(), SystemTime::now(), 3599).is_fresh());
    }

    #[test]
    fn a_long_expires_in_is_cut_to_a_day() {
        let asked = SystemTime::now();
        let token = AccessToken::new("t".into(), asked, u64::MAX);
        assert_eq!(token.expires_at, asked + MAX_LIFETIME);
        let old = AccessToken::new("t".into(), asked - 25 * HOUR, u64::MAX);
        assert!(!old.is_fresh());
    }

    #[test]
    fn a_short_life_is_not_fresh() {
        assert!(!AccessToken::new("t".into(), SystemTime::now(), 30).is_fresh());
        assert!(!AccessToken::new("t".into(), SystemTime::now(), 0).is_fresh());
    }
}
