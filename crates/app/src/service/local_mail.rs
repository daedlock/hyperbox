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
//! Each call does its blocking work (files, SQLite) off the GUI thread, on the mail runtime. The
//! calls that write or remove files take one lock (`local_writes`): an import that finds a file
//! there already must not race a delete of that file, or its new row would have no file.

use std::path::Path;

use hyperbox_backends::local::{self, BatchResult, ImportItem, LocalMailbox};
use hyperbox_core::contract::model::{Account, AccountId, Flags, FolderId, FolderRole, MessageId};
use hyperbox_core::contract::{Error, Result};
use hyperbox_sync::{DEFAULT_POLL, Engine};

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

/// A Message of the page whose file is gone (a cleaner tool, a backup restore): the export
/// goes on without it and names it as a problem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingMessage {
    pub folder: Vec<String>,
    pub subject: String,
}

/// One page of [`Service::local_messages`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LocalPage {
    pub messages: Vec<LocalMessage>,
    pub missing: Vec<MissingMessage>,
    /// Where the next page starts; `None` after the last page.
    pub next: Option<LocalCursor>,
}

/// The import batch size that the recovery of found files uses (ADR 0027: at most 500).
const RECOVERY_BATCH: usize = 500;

/// A place in the export order: after this Message in this Folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalCursor {
    folder: FolderId,
    message: MessageId,
}

impl Service {
    /// The id of the Account on this computer. Without one, `create` makes it ("On this
    /// computer", with the first free color, a Trash and an Archive folder) and starts its loop;
    /// else `None`. There is at most one. A new Account takes back the files of a lost store
    /// ([`settle`]). `Error::Invalid` in the demo for `create`.
    pub async fn local_account(&self, create: bool) -> Result<Option<AccountId>> {
        let _changing = self.account_changes.lock().await;
        let found = self.accounts().into_iter().find(|a| a.is_local());
        if !create {
            return Ok(found.map(|a| a.id));
        }
        let mailbox = self
            .backends
            .local_mail()
            .ok_or_else(|| Error::Invalid("The demo cannot keep mail on this computer.".into()))?;
        let _writing = self.local_writes.lock().await;
        let id = match found {
            Some(account) => account.id,
            None => {
                // The files of a removed Account go before a new one can take them back.
                settle(&self.engine, &mailbox).await?;
                let tones: Vec<u8> = self.accounts_ref().values().map(|a| a.tone).collect();
                let new = local::account(free_tone(&tones));
                let id = self.engine.add_account(new.clone()).await?;
                let account = Account { id, ..new };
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
        settle(&self.engine, &mailbox).await?;
        Ok(Some(id))
    }

    /// Imports one batch into the Account on this computer `account`: its files, then its
    /// Folders and new Messages. A Message the Account has already counts as `existing`: its
    /// flags stay, and it gets the batch's Folders. `Error::Invalid` for another Account;
    /// `Error::Storage` when a file cannot be written (a full disk), with no rows saved.
    pub async fn import_batch(
        &self,
        account: AccountId,
        items: Vec<ImportItem>,
    ) -> Result<BatchResult> {
        let mailbox = self.local_mailbox(account)?;
        let _writing = self.local_writes.lock().await;
        let batch = tokio::task::spawn_blocking(move || local::prepare(&mailbox, account, &items))
            .await
            .map_err(|e| Error::Storage(format!("an import task stopped: {e}")))??;
        self.engine
            .write_local(account, move |store| batch.save(store))
            .await
    }

    /// At most `limit` Messages of the Account on this computer from `from` (`None`: the first
    /// page), Folder by Folder in the order they were made, each Folder's Messages in the order
    /// they were imported. A Message in two Folders comes once in each. A Message whose file is
    /// gone is in [`LocalPage::missing`], and the page goes on without it.
    pub async fn local_messages(
        &self,
        account: AccountId,
        from: Option<LocalCursor>,
        limit: u32,
    ) -> Result<LocalPage> {
        use hyperbox_core::contract::store::Store;
        let mailbox = self.local_mailbox(account)?;
        let after = from.map(|c| (c.folder, c.message));
        let read = self
            .store_read(move |store| {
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
        let (mut page, gone) = tokio::task::spawn_blocking(move || {
            let next = rows.last().map(|last| LocalCursor {
                folder: last.folder,
                message: last.message,
            });
            let mut page = LocalPage {
                next,
                ..LocalPage::default()
            };
            let mut gone = Vec::new();
            for row in rows {
                let folder = folders.iter().find(|f| f.id == row.folder);
                let path = folder
                    .and_then(|f| local::folder_path(&f.remote_id))
                    .or_else(|| folder.map(|f| vec![f.name.clone()]))
                    .unwrap_or_default();
                match mailbox.read(&row.remote_id) {
                    Ok(raw) => page.messages.push(LocalMessage {
                        folder: path,
                        role: folder.and_then(|f| f.role),
                        raw,
                        flags: row.flags,
                    }),
                    Err(Error::NotFound(_)) => gone.push((path, row.message)),
                    Err(e) => return Err(e),
                }
            }
            Ok((page, gone))
        })
        .await
        .map_err(|e| Error::Storage(format!("an export task stopped: {e}")))??;
        if !gone.is_empty() {
            let ids: Vec<MessageId> = gone.iter().map(|(_, id)| *id).collect();
            let subjects = self
                .store_read(move |store| {
                    ids.into_iter()
                        .map(|id| Ok(store.message(id)?.1.subject))
                        .collect::<Result<Vec<String>>>()
                })
                .await
                .unwrap_or_else(|| Ok(Vec::new()))?;
            page.missing = gone
                .into_iter()
                .zip(subjects)
                .map(|((folder, _), subject)| MissingMessage { folder, subject })
                .collect();
        }
        Ok(page)
    }

    /// Deletes Messages of the Account on this computer for good: a journal of them, the rows,
    /// then their files. A stop on the way leaves only files with no row that the journal names,
    /// which the next start removes. Returns how many went (a Message with a queued action
    /// stays).
    pub async fn remove_local_messages(
        &self,
        account: AccountId,
        remote_ids: Vec<String>,
    ) -> Result<usize> {
        let mailbox = self.local_mailbox(account)?;
        let _writing = self.local_writes.lock().await;
        let journal = {
            let mailbox = mailbox.clone();
            let ids = remote_ids.clone();
            tokio::task::spawn_blocking(move || mailbox.journal(&ids))
                .await
                .map_err(|e| Error::Storage(format!("a journal write stopped: {e}")))??
        };
        let gone = self.engine.remove_local(account, remote_ids).await?;
        tokio::task::spawn_blocking(move || {
            for id in &gone {
                mailbox.remove(id)?;
            }
            journal.done();
            Ok(gone.len())
        })
        .await
        .map_err(|e| Error::Storage(format!("a file removal stopped: {e}")))?
    }

    /// The number of Messages of the Account on this computer `account`, for the remove dialog:
    /// they are on no server. 0 for another Account.
    pub async fn local_message_count(&self, account: AccountId) -> usize {
        use hyperbox_core::contract::store::Store;
        if !self.account(account).is_some_and(|a| a.is_local()) {
            return 0;
        }
        match self
            .store_read(move |store| Ok(store.remote_ids(account)?.len()))
            .await
        {
            Some(Ok(n)) => n,
            Some(Err(e)) => {
                log::warn!("the mail on this computer was not counted: {e}");
                0
            }
            None => 0,
        }
    }

    /// Removes the Account on this computer `account` with its files: the mark that gives the
    /// files up, the Account, then the files. A stop after the mark and before the store
    /// change keeps the files (the Account is still there); a stop after it leaves the files to
    /// the next start.
    pub(super) async fn remove_local_account(&self, account: AccountId) -> Result<()> {
        let mailbox = self.local_mailbox(account)?;
        let _writing = self.local_writes.lock().await;
        if let Some(data) = self.data_dir().map(Path::to_path_buf) {
            let importing = tokio::task::spawn_blocking(move || import_unfinished(&data))
                .await
                .map_err(|e| Error::Storage(format!("an import state read stopped: {e}")))??;
            if importing {
                return Err(Error::Rejected(
                    "Hyperbox is importing mail into this account. Cancel the import first, then \
                     remove the account."
                        .into(),
                ));
            }
        }
        {
            let mailbox = mailbox.clone();
            tokio::task::spawn_blocking(move || mailbox.give_up())
                .await
                .map_err(|e| Error::Storage(format!("a file write stopped: {e}")))??;
        }
        self.engine.remove_account(account).await?;
        if let Err(e) = settle(&self.engine, &mailbox).await {
            log::warn!("the files of the removed mail on this computer go at the next start: {e}");
        }
        Ok(())
    }

    fn local_mailbox(&self, account: AccountId) -> Result<LocalMailbox> {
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

/// An import into the Account on this computer runs or waits for Continue (`<data>/import.sqlite`,
/// docs/adr/0027): the Account stays while it does, or the import would go on into a new one
/// with only the rest of its mail.
fn import_unfinished(data: &Path) -> Result<bool> {
    let path = data.join("import.sqlite");
    if !path.exists() {
        return Ok(false);
    }
    let state = hyperbox_migrate::RunState::open(&path)
        .map_err(|e| Error::Storage(format!("the import state did not open: {e}")))?;
    state
        .unfinished()
        .map(|run| run.is_some())
        .map_err(|e| Error::Storage(format!("the import state did not read: {e}")))
}

/// Puts the files of the mailbox and the store in order ([`local::sweep`]): it removes the files
/// that a cut import or delete left and, after the Account was removed, all of them. Files that
/// nothing gave up come back to the Account on this computer ([`local::recovered`]); with no such
/// Account they stay until one is made. Runs at start, once the store is open and before any
/// import can start, and when the Account is made or removed.
pub(super) async fn settle(engine: &Engine, mailbox: &LocalMailbox) -> Result<()> {
    let swept = {
        let mailbox = mailbox.clone();
        engine
            .read(move |store| local::sweep(&mailbox, store))
            .await?
    };
    if swept.removed > 0 {
        log::info!(
            "removed {} files of mail on this computer that no message names",
            swept.removed
        );
    }
    if swept.found.is_empty() {
        return Ok(());
    }
    let account = engine
        .read(|store| {
            Ok(store
                .accounts()?
                .into_iter()
                .find(Account::is_local)
                .map(|a| a.id))
        })
        .await?;
    let Some(account) = account else {
        log::warn!(
            "{} messages on this computer have no account: Hyperbox keeps them and adds them \
             back when it makes the account on this computer",
            swept.found.len()
        );
        return Ok(());
    };
    log::warn!(
        "{} messages on this computer were not in the store: Hyperbox adds them back",
        swept.found.len()
    );
    for ids in swept.found.chunks(RECOVERY_BATCH) {
        let mailbox = mailbox.clone();
        let ids = ids.to_vec();
        let batch = tokio::task::spawn_blocking(move || {
            let items = local::recovered(&mailbox, &ids)?;
            local::prepare(&mailbox, account, &items)
        })
        .await
        .map_err(|e| Error::Storage(format!("a file read stopped: {e}")))??;
        engine
            .write_local(account, move |store| batch.save(store))
            .await?;
    }
    Ok(())
}

/// The start: [`settle`], with a problem logged. The app opens also when the files cannot be
/// checked; nothing is removed then.
pub(super) async fn settle_at_start(engine: &Engine, data: &std::path::Path) {
    if let Err(e) = settle(engine, &LocalMailbox::new(data)).await {
        log::warn!("the files of the mail on this computer were not checked: {e}");
    }
}

#[cfg(test)]
mod tests;
