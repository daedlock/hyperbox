//! Which Folder each Account's sync watches while lists show mail. The engine watches one Folder
//! per Account (`Engine::select_folder`), but several lists can be open at once: the Board has a
//! list for each Account, and the mailbox list stays behind it. A list claims the Folder it shows
//! and drops the claim when it closes. The newest claim of an Account is the one watched; when it
//! goes, the one before it is watched again, so a list that closes never ends the watch of another.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use hyperbox_core::contract::model::AccountId;

use crate::service::service;

static CLAIMS: LazyLock<Mutex<Claims>> = LazyLock::new(Mutex::default);

fn claims() -> MutexGuard<'static, Claims> {
    CLAIMS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The open claims of each Account, oldest first.
#[derive(Default)]
struct Claims {
    last: u64,
    open: HashMap<AccountId, Vec<(u64, String)>>,
}

impl Claims {
    fn add(&mut self, account: AccountId, folder: String) -> u64 {
        self.last += 1;
        self.open
            .entry(account)
            .or_default()
            .push((self.last, folder));
        self.last
    }

    fn remove(&mut self, account: AccountId, claim: u64) {
        if let Some(open) = self.open.get_mut(&account) {
            open.retain(|(id, _)| *id != claim);
            if open.is_empty() {
                self.open.remove(&account);
            }
        }
    }

    /// The Folder to watch: the newest claim's.
    fn watched(&self, account: AccountId) -> Option<String> {
        let (_, folder) = self.open.get(&account)?.last()?;
        Some(folder.clone())
    }

    /// Tells the engine; the same Folder again changes nothing there.
    fn watch(&self, account: AccountId) {
        service()
            .engine
            .select_folder(account, self.watched(account));
    }
}

/// A list shows this Folder, until the claim is dropped.
pub struct FolderClaim {
    account: AccountId,
    id: u64,
}

impl FolderClaim {
    pub fn new(account: AccountId, folder: String) -> Self {
        let mut claims = claims();
        let id = claims.add(account, folder);
        claims.watch(account);
        Self { account, id }
    }
}

impl Drop for FolderClaim {
    fn drop(&mut self) {
        let mut claims = claims();
        claims.remove(self.account, self.id);
        claims.watch(self.account);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: AccountId = AccountId(1);
    const HOME: AccountId = AccountId(2);

    /// The Board opens over a list on Travel, then closes: Travel is watched again, not nothing.
    #[test]
    fn a_list_that_closes_gives_the_watch_back_to_the_one_behind_it() {
        let mut claims = Claims::default();
        claims.add(WORK, "Travel".into());
        let column = claims.add(WORK, "INBOX".into());
        assert_eq!(claims.watched(WORK).as_deref(), Some("INBOX"));
        claims.remove(WORK, column);
        assert_eq!(claims.watched(WORK).as_deref(), Some("Travel"));
    }

    /// The mailbox list changes its view before the Board's columns are gone, and the reverse: in
    /// both orders the list still open keeps its watch.
    #[test]
    fn a_list_that_closes_late_does_not_end_the_watch_of_a_newer_one() {
        let mut claims = Claims::default();
        let column = claims.add(WORK, "INBOX".into());
        let list = claims.add(WORK, "SENT".into());
        claims.remove(WORK, column);
        assert_eq!(claims.watched(WORK).as_deref(), Some("SENT"));
        claims.remove(WORK, list);
        assert_eq!(claims.watched(WORK), None);
    }

    #[test]
    fn accounts_do_not_share_claims() {
        let mut claims = Claims::default();
        let work = claims.add(WORK, "INBOX".into());
        claims.add(HOME, "INBOX".into());
        claims.remove(HOME, work);
        claims.remove(WORK, work);
        assert_eq!(claims.watched(WORK), None);
        assert_eq!(claims.watched(HOME).as_deref(), Some("INBOX"));
    }
}
