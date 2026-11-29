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
    const ALL: [SecretKind; 8] = [
        SecretKind::RefreshToken,
        SecretKind::CalendarRefreshToken,
        SecretKind::CalendarWriteRefreshToken,
        SecretKind::CalendarRefreshTokenClient,
        SecretKind::CalendarWriteRefreshTokenClient,
        SecretKind::Password,
        SecretKind::CalendarPassword,
        SecretKind::BookingKey,
    ];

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
///
/// Hyperbox was named Hushbox until 2026-11-28, and the secrets saved before then carry the old
/// names ([`LEGACY`]). [`SecretService::move_legacy`] moves them to the new names; until it has,
/// a secret that is not under the new names is read under the old ones, and a removal removes
/// both.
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

    /// Moves every secret saved under the names before the rename to the current names (see
    /// [`move_secrets`]) and returns how many it copied. On an error the rest stay under the old
    /// names, where they are still read: a later call finishes the move.
    pub async fn move_legacy(&self) -> Result<usize> {
        if !hyperbox_core::profile::RELEASE {
            return Ok(0);
        }
        self.keyring.unlock().await.map_err(keyring_error)?;
        let items = self
            .keyring
            .search_items(&HashMap::from([("application", LEGACY.application)]))
            .await
            .map_err(keyring_error)?;
        let mut found = Vec::new();
        for item in items {
            let attributes = item.attributes().await.map_err(keyring_error)?;
            found.extend(LEGACY.secret_of(&attributes));
        }
        move_secrets(&found, &self.named(&LEGACY), &self.named(&NAMES)).await
    }

    fn named(&self, names: &'static Names) -> Named<'_> {
        Named {
            keyring: &self.keyring,
            names,
        }
    }
}

impl Secrets for SecretService {
    fn store<'a>(
        &'a self,
        account: AccountId,
        kind: SecretKind,
        secret: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move { self.named(&NAMES).store_secret(account, kind, secret).await })
    }

    fn load(&self, account: AccountId, kind: SecretKind) -> BoxFuture<'_, Result<Option<String>>> {
        Box::pin(async move {
            if !hyperbox_core::profile::RELEASE {
                return self.named(&NAMES).load_secret(account, kind).await;
            }
            load_renamed(&self.named(&NAMES), &self.named(&LEGACY), account, kind).await
        })
    }

    fn delete(&self, account: AccountId, kind: SecretKind) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            if !hyperbox_core::profile::RELEASE {
                return self.named(&NAMES).delete_secret(account, kind).await;
            }
            delete_renamed(&self.named(&NAMES), &self.named(&LEGACY), account, kind).await
        })
    }
}

/// The secret under the current names, else under the old ones.
async fn load_renamed(
    current: &dyn Secrets,
    legacy: &dyn Secrets,
    account: AccountId,
    kind: SecretKind,
) -> Result<Option<String>> {
    match current.load(account, kind).await? {
        Some(secret) => Ok(Some(secret)),
        None => legacy.load(account, kind).await,
    }
}

/// Removes the secret under both names, so an old copy never comes back after a removal.
async fn delete_renamed(
    current: &dyn Secrets,
    legacy: &dyn Secrets,
    account: AccountId,
    kind: SecretKind,
) -> Result<()> {
    current.delete(account, kind).await?;
    legacy.delete(account, kind).await
}

/// Moves each secret in `found` from `old` to `new` and returns how many it copied. A secret is
/// copied and read back before the old one is removed, so a cut at any point loses nothing: the
/// next run finishes the move. A secret that `new` has already stays as it is: it was saved after
/// the rename, so it is the newer one, and only the old copy goes. Stops at the first error.
async fn move_secrets(
    found: &[(AccountId, SecretKind)],
    old: &dyn Secrets,
    new: &dyn Secrets,
) -> Result<usize> {
    let mut copied = 0;
    for &(account, kind) in found {
        let Some(secret) = old.load(account, kind).await? else {
            continue;
        };
        if new.load(account, kind).await?.is_none() {
            new.store(account, kind, &secret).await?;
            if new.load(account, kind).await?.as_deref() != Some(secret.as_str()) {
                return Err(Error::Storage(format!(
                    "the {} of account {} did not read back under the new name",
                    kind.name(),
                    account.0
                )));
            }
            copied += 1;
        }
        old.delete(account, kind).await?;
    }
    Ok(copied)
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

/// The names before the rename from Hushbox (2026-11-28). Only the release app reads them: a dev
/// profile's account ids are not the ones those secrets belong to.
const LEGACY: Names = Names {
    schema: "org.hushbox.Account",
    application: "hushbox",
    label: "Hushbox",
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

    /// The secret an item with these `attributes` holds, when they are these names'.
    fn secret_of(&self, attributes: &HashMap<String, String>) -> Option<(AccountId, SecretKind)> {
        let has = |key: &str, value: &str| attributes.get(key).is_some_and(|v| v == value);
        if !has("xdg:schema", self.schema) || !has("application", self.application) {
            return None;
        }
        let account = attributes.get("account")?.parse().ok().map(AccountId)?;
        let kind = SecretKind::ALL
            .into_iter()
            .find(|k| attributes.get("kind").is_some_and(|v| v == k.name()))?;
        Some((account, kind))
    }
}

/// The keyring under one set of [`Names`].
struct Named<'a> {
    keyring: &'a oo7::Keyring,
    names: &'static Names,
}

impl Named<'_> {
    async fn store_secret(&self, account: AccountId, kind: SecretKind, secret: &str) -> Result<()> {
        self.keyring.unlock().await.map_err(keyring_error)?;
        let label = format!(
            "{} account {}: {}",
            self.names.label,
            account.0,
            kind.name()
        );
        self.keyring
            .create_item(
                &label,
                &self.names.attributes(account, kind),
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
            .search_items(&self.names.attributes(account, kind))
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
            .delete(&self.names.attributes(account, kind))
            .await
            .map_err(keyring_error)
    }
}

impl Secrets for Named<'_> {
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

fn keyring_error(e: oo7::Error) -> Error {
    Error::Storage(format!("the keyring failed: {e}"))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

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

    /// The items that Hushbox saved before the rename: only the old names' items are found.
    #[test]
    fn finds_the_secrets_of_the_old_names() {
        let item = |names: &Names, account: &str, kind: &str| {
            let mut attributes: HashMap<String, String> = names
                .attributes(AccountId(0), SecretKind::Password)
                .into_iter()
                .map(|(k, v)| (k.to_owned(), v))
                .collect();
            attributes.insert("account".into(), account.into());
            attributes.insert("kind".into(), kind.into());
            attributes
        };
        assert_eq!(
            LEGACY.secret_of(&item(&LEGACY, "7", "refresh-token")),
            Some((AccountId(7), SecretKind::RefreshToken))
        );
        assert_eq!(
            LEGACY.secret_of(&item(&LEGACY, "0", "booking-api-key")),
            Some((BOOKING_ACCOUNT, SecretKind::BookingKey))
        );
        assert_eq!(LEGACY.secret_of(&item(&NAMES, "7", "password")), None);
        assert_eq!(LEGACY.secret_of(&item(&LEGACY, "x", "password")), None);
        assert_eq!(LEGACY.secret_of(&item(&LEGACY, "7", "pin")), None);
        let mut other_app = item(&LEGACY, "7", "password");
        other_app.insert("xdg:schema".into(), "org.example.Other".into());
        assert_eq!(LEGACY.secret_of(&other_app), None);
    }

    /// Memory secrets that can refuse to save, or forget what they save.
    #[derive(Default)]
    struct Faulty {
        secrets: MemorySecrets,
        refuse: AtomicBool,
        forget: AtomicBool,
    }

    impl Secrets for Faulty {
        fn store<'a>(
            &'a self,
            account: AccountId,
            kind: SecretKind,
            secret: &'a str,
        ) -> BoxFuture<'a, Result<()>> {
            if self.refuse.load(Ordering::SeqCst) {
                return Box::pin(std::future::ready(Err(Error::Storage("locked".into()))));
            }
            if self.forget.load(Ordering::SeqCst) {
                return Box::pin(std::future::ready(Ok(())));
            }
            self.secrets.store(account, kind, secret)
        }

        fn load(
            &self,
            account: AccountId,
            kind: SecretKind,
        ) -> BoxFuture<'_, Result<Option<String>>> {
            self.secrets.load(account, kind)
        }

        fn delete(&self, account: AccountId, kind: SecretKind) -> BoxFuture<'_, Result<()>> {
            self.secrets.delete(account, kind)
        }
    }

    const A: (AccountId, SecretKind) = (AccountId(1), SecretKind::RefreshToken);
    const B: (AccountId, SecretKind) = (AccountId(2), SecretKind::Password);

    async fn put(secrets: &dyn Secrets, (account, kind): (AccountId, SecretKind), value: &str) {
        secrets.store(account, kind, value).await.unwrap();
    }

    async fn get(
        secrets: &dyn Secrets,
        (account, kind): (AccountId, SecretKind),
    ) -> Option<String> {
        secrets.load(account, kind).await.unwrap()
    }

    #[tokio::test]
    async fn moves_each_secret_and_then_removes_the_old_one() {
        let (old, new) = (MemorySecrets::new(), MemorySecrets::new());
        put(&old, A, "token-a").await;
        put(&old, B, "password-b").await;
        assert_eq!(move_secrets(&[A, B], &old, &new).await.unwrap(), 2);
        assert_eq!(get(&new, A).await.as_deref(), Some("token-a"));
        assert_eq!(get(&new, B).await.as_deref(), Some("password-b"));
        assert_eq!((get(&old, A).await, get(&old, B).await), (None, None));
        // A second run finds nothing to do.
        assert_eq!(move_secrets(&[A, B], &old, &new).await.unwrap(), 0);
        assert_eq!(get(&new, A).await.as_deref(), Some("token-a"));
    }

    /// Cut after the copy and before the removal: the next run removes the old copy only.
    #[tokio::test]
    async fn a_run_cut_after_the_copy_finishes_next_time() {
        let (old, new) = (MemorySecrets::new(), MemorySecrets::new());
        put(&old, A, "token-a").await;
        put(&new, A, "token-a").await;
        assert_eq!(move_secrets(&[A], &old, &new).await.unwrap(), 0);
        assert_eq!(get(&new, A).await.as_deref(), Some("token-a"));
        assert_eq!(get(&old, A).await, None);
    }

    /// The app saved a new refresh token under the new name while the old one was still there
    /// (the move had failed): the old one never overwrites it.
    #[tokio::test]
    async fn a_secret_saved_after_the_rename_wins() {
        let (old, new) = (MemorySecrets::new(), MemorySecrets::new());
        put(&old, A, "stale-token").await;
        put(&new, A, "fresh-token").await;
        move_secrets(&[A], &old, &new).await.unwrap();
        assert_eq!(get(&new, A).await.as_deref(), Some("fresh-token"));
        assert_eq!(get(&old, A).await, None);
    }

    /// A locked keyring refuses the copy: nothing is removed, and the next run moves it.
    #[tokio::test]
    async fn a_refused_copy_keeps_the_old_secret() {
        let (old, new) = (MemorySecrets::new(), Faulty::default());
        put(&old, A, "token-a").await;
        put(&old, B, "password-b").await;
        new.refuse.store(true, Ordering::SeqCst);
        assert!(move_secrets(&[A, B], &old, &new).await.is_err());
        assert_eq!(get(&old, A).await.as_deref(), Some("token-a"));
        assert_eq!(get(&old, B).await.as_deref(), Some("password-b"));
        new.refuse.store(false, Ordering::SeqCst);
        assert_eq!(move_secrets(&[A, B], &old, &new).await.unwrap(), 2);
        assert_eq!(get(&new, B).await.as_deref(), Some("password-b"));
        assert_eq!(get(&old, B).await, None);
    }

    /// A copy that does not read back is not trusted: the old secret stays.
    #[tokio::test]
    async fn a_copy_that_does_not_read_back_keeps_the_old_secret() {
        let (old, new) = (MemorySecrets::new(), Faulty::default());
        put(&old, A, "token-a").await;
        new.forget.store(true, Ordering::SeqCst);
        assert!(move_secrets(&[A], &old, &new).await.is_err());
        assert_eq!(get(&old, A).await.as_deref(), Some("token-a"));
    }

    /// Until the move, the app reads a secret under the old name; a removal removes both.
    #[tokio::test]
    async fn reads_the_old_name_until_the_move_and_removes_both() {
        let (current, legacy) = (MemorySecrets::new(), MemorySecrets::new());
        put(&legacy, A, "old-token").await;
        let load = |key: (AccountId, SecretKind)| load_renamed(&current, &legacy, key.0, key.1);
        assert_eq!(load(A).await.unwrap().as_deref(), Some("old-token"));
        put(&current, A, "new-token").await;
        assert_eq!(load(A).await.unwrap().as_deref(), Some("new-token"));
        assert_eq!(load(B).await.unwrap(), None);
        delete_renamed(&current, &legacy, A.0, A.1).await.unwrap();
        assert_eq!(
            (get(&current, A).await, get(&legacy, A).await),
            (None, None)
        );
    }
}
