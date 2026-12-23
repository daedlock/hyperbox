//! The display order of connected Accounts, stored in `account.settings["sort_order"]`.
//!
//! Accounts with an explicit `sort_order` appear first in ascending order. Accounts without one
//! (upgraded stores or freshly added accounts before any reorder) keep the deterministic fallback
//! order `(tone, id)` after explicitly ordered accounts.

use std::collections::{HashMap, HashSet};

use hyperbox_core::contract::model::{Account, AccountId};
use hyperbox_core::contract::{Error, Result};
use serde_json::{Value, json};

const SORT_ORDER: &str = "sort_order";

/// The explicit display position stored in `account.settings`, if any.
pub fn position(account: &Account) -> Option<u64> {
    account.settings.get(SORT_ORDER).and_then(Value::as_u64)
}

/// Returns `settings` with `sort_order` set to `position`.
pub fn with_position(settings: &Value, position: u64) -> Value {
    let mut settings = settings.clone();
    if !settings.is_object() {
        settings = json!({});
    }
    settings[SORT_ORDER] = json!(position);
    settings
}

/// Sorts accounts in place by custom `sort_order`, then deterministically by `(tone, id)`.
pub fn sort(accounts: &mut [Account]) {
    accounts.sort_by_key(|a| {
        let pos = position(a);
        (pos.is_none(), pos.unwrap_or(u64::MAX), a.tone, a.id)
    });
}

/// Next append position when at least one existing account already has an explicit `sort_order`.
/// Returns `None` when no custom order has been saved yet.
pub fn next_position<'a>(accounts: impl IntoIterator<Item = &'a Account>) -> Option<u64> {
    accounts
        .into_iter()
        .filter_map(position)
        .max()
        .map(|max| max.saturating_add(1))
}

/// Parses a JSON array of positive integer account IDs (`[1, 2, 3]`) from QML.
pub fn parse_ids(json: &str) -> Result<Vec<AccountId>> {
    let value: Value = serde_json::from_str(json)
        .map_err(|_| Error::Invalid("Account order is not valid.".into()))?;
    let Some(items) = value.as_array() else {
        return Err(Error::Invalid("Account order is not valid.".into()));
    };
    let mut ids = Vec::with_capacity(items.len());
    for item in items {
        let Some(raw) = item.as_i64().filter(|&id| id > 0) else {
            return Err(Error::Invalid("Account order is not valid.".into()));
        };
        ids.push(AccountId(raw));
    }
    Ok(ids)
}

/// Validates `order` against `current` and returns the updated accounts with dense `0..n`
/// `sort_order` values, or `Ok(None)` when `current` already matches `order` with dense positions.
pub fn reorder(current: &[Account], order: &[AccountId]) -> Result<Option<Vec<Account>>> {
    let mut seen = HashSet::with_capacity(order.len());
    for &id in order {
        if !seen.insert(id) {
            return Err(Error::Invalid(
                "Account order contains a duplicate account.".into(),
            ));
        }
    }
    let by_id: HashMap<AccountId, &Account> = current.iter().map(|a| (a.id, a)).collect();
    for &id in order {
        if !by_id.contains_key(&id) {
            return Err(Error::NotFound("This account is removed.".into()));
        }
    }
    if order.len() != current.len() {
        return Err(Error::Invalid(
            "Account order must include every account.".into(),
        ));
    }
    let already_dense = current
        .iter()
        .zip(order.iter())
        .enumerate()
        .all(|(idx, (account, &id))| account.id == id && position(account) == Some(idx as u64));
    if already_dense {
        return Ok(None);
    }
    let updated = order
        .iter()
        .enumerate()
        .map(|(idx, id)| {
            let account = by_id[id];
            Account {
                settings: with_position(&account.settings, idx as u64),
                ..account.clone()
            }
        })
        .collect();
    Ok(Some(updated))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyperbox_demo::demo_accounts;

    fn sample_accounts() -> Vec<Account> {
        demo_accounts()
            .into_iter()
            .enumerate()
            .map(|(i, mut a)| {
                a.id = AccountId((i + 1) as i64);
                a.tone = (i + 1) as u8;
                a
            })
            .collect()
    }

    #[test]
    fn sort_falls_back_to_tone_and_id_when_unset() {
        let mut accounts = sample_accounts();
        accounts.reverse();
        sort(&mut accounts);
        let ids: Vec<i64> = accounts.iter().map(|a| a.id.0).collect();
        assert_eq!(ids, vec![1, 2, 3]);
    }

    #[test]
    fn sort_uses_explicit_positions_and_appends_unordered_accounts() {
        let mut accounts = sample_accounts();
        accounts[2].settings = with_position(&accounts[2].settings, 0);
        accounts[0].settings = with_position(&accounts[0].settings, 1);
        // accounts[1] has no sort_order: appends after explicitly ordered accounts.
        sort(&mut accounts);
        let ids: Vec<i64> = accounts.iter().map(|a| a.id.0).collect();
        assert_eq!(ids, vec![3, 1, 2]);
    }

    #[test]
    fn position_ignores_non_integer_and_negative_values() {
        let mut account = sample_accounts().remove(0);
        for bad in [json!(-1), json!(1.5), json!("0"), json!(null), json!(true)] {
            account.settings = json!({ "sort_order": bad });
            assert_eq!(position(&account), None);
        }
        account.settings = json!({ "sort_order": 4 });
        assert_eq!(position(&account), Some(4));
    }

    #[test]
    fn reorder_assigns_dense_positions_and_preserves_other_settings() {
        let current = sample_accounts();
        let updated = reorder(&current, &[AccountId(3), AccountId(1), AccountId(2)])
            .unwrap()
            .expect("reorder should produce updates");
        let pairs: Vec<(i64, Option<u64>)> =
            updated.iter().map(|a| (a.id.0, position(a))).collect();
        assert_eq!(pairs, vec![(3, Some(0)), (1, Some(1)), (2, Some(2))]);
        assert_eq!(updated[0].settings["demo"], json!(true));

        // Second identical reorder is a clean no-op.
        assert_eq!(
            reorder(&updated, &[AccountId(3), AccountId(1), AccountId(2)]).unwrap(),
            None
        );
    }

    #[test]
    fn reorder_rejects_duplicate_unknown_and_missing_ids() {
        let current = sample_accounts();
        assert!(matches!(
            reorder(&current, &[AccountId(1), AccountId(1), AccountId(2)]),
            Err(Error::Invalid(_))
        ));
        assert!(matches!(
            reorder(&current, &[AccountId(1), AccountId(2), AccountId(99)]),
            Err(Error::NotFound(_))
        ));
        assert!(matches!(
            reorder(&current, &[AccountId(1), AccountId(2)]),
            Err(Error::Invalid(_))
        ));
    }

    #[test]
    fn parse_ids_rejects_invalid_payloads() {
        assert_eq!(
            parse_ids("[3, 1, 2]").unwrap(),
            vec![AccountId(3), AccountId(1), AccountId(2)]
        );
        for bad in ["", "{}", "[1, \"2\"]", "[1.5]", "[0]", "[-1]", "not json"] {
            assert!(matches!(parse_ids(bad), Err(Error::Invalid(_))), "{bad}");
        }
    }

    #[test]
    fn next_position_appends_only_after_custom_order_exists() {
        let mut accounts = sample_accounts();
        assert_eq!(next_position(&accounts), None);
        accounts[0].settings = with_position(&accounts[0].settings, 0);
        accounts[1].settings = with_position(&accounts[1].settings, 2);
        assert_eq!(next_position(&accounts), Some(3));
    }
}
