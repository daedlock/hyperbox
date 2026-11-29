//! How far back a full sync goes: the Account's `sync_days` setting.

use hyperbox_core::contract::model::Account;

/// Days of mail a first sync downloads (owner, 2026-11-11: as GNOME Geary does). Older mail
/// comes when a list reaches its end. The Account's `sync_days` setting changes it (HB-065).
pub const SYNC_DAYS: u32 = 14;
const SYNC_DAYS_KEY: &str = "sync_days";
/// The `sync_days` value for all mail.
const ALL_MAIL: &str = "all";

/// How far back a full sync goes: the Account's `sync_days` setting (Settings › Accounts, "Sync
/// window"): a number of days, or `"all"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncWindow {
    Days(u32),
    All,
}

impl SyncWindow {
    /// The Account's window; [`SYNC_DAYS`] when the setting is missing or not valid.
    pub fn of(account: &Account) -> Self {
        let value = account.settings.get(SYNC_DAYS_KEY);
        if value.and_then(serde_json::Value::as_str) == Some(ALL_MAIL) {
            return Self::All;
        }
        let days = value
            .and_then(serde_json::Value::as_u64)
            .and_then(|days| u32::try_from(days).ok())
            .filter(|&days| days > 0)
            .unwrap_or(SYNC_DAYS);
        Self::Days(days)
    }

    /// Parses the bridge's text: a number of days, or `"all"`.
    pub fn parse(text: &str) -> Option<Self> {
        if text == ALL_MAIL {
            return Some(Self::All);
        }
        text.parse().ok().filter(|&d| d > 0).map(Self::Days)
    }

    /// The bridge's text, as [`SyncWindow::parse`] reads it.
    pub fn text(self) -> String {
        match self {
            Self::Days(days) => days.to_string(),
            Self::All => ALL_MAIL.to_owned(),
        }
    }

    /// Puts this window in an Account's `settings`.
    pub fn apply(self, settings: &mut serde_json::Value) {
        if !settings.is_object() {
            *settings = serde_json::json!({});
        }
        settings[SYNC_DAYS_KEY] = match self {
            Self::Days(days) => days.into(),
            Self::All => ALL_MAIL.into(),
        };
    }
}
