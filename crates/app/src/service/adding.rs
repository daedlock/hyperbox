//! Insert the pending flag with the new account, in the same database row. Recovery can
//! then remove exactly the interrupted add, even when another account has the same address.

use hyperbox_core::contract::model::Account;

const PENDING: &str = "hyperbox_setup_pending";

pub fn pending(account: &Account) -> Account {
    let mut pending = account.clone();
    pending.settings[PENDING] = true.into();
    pending
}

pub fn is_pending(account: &Account) -> bool {
    account
        .settings
        .get(PENDING)
        .and_then(|value| value.as_bool())
        == Some(true)
}
