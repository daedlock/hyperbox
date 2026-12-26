//! Hyperbox mail backend for Proton Mail's native API (docs/adr/0016, contract v19 note).
//!
//! - [`sign_in`]: SRP, TOTP, key unlock, and the keyring session document.
//! - [`MailSource`]: folders from labels, the first sync and Proton's event stream, lazy
//!   bodies decrypted on demand, attachments, and message actions.
//! - [`MailSubmission`]: send through Proton's encrypted package API; Proton keeps the Sent
//!   copy.
//!
//! The transport is `hyperbox_net::Http`: rustls and HTTPS only, redirects only on the same
//! origin, a body-size limit, a rate limiter, and no URL, id or token in an error's text.
//! Sessions are kept in the account's keyring (`SecretKind::ProtonSession`), never on disk.
//! The client identifies itself honestly with `x-pm-appversion: Other`.

mod actions;
mod api;
mod auth;
mod body;
mod calendar;
mod crypto;
mod error;
mod folders;
mod hv;
mod labels;
mod model;
mod raw;
mod send;
mod sync;

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use hyperbox_auth::Secrets;
use hyperbox_core::contract::model::{AccountId, Flags};
use hyperbox_core::contract::source::{
    Action, Applied, Change, Changes, DeltaKind, MailCapabilities, MailSource, MailSubmission,
    Priority, Progress, PushKind, RemoteFolder, SentCopy, SyncCursor,
};
use hyperbox_core::contract::{BoxFuture, Error, Result};
use hyperbox_net::Lane;

pub use api::DEFAULT_BASE_URL;
pub use auth::{ProtonClient, ProtonSecret, ProtonSignIn, sign_in, sign_in_at};
pub use calendar::ProtonCalendar;
pub use hv::{HumanVerification, HvSolution, HvSolver};
pub use labels::ids;

use auth::ProtonAccount;

/// How long the last decrypted message is kept, so its attachments cost no second decrypt.
const KEEP: Duration = Duration::from_secs(60);

/// One Proton Mail account.
pub struct ProtonMail {
    client: Arc<ProtonClient>,
    window: Option<u32>,
    last: Mutex<Option<Kept>>,
}

/// The last decrypted message: its remote id, when it was read, and its bytes.
type Kept = (String, Instant, Arc<Vec<u8>>);

impl ProtonMail {
    pub fn new(secrets: Arc<dyn Secrets>, account: AccountId) -> Self {
        Self::with_client(Arc::new(ProtonClient::new(secrets, account)))
    }

    /// A mail source on a shared Proton session (the account's calendar uses the same one).
    pub fn with_client(client: Arc<ProtonClient>) -> Self {
        Self {
            client,
            window: None,
            last: Mutex::new(None),
        }
    }

    /// For a test fake: every request goes to `origin`, also over plain HTTP.
    #[cfg(any(test, feature = "fake"))]
    pub fn routed(secrets: Arc<dyn Secrets>, account: AccountId, origin: &str) -> Result<Self> {
        Ok(Self::with_client(Arc::new(ProtonClient::routed(
            secrets, account, origin,
        )?)))
    }

    /// A first sync brings only the mail of the last `days` days (at least 1); older mail
    /// comes page by page from [`MailSource::older`].
    pub fn with_window(self, days: u32) -> Self {
        Self {
            window: Some(days.max(1)),
            ..self
        }
    }

    async fn client(&self) -> Result<Arc<ProtonAccount>> {
        self.client.account().await
    }

    /// The addresses of this Proton account, in sending order.
    pub async fn addresses(&self) -> Result<Vec<String>> {
        Ok(self.client().await?.addresses.clone())
    }

    fn cached(&self, remote_id: &str) -> Option<Arc<Vec<u8>>> {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        match last.as_ref() {
            Some((id, at, raw)) if at.elapsed() < KEEP && id == remote_id => Some(Arc::clone(raw)),
            Some((_, at, _)) if at.elapsed() >= KEEP => {
                *last = None;
                None
            }
            _ => None,
        }
    }

    fn keep(&self, remote_id: &str, raw: Arc<Vec<u8>>) {
        *self.last.lock().unwrap_or_else(PoisonError::into_inner) =
            Some((remote_id.to_owned(), Instant::now(), raw));
    }

    async fn raw(&self, remote_id: &str, lane: Lane) -> Result<Arc<Vec<u8>>> {
        if let Some(raw) = self.cached(remote_id) {
            return Ok(raw);
        }
        let client = self.client().await?;
        let raw = Arc::new(body::raw_message(&client, remote_id, lane).await?);
        self.keep(remote_id, Arc::clone(&raw));
        Ok(raw)
    }
}

impl MailSource for ProtonMail {
    fn connect(&self) -> BoxFuture<'_, Result<MailCapabilities>> {
        Box::pin(async move {
            self.client().await?;
            Ok(MailCapabilities {
                moves: true,
                object_ids: true,
                delta: DeltaKind::History,
                // Proton's events are polled, not a stream Hyperbox can hold open.
                push: PushKind::None,
                server_search: false,
                draft_mirror: false,
                body_on_demand: true,
            })
        })
    }

    fn folders(&self) -> BoxFuture<'_, Result<Vec<RemoteFolder>>> {
        Box::pin(async move {
            let client = self.client().await?;
            folders::list(&client.api).await
        })
    }

    fn sync<'a>(
        &'a self,
        since: Option<&'a SyncCursor>,
        limit: usize,
    ) -> BoxFuture<'a, Result<Changes>> {
        Box::pin(async move {
            let client = self.client().await?;
            sync::sync(&client, self.window, since, limit).await
        })
    }

    fn folder_page<'a>(
        &'a self,
        folder: &'a str,
        from: Option<&'a SyncCursor>,
        limit: usize,
    ) -> BoxFuture<'a, Result<Changes>> {
        Box::pin(async move {
            let client = self.client().await?;
            sync::folder_page(&client, folder, from, limit).await
        })
    }

    fn recheck_members<'a>(&'a self, ids: &'a [String]) -> BoxFuture<'a, Result<Vec<Change>>> {
        Box::pin(async move {
            let client = self.client().await?;
            sync::recheck(&client, ids).await
        })
    }

    fn older<'a>(
        &'a self,
        from: Option<&'a SyncCursor>,
        limit: usize,
    ) -> BoxFuture<'a, Result<Changes>> {
        Box::pin(async move {
            let client = self.client().await?;
            sync::older(&client, self.window, from, limit).await
        })
    }

    fn sync_total(&self) -> BoxFuture<'_, Result<Option<u64>>> {
        Box::pin(async move {
            let client = self.client().await?;
            sync::total(&client, self.window).await
        })
    }

    fn sync_window(&self) -> Option<u32> {
        self.window
    }

    fn body<'a>(&'a self, remote_id: &'a str) -> BoxFuture<'a, Result<Vec<u8>>> {
        Box::pin(async move {
            let raw = self.raw(remote_id, Lane::Now).await?;
            Ok(raw.as_ref().clone())
        })
    }

    fn prefetch_body<'a>(&'a self, remote_id: &'a str) -> BoxFuture<'a, Result<Vec<u8>>> {
        Box::pin(async move {
            let raw = self.raw(remote_id, Lane::Sync).await?;
            Ok(raw.as_ref().clone())
        })
    }

    fn attachment<'a>(
        &'a self,
        remote_id: &'a str,
        part: &'a str,
    ) -> BoxFuture<'a, Result<Vec<u8>>> {
        Box::pin(async move {
            let raw = self.raw(remote_id, Lane::Now).await?;
            hyperbox_mime::part(&raw, part)
                .ok_or_else(|| Error::NotFound(format!("the message has no part {part}")))
        })
    }

    fn fetch_attachment<'a>(
        &'a self,
        remote_id: &'a str,
        part: &'a str,
        priority: Priority,
        progress: &'a Progress,
    ) -> BoxFuture<'a, Result<Option<Vec<u8>>>> {
        let lane = match priority {
            Priority::Now => Lane::Now,
            Priority::Background => Lane::Background,
        };
        Box::pin(async move {
            let raw = self.raw(remote_id, lane).await?;
            let bytes = hyperbox_mime::part(&raw, part)
                .ok_or_else(|| Error::NotFound(format!("the message has no part {part}")))?;
            let n = bytes.len() as u64;
            progress(n, n);
            Ok(Some(bytes))
        })
    }

    fn apply<'a>(&'a self, action: &'a Action) -> BoxFuture<'a, Result<Applied>> {
        Box::pin(async move {
            let client = self.client().await?;
            actions::apply(&client, action).await
        })
    }

    fn append<'a>(
        &'a self,
        _folder: &'a str,
        _raw: &'a [u8],
        _flags: Flags,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(std::future::ready(Err(Error::Rejected(
            "Proton keeps the Sent copy of mail it sends.".into(),
        ))))
    }
}

impl MailSubmission for ProtonMail {
    fn send<'a>(
        &'a self,
        raw: &'a [u8],
        thread: Option<&'a str>,
    ) -> BoxFuture<'a, Result<SentCopy>> {
        Box::pin(async move {
            let client = self.client().await?;
            send::send(&client, raw, thread).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::keys::{AddressKeys, StoredKey};
    use hyperbox_auth::{MemorySecrets, SecretKind, Secrets};
    use hyperbox_core::contract::calendar::CalendarSource;
    use hyperbox_core::contract::source::MailSource;
    use proton_crypto::crypto::{
        DataEncoding, KeyGenerator, KeyGeneratorAlgorithm, KeyGeneratorSync, PGPProviderSync,
    };
    use secrecy::SecretString;
    use serde_json::json;
    use wiremock::matchers::{body_json, header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn key<P: PGPProviderSync>(provider: &P, email: &str, pass: &str) -> String {
        let key = provider
            .new_key_generator()
            .with_user_id("Test", email)
            .with_algorithm(KeyGeneratorAlgorithm::ECC)
            .generate()
            .unwrap();
        String::from_utf8(
            provider
                .private_key_export(&key, pass, DataEncoding::Armor)
                .unwrap()
                .as_ref()
                .to_vec(),
        )
        .unwrap()
    }

    fn address_keys<P: PGPProviderSync>(provider: &P, email: &str, pass: &str) -> AddressKeys {
        let armored = key(provider, email, pass);
        AddressKeys {
            address_id: "addr1".into(),
            email: email.into(),
            keys: vec![StoredKey {
                armored,
                passphrase: SecretString::from(pass.to_string()),
            }],
        }
    }

    #[tokio::test]
    async fn mail_and_calendar_share_one_proton_session_refresh() {
        let server = MockServer::start().await;
        let provider = crate::crypto::provider();
        let skp = "skp-pass";
        let user_priv = key(&provider, "me@example.com", skp);
        let addr = address_keys(&provider, "me@example.com", skp);
        Mock::given(method("GET"))
            .and(path("/core/v4/users"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "Code": 1000,
                "User": { "Keys": [{ "ID": "uk1", "PrivateKey": user_priv, "Active": 1 }] }
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/core/v4/addresses"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "Code": 1000,
                "Addresses": [{
                    "ID": "addr1", "Email": "me@example.com", "Order": 1,
                    "Keys": [{ "ID": "ak1", "PrivateKey": addr.keys[0].armored, "Active": 1 }]
                }]
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/core/v4/labels"))
            .and(header("authorization", "Bearer old-access"))
            .respond_with(ResponseTemplate::new(401).set_body_json(json!({ "Code": 401 })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/core/v4/labels"))
            .and(header("authorization", "Bearer new-access"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "Code": 1000,
                "Labels": [{ "ID": "0", "Name": "Inbox", "Type": 4 }]
            })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/auth/v4/refresh"))
            .and(body_json(json!({
                "UID": "uid",
                "RefreshToken": "old-refresh",
                "ResponseType": "token",
                "GrantType": "refresh_token",
                "RedirectURI": "https://protonmail.ch",
                "State": "0"
            })))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "Code": 1000,
                "AccessToken": "new-access",
                "RefreshToken": "new-refresh"
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/calendar/v1"))
            .and(header("authorization", "Bearer old-access"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "Code": 1000, "Calendars": []
            })))
            .up_to_n_times(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/calendar/v1"))
            .and(header("authorization", "Bearer new-access"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "Code": 1000, "Calendars": []
            })))
            .mount(&server)
            .await;

        let secrets: Arc<dyn Secrets> = Arc::new(MemorySecrets::new());
        let secret = ProtonSecret::new(
            DEFAULT_BASE_URL,
            "uid".into(),
            "old-access".into(),
            "old-refresh".into(),
            skp.into(),
        );
        secrets
            .store(
                AccountId(1),
                SecretKind::ProtonSession,
                &serde_json::to_string(&secret).unwrap(),
            )
            .await
            .unwrap();
        let client = Arc::new(
            ProtonClient::routed(Arc::clone(&secrets), AccountId(1), &server.uri()).unwrap(),
        );
        let mail = ProtonMail::with_client(Arc::clone(&client));
        let calendar = ProtonCalendar::with_client(client);

        // Both sources start on the old tokens before the refresh.
        assert_eq!(
            mail.addresses().await.unwrap(),
            ["me@example.com".to_string()]
        );
        assert!(calendar.calendars().await.unwrap().is_empty());

        // Mail refreshes the rotated tokens once; calendar then uses the new access token.
        assert_eq!(mail.folders().await.unwrap().len(), 1);
        assert!(calendar.calendars().await.unwrap().is_empty());

        let requests = server.received_requests().await.unwrap();
        let refreshes = requests
            .iter()
            .filter(|r| r.url.path() == "/auth/v4/refresh")
            .count();
        assert_eq!(refreshes, 1, "one refresh for the shared session");
        let calendar_auth: Vec<String> = requests
            .iter()
            .filter(|r| r.url.path() == "/calendar/v1")
            .map(|r| {
                r.headers
                    .get("authorization")
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .to_owned()
            })
            .collect();
        assert_eq!(
            calendar_auth,
            ["Bearer old-access", "Bearer new-access"],
            "calendar follows the shared refresh"
        );
    }
}
