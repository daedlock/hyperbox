//! Only the keyring holds the PKCS#12 path and password. Reopen the file
//! for each send so a missing, replaced or expired key cannot silently sign.
use super::*;
use hyperbox_core::contract::BoxFuture;
use hyperbox_mime::smime::Identity;
use sha2::{Digest, Sha256};
use std::io::Read;
use zeroize::Zeroizing;

pub(super) struct Keys(pub Arc<dyn Secrets>);

fn missing() -> Error {
    Error::Invalid("Select an S/MIME certificate in Settings under Accounts.".into())
}

async fn open(record: Zeroizing<String>, email: String) -> Result<(Identity, String)> {
    tokio::task::spawn_blocking(move || {
        let (expected, rest) = record.split_once('\0').ok_or_else(missing)?;
        let (file, password) = rest.split_once('\0').ok_or_else(missing)?;
        let path = crate::file_url::local_path(file);
        let metadata = path.metadata().map_err(|_| missing())?;
        if !metadata.is_file() || metadata.len() > 4 * 1024 * 1024 {
            return Err(missing());
        }
        let mut bytes = Zeroizing::new(Vec::with_capacity(metadata.len() as usize));
        std::fs::File::open(path)
            .map_err(|_| missing())?
            .take(4 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| missing())?;
        let digest = format!("{:x}", Sha256::digest(&*bytes));
        if bytes.len() > 4 * 1024 * 1024 || (!expected.is_empty() && expected != digest) {
            return Err(missing());
        }
        Ok((Identity::load(&bytes, password, &email)?, digest))
    })
    .await
    .map_err(|_| missing())?
}

impl hyperbox_sync::SigningKeys for Keys {
    fn identity(&self, account: AccountId, email: String) -> BoxFuture<'_, Result<Identity>> {
        Box::pin(async move {
            let record = self
                .0
                .load(account, SecretKind::Smime)
                .await
                .map_err(|_| missing())?
                .ok_or_else(missing)?;
            open(Zeroizing::new(record), email).await.map(|(id, _)| id)
        })
    }
}

impl Service {
    pub(crate) async fn configure_smime(
        &self,
        id: AccountId,
        file: String,
        password: Zeroizing<String>,
    ) -> Result<()> {
        let _changing = self.account_changes.lock().await;
        let account = self.account(id).ok_or_else(missing)?;
        let keys = self.secrets.as_ref().ok_or_else(missing)?;
        if file.is_empty() {
            return keys.delete(id, SecretKind::Smime).await;
        }
        if file.contains('\0') {
            return Err(missing());
        }
        let mut record = Zeroizing::new(format!("\0{file}\0{}", password.as_str()));
        let (_, digest) = open(record.clone(), account.address).await?;
        record.insert_str(0, &digest);
        keys.store(id, SecretKind::Smime, &record).await
    }
}
