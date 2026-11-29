//! Where Account secrets live: the [`Secrets`] trait, the Secret Service keyring
//! ([`SecretService`]) and an in-memory store for tests ([`MemorySecrets`]).

use std::collections::HashMap;
use std::sync::Mutex;

use hyperbox_core::contract::model::{AccountId, GrantId};
use hyperbox_core::contract::{BoxFuture, Error, Result};

/// What a secret is for. An Account has at most one secret of each kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SecretKind {
    /// The Google OAuth refresh token of a Gmail Account.
    RefreshToken,
    /// The Google refresh token for the account’s read-only calendar connection.
    CalendarRefreshToken,
    /// Separate Google grant for saving calendar events.
    CalendarWriteRefreshToken,
    /// The id of the OAuth client that issued [`SecretKind::CalendarRefreshToken`] (not a
    /// secret; it is kept beside the grant, see [`crate::grants`]).
    CalendarRefreshTokenClient,
    /// The id of the OAuth client that issued [`SecretKind::CalendarWriteRefreshToken`].
    CalendarWriteRefreshTokenClient,
    /// The password of an IMAP Account, for IMAP and SMTP.
    Password,
    /// A password for the calendar only (contract v13): an app password scoped to one service.
    CalendarPassword,
    /// The booking service's API key (product/journeys/booking.md). It belongs to the install,
    /// not to an Account: the app keeps it under [`BOOKING_ACCOUNT`].
    BookingKey,
}

/// The id the booking key is kept under: no Account has it (store ids start at 1).
pub const BOOKING_ACCOUNT: AccountId = AccountId(0);

impl From<GrantId> for SecretKind {
    fn from(grant: GrantId) -> Self {
        match grant {
            GrantId::Mail => SecretKind::RefreshToken,
            GrantId::CalendarRead => SecretKind::CalendarRefreshToken,
            GrantId::CalendarWrite => SecretKind::CalendarWriteRefreshToken,
        }
    }
}

impl SecretKind {
    /// The name in the keyring's attributes. Never change one: stored secrets use it.
    pub(crate) fn name(self) -> &'static str {
        match self {
            SecretKind::RefreshToken => "refresh-token",
            SecretKind::CalendarRefreshToken => "calendar-refresh-token",
            SecretKind::CalendarWriteRefreshToken => "calendar-write-refresh-token",
            SecretKind::CalendarRefreshTokenClient => "calendar-refresh-token-client",
            SecretKind::CalendarWriteRefreshTokenClient => "calendar-write-refresh-token-client",
            SecretKind::Password => "password",
            SecretKind::CalendarPassword => "calendar-password",
            SecretKind::BookingKey => "booking-api-key",
        }
    }
}

/// Account secrets, found by Account and kind. Failures are [`Error::Storage`].
pub trait Secrets: Send + Sync {
    /// Saves `secret`, in place of the one this Account has of this kind.
    fn store<'a>(
        &'a self,
        account: AccountId,
        kind: SecretKind,
        secret: &'a str,
    ) -> BoxFuture<'a, Result<()>>;

    /// `None` when there is none.
    fn load(&self, account: AccountId, kind: SecretKind) -> BoxFuture<'_, Result<Option<String>>>;

    /// Removes it. Removing a secret that is not there is not an error.
    fn delete(&self, account: AccountId, kind: SecretKind) -> BoxFuture<'_, Result<()>>;
}

/// Secrets in memory, for tests and for code that must not touch the keyring.
#[derive(Default)]
pub struct MemorySecrets {
    secrets: Mutex<HashMap<(AccountId, SecretKind), String>>,
}

impl MemorySecrets {
    pub fn new() -> Self {
        Self::default()
    }

    fn with<T>(
        &self,
        f: impl FnOnce(&mut HashMap<(AccountId, SecretKind), String>) -> T,
    ) -> Result<T> {
        let mut secrets = self
            .secrets
            .lock()
            .map_err(|_| Error::Storage("the in-memory secrets are poisoned".into()))?;
        Ok(f(&mut secrets))
    }
}

impl Secrets for MemorySecrets {
    fn store<'a>(
        &'a self,
        account: AccountId,
        kind: SecretKind,
        secret: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        let result = self.with(|s| {
            s.insert((account, kind), secret.to_owned());
        });
        Box::pin(std::future::ready(result))
    }

    fn load(&self, account: AccountId, kind: SecretKind) -> BoxFuture<'_, Result<Option<String>>> {
        let result = self.with(|s| s.get(&(account, kind)).cloned());
        Box::pin(std::future::ready(result))
    }

    fn delete(&self, account: AccountId, kind: SecretKind) -> BoxFuture<'_, Result<()>> {
        let result = self.with(|s| {
            s.remove(&(account, kind));
        });
        Box::pin(std::future::ready(result))
    }
}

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
        let secret = item.secret().await.map_err(keyring_error)?;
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

fn keyring_error(e: oo7::Error) -> Error {
    Error::Storage(format!("the keyring failed: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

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
