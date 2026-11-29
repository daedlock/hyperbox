//! The in-memory secrets backend through the `Secrets` trait. The real keyring is never used.

use hyperbox_auth::{MemorySecrets, SecretKind, Secrets};
use hyperbox_core::contract::model::AccountId;

#[tokio::test]
async fn store_load_replace_and_delete() {
    let secrets: Box<dyn Secrets> = Box::new(MemorySecrets::new());
    let account = AccountId(1);

    assert_eq!(
        secrets.load(account, SecretKind::Password).await.unwrap(),
        None
    );
    secrets
        .store(account, SecretKind::Password, "first")
        .await
        .unwrap();
    secrets
        .store(account, SecretKind::Password, "second")
        .await
        .unwrap();
    assert_eq!(
        secrets.load(account, SecretKind::Password).await.unwrap(),
        Some("second".into())
    );

    secrets.delete(account, SecretKind::Password).await.unwrap();
    assert_eq!(
        secrets.load(account, SecretKind::Password).await.unwrap(),
        None
    );
    // Deleting again is fine.
    secrets.delete(account, SecretKind::Password).await.unwrap();
}

#[tokio::test]
async fn accounts_and_kinds_are_apart() {
    let secrets = MemorySecrets::new();
    secrets
        .store(AccountId(1), SecretKind::RefreshToken, "token-1")
        .await
        .unwrap();
    secrets
        .store(AccountId(2), SecretKind::RefreshToken, "token-2")
        .await
        .unwrap();
    secrets
        .store(AccountId(1), SecretKind::Password, "password-1")
        .await
        .unwrap();

    secrets
        .delete(AccountId(1), SecretKind::Password)
        .await
        .unwrap();
    assert_eq!(
        secrets
            .load(AccountId(1), SecretKind::RefreshToken)
            .await
            .unwrap(),
        Some("token-1".into())
    );
    assert_eq!(
        secrets
            .load(AccountId(2), SecretKind::RefreshToken)
            .await
            .unwrap(),
        Some("token-2".into())
    );
    assert_eq!(
        secrets
            .load(AccountId(2), SecretKind::Password)
            .await
            .unwrap(),
        None
    );
}
