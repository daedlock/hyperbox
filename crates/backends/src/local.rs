//! The mail on this computer (contract v19, docs/adr/0027): the Account with no server that holds
//! the mail imported from other apps.
//!
//! - [`LocalMailbox`] keeps each Message once, as a file of its bytes:
//!   `<home>/local-mail/<first two hex>/<sha256>.eml`. A file is written to a temporary name,
//!   synced, renamed, and its folder is synced, so a final name always holds a whole Message.
//! - [`LocalSource`] is the Account's [`MailSource`]: it reads those files. The engine runs no sync
//!   for the Account, so the source never lists anything; an action changes only the store.
//! - [`prepare`] and [`Batch::save`] import Messages: the files first, then the store rows in one
//!   transaction. [`sweep`] removes the files with no row at start. A cut import or delete
//!   therefore leaves only files with no row, never a row with no file, and an import done again
//!   finds its Messages by `remote_id` and adds nothing.
//!
//! Every call here blocks (files, SQLite): run it on a worker thread.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use hyperbox_core::contract::model::{
    Account, AccountId, CredentialRef, Flags, FolderId, FolderRole, MailBackend, MailSemantics,
    MessageBody, MessageMeta, ProfileId, ServiceConfig, SubmitBackend,
};
use hyperbox_core::contract::source::{
    Action, Applied, Changes, DeltaKind, MailCapabilities, MailSource, MailSubmission, PushKind,
    RemoteFolder, SentCopy, SyncCursor,
};
use hyperbox_core::contract::store::Store;
use hyperbox_core::contract::{BoxFuture, Error, Result};
use sha2::{Digest, Sha256};

/// The name of the Account on this computer, as the account list shows it.
pub const NAME: &str = "On this computer";

/// The record of the Account on this computer, with mark `tone`. It has no address: it never
/// sends, and nothing addresses mail to it.
pub fn account(tone: u8) -> Account {
    Account {
        id: AccountId(0),
        address: String::new(),
        name: NAME.into(),
        tone,
        profile: ProfileId::Local,
        identities: Vec::new(),
        mail: ServiceConfig::new(MailBackend::Local, CredentialRef::NoSecret),
        submit: ServiceConfig::new(SubmitBackend::NoSending, CredentialRef::NoSecret),
        calendar: None,
        semantics: MailSemantics::folders(),
        settings: serde_json::json!({}),
    }
}

/// The Folders a new Account on this computer starts with: a Trash, so a Message moved to the
/// trash stays in a Folder (`Engine::trash` leaves a Message in no Folder when there is none).
pub fn first_folders() -> Vec<RemoteFolder> {
    vec![folder(&["Trash".to_owned()], Some(FolderRole::Trash))]
}

/// The mbox status headers. Other apps write a Message's read state in them, so the same Message
/// from two exports differs only here (docs/adr/0027).
const STATUS_HEADERS: [&str; 5] = [
    "status",
    "x-status",
    "x-mozilla-status",
    "x-mozilla-status2",
    "x-mozilla-keys",
];

/// `raw` without the mbox status header lines (with their folded lines), in the header section
/// only. Everything else, the line ends too, stays as it was.
pub fn normalize(raw: &[u8]) -> Cow<'_, [u8]> {
    let mut out: Option<Vec<u8>> = None;
    let mut start = 0;
    let mut dropping = false;
    while start < raw.len() {
        let end = raw[start..]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(raw.len(), |i| start + i + 1);
        let line = &raw[start..end];
        let content = line.strip_suffix(b"\n").unwrap_or(line);
        let content = content.strip_suffix(b"\r").unwrap_or(content);
        if content.is_empty() {
            break;
        }
        let folded = matches!(line[0], b' ' | b'\t');
        if !folded {
            dropping = content
                .iter()
                .position(|&b| b == b':')
                .and_then(|colon| std::str::from_utf8(&content[..colon]).ok())
                .is_some_and(|name| {
                    STATUS_HEADERS
                        .iter()
                        .any(|h| name.trim_end().eq_ignore_ascii_case(h))
                });
        }
        if dropping {
            out.get_or_insert_with(|| raw[..start].to_vec());
        } else if let Some(out) = &mut out {
            out.extend_from_slice(line);
        }
        start = end;
    }
    match out {
        Some(mut out) => {
            out.extend_from_slice(&raw[start..]);
            Cow::Owned(out)
        }
        None => Cow::Borrowed(raw),
    }
}

/// The id of a Message on this computer: the SHA-256 of its [`normalize`]d bytes, in lowercase
/// hex. It is the Message's `remote_id` and the name of its file.
pub fn message_id(raw: &[u8]) -> String {
    hex(&Sha256::digest(normalize(raw)))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn is_id(name: &str) -> bool {
    name.len() == 64 && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The Folder of the Account on this computer for a path of the other app
/// (`["Local Folders", "Invoices", "2024"]`). Its `remote_id` is the path as a JSON array, so no
/// name can make two paths one; its `name` is the parts joined with `/`, as the sidebar nests
/// Folders.
pub fn folder(path: &[String], role: Option<FolderRole>) -> RemoteFolder {
    RemoteFolder {
        remote_id: serde_json::to_string(path).unwrap_or_default(),
        name: path.join("/"),
        role,
    }
}

/// The path of a Folder of the Account on this computer, from its `remote_id`. `None` for a
/// `remote_id` that [`folder`] did not make.
pub fn folder_path(remote_id: &str) -> Option<Vec<String>> {
    serde_json::from_str(remote_id).ok()
}

/// The files of the Account on this computer.
#[derive(Debug, Clone)]
pub struct LocalMailbox {
    dir: PathBuf,
}

/// Makes each temporary name unique in this process.
static TEMPORARY: AtomicU64 = AtomicU64::new(0);

impl LocalMailbox {
    /// The files in `<home>/local-mail`. Nothing is made before the first [`LocalMailbox::put`].
    pub fn new(home: &Path) -> Self {
        Self {
            dir: home.join("local-mail"),
        }
    }

    fn path(&self, id: &str) -> PathBuf {
        self.dir.join(&id[..2]).join(format!("{id}.eml"))
    }

    /// Keeps `raw` without its status headers ([`normalize`]) and returns its id. A Message that
    /// is there already is not written again.
    pub fn put(&self, raw: &[u8]) -> Result<String> {
        let bytes = normalize(raw);
        let id = hex(&Sha256::digest(&bytes));
        let path = self.path(&id);
        if path.is_file() {
            return Ok(id);
        }
        let folder = path.parent().unwrap_or(&self.dir);
        if !folder.is_dir() {
            fs::create_dir_all(folder).map_err(|e| failed(folder, &e))?;
            sync_dir(&self.dir)?;
            if let Some(home) = self.dir.parent() {
                sync_dir(home)?;
            }
        }
        let temporary = folder.join(format!(
            ".{id}.{}-{}.tmp",
            std::process::id(),
            TEMPORARY.fetch_add(1, Ordering::Relaxed)
        ));
        let written = File::create(&temporary)
            .and_then(|mut file| {
                file.write_all(&bytes)?;
                file.sync_all()
            })
            .and_then(|()| fs::rename(&temporary, &path));
        if let Err(e) = written {
            let _ = fs::remove_file(&temporary);
            return Err(failed(&path, &e));
        }
        sync_dir(folder)?;
        Ok(id)
    }

    /// The bytes of the Message `id`. `Error::NotFound` when there is no such file.
    pub fn read(&self, id: &str) -> Result<Vec<u8>> {
        if !is_id(id) {
            return Err(Error::NotFound(
                "The message is not on this computer.".into(),
            ));
        }
        let path = self.path(id);
        fs::read(&path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => {
                Error::NotFound("The message is not on this computer.".into())
            }
            _ => failed(&path, &e),
        })
    }

    /// Removes the file of the Message `id`, after its row is gone. A missing file is no error.
    pub fn remove(&self, id: &str) -> Result<()> {
        if !is_id(id) {
            return Ok(());
        }
        let path = self.path(id);
        match fs::remove_file(&path) {
            Ok(()) => sync_dir(path.parent().unwrap_or(&self.dir)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(failed(&path, &e)),
        }
    }

    /// Removes every file in the mailbox whose id is not in `keep`, and every temporary file:
    /// what a cut import or delete left. Run it only after the store is open and `keep` holds
    /// every `remote_id` of the Account on this computer, and before any import starts. Other
    /// files (not in a two-hex folder) stay. Returns how many files went.
    pub fn sweep(&self, keep: &HashSet<String>) -> Result<usize> {
        let folders = match fs::read_dir(&self.dir) {
            Ok(folders) => folders,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
            Err(e) => return Err(failed(&self.dir, &e)),
        };
        let mut removed = 0;
        for folder in folders {
            let folder = folder.map_err(|e| failed(&self.dir, &e))?;
            let name = folder.file_name();
            let Some(prefix) = name.to_str() else {
                continue;
            };
            let hex_pair = prefix.len() == 2
                && prefix
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
            if !hex_pair || !folder.path().is_dir() {
                continue;
            }
            let files = fs::read_dir(folder.path()).map_err(|e| failed(&folder.path(), &e))?;
            let mut changed = false;
            for file in files {
                let file = file.map_err(|e| failed(&folder.path(), &e))?;
                let name = file.file_name();
                let name = name.to_string_lossy();
                let kept = name
                    .strip_suffix(".eml")
                    .is_some_and(|id| is_id(id) && id.starts_with(prefix) && keep.contains(id));
                let ours = name.ends_with(".eml") || name.ends_with(".tmp");
                if kept || !ours || !file.path().is_file() {
                    continue;
                }
                fs::remove_file(file.path()).map_err(|e| failed(&file.path(), &e))?;
                removed += 1;
                changed = true;
            }
            if changed {
                sync_dir(&folder.path())?;
            }
        }
        Ok(removed)
    }
}

/// A rename or a new file is on the disk only when its folder is synced too.
fn sync_dir(dir: &Path) -> Result<()> {
    File::open(dir)
        .and_then(|d| d.sync_all())
        .map_err(|e| failed(dir, &e))
}

fn failed(path: &Path, error: &std::io::Error) -> Error {
    Error::Storage(format!("{}: {error}", path.display()))
}

/// One Message to import, as another app keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportItem {
    /// Its Folder in the other app, from the top (`["Local Folders", "Invoices"]`). Not empty.
    pub folder: Vec<String>,
    /// The Folder's role when the other app gives one (its Inbox, Sent, Drafts, Trash).
    pub role: Option<FolderRole>,
    /// The whole RFC 5322 message, without an mbox `From ` line.
    pub raw: Vec<u8>,
    pub flags: Flags,
}

/// What [`Batch::save`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BatchResult {
    /// New Messages in the store.
    pub added: usize,
    /// Messages the Account had already: they stay as they are (the person may have changed
    /// them since).
    pub existing: usize,
    /// The indexes of the items that are not mail (`hyperbox_mime::parse` found no message):
    /// nothing of them is kept, so the caller keeps their bytes as import problems.
    pub unreadable: Vec<usize>,
}

/// A batch whose files are written, ready for its store rows.
#[derive(Debug)]
pub struct Batch {
    account: AccountId,
    folders: Vec<RemoteFolder>,
    /// Each Message once, with the `remote_id`s of its Folders.
    messages: Vec<(MessageMeta, MessageBody, Vec<String>)>,
    unreadable: Vec<usize>,
}

/// Writes the files of `items` and parses them, for the Account on this computer `account`.
/// An item that is not mail writes nothing and is reported in [`BatchResult::unreadable`]. The
/// same Message twice in one batch is one Message in each of its Folders. `Error::Invalid` for an
/// empty folder path; `Error::Storage` when a file cannot be written (a full disk): files written
/// before stay until [`sweep`] removes them.
pub fn prepare(mailbox: &LocalMailbox, account: AccountId, items: &[ImportItem]) -> Result<Batch> {
    let mut folders: Vec<RemoteFolder> = Vec::new();
    let mut messages: Vec<(MessageMeta, MessageBody, Vec<String>)> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut unreadable = Vec::new();
    for (index, item) in items.iter().enumerate() {
        if item.folder.is_empty() || item.folder.iter().any(String::is_empty) {
            return Err(Error::Invalid(
                "An imported message has no folder name.".into(),
            ));
        }
        let folder = folder(&item.folder, item.role);
        if !folders.iter().any(|f| f.remote_id == folder.remote_id) {
            folders.push(folder.clone());
        }
        let bytes = normalize(&item.raw);
        let id = hex(&Sha256::digest(&bytes));
        if let Some(&i) = at.get(&id) {
            let held = &mut messages[i].2;
            if !held.contains(&folder.remote_id) {
                held.push(folder.remote_id);
            }
            continue;
        }
        let Ok((mut meta, body)) = hyperbox_mime::parse(&bytes, account, &id, None) else {
            unreadable.push(index);
            continue;
        };
        mailbox.put(&bytes)?;
        meta.flags = item.flags;
        at.insert(id, messages.len());
        messages.push((meta, body, vec![folder.remote_id]));
    }
    Ok(Batch {
        account,
        folders,
        messages,
        unreadable,
    })
}

impl Batch {
    /// Saves the batch's Folders (the Account's other Folders stay), then its new Messages in one
    /// transaction. A Message the Account has already is left as it is. `Error::Invalid` when
    /// `store` has no such Account on this computer.
    pub fn save(self, store: &mut dyn Store) -> Result<BatchResult> {
        let account = self.account;
        let record = store
            .accounts()?
            .into_iter()
            .find(|a| a.id == account)
            .ok_or_else(|| Error::NotFound("The account on this computer is removed.".into()))?;
        if !record.is_local() {
            return Err(Error::Invalid(
                "Only the account on this computer takes imported mail.".into(),
            ));
        }
        let ids = add_folders(store, account, &self.folders)?;
        let remote_ids: Vec<String> = self
            .messages
            .iter()
            .map(|(meta, ..)| meta.remote_id.clone())
            .collect();
        let existing: HashSet<String> = store
            .existing_remote_ids(account, &remote_ids)?
            .into_iter()
            .collect();
        let new: Vec<(MessageMeta, MessageBody)> = self
            .messages
            .into_iter()
            .filter(|(meta, ..)| !existing.contains(&meta.remote_id))
            .map(|(mut meta, body, folders)| {
                meta.folders = folders.iter().filter_map(|f| ids.get(f).copied()).collect();
                (meta, body)
            })
            .collect();
        store.upsert_messages(&new)?;
        Ok(BatchResult {
            added: new.len(),
            existing: existing.len(),
            unreadable: self.unreadable,
        })
    }
}

/// Adds the Folders the Account does not have yet and keeps the others as they are
/// (`Store::set_folders` makes the list match, so it gets the whole list). Returns remote id →
/// local id.
pub fn add_folders(
    store: &mut dyn Store,
    account: AccountId,
    wanted: &[RemoteFolder],
) -> Result<HashMap<String, FolderId>> {
    let mut saved = store.folders(account)?;
    if wanted
        .iter()
        .any(|w| !saved.iter().any(|f| f.remote_id == w.remote_id))
    {
        let mut all: Vec<RemoteFolder> = saved
            .iter()
            .map(|f| RemoteFolder {
                remote_id: f.remote_id.clone(),
                name: f.name.clone(),
                role: f.role,
            })
            .collect();
        for w in wanted {
            if !all.iter().any(|f| f.remote_id == w.remote_id) {
                all.push(w.clone());
            }
        }
        saved = store.set_folders(account, &all)?;
    }
    Ok(saved.into_iter().map(|f| (f.remote_id, f.id)).collect())
}

/// Removes the files of the mailbox that no row of the Account on this computer names, in
/// `store`. With no such Account, every file goes (its mail was removed with it).
pub fn sweep(mailbox: &LocalMailbox, store: &dyn Store) -> Result<usize> {
    let mut keep = HashSet::new();
    for account in store.accounts()?.iter().filter(|a| a.is_local()) {
        keep.extend(store.remote_ids(account.id)?);
    }
    mailbox.sweep(&keep)
}

/// The [`MailSource`] of the Account on this computer: it reads the files of its mailbox.
pub struct LocalSource {
    mailbox: Arc<LocalMailbox>,
}

impl LocalSource {
    pub fn new(mailbox: Arc<LocalMailbox>) -> Self {
        Self { mailbox }
    }

    async fn read(&self, id: &str) -> Result<Vec<u8>> {
        let mailbox = Arc::clone(&self.mailbox);
        let id = id.to_owned();
        tokio::task::spawn_blocking(move || mailbox.read(&id))
            .await
            .map_err(|e| Error::Storage(format!("a file read stopped: {e}")))?
    }
}

/// The engine never asks this source for a list (it runs no sync for the Account). A list would
/// be empty, and an empty first sync removes the mail it did not see: so the source refuses.
fn no_server() -> Error {
    Error::Rejected("The mail on this computer has no server.".into())
}

impl MailSource for LocalSource {
    fn connect(&self) -> BoxFuture<'_, Result<MailCapabilities>> {
        Box::pin(async {
            Ok(MailCapabilities {
                moves: true,
                object_ids: true,
                delta: DeltaKind::History,
                push: PushKind::None,
                server_search: false,
                draft_mirror: false,
                body_on_demand: false,
            })
        })
    }

    fn folders(&self) -> BoxFuture<'_, Result<Vec<RemoteFolder>>> {
        Box::pin(async { Err(no_server()) })
    }

    fn sync<'a>(
        &'a self,
        _since: Option<&'a SyncCursor>,
        _limit: usize,
    ) -> BoxFuture<'a, Result<Changes>> {
        Box::pin(async { Err(no_server()) })
    }

    fn attachment<'a>(
        &'a self,
        remote_id: &'a str,
        part: &'a str,
    ) -> BoxFuture<'a, Result<Vec<u8>>> {
        Box::pin(async move {
            let raw = self.read(remote_id).await?;
            let part = part.to_owned();
            tokio::task::spawn_blocking(move || hyperbox_mime::part(&raw, &part))
                .await
                .map_err(|e| Error::Storage(format!("a part read stopped: {e}")))?
                .ok_or_else(|| Error::NotFound("The message has no such attachment.".into()))
        })
    }

    fn body<'a>(&'a self, remote_id: &'a str) -> BoxFuture<'a, Result<Vec<u8>>> {
        Box::pin(self.read(remote_id))
    }

    /// The store has the change already, and no server keeps a copy: nothing to do. A move keeps
    /// the id, which is the hash of the bytes.
    fn apply<'a>(&'a self, _action: &'a Action) -> BoxFuture<'a, Result<Applied>> {
        Box::pin(async { Ok(Applied::Unchanged) })
    }

    fn append<'a>(
        &'a self,
        _folder: &'a str,
        _raw: &'a [u8],
        _flags: Flags,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Err(no_server()) })
    }
}

/// The submission of the Account on this computer: it cannot send.
pub struct NoSending;

impl MailSubmission for NoSending {
    fn send<'a>(
        &'a self,
        _raw: &'a [u8],
        _thread: Option<&'a str>,
    ) -> BoxFuture<'a, Result<SentCopy>> {
        Box::pin(async { Err(cannot_send()) })
    }
}

/// Why the Account on this computer sends nothing: for the Outbox and the composer.
pub fn cannot_send() -> Error {
    Error::Rejected(
        "The mail on this computer cannot be sent. Choose another account in From.".into(),
    )
}

#[cfg(test)]
mod tests;
