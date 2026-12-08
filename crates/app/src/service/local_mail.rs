//! The mail on this computer (contract v19, docs/adr/0027): the one Account with no server, which
//! holds the mail imported from other apps. The import and export flows (`hyperbox-migrate` and
//! the app's `Migrate` bridge) use only these calls:
//!
//! 1. [`Service::local_account`] with `create: true` before the first batch of a run.
//! 2. [`Service::import_batch`] for each batch (at most 500 messages or 32 MB): the files, then
//!    the rows in one store transaction. A batch done again adds nothing, so a run that starts
//!    again after a stop repeats its last batch safely.
//! 3. [`Service::local_messages`] page by page for an export, folder by folder.
//!
//! Each call does its blocking work (files, SQLite) off the GUI thread, on the mail runtime.

use hyperbox_backends::local::{self, BatchResult, ImportItem};
use hyperbox_core::contract::model::{AccountId, Flags, FolderId, FolderRole, MessageId};
use hyperbox_core::contract::{Error, Result};
use hyperbox_sync::DEFAULT_POLL;

use super::{Service, free_tone};

/// One Message of the Account on this computer, for an export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalMessage {
    /// Its Folder's path from the top, as the import gave it (`["Local Folders", "Invoices"]`).
    pub folder: Vec<String>,
    pub role: Option<FolderRole>,
    /// The Message as it was imported, without the mbox status headers.
    pub raw: Vec<u8>,
    pub flags: Flags,
}

/// One page of [`Service::local_messages`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LocalPage {
    pub messages: Vec<LocalMessage>,
    /// Where the next page starts; `None` after the last page.
    pub next: Option<LocalCursor>,
}

/// A place in the export order: after this Message in this Folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalCursor {
    folder: FolderId,
    message: MessageId,
}

impl Service {
    /// The id of the Account on this computer. Without one, `create` makes it ("On this
    /// computer", with the first free color and a Trash folder) and starts its loop; else
    /// `None`. There is at most one. `Error::Invalid` in the demo for `create`.
    pub async fn local_account(&self, create: bool) -> Result<Option<AccountId>> {
        let _changing = self.account_changes.lock().await;
        let found = self.accounts().into_iter().find(|a| a.is_local());
        if !create {
            return Ok(found.map(|a| a.id));
        }
        if self.backends.local_mail().is_none() {
            return Err(Error::Invalid(
                "The demo cannot keep mail on this computer.".into(),
            ));
        }
        let id = match found {
            Some(account) => account.id,
            None => {
                let tones: Vec<u8> = self.accounts_ref().values().map(|a| a.tone).collect();
                let new = local::account(free_tone(&tones));
                let id = self.engine.add_account(new.clone()).await?;
                let account = hyperbox_core::contract::model::Account { id, ..new };
                self.engine
                    .start(id, self.backends.build(&account)?, DEFAULT_POLL)?;
                self.accounts.send_modify(|map| {
                    map.insert(id, account);
                });
                id
            }
        };
        // Also after a stop between the add and this write.
        self.engine
            .write_local(id, move |store| {
                local::add_folders(store, id, &local::first_folders()).map(drop)
            })
            .await?;
        Ok(Some(id))
    }

    /// Imports one batch into the Account on this computer `account`: its files, then its
    /// Folders and new Messages. A Message the Account has already counts as `existing` and is
    /// left as it is. `Error::Invalid` for another Account; `Error::Storage` when a file cannot
    /// be written (a full disk), with no rows saved.
    pub async fn import_batch(
        &self,
        account: AccountId,
        items: Vec<ImportItem>,
    ) -> Result<BatchResult> {
        let mailbox = self.local_mailbox(account)?;
        let batch = tokio::task::spawn_blocking(move || local::prepare(&mailbox, account, &items))
            .await
            .map_err(|e| Error::Storage(format!("an import task stopped: {e}")))??;
        self.engine
            .write_local(account, move |store| batch.save(store))
            .await
    }

    /// At most `limit` Messages of the Account on this computer from `from` (`None`: the first
    /// page), Folder by Folder in the order they were made, each Folder's Messages in the order
    /// they were imported. A Message in two Folders comes once in each. `Error::NotFound` when a
    /// Message's file is gone.
    pub async fn local_messages(
        &self,
        account: AccountId,
        from: Option<LocalCursor>,
        limit: u32,
    ) -> Result<LocalPage> {
        let mailbox = self.local_mailbox(account)?;
        let after = from.map(|c| (c.folder, c.message));
        let read = self
            .store_read(move |store| {
                use hyperbox_core::contract::store::Store;
                Ok((
                    store.folder_messages(account, after, limit)?,
                    store.folders(account)?,
                ))
            })
            .await;
        let Some(read) = read else {
            return Ok(LocalPage::default());
        };
        let (rows, folders) = read?;
        tokio::task::spawn_blocking(move || {
            let next = rows.last().map(|last| LocalCursor {
                folder: last.folder,
                message: last.message,
            });
            let mut messages = Vec::with_capacity(rows.len());
            for row in rows {
                let folder = folders.iter().find(|f| f.id == row.folder);
                messages.push(LocalMessage {
                    folder: folder
                        .and_then(|f| local::folder_path(&f.remote_id))
                        .or_else(|| folder.map(|f| vec![f.name.clone()]))
                        .unwrap_or_default(),
                    role: folder.and_then(|f| f.role),
                    raw: mailbox.read(&row.remote_id)?,
                    flags: row.flags,
                });
            }
            Ok(LocalPage { messages, next })
        })
        .await
        .map_err(|e| Error::Storage(format!("an export task stopped: {e}")))?
    }

    /// Deletes Messages of the Account on this computer for good: the rows first, then their
    /// files. A stop between the two leaves only files with no row, which the next start
    /// removes. Returns how many went (a Message with a queued action stays).
    pub async fn remove_local_messages(
        &self,
        account: AccountId,
        remote_ids: Vec<String>,
    ) -> Result<usize> {
        let mailbox = self.local_mailbox(account)?;
        let gone = self.engine.remove_local(account, remote_ids).await?;
        tokio::task::spawn_blocking(move || {
            for id in &gone {
                mailbox.remove(id)?;
            }
            Ok(gone.len())
        })
        .await
        .map_err(|e| Error::Storage(format!("a file removal stopped: {e}")))?
    }

    fn local_mailbox(&self, account: AccountId) -> Result<local::LocalMailbox> {
        if !self.account(account).is_some_and(|a| a.is_local()) {
            return Err(Error::Invalid(
                "Only the account on this computer keeps mail on this computer.".into(),
            ));
        }
        self.backends
            .local_mail()
            .map(|mailbox| (*mailbox).clone())
            .ok_or_else(|| Error::Invalid("The demo cannot keep mail on this computer.".into()))
    }
}

/// The start sweep: removes the files of the mailbox in `data` that no row names. It runs once
/// the store is open and before any import can start.
pub(super) async fn sweep(engine: &hyperbox_sync::Engine, data: &std::path::Path) {
    let mailbox = local::LocalMailbox::new(data);
    match engine
        .read(move |store| local::sweep(&mailbox, store))
        .await
    {
        Ok(0) => {}
        Ok(n) => log::info!("removed {n} files of mail on this computer that no message names"),
        Err(e) => log::warn!("the files of the mail on this computer were not checked: {e}"),
    }
}

#[cfg(test)]
mod tests;
