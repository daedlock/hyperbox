//! The Google calendar grants and the OAuth client that issued each one.
//!
//! A refresh token works only with the client that issued it: Google answers
//! `unauthorized_client` for a grant of another client. Hyperbox changed its Google client
//! once (2026-11-28), and grants of the old client stayed in the keyring. So each calendar
//! grant is kept with the id of its client ([`SecretKind::client_record`]); a grant of
//! another client counts as missing and is removed. A grant saved before the client was
//! recorded is unknown: it is used, and its first refusal removes it.

use hyperbox_core::contract::Result;
use hyperbox_core::contract::model::AccountId;

use crate::secrets::{SecretKind, Secrets};

/// The calendar grants, which have a client record.
pub const CALENDAR: [SecretKind; 2] = [
    SecretKind::CalendarRefreshToken,
    SecretKind::CalendarWriteRefreshToken,
];

impl SecretKind {
    /// Where the id of the client that issued this grant is kept; `None` for a kind that has
    /// no record.
    pub fn client_record(self) -> Option<SecretKind> {
        match self {
            SecretKind::CalendarRefreshToken => Some(SecretKind::CalendarRefreshTokenClient),
            SecretKind::CalendarWriteRefreshToken => {
                Some(SecretKind::CalendarWriteRefreshTokenClient)
            }
            _ => None,
        }
    }
}

/// Saves `grant` and the `client` id that issued it.
pub async fn keep(
    secrets: &dyn Secrets,
    account: AccountId,
    kind: SecretKind,
    grant: &str,
    client: &str,
) -> Result<()> {
    secrets.store(account, kind, grant).await?;
    if let Some(record) = kind.client_record() {
        secrets.store(account, record, client).await?;
    }
    Ok(())
}

/// The grant for `client`. `None` when there is none, or when another client issued it: that
/// grant is removed, so a new consent replaces it.
pub async fn load(
    secrets: &dyn Secrets,
    account: AccountId,
    kind: SecretKind,
    client: &str,
) -> Result<Option<String>> {
    if from_other_client(secrets, account, kind, client).await? {
        forget(secrets, account, kind).await?;
        return Ok(None);
    }
    secrets.load(account, kind).await
}

/// Removes a grant and its client record.
pub async fn forget(secrets: &dyn Secrets, account: AccountId, kind: SecretKind) -> Result<()> {
    secrets.delete(account, kind).await?;
    if let Some(record) = kind.client_record() {
        secrets.delete(account, record).await?;
    }
    Ok(())
}

/// The calendar grants that a client other than `client` issued (after a sign-in, the caller
/// ends their sessions, then [`forget`]s them).
pub async fn other_clients(
    secrets: &dyn Secrets,
    account: AccountId,
    client: &str,
) -> Result<Vec<SecretKind>> {
    let mut found = Vec::new();
    for kind in CALENDAR {
        if from_other_client(secrets, account, kind, client).await? {
            found.push(kind);
        }
    }
    Ok(found)
}

async fn from_other_client(
    secrets: &dyn Secrets,
    account: AccountId,
    kind: SecretKind,
    client: &str,
) -> Result<bool> {
    let Some(record) = kind.client_record() else {
        return Ok(false);
    };
    Ok(secrets
        .load(account, record)
        .await?
        .is_some_and(|issuer| issuer != client))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::MemorySecrets;

    const ID: AccountId = AccountId(4);
    const NEW: &str = "new-client.apps.example.com";
    const OLD: &str = "old-client.apps.example.com";

    fn run<T>(f: impl std::future::Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(f)
    }

    #[test]
    fn a_grant_of_another_client_counts_as_missing_and_goes() {
        run(async {
            let secrets = MemorySecrets::new();
            let kind = SecretKind::CalendarWriteRefreshToken;
            keep(&secrets, ID, kind, "old-grant", OLD).await.unwrap();
            assert_eq!(load(&secrets, ID, kind, NEW).await.unwrap(), None);
            // Removed with its record: the old client's grant is gone for good.
            assert_eq!(secrets.load(ID, kind).await.unwrap(), None);
            assert_eq!(load(&secrets, ID, kind, OLD).await.unwrap(), None);

            keep(&secrets, ID, kind, "new-grant", NEW).await.unwrap();
            assert_eq!(
                load(&secrets, ID, kind, NEW).await.unwrap().as_deref(),
                Some("new-grant")
            );
        });
    }

    #[test]
    fn a_grant_without_a_record_is_kept_until_its_first_refusal() {
        run(async {
            let secrets = MemorySecrets::new();
            let kind = SecretKind::CalendarRefreshToken;
            secrets.store(ID, kind, "unknown-grant").await.unwrap();
            assert_eq!(
                load(&secrets, ID, kind, NEW).await.unwrap().as_deref(),
                Some("unknown-grant")
            );
            assert!(other_clients(&secrets, ID, NEW).await.unwrap().is_empty());
            assert!(secrets.load(ID, kind).await.unwrap().is_some());
        });
    }

    #[test]
    fn a_sign_in_finds_only_the_grants_of_another_client() {
        run(async {
            let secrets = MemorySecrets::new();
            keep(&secrets, ID, SecretKind::CalendarRefreshToken, "read", NEW)
                .await
                .unwrap();
            keep(
                &secrets,
                ID,
                SecretKind::CalendarWriteRefreshToken,
                "events",
                OLD,
            )
            .await
            .unwrap();
            secrets
                .store(ID, SecretKind::RefreshToken, "mail")
                .await
                .unwrap();
            let found = other_clients(&secrets, ID, NEW).await.unwrap();
            assert_eq!(found, [SecretKind::CalendarWriteRefreshToken]);
            forget(&secrets, ID, found[0]).await.unwrap();
            let left = |kind| secrets.load(ID, kind);
            assert_eq!(
                left(SecretKind::CalendarRefreshToken)
                    .await
                    .unwrap()
                    .as_deref(),
                Some("read")
            );
            assert_eq!(
                left(SecretKind::CalendarWriteRefreshToken).await.unwrap(),
                None
            );
            assert_eq!(
                left(SecretKind::CalendarWriteRefreshTokenClient)
                    .await
                    .unwrap(),
                None
            );
            assert_eq!(
                left(SecretKind::RefreshToken).await.unwrap().as_deref(),
                Some("mail")
            );
        });
    }
}
