//! Account secrets in the macOS Keychain ([`Keychain`]): one generic password item for each
//! secret, with the service [`hyperbox_core::profile::APP_ID`] (a dev profile has its own, so it
//! never reads the release app's secrets) and the account `<account id>/<kind>`. Keychain Access
//! shows them under the app ID. The Security framework may ask the person to allow the access;
//! every call runs off the async runtime's threads.

use hyperbox_core::contract::model::AccountId;
use hyperbox_core::contract::{BoxFuture, Error, Result};
use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};

use crate::secrets::{SecretKind, Secrets};

/// The service of every item: the app ID of this profile.
const SERVICE: &str = hyperbox_core::profile::APP_ID;
/// The Security framework's "item not found".
const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;

pub struct Keychain;

impl Keychain {
    /// The Keychain is part of macOS: connecting cannot fail.
    pub async fn connect() -> Result<Self> {
        Ok(Self)
    }

    /// The login keychain unlocks with the session; nothing to check.
    pub async fn ready(&self) -> Result<()> {
        Ok(())
    }
}

/// The account name of a secret's item. Never change it: stored secrets use it.
fn account_name(account: AccountId, kind: SecretKind) -> String {
    format!("{}/{}", account.0, kind.name())
}

fn keychain_error(what: &str, e: security_framework::base::Error) -> Error {
    Error::Storage(format!("the Keychain could not {what}: {e}"))
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| Error::Storage(format!("the Keychain call did not finish: {e}")))?
}

impl Secrets for Keychain {
    fn store<'a>(
        &'a self,
        account: AccountId,
        kind: SecretKind,
        secret: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        let name = account_name(account, kind);
        let secret = secret.to_owned();
        Box::pin(blocking(move || {
            set_generic_password(SERVICE, &name, secret.as_bytes())
                .map_err(|e| keychain_error("save the secret", e))
        }))
    }

    fn load(&self, account: AccountId, kind: SecretKind) -> BoxFuture<'_, Result<Option<String>>> {
        let name = account_name(account, kind);
        Box::pin(blocking(move || {
            match get_generic_password(SERVICE, &name) {
                Ok(bytes) => String::from_utf8(bytes).map(Some).map_err(|_| {
                    Error::Storage(format!("the {} in the Keychain is not text", kind.name()))
                }),
                Err(e) if e.code() == ERR_SEC_ITEM_NOT_FOUND => Ok(None),
                Err(e) => Err(keychain_error("read the secret", e)),
            }
        }))
    }

    fn delete(&self, account: AccountId, kind: SecretKind) -> BoxFuture<'_, Result<()>> {
        let name = account_name(account, kind);
        Box::pin(blocking(move || {
            match delete_generic_password(SERVICE, &name) {
                Ok(()) => Ok(()),
                Err(e) if e.code() == ERR_SEC_ITEM_NOT_FOUND => Ok(()),
                Err(e) => Err(keychain_error("remove the secret", e)),
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A round trip through the login keychain of this Mac, under the dev profile's app ID.
    /// Ignored: it writes to the person's keychain. Run it once by hand on a Mac:
    /// `cargo test -p hyperbox-auth keychain -- --ignored`.
    #[test]
    #[ignore]
    fn a_secret_goes_in_and_comes_out_of_the_keychain() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let keychain = Keychain::connect().await.unwrap();
            let account = AccountId(999_999);
            let load = || keychain.load(account, SecretKind::Password);
            keychain
                .delete(account, SecretKind::Password)
                .await
                .unwrap();
            assert_eq!(load().await.unwrap(), None);
            keychain
                .store(account, SecretKind::Password, "not-a-real-password")
                .await
                .unwrap();
            keychain
                .store(account, SecretKind::Password, "replaced")
                .await
                .unwrap();
            assert_eq!(load().await.unwrap(), Some("replaced".into()));
            keychain
                .delete(account, SecretKind::Password)
                .await
                .unwrap();
            keychain
                .delete(account, SecretKind::Password)
                .await
                .unwrap();
            assert_eq!(load().await.unwrap(), None);
        });
    }

    #[test]
    fn the_item_names_the_account_and_the_kind() {
        assert_eq!(
            account_name(AccountId(7), SecretKind::Password),
            "7/password"
        );
        assert_eq!(
            account_name(AccountId(7), SecretKind::RefreshToken),
            "7/refresh-token"
        );
        assert_eq!(SERVICE, hyperbox_core::profile::APP_ID);
    }
}
