//! The vault of the macOS Keychain (`keychain.rs`): all secrets of one app ID live in one generic
//! password item (`service` = [`hyperbox_core::profile::APP_ID`], `account` = `secrets`), so an
//! update to an unsigned or ad-hoc-signed app asks the person for Keychain access at most once
//! instead of once per account.
//!
//! Each entry in the consolidated JSON map is scoped to the canonicalized profile home folder
//! (`<sha256(home)>/<account id>/<kind>`), so two copies with different `HYPERBOX_HOME` folders
//! never share or overwrite each other's secrets.
//!
//! Existing unscoped entries (`<account id>/<kind>` in the consolidated item) and older per-secret
//! Keychain items (`account` = `<account id>/<kind>`) belong to the default profile home
//! (`~/.hyperbox` or `~/.hyperbox-<profile>`): they are migrated into the default home's scoped
//! keys, read back to verify, and removed only after that verification succeeds. Every
//! [`KeychainStore`] call runs off the async runtime's threads.
//!
//! No Security framework calls here, so the tests run on every Unix (the lock file has Unix
//! permissions).

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::fs::{DirBuilder, File, OpenOptions};
use std::io::ErrorKind;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

use hyperbox_core::contract::model::AccountId;
use hyperbox_core::contract::{BoxFuture, Error, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::{Zeroize, Zeroizing};

use crate::secrets::{SecretKind, Secrets};

/// The service of every item: the app ID of this profile (a dev profile has its own, so it never
/// reads the release app's secrets).
pub(crate) const SERVICE: &str = hyperbox_core::profile::APP_ID;
/// The account name of the single consolidated Keychain item. Legacy per-secret items always
/// contain `/` (`<account id>/<kind>`), so this name never collides with them.
const VAULT_ACCOUNT: &str = "secrets";
/// Schema version of the consolidated Keychain payload.
const VAULT_VERSION: u32 = 1;

/// The unscoped key used by pre-consolidation per-secret Keychain items and earlier consolidated
/// vaults. Never change it: migration reads stored secrets under this name.
fn account_name(account: AccountId, kind: SecretKind) -> String {
    format!("{}/{}", account.0, kind.name())
}

/// True for an unscoped `<account id>/<kind>` key from earlier consolidated vaults. Scoped keys
/// always have three `/`-separated segments (`<home hash>/<account id>/<kind>`).
fn is_unscoped_key(key: &str) -> bool {
    let Some((account, kind)) = key.split_once('/') else {
        return false;
    };
    !account.is_empty()
        && account.bytes().all(|b| b.is_ascii_digit())
        && !kind.is_empty()
        && !kind.contains('/')
}

/// The default home folder of this build when `HYPERBOX_HOME` is unset, matching
/// [`hyperbox_core::profile::home`].
fn default_home_in(user_home: Option<PathBuf>, temp_dir: PathBuf) -> PathBuf {
    user_home
        .filter(|h| h.is_absolute())
        .unwrap_or(temp_dir)
        .join(format!(".{}", hyperbox_core::profile::SLUG))
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => out.push(prefix.as_os_str()),
            Component::RootDir => out.push(Component::RootDir.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(part) => out.push(part),
        }
    }
    out
}

/// Resolves symlinks and normalizes path separators even when the leaf profile folder has not been
/// created yet, so a folder's scope stays identical before and after creation.
fn canonicalize_home(path: &Path) -> PathBuf {
    if let Ok(canon) = std::fs::canonicalize(path) {
        return canon;
    }
    let cleaned = normalize_lexical(path);
    let mut current = cleaned.as_path();
    let mut tail = Vec::new();
    while let Some(name) = current.file_name() {
        if let Ok(canon) = std::fs::canonicalize(current) {
            let mut out = canon;
            for part in tail.into_iter().rev() {
                out.push(part);
            }
            return out;
        }
        tail.push(name.to_os_string());
        let Some(parent) = current.parent() else {
            break;
        };
        current = parent;
    }
    if let Ok(mut out) = std::fs::canonicalize(current) {
        for part in tail.into_iter().rev() {
            out.push(part);
        }
        return out;
    }
    cleaned
}

fn scope_id_for_canonical(canonical_home: &Path) -> String {
    let digest = Sha256::digest(canonical_home.as_os_str().as_encoded_bytes());
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ProfileScope {
    /// Lowercase SHA-256 hex digest of the canonicalized profile home folder.
    id: String,
    /// True only for the default profile home (`~/.hyperbox` or `~/.hyperbox-<profile>`). Only
    /// the default home migrates or cleans up unscoped entries and pre-consolidation per-secret
    /// Keychain items, so a second copy with another `HYPERBOX_HOME` never reads, steals, or
    /// deletes the default copy's secrets.
    owns_unscoped: bool,
}

impl ProfileScope {
    fn new(home: &Path, default_home: &Path) -> Self {
        let canonical_home = canonicalize_home(home);
        let canonical_default = canonicalize_home(default_home);
        Self {
            id: scope_id_for_canonical(&canonical_home),
            owns_unscoped: canonical_home == canonical_default,
        }
    }

    pub(crate) fn current() -> Self {
        let home = hyperbox_core::profile::home();
        let default_home = default_home_in(std::env::home_dir(), std::env::temp_dir());
        Self::new(&home, &default_home)
    }

    fn scoped_key(&self, account: AccountId, kind: SecretKind) -> String {
        self.scoped_key_from_legacy(&account_name(account, kind))
    }

    fn scoped_key_from_legacy(&self, legacy_key: &str) -> String {
        format!("{}/{legacy_key}", self.id)
    }
}

/// Lock file shared by every process that writes to this profile's Keychain service (`APP_ID`),
/// regardless of `HYPERBOX_HOME`.
pub(crate) fn lock_path_in(user_home: Option<PathBuf>, temp_dir: PathBuf) -> PathBuf {
    match user_home.filter(|h| h.is_absolute()) {
        Some(home) => home
            .join("Library")
            .join("Caches")
            .join(SERVICE)
            .join("keychain.lock"),
        None => temp_dir.join(format!("{SERVICE}.keychain.lock")),
    }
}

pub(crate) fn acquire_file_lock(path: &Path) -> Result<File> {
    if let Some(parent) = path.parent() {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)
            .map_err(|e| {
                Error::Storage(format!(
                    "the Keychain lock folder could not be created: {e}"
                ))
            })?;
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(path)
        .map_err(|e| Error::Storage(format!("the Keychain lock could not be opened: {e}")))?;
    loop {
        match file.lock() {
            Ok(()) => return Ok(file),
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => {
                return Err(Error::Storage(format!(
                    "the Keychain lock could not be acquired: {e}"
                )));
            }
        }
    }
}

/// Low-level generic-password operations, abstracted for deterministic unit tests that never touch
/// the developer's login keychain.
pub(crate) trait KeychainStore: Send + Sync + 'static {
    /// Exclusive lock guard serializing read-modify-write changes across connections and processes.
    type LockGuard;
    /// Acquires the exclusive lock before modifying the consolidated item.
    fn lock(&self) -> Result<Self::LockGuard>;
    /// Reads one item; `Ok(None)` when the item does not exist.
    fn get(&self, account: &str) -> Result<Option<Zeroizing<Vec<u8>>>>;
    /// Creates or replaces one item in place.
    fn set(&self, account: &str, bytes: &[u8]) -> Result<()>;
    /// Deletes one item; missing item is `Ok(())`.
    fn delete(&self, account: &str) -> Result<()>;
}

#[derive(Default)]
struct Vault {
    entries: BTreeMap<String, String>,
}

impl Vault {
    fn has_unscoped(&self) -> bool {
        self.entries.keys().any(|k| is_unscoped_key(k))
    }
}

impl Drop for Vault {
    fn drop(&mut self) {
        for value in self.entries.values_mut() {
            value.zeroize();
        }
    }
}

#[derive(Serialize)]
struct WireVault<'a> {
    v: u32,
    secrets: &'a BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct ParsedVault {
    v: u32,
    secrets: BTreeMap<String, String>,
}

fn encode_vault(entries: &BTreeMap<String, String>) -> Result<Zeroizing<Vec<u8>>> {
    let bytes = serde_json::to_vec(&WireVault {
        v: VAULT_VERSION,
        secrets: entries,
    })
    .map_err(|e| Error::Storage(format!("the Keychain payload could not be encoded: {e}")))?;
    Ok(Zeroizing::new(bytes))
}

fn decode_vault(bytes: &[u8]) -> Result<Vault> {
    let parsed: ParsedVault = serde_json::from_slice(bytes).map_err(|_| {
        Error::Storage("the consolidated secrets item in the Keychain is not readable".into())
    })?;
    if parsed.v != VAULT_VERSION {
        return Err(Error::Storage(
            "the consolidated secrets item in the Keychain uses an unsupported version".into(),
        ));
    }
    Ok(Vault {
        entries: parsed.secrets,
    })
}

pub(crate) struct VaultState<S: KeychainStore> {
    store: S,
    /// Cached consolidated vault after the first successful read, so loading multiple accounts
    /// reads the Keychain item at most once per session.
    cache: Option<Vault>,
    /// Legacy `<account id>/<kind>` keys already confirmed absent in this session.
    absent_legacy: HashSet<String>,
}

impl<S: KeychainStore> VaultState<S> {
    /// Reads the consolidated vault directly from the Keychain without using `self.cache`.
    /// Any error other than item-not-found (for example denied access, locked keychain, or
    /// corrupt JSON) fails without returning an empty map, so a write never overwrites unreadable
    /// secrets.
    fn read_fresh(&self) -> Result<Vault> {
        match self.store.get(VAULT_ACCOUNT)? {
            Some(bytes) => decode_vault(&bytes),
            None => Ok(Vault::default()),
        }
    }

    /// Loads the consolidated vault into `self.cache` if not yet cached.
    fn ensure_loaded(&mut self) -> Result<&mut Vault> {
        if self.cache.is_none() {
            self.cache = Some(self.read_fresh()?);
        }
        Ok(self.cache.as_mut().expect("vault cache populated"))
    }

    fn persist_entries(&self, entries: &BTreeMap<String, String>) -> Result<()> {
        if entries.is_empty() {
            self.store.delete(VAULT_ACCOUNT)
        } else {
            let encoded = encode_vault(entries)?;
            self.store.set(VAULT_ACCOUNT, &encoded)
        }
    }

    /// Saves `key = secret` into a freshly-read vault (caller must hold `self.store.lock()`),
    /// reads the consolidated item back to verify the Keychain kept the write, and updates
    /// `self.cache` only after verification succeeds.
    fn write_and_verify(&mut self, mut next: Vault, key: &str, secret: &str) -> Result<()> {
        next.entries.insert(key.to_owned(), secret.to_owned());
        let encoded = encode_vault(&next.entries)?;
        self.store.set(VAULT_ACCOUNT, &encoded)?;
        let verified = self.read_fresh()?;
        if verified.entries != next.entries {
            return Err(Error::Storage(
                "the Keychain did not keep the saved secret".into(),
            ));
        }
        self.cache = Some(verified);
        Ok(())
    }

    /// Moves every unscoped `<account id>/<kind>` entry in the consolidated vault into this
    /// default profile's scoped keys in two phases: first writes all scoped copies while keeping
    /// the old keys and reads the item back to verify, then removes the old unscoped keys only
    /// after verification succeeds.
    fn migrate_unscoped_entries(&mut self, scope: &ProfileScope) -> Result<()> {
        if !scope.owns_unscoped {
            return Ok(());
        }
        let _lock = self.store.lock()?;
        let fresh = self.read_fresh()?;
        let unscoped_keys: Vec<String> = fresh
            .entries
            .keys()
            .filter(|k| is_unscoped_key(k))
            .cloned()
            .collect();
        if unscoped_keys.is_empty() {
            self.cache = Some(fresh);
            return Ok(());
        }

        // Phase 1: write scoped copies without deleting the old unscoped entries yet, and verify
        // by read-back. Never overwrite a scoped key that already holds a newer secret.
        let mut staged = Vault {
            entries: fresh.entries.clone(),
        };
        let mut added_any = false;
        for old_key in &unscoped_keys {
            let new_key = scope.scoped_key_from_legacy(old_key);
            if !staged.entries.contains_key(&new_key)
                && let Some(value) = fresh.entries.get(old_key)
            {
                staged.entries.insert(new_key, value.clone());
                added_any = true;
            }
        }

        let staged_verified = if added_any {
            let encoded = encode_vault(&staged.entries)?;
            self.store.set(VAULT_ACCOUNT, &encoded)?;
            let verified = self.read_fresh()?;
            if verified.entries != staged.entries {
                return Err(Error::Storage(
                    "the Keychain did not keep the migrated secrets".into(),
                ));
            }
            verified
        } else {
            fresh
        };

        // Phase 2: remove the old unscoped keys now that every scoped copy is verified in the
        // Keychain. A failure here is non-fatal because reads always prefer the scoped keys and a
        // later run will finish removing the leftover unscoped keys.
        let mut cleaned = Vault {
            entries: staged_verified.entries.clone(),
        };
        for old_key in &unscoped_keys {
            if let Some(mut old) = cleaned.entries.remove(old_key) {
                old.zeroize();
            }
        }
        let cleanup_result = (|| -> Result<Vault> {
            let encoded = encode_vault(&cleaned.entries)?;
            self.store.set(VAULT_ACCOUNT, &encoded)?;
            let verified = self.read_fresh()?;
            if verified.entries != cleaned.entries {
                return Err(Error::Storage(
                    "the Keychain did not keep the cleaned secrets".into(),
                ));
            }
            Ok(verified)
        })();

        match cleanup_result {
            Ok(verified) => {
                self.cache = Some(verified);
            }
            Err(e) => {
                log::warn!("could not remove migrated unscoped Keychain entries: {e}");
                self.cache = Some(staged_verified);
            }
        }
        Ok(())
    }

    fn store_secret(
        &mut self,
        scope: &ProfileScope,
        account: AccountId,
        kind: SecretKind,
        secret: Zeroizing<String>,
    ) -> Result<()> {
        let scoped_key = scope.scoped_key(account, kind);
        let legacy_key = account_name(account, kind);

        let _lock = self.store.lock()?;
        let fresh = self.read_fresh()?;
        self.write_and_verify(fresh, &scoped_key, &secret)?;

        // For the default profile, remove any stale unscoped entry in the vault and any legacy
        // per-secret Keychain item now that the scoped entry is saved and verified by read-back.
        // Failure here is non-fatal because reads always prefer the scoped entry.
        if scope.owns_unscoped {
            if let Some(cached) = self.cache.as_ref()
                && cached.entries.contains_key(&legacy_key)
            {
                let mut cleaned = Vault {
                    entries: cached.entries.clone(),
                };
                if let Some(mut old) = cleaned.entries.remove(&legacy_key) {
                    old.zeroize();
                }
                let cleanup = (|| -> Result<Vault> {
                    let encoded = encode_vault(&cleaned.entries)?;
                    self.store.set(VAULT_ACCOUNT, &encoded)?;
                    let verified = self.read_fresh()?;
                    if verified.entries != cleaned.entries {
                        return Err(Error::Storage(
                            "the Keychain did not keep the cleaned secrets".into(),
                        ));
                    }
                    Ok(verified)
                })();
                match cleanup {
                    Ok(verified) => self.cache = Some(verified),
                    Err(e) => {
                        log::warn!("could not remove an unscoped Keychain entry after saving: {e}");
                    }
                }
            }
            if !self.absent_legacy.contains(&legacy_key) {
                match self.store.delete(&legacy_key) {
                    Ok(()) => {
                        self.absent_legacy.insert(legacy_key);
                    }
                    Err(e) => {
                        log::warn!("could not remove a legacy Keychain item after saving: {e}");
                    }
                }
            }
        }
        Ok(())
    }

    fn load_secret(
        &mut self,
        scope: &ProfileScope,
        account: AccountId,
        kind: SecretKind,
    ) -> Result<Option<String>> {
        let scoped_key = scope.scoped_key(account, kind);
        let legacy_key = account_name(account, kind);

        let needs_unscoped_migration = {
            let cached = self.ensure_loaded()?;
            scope.owns_unscoped && cached.has_unscoped()
        };
        if needs_unscoped_migration {
            self.migrate_unscoped_entries(scope)?;
        }
        if let Some(found) = self.ensure_loaded()?.entries.get(&scoped_key).cloned() {
            return Ok(Some(found));
        }
        if !scope.owns_unscoped || self.absent_legacy.contains(&legacy_key) {
            return Ok(None);
        }
        let Some(bytes) = self.store.get(&legacy_key)? else {
            self.absent_legacy.insert(legacy_key);
            return Ok(None);
        };
        let secret = Zeroizing::new(String::from_utf8(bytes.to_vec()).map_err(|_| {
            Error::Storage(format!("the {} in the Keychain is not text", kind.name()))
        })?);
        // Lock, re-read the consolidated item, and verify the write BEFORE deleting the legacy
        // item so an interrupted or dropped write never loses the secret and a newer scoped
        // entry is never overwritten by a stale legacy item.
        let _lock = self.store.lock()?;
        let fresh = self.read_fresh()?;
        let value = if let Some(existing) = fresh.entries.get(&scoped_key).cloned() {
            self.cache = Some(fresh);
            existing
        } else {
            self.write_and_verify(fresh, &scoped_key, &secret)?;
            (*secret).clone()
        };
        match self.store.delete(&legacy_key) {
            Ok(()) => {
                self.absent_legacy.insert(legacy_key);
            }
            Err(e) => {
                log::warn!("could not remove a migrated Keychain item: {e}");
            }
        }
        Ok(Some(value))
    }

    fn delete_secret(
        &mut self,
        scope: &ProfileScope,
        account: AccountId,
        kind: SecretKind,
    ) -> Result<()> {
        let scoped_key = scope.scoped_key(account, kind);
        let legacy_key = account_name(account, kind);

        let _lock = self.store.lock()?;
        let mut next = self.read_fresh()?;
        let removed_scoped = next.entries.remove(&scoped_key);
        let removed_legacy = if scope.owns_unscoped {
            next.entries.remove(&legacy_key)
        } else {
            None
        };
        if removed_scoped.is_some() || removed_legacy.is_some() {
            if let Some(mut old) = removed_scoped {
                old.zeroize();
            }
            if let Some(mut old) = removed_legacy {
                old.zeroize();
            }
            self.persist_entries(&next.entries)?;
        }
        self.cache = Some(next);
        // For the default profile, delete any unmigrated legacy per-secret item too, propagating
        // real errors so a deleted secret cannot silently come back on the next load.
        if scope.owns_unscoped && !self.absent_legacy.contains(&legacy_key) {
            self.store.delete(&legacy_key)?;
            self.absent_legacy.insert(legacy_key);
        }
        Ok(())
    }
}

pub(crate) struct VaultKeychain<S: KeychainStore> {
    pub(crate) state: Arc<Mutex<VaultState<S>>>,
    scope: ProfileScope,
}

impl<S: KeychainStore> VaultKeychain<S> {
    pub(crate) fn new_state(store: S) -> Arc<Mutex<VaultState<S>>> {
        Arc::new(Mutex::new(VaultState {
            store,
            cache: None,
            absent_legacy: HashSet::new(),
        }))
    }

    pub(crate) fn from_state(state: Arc<Mutex<VaultState<S>>>, scope: ProfileScope) -> Self {
        Self { state, scope }
    }

    #[cfg(test)]
    fn new(store: S) -> Self {
        let default_home = PathBuf::from("/Users/test/.hyperbox-test");
        Self::with_scope(store, ProfileScope::new(&default_home, &default_home))
    }

    #[cfg(test)]
    fn with_scope(store: S, scope: ProfileScope) -> Self {
        Self::from_state(Self::new_state(store), scope)
    }

    async fn blocking<T: Send + 'static>(
        state: Arc<Mutex<VaultState<S>>>,
        work: impl FnOnce(&mut VaultState<S>) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        tokio::task::spawn_blocking(move || {
            let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
            work(&mut guard)
        })
        .await
        .map_err(|e| Error::Storage(format!("the Keychain call did not finish: {e}")))?
    }
}

impl<S: KeychainStore> Secrets for VaultKeychain<S> {
    fn store<'a>(
        &'a self,
        account: AccountId,
        kind: SecretKind,
        secret: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        let state = Arc::clone(&self.state);
        let scope = self.scope.clone();
        let secret = Zeroizing::new(secret.to_owned());
        Box::pin(Self::blocking(state, move |vault| {
            vault.store_secret(&scope, account, kind, secret)
        }))
    }

    fn load(&self, account: AccountId, kind: SecretKind) -> BoxFuture<'_, Result<Option<String>>> {
        let state = Arc::clone(&self.state);
        let scope = self.scope.clone();
        Box::pin(Self::blocking(state, move |vault| {
            vault.load_secret(&scope, account, kind)
        }))
    }

    fn delete(&self, account: AccountId, kind: SecretKind) -> BoxFuture<'_, Result<()>> {
        let state = Arc::clone(&self.state);
        let scope = self.scope.clone();
        Box::pin(Self::blocking(state, move |vault| {
            vault.delete_secret(&scope, account, kind)
        }))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::secrets::INSTALL_SECRETS;

    #[derive(Default)]
    struct FakeInner {
        items: BTreeMap<String, Vec<u8>>,
        fail_get: HashSet<String>,
        fail_set: HashSet<String>,
        fail_set_on_call: Option<usize>,
        drop_set: HashSet<String>,
        fail_delete: HashSet<String>,
    }

    #[derive(Clone)]
    struct FakeStore {
        inner: Arc<Mutex<FakeInner>>,
        lock_dir: Arc<tempfile::TempDir>,
        gets: Arc<AtomicUsize>,
        sets: Arc<AtomicUsize>,
        deletes: Arc<AtomicUsize>,
    }

    impl Default for FakeStore {
        fn default() -> Self {
            Self {
                inner: Arc::new(Mutex::new(FakeInner::default())),
                lock_dir: Arc::new(tempfile::tempdir().expect("temp dir for keychain lock")),
                gets: Arc::new(AtomicUsize::new(0)),
                sets: Arc::new(AtomicUsize::new(0)),
                deletes: Arc::new(AtomicUsize::new(0)),
            }
        }
    }

    impl FakeStore {
        fn lock_path(&self) -> PathBuf {
            self.lock_dir.path().join("keychain.lock")
        }

        fn insert_raw(&self, account: &str, bytes: &[u8]) {
            self.inner
                .lock()
                .unwrap()
                .items
                .insert(account.to_owned(), bytes.to_vec());
        }

        fn keys(&self) -> Vec<String> {
            self.inner.lock().unwrap().items.keys().cloned().collect()
        }

        fn raw(&self, account: &str) -> Option<Vec<u8>> {
            self.inner.lock().unwrap().items.get(account).cloned()
        }

        fn vault_entries(&self) -> BTreeMap<String, String> {
            self.raw(VAULT_ACCOUNT)
                .map(|bytes| {
                    decode_vault(&bytes)
                        .expect("valid vault JSON")
                        .entries
                        .clone()
                })
                .unwrap_or_default()
        }

        fn gets(&self) -> usize {
            self.gets.load(Ordering::SeqCst)
        }

        fn sets(&self) -> usize {
            self.sets.load(Ordering::SeqCst)
        }

        fn reset_counts(&self) {
            self.gets.store(0, Ordering::SeqCst);
            self.sets.store(0, Ordering::SeqCst);
            self.deletes.store(0, Ordering::SeqCst);
        }
    }

    impl KeychainStore for FakeStore {
        type LockGuard = File;

        fn lock(&self) -> Result<File> {
            acquire_file_lock(&self.lock_path())
        }

        fn get(&self, account: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
            self.gets.fetch_add(1, Ordering::SeqCst);
            let guard = self.inner.lock().unwrap();
            if guard.fail_get.contains(account) {
                return Err(Error::Storage("simulated keychain read failure".into()));
            }
            Ok(guard.items.get(account).cloned().map(Zeroizing::new))
        }

        fn set(&self, account: &str, bytes: &[u8]) -> Result<()> {
            let call = self.sets.fetch_add(1, Ordering::SeqCst) + 1;
            let mut guard = self.inner.lock().unwrap();
            if guard.fail_set.contains(account) || guard.fail_set_on_call == Some(call) {
                return Err(Error::Storage("simulated keychain write failure".into()));
            }
            if guard.drop_set.contains(account) {
                // Simulates a Keychain write that returns Ok without persisting the bytes.
                return Ok(());
            }
            guard.items.insert(account.to_owned(), bytes.to_vec());
            Ok(())
        }

        fn delete(&self, account: &str) -> Result<()> {
            self.deletes.fetch_add(1, Ordering::SeqCst);
            let mut guard = self.inner.lock().unwrap();
            if guard.fail_delete.contains(account) {
                return Err(Error::Storage("simulated keychain delete failure".into()));
            }
            guard.items.remove(account);
            Ok(())
        }
    }

    #[tokio::test]
    async fn all_secrets_live_in_one_item_and_load_with_one_read_after_restart() {
        let store = FakeStore::default();
        let first = VaultKeychain::new(store.clone());

        for id in 1..=4 {
            first
                .store(AccountId(id), SecretKind::Password, &format!("pw-{id}"))
                .await
                .unwrap();
        }
        first
            .store(INSTALL_SECRETS, SecretKind::BookingKey, "booking-key")
            .await
            .unwrap();

        // Exactly one item in the Keychain for all five secrets.
        assert_eq!(store.keys(), [VAULT_ACCOUNT]);

        // Cold restart (new Keychain instance): reading all five secrets reads the Keychain once.
        store.reset_counts();
        let reopened = VaultKeychain::new(store.clone());
        for id in 1..=4 {
            assert_eq!(
                reopened
                    .load(AccountId(id), SecretKind::Password)
                    .await
                    .unwrap()
                    .as_deref(),
                Some(format!("pw-{id}").as_str())
            );
        }
        assert_eq!(
            reopened
                .load(INSTALL_SECRETS, SecretKind::BookingKey)
                .await
                .unwrap()
                .as_deref(),
            Some("booking-key")
        );
        assert_eq!(store.gets(), 1);
    }

    #[tokio::test]
    async fn legacy_items_migrate_on_load_without_losing_data_on_interrupted_write() {
        let store = FakeStore::default();
        store.insert_raw("1/password", b"legacy-pw-1");
        store.insert_raw("2/refresh-token", b"legacy-rt-2");
        store.insert_raw("0/booking-api-key", b"legacy-booking");

        // Inject a write failure on the consolidated item during the first migration attempt.
        store
            .inner
            .lock()
            .unwrap()
            .fail_set
            .insert(VAULT_ACCOUNT.to_owned());
        let kc = VaultKeychain::new(store.clone());
        let err = kc.load(AccountId(1), SecretKind::Password).await;
        assert!(matches!(err, Err(Error::Storage(_))));
        // The legacy item must still be intact.
        assert_eq!(
            store.raw("1/password").as_deref(),
            Some(b"legacy-pw-1".as_slice())
        );
        assert_eq!(store.raw(VAULT_ACCOUNT), None);

        // Clear the write fault and retry: all three migrate cleanly and legacy items are removed.
        store.inner.lock().unwrap().fail_set.clear();
        assert_eq!(
            kc.load(AccountId(1), SecretKind::Password)
                .await
                .unwrap()
                .as_deref(),
            Some("legacy-pw-1")
        );
        assert_eq!(
            kc.load(AccountId(2), SecretKind::RefreshToken)
                .await
                .unwrap()
                .as_deref(),
            Some("legacy-rt-2")
        );
        assert_eq!(
            kc.load(INSTALL_SECRETS, SecretKind::BookingKey)
                .await
                .unwrap()
                .as_deref(),
            Some("legacy-booking")
        );
        assert_eq!(store.keys(), [VAULT_ACCOUNT]);

        // After restart, all migrated secrets come from one read of the single item.
        store.reset_counts();
        let reopened = VaultKeychain::new(store.clone());
        assert_eq!(
            reopened
                .load(AccountId(1), SecretKind::Password)
                .await
                .unwrap()
                .as_deref(),
            Some("legacy-pw-1")
        );
        assert_eq!(
            reopened
                .load(AccountId(2), SecretKind::RefreshToken)
                .await
                .unwrap()
                .as_deref(),
            Some("legacy-rt-2")
        );
        assert_eq!(
            reopened
                .load(INSTALL_SECRETS, SecretKind::BookingKey)
                .await
                .unwrap()
                .as_deref(),
            Some("legacy-booking")
        );
        assert_eq!(store.gets(), 1);
    }

    #[tokio::test]
    async fn store_and_delete_clean_up_legacy_items_and_delete_empty_vault() {
        let store = FakeStore::default();
        store.insert_raw("1/password", b"old-legacy");
        store.insert_raw("2/password", b"other-legacy");
        let kc = VaultKeychain::new(store.clone());

        // Overwriting an unmigrated legacy secret removes the legacy item.
        kc.store(AccountId(1), SecretKind::Password, "new-pw")
            .await
            .unwrap();
        assert_eq!(store.raw("1/password"), None);
        assert_eq!(
            kc.load(AccountId(1), SecretKind::Password)
                .await
                .unwrap()
                .as_deref(),
            Some("new-pw")
        );

        // Deleting an unmigrated legacy secret removes it even when not in the vault.
        kc.delete(AccountId(2), SecretKind::Password).await.unwrap();
        assert_eq!(store.raw("2/password"), None);
        assert_eq!(
            kc.load(AccountId(2), SecretKind::Password).await.unwrap(),
            None
        );

        // Deleting the last secret removes the consolidated item too.
        kc.delete(AccountId(1), SecretKind::Password).await.unwrap();
        assert!(store.keys().is_empty());
        assert_eq!(
            kc.load(AccountId(1), SecretKind::Password).await.unwrap(),
            None
        );
        // Deleting again is idempotent.
        kc.delete(AccountId(1), SecretKind::Password).await.unwrap();
    }

    #[tokio::test]
    async fn failed_legacy_delete_is_reported_so_deleted_secret_cannot_resurrect() {
        let store = FakeStore::default();
        store.insert_raw("3/password", b"stale");
        store
            .inner
            .lock()
            .unwrap()
            .fail_delete
            .insert("3/password".to_owned());
        let kc = VaultKeychain::new(store.clone());

        let err = kc.delete(AccountId(3), SecretKind::Password).await;
        assert!(matches!(err, Err(Error::Storage(_))));
    }

    #[tokio::test]
    async fn corrupt_or_denied_vault_is_never_overwritten_by_store_or_delete() {
        let store = FakeStore::default();
        store.insert_raw(VAULT_ACCOUNT, b"{not valid json");
        let kc = VaultKeychain::new(store.clone());

        assert!(matches!(
            kc.load(AccountId(1), SecretKind::Password).await,
            Err(Error::Storage(_))
        ));
        assert!(matches!(
            kc.store(AccountId(1), SecretKind::Password, "pw").await,
            Err(Error::Storage(_))
        ));
        assert!(matches!(
            kc.delete(AccountId(1), SecretKind::Password).await,
            Err(Error::Storage(_))
        ));
        assert_eq!(
            store.raw(VAULT_ACCOUNT).as_deref(),
            Some(b"{not valid json".as_slice())
        );

        // A denied read (user clicked Deny) also never overwrites the existing vault.
        let denied = FakeStore::default();
        let valid = encode_vault(&BTreeMap::from([("1/password".into(), "keep".into())])).unwrap();
        denied.insert_raw(VAULT_ACCOUNT, &valid);
        denied
            .inner
            .lock()
            .unwrap()
            .fail_get
            .insert(VAULT_ACCOUNT.to_owned());
        let kc = VaultKeychain::new(denied.clone());
        assert!(matches!(
            kc.store(AccountId(2), SecretKind::Password, "pw2").await,
            Err(Error::Storage(_))
        ));
        assert_eq!(denied.raw(VAULT_ACCOUNT).as_deref(), Some(valid.as_slice()));
    }

    #[tokio::test]
    async fn concurrent_stores_do_not_lose_updates() {
        let store = FakeStore::default();
        let kc = Arc::new(VaultKeychain::new(store.clone()));
        let mut tasks = Vec::new();
        for id in 1..=12 {
            let kc = Arc::clone(&kc);
            tasks.push(tokio::spawn(async move {
                kc.store(AccountId(id), SecretKind::Password, &format!("pw-{id}"))
                    .await
                    .unwrap();
            }));
        }
        for task in tasks {
            task.await.unwrap();
        }
        let reopened = VaultKeychain::new(store);
        for id in 1..=12 {
            assert_eq!(
                reopened
                    .load(AccountId(id), SecretKind::Password)
                    .await
                    .unwrap()
                    .as_deref(),
                Some(format!("pw-{id}").as_str())
            );
        }
    }

    #[test]
    fn hostile_vault_bytes_never_panic_and_reject_unknown_versions() {
        for bad in [
            b"".as_slice(),
            b"null",
            b"{}",
            b"{\"v\":2,\"secrets\":{}}",
            b"{\"v\":1,\"secrets\":\"nope\"}",
            b"\xff\xfe\xfd",
        ] {
            assert!(matches!(decode_vault(bad), Err(Error::Storage(_))));
        }
    }

    #[tokio::test]
    async fn two_connections_on_one_store_do_not_erase_each_others_secrets() {
        let store = FakeStore::default();
        let a = VaultKeychain::new(store.clone());
        let b = VaultKeychain::new(store.clone());

        // Both connections load while the vault is empty so each caches an empty map.
        assert_eq!(
            a.load(AccountId(1), SecretKind::Password).await.unwrap(),
            None
        );
        assert_eq!(
            b.load(AccountId(1), SecretKind::Password).await.unwrap(),
            None
        );

        // Store account password through A, then booking key through B.
        a.store(AccountId(1), SecretKind::Password, "pw-1")
            .await
            .unwrap();
        b.store(INSTALL_SECRETS, SecretKind::BookingKey, "booking-key")
            .await
            .unwrap();

        // A new connection sees both secrets.
        let c = VaultKeychain::new(store.clone());
        assert_eq!(
            c.load(AccountId(1), SecretKind::Password)
                .await
                .unwrap()
                .as_deref(),
            Some("pw-1")
        );
        assert_eq!(
            c.load(INSTALL_SECRETS, SecretKind::BookingKey)
                .await
                .unwrap()
                .as_deref(),
            Some("booking-key")
        );

        // Deleting through A after B saves another secret keeps B's secret and removes the
        // deleted one.
        b.store(AccountId(2), SecretKind::Password, "pw-2")
            .await
            .unwrap();
        a.delete(INSTALL_SECRETS, SecretKind::BookingKey)
            .await
            .unwrap();

        let d = VaultKeychain::new(store);
        assert_eq!(
            d.load(AccountId(1), SecretKind::Password)
                .await
                .unwrap()
                .as_deref(),
            Some("pw-1")
        );
        assert_eq!(
            d.load(AccountId(2), SecretKind::Password)
                .await
                .unwrap()
                .as_deref(),
            Some("pw-2")
        );
        assert_eq!(
            d.load(INSTALL_SECRETS, SecretKind::BookingKey)
                .await
                .unwrap(),
            None
        );
    }

    #[tokio::test]
    async fn dropped_keychain_write_fails_without_deleting_legacy_item_or_poisoning_cache() {
        let store = FakeStore::default();
        store.insert_raw("1/password", b"legacy-pw-1");
        store
            .inner
            .lock()
            .unwrap()
            .drop_set
            .insert(VAULT_ACCOUNT.to_owned());

        let kc = VaultKeychain::new(store.clone());
        // Migration must fail when read-back shows the Keychain did not keep the write, and the
        // legacy item must remain intact.
        let err = kc.load(AccountId(1), SecretKind::Password).await;
        assert!(matches!(err, Err(Error::Storage(_))));
        assert_eq!(
            store.raw("1/password").as_deref(),
            Some(b"legacy-pw-1".as_slice())
        );

        // Direct store must also fail without caching the unpersisted value.
        let err = kc.store(AccountId(2), SecretKind::Password, "pw-2").await;
        assert!(matches!(err, Err(Error::Storage(_))));
        assert_eq!(
            kc.load(AccountId(2), SecretKind::Password).await.unwrap(),
            None
        );

        // Once writes persist again, migration succeeds cleanly and removes the legacy item.
        store.inner.lock().unwrap().drop_set.clear();
        assert_eq!(
            kc.load(AccountId(1), SecretKind::Password)
                .await
                .unwrap()
                .as_deref(),
            Some("legacy-pw-1")
        );
        assert_eq!(store.raw("1/password"), None);
    }

    #[tokio::test]
    async fn legacy_migration_does_not_overwrite_newer_consolidated_secret() {
        let store = FakeStore::default();
        store.insert_raw("1/password", b"old-legacy");
        let a = VaultKeychain::new(store.clone());
        let b = VaultKeychain::new(store.clone());

        // A caches an empty consolidated vault while the legacy item is still present.
        assert_eq!(
            a.load(AccountId(9), SecretKind::Password).await.unwrap(),
            None
        );

        // B writes a newer secret for account 1, but its legacy cleanup fails so the stale
        // legacy item remains.
        store
            .inner
            .lock()
            .unwrap()
            .fail_delete
            .insert("1/password".to_owned());
        b.store(AccountId(1), SecretKind::Password, "new-pw")
            .await
            .unwrap();
        store.inner.lock().unwrap().fail_delete.clear();

        // A misses its stale cache, reads the legacy item, re-reads the consolidated vault under
        // the lock, and must return the newer consolidated secret without overwriting it.
        assert_eq!(
            a.load(AccountId(1), SecretKind::Password)
                .await
                .unwrap()
                .as_deref(),
            Some("new-pw")
        );
        let reopened = VaultKeychain::new(store);
        assert_eq!(
            reopened
                .load(AccountId(1), SecretKind::Password)
                .await
                .unwrap()
                .as_deref(),
            Some("new-pw")
        );
    }

    #[tokio::test]
    async fn file_lock_serializes_writes_across_connections() {
        let store = FakeStore::default();
        let kc = Arc::new(VaultKeychain::new(store.clone()));

        let guard = acquire_file_lock(&store.lock_path()).unwrap();
        let writer = tokio::spawn({
            let kc = Arc::clone(&kc);
            async move {
                kc.store(AccountId(1), SecretKind::Password, "locked-pw")
                    .await
                    .unwrap();
            }
        });

        // While the file lock is held, the write must wait.
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(!writer.is_finished());

        drop(guard);
        writer.await.unwrap();

        let reopened = VaultKeychain::new(store);
        assert_eq!(
            reopened
                .load(AccountId(1), SecretKind::Password)
                .await
                .unwrap()
                .as_deref(),
            Some("locked-pw")
        );
    }

    #[tokio::test]
    async fn process_connections_share_one_cached_state() {
        let store = FakeStore::default();
        let shared = VaultKeychain::new_state(store.clone());
        let default_home = PathBuf::from("/Users/test/.hyperbox-test");
        let scope = ProfileScope::new(&default_home, &default_home);
        let a = VaultKeychain::from_state(Arc::clone(&shared), scope.clone());
        let b = VaultKeychain::from_state(shared, scope);

        a.store(AccountId(1), SecretKind::Password, "pw-1")
            .await
            .unwrap();
        store.reset_counts();
        // Both handles read from the shared cache with zero extra Keychain reads.
        assert_eq!(
            b.load(AccountId(1), SecretKind::Password)
                .await
                .unwrap()
                .as_deref(),
            Some("pw-1")
        );
        assert_eq!(store.gets(), 0);
    }

    #[tokio::test]
    async fn two_profiles_with_different_homes_isolate_same_account_ids() {
        let store = FakeStore::default();
        let dir = tempfile::tempdir().unwrap();
        let home_a = dir.path().join("default-home");
        let home_b = dir.path().join("portable-home");
        let scope_a = ProfileScope::new(&home_a, &home_a);
        let scope_b = ProfileScope::new(&home_b, &home_a);

        let copy_a = VaultKeychain::with_scope(store.clone(), scope_a.clone());
        let copy_b = VaultKeychain::with_scope(store.clone(), scope_b.clone());

        copy_a
            .store(AccountId(1), SecretKind::Password, "alice-pw")
            .await
            .unwrap();
        copy_a
            .store(INSTALL_SECRETS, SecretKind::BookingKey, "alice-booking")
            .await
            .unwrap();
        copy_b
            .store(AccountId(1), SecretKind::Password, "bob-pw")
            .await
            .unwrap();
        copy_b
            .store(INSTALL_SECRETS, SecretKind::BookingKey, "bob-booking")
            .await
            .unwrap();

        // Both profiles share one consolidated Keychain item with distinct scoped keys.
        assert_eq!(store.keys(), [VAULT_ACCOUNT]);
        assert_eq!(store.vault_entries().len(), 4);

        // Cold restart of both copies reads only each copy's own secrets.
        let reopened_a = VaultKeychain::with_scope(store.clone(), scope_a.clone());
        let reopened_b = VaultKeychain::with_scope(store.clone(), scope_b.clone());
        assert_eq!(
            reopened_a
                .load(AccountId(1), SecretKind::Password)
                .await
                .unwrap()
                .as_deref(),
            Some("alice-pw")
        );
        assert_eq!(
            reopened_a
                .load(INSTALL_SECRETS, SecretKind::BookingKey)
                .await
                .unwrap()
                .as_deref(),
            Some("alice-booking")
        );
        assert_eq!(
            reopened_b
                .load(AccountId(1), SecretKind::Password)
                .await
                .unwrap()
                .as_deref(),
            Some("bob-pw")
        );
        assert_eq!(
            reopened_b
                .load(INSTALL_SECRETS, SecretKind::BookingKey)
                .await
                .unwrap()
                .as_deref(),
            Some("bob-booking")
        );

        // Deleting all of copy B's secrets leaves copy A's secrets and the vault item intact.
        reopened_b
            .delete(AccountId(1), SecretKind::Password)
            .await
            .unwrap();
        reopened_b
            .delete(INSTALL_SECRETS, SecretKind::BookingKey)
            .await
            .unwrap();
        assert_eq!(store.keys(), [VAULT_ACCOUNT]);
        assert_eq!(store.vault_entries().len(), 2);

        let verify_a = VaultKeychain::with_scope(store.clone(), scope_a);
        assert_eq!(
            verify_a
                .load(AccountId(1), SecretKind::Password)
                .await
                .unwrap()
                .as_deref(),
            Some("alice-pw")
        );
        assert_eq!(
            verify_a
                .load(INSTALL_SECRETS, SecretKind::BookingKey)
                .await
                .unwrap()
                .as_deref(),
            Some("alice-booking")
        );

        // Removing copy A's last secrets removes the empty consolidated item.
        verify_a
            .delete(AccountId(1), SecretKind::Password)
            .await
            .unwrap();
        verify_a
            .delete(INSTALL_SECRETS, SecretKind::BookingKey)
            .await
            .unwrap();
        assert!(store.keys().is_empty());
    }

    #[tokio::test]
    async fn unscoped_vault_entries_migrate_once_with_read_back_before_removal() {
        let store = FakeStore::default();
        let dir = tempfile::tempdir().unwrap();
        let default_home = dir.path().join("default");
        let scope = ProfileScope::new(&default_home, &default_home);

        let initial = BTreeMap::from([
            ("1/password".to_owned(), "pw-1".to_owned()),
            ("2/refresh-token".to_owned(), "rt-2".to_owned()),
            ("0/booking-api-key".to_owned(), "bk-0".to_owned()),
        ]);
        store.insert_raw(VAULT_ACCOUNT, &encode_vault(&initial).unwrap());

        // Write failure during Phase 1 must fail and keep all unscoped entries untouched.
        store
            .inner
            .lock()
            .unwrap()
            .fail_set
            .insert(VAULT_ACCOUNT.to_owned());
        let kc = VaultKeychain::with_scope(store.clone(), scope.clone());
        assert!(matches!(
            kc.load(AccountId(1), SecretKind::Password).await,
            Err(Error::Storage(_))
        ));
        assert_eq!(store.vault_entries(), initial);
        store.inner.lock().unwrap().fail_set.clear();

        // Silent dropped write during Phase 1 must also fail read-back verification and keep all
        // unscoped entries intact.
        store
            .inner
            .lock()
            .unwrap()
            .drop_set
            .insert(VAULT_ACCOUNT.to_owned());
        assert!(matches!(
            kc.load(AccountId(1), SecretKind::Password).await,
            Err(Error::Storage(_))
        ));
        assert_eq!(store.vault_entries(), initial);
        store.inner.lock().unwrap().drop_set.clear();

        // Once writes persist, loading account 1 moves all three unscoped entries in one pass.
        assert_eq!(
            kc.load(AccountId(1), SecretKind::Password)
                .await
                .unwrap()
                .as_deref(),
            Some("pw-1")
        );
        let migrated = store.vault_entries();
        assert_eq!(
            migrated,
            BTreeMap::from([
                (
                    scope.scoped_key(AccountId(1), SecretKind::Password),
                    "pw-1".to_owned()
                ),
                (
                    scope.scoped_key(AccountId(2), SecretKind::RefreshToken),
                    "rt-2".to_owned()
                ),
                (
                    scope.scoped_key(INSTALL_SECRETS, SecretKind::BookingKey),
                    "bk-0".to_owned()
                ),
            ])
        );

        // Remaining secrets load from cache with zero extra reads or writes.
        store.reset_counts();
        assert_eq!(
            kc.load(AccountId(2), SecretKind::RefreshToken)
                .await
                .unwrap()
                .as_deref(),
            Some("rt-2")
        );
        assert_eq!(
            kc.load(INSTALL_SECRETS, SecretKind::BookingKey)
                .await
                .unwrap()
                .as_deref(),
            Some("bk-0")
        );
        assert_eq!(store.gets(), 0);
        assert_eq!(store.sets(), 0);

        // Cold restart reads the consolidated item once and performs zero writes.
        let reopened = VaultKeychain::with_scope(store.clone(), scope);
        assert_eq!(
            reopened
                .load(AccountId(1), SecretKind::Password)
                .await
                .unwrap()
                .as_deref(),
            Some("pw-1")
        );
        assert_eq!(
            reopened
                .load(AccountId(2), SecretKind::RefreshToken)
                .await
                .unwrap()
                .as_deref(),
            Some("rt-2")
        );
        assert_eq!(
            reopened
                .load(INSTALL_SECRETS, SecretKind::BookingKey)
                .await
                .unwrap()
                .as_deref(),
            Some("bk-0")
        );
        assert_eq!(store.gets(), 1);
        assert_eq!(store.sets(), 0);
    }

    #[tokio::test]
    async fn interrupted_unscoped_migration_cleanup_preserves_scoped_secrets_and_recovers() {
        let store = FakeStore::default();
        let dir = tempfile::tempdir().unwrap();
        let default_home = dir.path().join("default");
        let scope = ProfileScope::new(&default_home, &default_home);
        let scoped_1 = scope.scoped_key(AccountId(1), SecretKind::Password);

        store.insert_raw(
            VAULT_ACCOUNT,
            &encode_vault(&BTreeMap::from([(
                "1/password".to_owned(),
                "old-pw".into(),
            )]))
            .unwrap(),
        );

        // Let Phase 1 write + verify succeed (set call #1), then fail Phase 2 cleanup (call #2).
        store.inner.lock().unwrap().fail_set_on_call = Some(2);
        let first = VaultKeychain::with_scope(store.clone(), scope.clone());
        assert_eq!(
            first
                .load(AccountId(1), SecretKind::Password)
                .await
                .unwrap()
                .as_deref(),
            Some("old-pw")
        );
        // Both the verified scoped key and the unremoved unscoped key exist after Phase 2 failure.
        let after_partial = store.vault_entries();
        assert_eq!(
            after_partial.get(&scoped_1).map(String::as_str),
            Some("old-pw")
        );
        assert_eq!(
            after_partial.get("1/password").map(String::as_str),
            Some("old-pw")
        );

        // Simulate a newer scoped secret written before cleanup completes.
        store.inner.lock().unwrap().fail_set_on_call = None;
        let mut with_newer = after_partial;
        with_newer.insert(scoped_1.clone(), "new-pw".into());
        store.insert_raw(VAULT_ACCOUNT, &encode_vault(&with_newer).unwrap());

        // Next run finishes cleanup without overwriting the newer scoped secret.
        let second = VaultKeychain::with_scope(store.clone(), scope);
        assert_eq!(
            second
                .load(AccountId(1), SecretKind::Password)
                .await
                .unwrap()
                .as_deref(),
            Some("new-pw")
        );
        assert_eq!(
            store.vault_entries(),
            BTreeMap::from([(scoped_1, "new-pw".to_owned())])
        );
    }

    #[tokio::test]
    async fn custom_hyperbox_home_never_steals_or_deletes_default_unscoped_or_legacy_secrets() {
        let store = FakeStore::default();
        let dir = tempfile::tempdir().unwrap();
        let default_home = dir.path().join("default");
        let custom_home = dir.path().join("custom");
        let default_scope = ProfileScope::new(&default_home, &default_home);
        let custom_scope = ProfileScope::new(&custom_home, &default_home);

        // Seed both an unscoped consolidated entry and a pre-consolidation per-secret item.
        store.insert_raw(
            VAULT_ACCOUNT,
            &encode_vault(&BTreeMap::from([(
                "1/password".to_owned(),
                "default-unscoped".into(),
            )]))
            .unwrap(),
        );
        store.insert_raw("2/password", b"default-legacy");

        // A copy with another HYPERBOX_HOME runs before the default profile migrates.
        let custom = VaultKeychain::with_scope(store.clone(), custom_scope.clone());
        assert_eq!(
            custom
                .load(AccountId(1), SecretKind::Password)
                .await
                .unwrap(),
            None
        );
        assert_eq!(
            custom
                .load(AccountId(2), SecretKind::Password)
                .await
                .unwrap(),
            None
        );
        custom
            .store(AccountId(1), SecretKind::Password, "custom-pw")
            .await
            .unwrap();
        custom
            .delete(AccountId(1), SecretKind::Password)
            .await
            .unwrap();
        custom
            .delete(AccountId(2), SecretKind::Password)
            .await
            .unwrap();

        // Neither the default profile's unscoped vault entry nor its legacy item was touched.
        assert_eq!(
            store.vault_entries(),
            BTreeMap::from([("1/password".to_owned(), "default-unscoped".into())])
        );
        assert_eq!(
            store.raw("2/password").as_deref(),
            Some(b"default-legacy".as_slice())
        );

        // Now keep a secret in the custom profile too, and verify the default profile migrates
        // its own secrets without affecting the custom profile's entry.
        custom
            .store(AccountId(1), SecretKind::Password, "custom-pw")
            .await
            .unwrap();
        let default_kc = VaultKeychain::with_scope(store.clone(), default_scope.clone());
        assert_eq!(
            default_kc
                .load(AccountId(1), SecretKind::Password)
                .await
                .unwrap()
                .as_deref(),
            Some("default-unscoped")
        );
        assert_eq!(
            default_kc
                .load(AccountId(2), SecretKind::Password)
                .await
                .unwrap()
                .as_deref(),
            Some("default-legacy")
        );
        assert_eq!(store.raw("2/password"), None);
        assert_eq!(
            store.vault_entries(),
            BTreeMap::from([
                (
                    default_scope.scoped_key(AccountId(1), SecretKind::Password),
                    "default-unscoped".to_owned()
                ),
                (
                    default_scope.scoped_key(AccountId(2), SecretKind::Password),
                    "default-legacy".to_owned()
                ),
                (
                    custom_scope.scoped_key(AccountId(1), SecretKind::Password),
                    "custom-pw".to_owned()
                ),
            ])
        );
    }

    #[tokio::test]
    async fn store_and_delete_clean_up_unscoped_vault_entries_for_default_home() {
        let store = FakeStore::default();
        let dir = tempfile::tempdir().unwrap();
        let default_home = dir.path().join("default");
        let scope = ProfileScope::new(&default_home, &default_home);
        store.insert_raw(
            VAULT_ACCOUNT,
            &encode_vault(&BTreeMap::from([
                ("1/password".to_owned(), "old-1".into()),
                ("2/password".to_owned(), "old-2".into()),
            ]))
            .unwrap(),
        );

        let kc = VaultKeychain::with_scope(store.clone(), scope.clone());
        // Storing account 1 replaces it under the scoped key and removes stale unscoped 1/password.
        kc.store(AccountId(1), SecretKind::Password, "new-1")
            .await
            .unwrap();
        let entries = store.vault_entries();
        assert!(!entries.contains_key("1/password"));
        assert_eq!(
            entries
                .get(&scope.scoped_key(AccountId(1), SecretKind::Password))
                .map(String::as_str),
            Some("new-1")
        );
        assert_eq!(entries.get("2/password").map(String::as_str), Some("old-2"));

        // Deleting unmigrated unscoped account 2 removes it so it cannot resurrect on load.
        kc.delete(AccountId(2), SecretKind::Password).await.unwrap();
        assert!(!store.vault_entries().contains_key("2/password"));
        assert_eq!(
            kc.load(AccountId(2), SecretKind::Password).await.unwrap(),
            None
        );
    }

    #[test]
    fn scope_canonicalizes_symlinks_trailing_slashes_and_nonexistent_homes() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("profile-a");
        let other = dir.path().join("profile-b");

        // Scope computed before the folder exists matches the scope after creation.
        let before_create = ProfileScope::new(&target, &target);
        assert!(before_create.owns_unscoped);
        std::fs::create_dir(&target).unwrap();
        let after_create = ProfileScope::new(&target, &target);
        assert_eq!(before_create, after_create);

        // Trailing slash, dot/dotdot segments, and symlinks all produce the same scope.
        let with_slash = PathBuf::from(format!("{}/", target.display()));
        let with_dots = dir
            .path()
            .join(".")
            .join("tmp")
            .join("..")
            .join("profile-a");
        let link = dir.path().join("link-a");
        std::os::unix::fs::symlink(&target, &link).unwrap();

        assert_eq!(ProfileScope::new(&with_slash, &target), after_create);
        assert_eq!(ProfileScope::new(&with_dots, &target), after_create);
        assert_eq!(ProfileScope::new(&link, &target), after_create);

        // A distinct home folder gets a distinct scope and does not own unscoped entries.
        let other_scope = ProfileScope::new(&other, &target);
        assert_ne!(other_scope.id, after_create.id);
        assert!(!other_scope.owns_unscoped);

        // Default home helper and current-process scope produce valid SHA-256 hex IDs.
        let slug = hyperbox_core::profile::SLUG;
        assert_eq!(
            default_home_in(Some(PathBuf::from("/Users/alice")), PathBuf::from("/tmp")),
            PathBuf::from(format!("/Users/alice/.{slug}"))
        );
        assert_eq!(
            default_home_in(None, PathBuf::from("/tmp")),
            PathBuf::from(format!("/tmp/.{slug}"))
        );
        let current = ProfileScope::current();
        assert_eq!(current.id.len(), 64);
        assert!(
            current
                .id
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );

        // Key classification distinguishes unscoped keys from scoped keys and malformed strings.
        assert!(is_unscoped_key("1/password"));
        assert!(is_unscoped_key("0/booking-api-key"));
        assert!(!is_unscoped_key(
            &after_create.scoped_key(AccountId(1), SecretKind::Password)
        ));
        assert!(!is_unscoped_key("123456/1/password"));
        assert!(!is_unscoped_key("secrets"));
        assert!(!is_unscoped_key("1/"));
        assert!(!is_unscoped_key("/password"));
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
        assert!(!VAULT_ACCOUNT.contains('/'));
        assert_eq!(
            lock_path_in(Some(PathBuf::from("/Users/alice")), PathBuf::from("/tmp")),
            PathBuf::from(format!(
                "/Users/alice/Library/Caches/{SERVICE}/keychain.lock"
            ))
        );
        assert_eq!(
            lock_path_in(None, PathBuf::from("/tmp")),
            PathBuf::from(format!("/tmp/{SERVICE}.keychain.lock"))
        );
    }
}
