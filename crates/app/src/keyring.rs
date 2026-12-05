//! The system keyring (the Secret Service on Linux, the Keychain on macOS), connected on first
//! use. Hyperbox starts without one (likely on a tiling desktop with no GNOME Keyring); a saved
//! Account then cannot sign in, and adding one shows the "no keyring" state (journey spec F12).
//! Each use tries to connect again until it works.

use hyperbox_auth::{SecretKind, Secrets, SystemSecrets};
use hyperbox_core::contract::model::AccountId;
use hyperbox_core::contract::{BoxFuture, Result};
use tokio::sync::OnceCell;

#[derive(Default)]
pub struct Keyring {
    service: OnceCell<SystemSecrets>,
}

impl Keyring {
    async fn service(&self) -> Result<&SystemSecrets> {
        self.service.get_or_try_init(SystemSecrets::connect).await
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
