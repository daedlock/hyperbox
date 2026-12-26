//! Proton sign-in and key unlock: SRP, TOTP, two-password accounts, and the key hierarchy.
//!
//! The session secret kept in the keyring is one JSON document: the session UID, the access
//! and refresh tokens, and the key passphrase (`skp`) that unlocks the user keys. The account
//! password is never kept.

use std::sync::Arc;

use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use zeroize::{Zeroize, ZeroizeOnDrop};

use hyperbox_auth::{SecretKind, Secrets};
use hyperbox_core::contract::model::AccountId;
use hyperbox_core::contract::{Error, Result};
use hyperbox_net::Lane;

use crate::api::{Api, DEFAULT_BASE_URL, Persist};
use crate::error;
use crate::hv::HvSolver;

/// The keyring secret of a Proton Account. It is serialized as JSON into one keyring item.
#[derive(Clone, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub struct ProtonSecret {
    pub base_url: String,
    pub uid: String,
    pub access: String,
    pub refresh: String,
    pub key_passphrase: String,
}

impl ProtonSecret {
    pub fn new(base_url: &str, uid: String, access: String, refresh: String, skp: String) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_owned(),
            uid,
            access,
            refresh,
            key_passphrase: skp,
        }
    }
}

/// What a successful sign-in gives the app: the secret to store and the account's addresses.
pub struct ProtonSignIn {
    pub secret: ProtonSecret,
    pub primary_email: String,
    pub addresses: Vec<String>,
}

/// The unlocked account: the API session and the key store.
pub struct ProtonAccount {
    pub api: Api,
    pub keys: crate::crypto::keys::KeyStore,
    pub email: String,
    pub addresses: Vec<String>,
}

/// One account's resumed Proton session. Mail and calendar share one client so a token refresh
/// writes one session and both see the new tokens.
pub struct ProtonClient {
    secrets: Arc<dyn Secrets>,
    account: AccountId,
    route: Option<reqwest::Url>,
    inner: tokio::sync::OnceCell<Arc<ProtonAccount>>,
}

impl ProtonClient {
    pub fn new(secrets: Arc<dyn Secrets>, account: AccountId) -> Self {
        Self::with_route(secrets, account, None)
    }

    #[cfg(any(test, feature = "fake"))]
    pub fn routed(secrets: Arc<dyn Secrets>, account: AccountId, origin: &str) -> Result<Self> {
        let route = reqwest::Url::parse(origin)
            .map_err(|_| Error::Invalid("bad fake Proton address".into()))?;
        Ok(Self::with_route(secrets, account, Some(route)))
    }

    fn with_route(
        secrets: Arc<dyn Secrets>,
        account: AccountId,
        route: Option<reqwest::Url>,
    ) -> Self {
        Self {
            secrets,
            account,
            route,
            inner: tokio::sync::OnceCell::new(),
        }
    }

    pub(crate) async fn account(&self) -> Result<Arc<ProtonAccount>> {
        let account = self
            .inner
            .get_or_try_init(|| async {
                resume(Arc::clone(&self.secrets), self.account, self.route.clone())
                    .await
                    .map(Arc::new)
            })
            .await?;
        Ok(Arc::clone(account))
    }
}

/// Fetch the session secret from the keyring.
pub(crate) async fn load_secret(
    secrets: &std::sync::Arc<dyn Secrets>,
    account: AccountId,
) -> Result<ProtonSecret> {
    let text = secrets
        .load(account, SecretKind::ProtonSession)
        .await?
        .ok_or_else(|| Error::Auth("No Proton sign-in is saved for this account.".into()))?;
    serde_json::from_str(&text)
        .map_err(|_| Error::Auth("The saved Proton sign-in cannot be read. Sign in again.".into()))
}

/// Sign in to Proton: SRP, optional TOTP, then unlock the keys. The password is dropped at
/// the end of the call; the caller stores `sign_in.secret` in the keyring.
pub async fn sign_in(
    username: &str,
    password: &str,
    totp: Option<&str>,
    mailbox_password: Option<&str>,
    hv_solver: Option<HvSolver>,
) -> Result<ProtonSignIn> {
    sign_in_at(
        DEFAULT_BASE_URL,
        username,
        password,
        totp,
        mailbox_password,
        None,
        hv_solver,
    )
    .await
}

/// [`sign_in`] with a fixed API origin: for tests and a local fake.
pub async fn sign_in_at(
    base_url: &str,
    username: &str,
    password: &str,
    totp: Option<&str>,
    mailbox_password: Option<&str>,
    route: Option<reqwest::Url>,
    hv_solver: Option<HvSolver>,
) -> Result<ProtonSignIn> {
    let mut api = Api::new(
        ProtonSecret::new(
            base_url,
            String::new(),
            String::new(),
            String::new(),
            String::new(),
        ),
        None,
        route,
    )?;
    if let Some(solver) = hv_solver {
        api.set_hv_solver(solver);
    }

    // 1. Unauthenticated session.
    let session = api
        .public_json(
            reqwest::Method::POST,
            "/auth/v4/sessions",
            &[],
            Some(serde_json::json!({})),
            true,
        )
        .await?;
    let uid = string(&session, "UID")?;
    let access = string(&session, "AccessToken")?;
    let refresh = string(&session, "RefreshToken")?;
    api.set_tokens(uid.clone(), access, refresh).await;

    // 2. SRP challenge.
    let info = api
        .public_json(
            reqwest::Method::POST,
            "/core/v4/auth/info",
            &[],
            Some(serde_json::json!({ "Username": username })),
            false,
        )
        .await?;
    let modulus = string(&info, "Modulus")?;
    let server_ephemeral = string(&info, "ServerEphemeral")?;
    let version_number = info
        .get("Version")
        .and_then(Value::as_u64)
        .ok_or_else(error::unreadable)?;
    let salt = string(&info, "Salt")?;
    let srp_session = string(&info, "SRPSession")?;
    let version = u8::try_from(version_number)
        .ok()
        .and_then(|v| proton_srp::SrpHashVersion::try_from(v).ok())
        .ok_or_else(|| {
            Error::Auth("This Proton account uses an unsupported sign-in version.".into())
        })?;
    let verifier = proton_srp::RPGPVerifier::default();
    let secret_password = SecretString::from(password.to_owned());
    let srp = proton_srp::SRPAuth::new(
        &verifier,
        Some(username),
        secret_password.expose_secret(),
        version,
        &salt,
        &modulus,
        &server_ephemeral,
    )
    .map_err(|_| Error::Auth("Proton sign-in failed at the SRP step.".into()))?;
    let proof = srp
        .generate_proofs()
        .map_err(|_| Error::Auth("Proton sign-in failed at the SRP step.".into()))?;
    let b64: proton_srp::SRPProofB64 = proof.into();

    // 3. Submit proof.
    let auth = api
        .public_json(
            reqwest::Method::POST,
            "/core/v4/auth",
            &[],
            Some(serde_json::json!({
                "Username": username,
                "ClientProof": b64.client_proof,
                "ClientEphemeral": b64.client_ephemeral,
                "SRPSession": srp_session,
            })),
            false,
        )
        .await?;
    let server_proof = auth
        .get("ServerProof")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !b64.compare_server_proof(server_proof) {
        return Err(Error::Auth("Proton's server proof did not verify.".into()));
    }
    let uid = string(&auth, "UID")?;
    let access = string(&auth, "AccessToken")?;
    let refresh = string(&auth, "RefreshToken")?;
    api.set_tokens(uid.clone(), access.clone(), refresh.clone())
        .await;
    let password_mode = auth
        .get("PasswordMode")
        .and_then(Value::as_u64)
        .unwrap_or(1);
    let two_fa = auth
        .get("2FA")
        .and_then(|v| v.get("Enabled"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if two_fa & 1 == 0 && two_fa & 2 != 0 {
        return Err(Error::Auth(
            "This account uses a security key for two-factor authentication, which this client does not support yet."
                .into(),
        ));
    }
    if two_fa & 1 != 0 {
        let code =
            totp.ok_or_else(|| Error::Auth("This Proton account needs a two-factor code.".into()))?;
        api.public_post(
            "/core/v4/auth/2fa",
            serde_json::json!({ "TwoFactorCode": code }),
        )
        .await?;
    }

    // 4. Keys and salts.
    let salts_value = api.get_json("/core/v4/keys/salts", &[], Lane::Now).await?;
    let salts: Vec<crate::crypto::keys::KeySalt> = serde_json::from_value(
        salts_value
            .get("KeySalts")
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new())),
    )
    .map_err(|_| error::unreadable())?;
    let user_value = api.get_json("/core/v4/users", &[], Lane::Now).await?;
    let user: crate::crypto::keys::User = serde_json::from_value(
        user_value
            .get("User")
            .cloned()
            .ok_or_else(error::unreadable)?,
    )
    .map_err(|_| error::unreadable())?;
    let addresses_value = api.get_json("/core/v4/addresses", &[], Lane::Now).await?;
    let addresses: Vec<crate::crypto::keys::Address> = serde_json::from_value(
        addresses_value
            .get("Addresses")
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new())),
    )
    .map_err(|_| error::unreadable())?;

    let mailbox = if password_mode == 2 {
        SecretString::from(
            mailbox_password
                .ok_or_else(|| {
                    Error::Auth("This Proton account uses a separate mailbox password.".into())
                })?
                .to_owned(),
        )
    } else {
        SecretString::from(password.to_owned())
    };
    let provider = crate::crypto::provider();
    let (keys, skp) = crate::crypto::keys::unlock(&provider, &user, &addresses, &mailbox, &salts)
        .map_err(|_| {
        Error::Auth("The Proton account password did not unlock its keys.".into())
    })?;

    let primary = keys
        .primary_address()
        .ok_or_else(|| Error::Auth("This Proton account has no address.".into()))?;
    let primary_email = primary.email.clone();
    let all_addresses: Vec<String> = keys.addresses.iter().map(|a| a.email.clone()).collect();
    let secret = ProtonSecret::new(
        base_url,
        uid,
        access,
        refresh,
        skp.expose_secret().to_owned(),
    );
    Ok(ProtonSignIn {
        secret,
        primary_email,
        addresses: all_addresses,
    })
}

/// Resume an account from the keyring secret: read the user and address keys and unlock them
/// with the saved key passphrase.
pub(crate) async fn resume(
    secrets: std::sync::Arc<dyn Secrets>,
    account: AccountId,
    route: Option<reqwest::Url>,
) -> Result<ProtonAccount> {
    let secret = load_secret(&secrets, account).await?;
    let api = Api::new(
        secret,
        Some(Persist {
            secrets: std::sync::Arc::clone(&secrets),
            account,
        }),
        route,
    )?;
    let user_value = api.get_json("/core/v4/users", &[], Lane::Now).await?;
    let user: crate::crypto::keys::User = serde_json::from_value(
        user_value
            .get("User")
            .cloned()
            .ok_or_else(error::unreadable)?,
    )
    .map_err(|_| error::unreadable())?;
    let addresses_value = api.get_json("/core/v4/addresses", &[], Lane::Now).await?;
    let addresses: Vec<crate::crypto::keys::Address> = serde_json::from_value(
        addresses_value
            .get("Addresses")
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new())),
    )
    .map_err(|_| error::unreadable())?;
    let secret = api.secret();
    let skp = SecretString::from(secret.key_passphrase.clone());
    let provider = crate::crypto::provider();
    let keys =
        crate::crypto::keys::unlock_with_skp(&provider, &user, &addresses, &skp).map_err(|_| {
            Error::Auth("The saved Proton sign-in cannot unlock its keys. Sign in again.".into())
        })?;
    let primary = keys
        .primary_address()
        .ok_or_else(|| Error::Auth("This Proton account has no address.".into()))?;
    let email = primary.email.clone();
    let all_addresses: Vec<String> = keys.addresses.iter().map(|a| a.email.clone()).collect();
    Ok(ProtonAccount {
        api,
        keys,
        email,
        addresses: all_addresses,
    })
}

fn string(value: &Value, key: &str) -> Result<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(error::unreadable)
}
