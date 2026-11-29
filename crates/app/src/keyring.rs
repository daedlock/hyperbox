//! The system keyring, connected on first use. Hyperbox starts without one (likely on a tiling
//! desktop with no GNOME Keyring); a saved Account then cannot sign in, and adding one shows
//! the "no keyring" state (journey spec F12). Each use tries to connect again until it works.
//! The first connection moves the secrets that Hushbox saved before the rename to Hyperbox
//! (2026-11-28) to the new names, before any secret is read or written.

use hyperbox_auth::{SecretKind, SecretService, Secrets};
use hyperbox_core::contract::model::AccountId;
use hyperbox_core::contract::{BoxFuture, Result};
use tokio::sync::OnceCell;

#[derive(Default)]
pub struct Keyring {
    service: OnceCell<SecretService>,
}

impl Keyring {
    async fn service(&self) -> Result<&SecretService> {
        self.service
            .get_or_try_init(|| async {
                let service = SecretService::connect().await?;
                // A failed move loses nothing: the secrets are still read under the old names,
                // and the next start tries again.
                match service.move_legacy().await {
                    Ok(0) => {}
                    Ok(n) => eprintln!("hyperbox: moved {n} secrets from the Hushbox name"),
                    Err(e) => eprintln!(
                        "hyperbox: the keyring secrets keep the Hushbox name until the next start: {e}"
                    ),
                }
                Ok(service)
            })
            .await
    }

    /// A keyring runs and is unlocked (it may ask the person to unlock it).
    pub async fn ready(&self) -> Result<()> {
        self.service().await?.ready().await
    }
}

impl Secrets for Keyring {
    fn store<'a>(
        &'a self,
        account: AccountId,
        kind: SecretKind,
        secret: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move { self.service().await?.store(account, kind, secret).await })
    }

    fn load(&self, account: AccountId, kind: SecretKind) -> BoxFuture<'_, Result<Option<String>>> {
        Box::pin(async move { self.service().await?.load(account, kind).await })
    }

    fn delete(&self, account: AccountId, kind: SecretKind) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { self.service().await?.delete(account, kind).await })
    }
}
