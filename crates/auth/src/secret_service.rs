//! The Secret Service keyring on Linux ([`SecretService`]): GNOME Keyring, KWallet or KeePassXC on
//! the host, or the Secret portal's file keyring inside a Flatpak.

use std::collections::HashMap;

use hyperbox_core::contract::model::AccountId;
use hyperbox_core::contract::{BoxFuture, Error, Result};

use crate::secrets::{SecretKind, Secrets};

/// The desktop keyring through `oo7`: the Secret Service on the host (GNOME Keyring, KWallet),
/// or the Secret portal's file keyring inside a Flatpak. Each secret is an item in the default
/// collection with the attributes `xdg:schema=org.hyperbox.Account`, `application=hyperbox` (or
/// `hyperbox-<profile>` in a dev profile),
/// `account=<id>` and `kind=<kind>`.
pub struct SecretService {
    keyring: oo7::Keyring,
}

impl SecretService {
    /// Connects over D-Bus. No keyring service is [`Error::Storage`].
    pub async fn connect() -> Result<Self> {
        let keyring = oo7::Keyring::new().await.map_err(keyring_error)?;
        Ok(Self { keyring })
    }

    /// Checks that the keyring can take a secret now: a keyring service runs and its default
    /// collection is unlocked (the keyring may ask the person to unlock it). No service, or a
    /// refused unlock, is [`Error::Storage`].
    pub async fn ready(&self) -> Result<()> {
        self.keyring.unlock().await.map_err(keyring_error)
    }

    async fn store_secret(&self, account: AccountId, kind: SecretKind, secret: &str) -> Result<()> {
        self.keyring.unlock().await.map_err(keyring_error)?;
        let label = format!("{} account {}: {}", NAMES.label, account.0, kind.name());
        self.keyring
            .create_item(
                &label,
                &NAMES.attributes(account, kind),
                oo7::Secret::text(secret),
                true,
            )
            .await
            .map_err(keyring_error)
    }

    async fn load_secret(&self, account: AccountId, kind: SecretKind) -> Result<Option<String>> {
        self.keyring.unlock().await.map_err(keyring_error)?;
        let items = self
            .keyring
            .search_items(&NAMES.attributes(account, kind))
            .await
            .map_err(keyring_error)?;
        let Some(item) = items.first() else {
            return Ok(None);
        };
        // KeePassXC can lock individual items even when their collection is unlocked.
        let locked = item.is_locked().await.map_err(keyring_error)?;
        let secret = read_item(locked, item.unlock(), item.secret()).await?;
        String::from_utf8(secret.as_bytes().to_vec())
            .map(Some)
            .map_err(|_| Error::Storage(format!("the {} in the keyring is not text", kind.name())))
    }

    async fn delete_secret(&self, account: AccountId, kind: SecretKind) -> Result<()> {
        // A locked collection hides its items from the search, and the delete would do nothing.
        self.keyring.unlock().await.map_err(keyring_error)?;
        self.keyring
            .delete(&NAMES.attributes(account, kind))
            .await
            .map_err(keyring_error)
    }
}

impl Secrets for SecretService {
    fn store<'a>(
        &'a self,
        account: AccountId,
        kind: SecretKind,
        secret: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.store_secret(account, kind, secret))
    }

    fn load(&self, account: AccountId, kind: SecretKind) -> BoxFuture<'_, Result<Option<String>>> {
        Box::pin(self.load_secret(account, kind))
    }

    fn delete(&self, account: AccountId, kind: SecretKind) -> BoxFuture<'_, Result<()>> {
        Box::pin(self.delete_secret(account, kind))
    }
}

/// The names of a keyring item. Never change one: stored secrets use them.
struct Names {
    /// The `xdg:schema`: keyring tools group and name items by it.
    schema: &'static str,
    application: &'static str,
    /// The item label starts with it.
    label: &'static str,
}

/// The names of Hyperbox items. A dev profile (`hyperbox_core::profile`) has its own
/// `application` and label, so it never reads or changes the release app's secrets.
const NAMES: Names = Names {
    schema: "org.hyperbox.Account",
    application: hyperbox_core::profile::SLUG,
    label: hyperbox_core::profile::FOLDER,
};

impl Names {
    /// The keyring item attributes of a secret.
    fn attributes(&self, account: AccountId, kind: SecretKind) -> HashMap<&'static str, String> {
        HashMap::from([
            ("xdg:schema", self.schema.to_owned()),
            ("application", self.application.to_owned()),
            ("account", account.0.to_string()),
            ("kind", kind.name().to_owned()),
        ])
    }
}

/// A refused or closed prompt is a storage error, not a missing credential.
/// Do not poll the read until the client has permission.
async fn read_item(
    locked: bool,
    unlock: impl Future<Output = oo7::Result<()>>,
    read: impl Future<Output = oo7::Result<oo7::Secret>>,
) -> Result<oo7::Secret> {
    if locked {
        unlock.await.map_err(keyring_error)?;
    }
    read.await.map_err(keyring_error)
}

fn keyring_error(e: oo7::Error) -> Error {
    Error::Storage(format!("the keyring failed: {e}"))
}

#[cfg(test)]
mod tests {
    use hyperbox_core::contract::model::GrantId;

    use super::*;

    #[tokio::test]
    async fn a_locked_item_is_read_only_after_approval() {
        let approved = std::cell::Cell::new(false);
        let unlock = async {
            approved.set(true);
            Ok(())
        };
        let read = async {
            assert!(approved.get());
            Ok(oo7::Secret::text("test password"))
        };
        let secret = read_item(true, unlock, read).await.unwrap();
        assert_eq!(secret.as_bytes(), b"test password");
    }

    #[tokio::test]
    async fn refusing_or_closing_the_prompt_stops_the_read() {
        // KeePassXC reports both actions as a dismissed Secret Service prompt.
        let unlock = async { Err(oo7::dbus::Error::Dismissed.into()) };
        let read = async { panic!("must not request a secret after dismissal") };
        assert!(matches!(
            read_item(true, unlock, read).await,
            Err(Error::Storage(_))
        ));
    }

    #[tokio::test]
    async fn an_unlocked_item_needs_no_prompt() {
        let unlock = async { panic!("already authorized") };
        let read = async { Ok(oo7::Secret::text("test password")) };
        let secret = read_item(false, unlock, read).await.unwrap();
        assert_eq!(secret.as_bytes(), b"test password");
    }

    #[test]
    fn attributes_name_the_app_the_account_and_the_kind() {
        let attrs = NAMES.attributes(AccountId(7), SecretKind::Password);
        assert_eq!(attrs.len(), 4);
        assert_eq!(attrs["xdg:schema"], "org.hyperbox.Account");
        assert_eq!(attrs["application"], hyperbox_core::profile::SLUG);
        assert_eq!(attrs["account"], "7");
        assert_eq!(attrs["kind"], "password");
        assert_eq!(
            NAMES.attributes(AccountId(7), SecretKind::RefreshToken)["kind"],
            "refresh-token"
        );
    }

    /// Contract v13 names the OAuth secrets by `GrantId`; the keyring names stay the old ones,
    /// so every Account finds its secrets after the upgrade.
    #[test]
    fn each_grant_opens_the_secret_it_had_before() {
        let kind = |grant| NAMES.attributes(AccountId(7), SecretKind::from(grant))["kind"].clone();
        assert_eq!(kind(GrantId::Mail), "refresh-token");
        assert_eq!(kind(GrantId::CalendarRead), "calendar-refresh-token");
        assert_eq!(kind(GrantId::CalendarWrite), "calendar-write-refresh-token");
        assert_eq!(
            NAMES.attributes(AccountId(7), SecretKind::CalendarPassword)["kind"],
            "calendar-password"
        );
    }
}
