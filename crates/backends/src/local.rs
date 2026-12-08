//! The mail on this computer (contract v19, docs/adr/0027): the Account with no server that holds
//! the mail imported from other apps.
//!
//! - [`LocalMailbox`] keeps each Message once, as a file of its bytes:
//!   `<home>/local-mail/<first two hex>/<sha256>.eml`. A file is written to a temporary name,
//!   synced, renamed, and its folder is synced, so a final name always holds a whole Message.
//! - [`LocalSource`] is the Account's [`MailSource`]: it reads those files. The engine runs no sync
//!   for the Account, so the source never lists anything; an action changes only the store.
//! - [`prepare`] and [`Batch::save`] import Messages: the files first, then the store rows in one
//!   transaction. A cut import or delete therefore leaves only files with no row, never a row
//!   with no file, and an import done again finds its Messages by `remote_id` and adds nothing.
//! - [`sweep`] runs at start. It removes only the files that are certainly given up: the files of
//!   a cut import or delete (a [`Journal`] names them before they are written or their rows go),
//!   and all files after the Account was removed (a mark that [`LocalMailbox::give_up`] writes).
//!   Other files with no row are the only copy of mail whose store was lost or replaced: the
//!   sweep keeps them, and [`recovered`] adds them back to the Account.
//!
//! Every call here blocks (files, SQLite): run it on a worker thread.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use hyperbox_core::contract::model::{
    Account, AccountId, CredentialRef, Flags, Folder, FolderId, FolderRole, MailBackend,
    MailSemantics, MessageBody, MessageMeta, ProfileId, ServiceConfig, SubmitBackend,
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

/// The Folders a new Account on this computer starts with. A Trash, so a Message moved to the
/// trash stays in a Folder (`Engine::trash` leaves a Message in no Folder when there is none). An
/// Archive, so Archive works also when the other app had no archive folder.
pub fn first_folders() -> Vec<RemoteFolder> {
    vec![
        folder(&["Trash".to_owned()], Some(FolderRole::Trash)),
        folder(&["Archive".to_owned()], Some(FolderRole::Archive)),
    ]
}

/// The Folder of the Messages that [`recovered`] adds back.
pub const RECOVERED: &str = "Recovered";

/// The name for a Folder of the other app with no name.
const UNNAMED: &str = "Unnamed";

/// The mbox status headers. Other apps write a Message's read state in them, so the same Message
/// from two exports differs only here (docs/adr/0027).
const STATUS_HEADERS: [&str; 5] = [
    "status",
    "x-status",
    "x-mozilla-status",
    "x-mozilla-status2",
    "x-mozilla-keys",
];

/// The header lines of `raw`, up to the empty line that ends them: each as (its content, its
/// end after the line break). A line ends at CRLF, LF or a bare CR: old Mac apps and damaged
/// exports end header lines with CR only, and a reader that looks only for LF reads all the
/// headers as one line.
fn header_lines(raw: &[u8]) -> impl Iterator<Item = (&[u8], usize)> {
    let mut start = 0;
    std::iter::from_fn(move || {
        if start >= raw.len() {
            return None;
        }
        let rest = &raw[start..];
        let (content, next) = match rest.iter().position(|&b| b == b'\r' || b == b'\n') {
            Some(i) if rest[i] == b'\r' && rest.get(i + 1) == Some(&b'\n') => (&rest[..i], i + 2),
            Some(i) => (&rest[..i], i + 1),
            None => (rest, rest.len()),
        };
        if content.is_empty() {
            return None;
        }
        start += next;
        Some((content, start))
    })
}

/// The name of a header field line (`Subject` of `Subject: a`), or `None` when the line is not
/// a field: RFC 5322 names are printable ASCII with no colon, and old mail may have space before
/// the colon.
fn field_name(line: &[u8]) -> Option<&str> {
    let colon = line.iter().position(|&b| b == b':')?;
    let name = std::str::from_utf8(&line[..colon]).ok()?.trim_end();
    (!name.is_empty() && name.bytes().all(|b| (33..=126).contains(&b))).then_some(name)
}

/// `raw` without the mbox status header lines (with their folded lines), in the header section
/// only. Everything else, the line ends too, stays as it was.
pub fn normalize(raw: &[u8]) -> Cow<'_, [u8]> {
    let mut out: Option<Vec<u8>> = None;
    let mut start = 0;
    let mut dropping = false;
    for (content, end) in header_lines(raw) {
        let folded = matches!(content[0], b' ' | b'\t');
        if !folded {
            dropping = field_name(content)
                .is_some_and(|name| STATUS_HEADERS.iter().any(|h| name.eq_ignore_ascii_case(h)));
        }
        if dropping {
            out.get_or_insert_with(|| raw[..start].to_vec());
        } else if let Some(out) = &mut out {
            out.extend_from_slice(&raw[start..end]);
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

/// Whether `raw` has the shape of a mail message: its first line is a header field, and its
/// header section has a From, Date or Message-ID. `hyperbox_mime::parse` takes almost any bytes,
/// so without this check a damaged part of an mbox becomes empty messages, not import problems.
pub fn is_mail(raw: &[u8]) -> bool {
    let mut lines = header_lines(raw);
    let Some((first, _)) = lines.next() else {
        return false;
    };
    let known = |line: &[u8]| {
        field_name(line).is_some_and(|name| {
            ["from", "date", "message-id"]
                .iter()
                .any(|k| name.eq_ignore_ascii_case(k))
        })
    };
    field_name(first).is_some() && (known(first) || lines.any(|(line, _)| known(line)))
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

/// Makes each temporary and journal name unique in this process.
static TEMPORARY: AtomicU64 = AtomicU64::new(0);

/// The mark that the Account was removed: its files are given up (see [`LocalMailbox::give_up`]).
const GIVEN_UP: &str = "removed";

/// At most this many threads write the files of one batch. Each file waits for its own sync, and
/// the disk takes several syncs at once.
const WRITERS: usize = 4;

/// A list of the ids that an import batch or a delete can leave as files with no row. It is on
/// the disk before the first of those files is written or the first of those rows goes, so the
/// start [`sweep`] removes exactly these files when the work was cut.
#[derive(Debug)]
pub struct Journal {
    path: PathBuf,
}

impl Journal {
    /// The work is done: its files have their rows, or they are removed. A journal that stays (a
    /// failed removal) is no risk: the sweep keeps every file that has a row.
    pub fn done(self) {
        if let Err(e) = fs::remove_file(&self.path)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            log::warn!("a journal of the mail on this computer stays: {e}");
        }
    }
}

/// The files of the mailbox.
#[derive(Debug, Default)]
struct Listing {
    /// Each Message file: its id and path.
    messages: Vec<(String, PathBuf)>,
    temporary: Vec<PathBuf>,
}

/// What [`sweep`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Swept {
    /// The files it removed.
    pub removed: usize,
    /// The Messages with a file and no row that nothing gave up: the store that had them was lost
    /// or replaced. They stay; with an Account on this computer, [`recovered`] adds them back.
    pub found: Vec<String>,
}

impl LocalMailbox {
    /// The files in `<home>/local-mail`. Nothing is made before the first file is written.
    pub fn new(home: &Path) -> Self {
        Self {
            dir: home.join("local-mail"),
        }
    }

    fn path(&self, id: &str) -> PathBuf {
        self.dir.join(&id[..2]).join(format!("{id}.eml"))
    }

    /// Whether the Message `id` has its file.
    pub fn has(&self, id: &str) -> bool {
        is_id(id) && self.path(id).is_file()
    }

    /// Keeps `raw` without its status headers ([`normalize`]) and returns its id. A Message that
    /// is there already is not written again.
    pub fn put(&self, raw: &[u8]) -> Result<String> {
        let bytes = normalize(raw);
        let id = hex(&Sha256::digest(&bytes));
        if !self.has(&id) {
            self.write(&[(id.clone(), &bytes)])?;
        }
        Ok(id)
    }

    /// Writes each `(id, normalized bytes)` to a temporary name, syncs it and renames it, on a
    /// few threads; then syncs each folder once. When this returns, every file is on the disk
    /// with its final name. Each folder is synced once per call, not once per file: a sync of
    /// the folder costs as much as a sync of the file.
    fn write(&self, messages: &[(String, &[u8])]) -> Result<()> {
        let folders: BTreeSet<PathBuf> = messages
            .iter()
            .map(|(id, _)| self.dir.join(&id[..2]))
            .collect();
        let mut made = false;
        for folder in &folders {
            if !folder.is_dir() {
                fs::create_dir_all(folder).map_err(|e| failed(folder, &e))?;
                made = true;
            }
        }
        if made {
            sync_dir(&self.dir)?;
            if let Some(home) = self.dir.parent() {
                sync_dir(home)?;
            }
        }
        let writers = WRITERS.min(messages.len()).max(1);
        let chunk = messages.len().div_ceil(writers).max(1);
        std::thread::scope(|scope| {
            let handles: Vec<_> = messages
                .chunks(chunk)
                .map(|part| {
                    scope.spawn(move || {
                        part.iter()
                            .try_for_each(|(id, bytes)| self.write_file(id, bytes))
                    })
                })
                .collect();
            handles.into_iter().try_for_each(|h| {
                h.join()
                    .map_err(|_| Error::Storage("a file writer stopped".into()))?
            })
        })?;
        folders.iter().try_for_each(|folder| sync_dir(folder))
    }

    fn write_file(&self, id: &str, bytes: &[u8]) -> Result<()> {
        let path = self.path(id);
        let temporary = path.with_file_name(format!(
            ".{id}.{}-{}.tmp",
            std::process::id(),
            TEMPORARY.fetch_add(1, Ordering::Relaxed)
        ));
        let written = File::create(&temporary)
            .and_then(|mut file| {
                file.write_all(bytes)?;
                file.sync_data()
            })
            .and_then(|()| fs::rename(&temporary, &path));
        if let Err(e) = written {
            let _ = fs::remove_file(&temporary);
            return Err(failed(&path, &e));
        }
        Ok(())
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

    /// Writes a [`Journal`] of `ids` and syncs it. Call it before the files are written or the
    /// rows go.
    pub fn journal(&self, ids: &[String]) -> Result<Journal> {
        if !self.dir.is_dir() {
            fs::create_dir_all(&self.dir).map_err(|e| failed(&self.dir, &e))?;
            if let Some(home) = self.dir.parent() {
                sync_dir(home)?;
            }
        }
        let path = self.dir.join(format!(
            "journal-{}-{}",
            std::process::id(),
            TEMPORARY.fetch_add(1, Ordering::Relaxed)
        ));
        let text: String = ids.iter().map(|id| format!("{id}\n")).collect();
        File::create(&path)
            .and_then(|mut file| {
                file.write_all(text.as_bytes())?;
                file.sync_all()
            })
            .map_err(|e| failed(&path, &e))?;
        sync_dir(&self.dir)?;
        Ok(Journal { path })
    }

    /// Marks every file of the mailbox as given up, before the Account on this computer is
    /// removed from the store. The next [`sweep`] with no such Account removes them all; with
    /// the Account still there (the removal did not finish), it removes the mark only.
    pub fn give_up(&self) -> Result<()> {
        fs::create_dir_all(&self.dir).map_err(|e| failed(&self.dir, &e))?;
        let path = self.dir.join(GIVEN_UP);
        File::create(&path)
            .and_then(|file| file.sync_all())
            .map_err(|e| failed(&path, &e))?;
        sync_dir(&self.dir)
    }

    fn given_up(&self) -> bool {
        self.dir.join(GIVEN_UP).is_file()
    }

    /// Every Message file and every temporary file of the mailbox. Other files (not in a
    /// two-hex folder) are not ours and stay.
    fn listing(&self) -> Result<Listing> {
        let mut listing = Listing::default();
        let (messages, temporary) = (&mut listing.messages, &mut listing.temporary);
        let folders = match fs::read_dir(&self.dir) {
            Ok(folders) => folders,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(listing),
            Err(e) => return Err(failed(&self.dir, &e)),
        };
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
            for file in fs::read_dir(folder.path()).map_err(|e| failed(&folder.path(), &e))? {
                let file = file.map_err(|e| failed(&folder.path(), &e))?;
                if !file.path().is_file() {
                    continue;
                }
                let name = file.file_name();
                let name = name.to_string_lossy();
                match name.strip_suffix(".eml") {
                    Some(id) if is_id(id) && id.starts_with(prefix) => {
                        messages.push((id.to_owned(), file.path()));
                    }
                    _ if name.ends_with(".tmp") => temporary.push(file.path()),
                    _ => {}
                }
            }
        }
        Ok(listing)
    }

    /// The ids in every journal, and the journals' paths. A journal cut while it was written
    /// names fewer ids; none of its files were written yet.
    fn journals(&self) -> Result<(HashSet<String>, Vec<PathBuf>)> {
        let (mut ids, mut paths) = (HashSet::new(), Vec::new());
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((ids, paths)),
            Err(e) => return Err(failed(&self.dir, &e)),
        };
        for entry in entries {
            let entry = entry.map_err(|e| failed(&self.dir, &e))?;
            if !entry.file_name().to_string_lossy().starts_with("journal-") {
                continue;
            }
            let text = fs::read(entry.path()).map_err(|e| failed(&entry.path(), &e))?;
            ids.extend(
                String::from_utf8_lossy(&text)
                    .lines()
                    .filter(|id| is_id(id))
                    .map(str::to_owned),
            );
            paths.push(entry.path());
        }
        Ok((ids, paths))
    }

    /// Removes `paths` and syncs each folder that changed. Returns how many went.
    fn remove_all(&self, paths: &[&Path]) -> Result<usize> {
        let mut changed = BTreeSet::new();
        let mut removed = 0;
        for path in paths {
            match fs::remove_file(path) {
                Ok(()) => removed += 1,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(failed(path, &e)),
            }
            if let Some(folder) = path.parent() {
                changed.insert(folder.to_path_buf());
            }
        }
        changed.iter().try_for_each(|folder| sync_dir(folder))?;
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
    /// Its Folder in the other app, from the top (`["Local Folders", "Invoices"]`). An empty
    /// part is left out; with no part left, the Message goes to the Folder "Unnamed".
    pub folder: Vec<String>,
    /// The Folder's role when the other app gives one (its Inbox, Sent, Drafts, Trash).
    pub role: Option<FolderRole>,
    /// The whole RFC 5322 message, without an mbox `From ` line.
    pub raw: Vec<u8>,
    pub flags: Flags,
}

/// What [`Batch::save`] did. `added + existing + copies + unreadable.len()` is the number of
/// items.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BatchResult {
    /// New Messages in the store.
    pub added: usize,
    /// Messages the Account had already: their flags stay as they are (the person may have
    /// changed them since); they are added to the batch's Folders they are not in.
    pub existing: usize,
    /// Items that are the same Message as an item before them in the batch (one Message kept in
    /// two Folders of the other app).
    pub copies: usize,
    /// The indexes of the items that are not mail ([`is_mail`]): nothing of them is kept, so the
    /// caller keeps their bytes as import problems.
    pub unreadable: Vec<usize>,
}

/// A batch whose files are written, ready for its store rows.
#[derive(Debug)]
pub struct Batch {
    account: AccountId,
    folders: Vec<RemoteFolder>,
    /// Each Message once, with the `remote_id`s of its Folders.
    messages: Vec<(MessageMeta, MessageBody, Vec<String>)>,
    copies: usize,
    unreadable: Vec<usize>,
    journal: Option<Journal>,
}

/// The path of an imported Folder: no empty part, and never no part.
fn clean_path(path: &[String]) -> Vec<String> {
    let parts: Vec<String> = path.iter().filter(|p| !p.is_empty()).cloned().collect();
    if parts.is_empty() {
        vec![UNNAMED.to_owned()]
    } else {
        parts
    }
}

/// Adds the Folder at `path` to `folders` with every Folder above it, so the sidebar shows each
/// level (`Local Folders`, then `Local Folders/Invoices` under it). A Folder that is there with
/// no role takes `role`. Returns its `remote_id`.
fn add_with_parents(
    folders: &mut Vec<RemoteFolder>,
    path: &[String],
    role: Option<FolderRole>,
) -> String {
    for end in 1..=path.len() {
        let wanted = folder(&path[..end], if end == path.len() { role } else { None });
        match folders.iter_mut().find(|f| f.remote_id == wanted.remote_id) {
            Some(held) => {
                if held.role.is_none() {
                    held.role = wanted.role;
                }
            }
            None => folders.push(wanted),
        }
    }
    folder(path, role).remote_id
}

/// Parses `items` and writes their files, for the Account on this computer `account`. An item
/// that is not mail ([`is_mail`]) writes nothing and is reported in [`BatchResult::unreadable`].
/// The same Message twice in one batch is one Message in each of its Folders. `Error::Storage`
/// when a file cannot be written (a full disk): the files written before stay until the next
/// [`sweep`] removes them, as the batch's journal names them.
pub fn prepare(mailbox: &LocalMailbox, account: AccountId, items: &[ImportItem]) -> Result<Batch> {
    let mut folders: Vec<RemoteFolder> = Vec::new();
    let mut messages: Vec<(MessageMeta, MessageBody, Vec<String>)> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut new: Vec<(String, Cow<'_, [u8]>)> = Vec::new();
    let (mut copies, mut unreadable) = (0, Vec::new());
    for (index, item) in items.iter().enumerate() {
        let bytes = normalize(&item.raw);
        let id = hex(&Sha256::digest(&bytes));
        if let Some(&i) = at.get(&id) {
            let remote_id = add_with_parents(&mut folders, &clean_path(&item.folder), item.role);
            let held = &mut messages[i].2;
            if !held.contains(&remote_id) {
                held.push(remote_id);
            }
            copies += 1;
            continue;
        }
        let parsed = is_mail(&bytes)
            .then(|| hyperbox_mime::parse(&bytes, account, &id, None).ok())
            .flatten();
        let Some((mut meta, body)) = parsed else {
            unreadable.push(index);
            continue;
        };
        let remote_id = add_with_parents(&mut folders, &clean_path(&item.folder), item.role);
        meta.flags = item.flags;
        at.insert(id.clone(), messages.len());
        messages.push((meta, body, vec![remote_id]));
        if !mailbox.has(&id) {
            new.push((id, bytes));
        }
    }
    let journal = if new.is_empty() {
        None
    } else {
        let ids: Vec<String> = new.iter().map(|(id, _)| id.clone()).collect();
        Some(mailbox.journal(&ids)?)
    };
    let files: Vec<(String, &[u8])> = new.iter().map(|(id, b)| (id.clone(), &**b)).collect();
    mailbox.write(&files)?;
    Ok(Batch {
        account,
        folders,
        messages,
        copies,
        unreadable,
        journal,
    })
}

impl Batch {
    /// Saves the batch's Folders (the Account's other Folders stay), then its new Messages in one
    /// transaction. A Message the Account has already keeps its flags and gets the batch's
    /// Folders it is not in, unless it is in the trash: the person threw it away. `Error::Invalid`
    /// when `store` has no such Account on this computer.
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
        let saved = add_folder_list(store, account, &self.folders)?;
        let ids: HashMap<&str, FolderId> =
            saved.iter().map(|f| (f.remote_id.as_str(), f.id)).collect();
        let trash: HashSet<FolderId> = saved
            .iter()
            .filter(|f| f.role == Some(FolderRole::Trash))
            .map(|f| f.id)
            .collect();
        let remote_ids: Vec<String> = self
            .messages
            .iter()
            .map(|(meta, ..)| meta.remote_id.clone())
            .collect();
        let existing: HashSet<String> = store
            .existing_remote_ids(account, &remote_ids)?
            .into_iter()
            .collect();
        let mut new = Vec::new();
        for (mut meta, body, folders) in self.messages {
            let folders: Vec<FolderId> = folders
                .iter()
                .filter_map(|f| ids.get(f.as_str()).copied())
                .collect();
            if !existing.contains(&meta.remote_id) {
                meta.folders = folders;
                new.push((meta, body));
                continue;
            }
            let Some((_, held)) = store.message_state(account, &meta.remote_id)? else {
                continue;
            };
            if held.iter().any(|f| trash.contains(f)) {
                continue;
            }
            let mut all = held.clone();
            all.extend(folders.into_iter().filter(|f| !held.contains(f)));
            if all.len() != held.len() {
                store.set_message_folders(account, &meta.remote_id, &all)?;
            }
        }
        store.upsert_messages(&new)?;
        if let Some(journal) = self.journal {
            journal.done();
        }
        Ok(BatchResult {
            added: new.len(),
            existing: existing.len(),
            copies: self.copies,
            unreadable: self.unreadable,
        })
    }
}

/// Adds the Folders the Account does not have yet and keeps the others as they are
/// (`Store::set_folders` makes the list match, so it gets the whole list). A Folder that has no
/// role takes the role `wanted` gives it. Returns remote id → local id.
pub fn add_folders(
    store: &mut dyn Store,
    account: AccountId,
    wanted: &[RemoteFolder],
) -> Result<HashMap<String, FolderId>> {
    Ok(add_folder_list(store, account, wanted)?
        .into_iter()
        .map(|f| (f.remote_id, f.id))
        .collect())
}

fn add_folder_list(
    store: &mut dyn Store,
    account: AccountId,
    wanted: &[RemoteFolder],
) -> Result<Vec<Folder>> {
    let saved = store.folders(account)?;
    let mut all: Vec<RemoteFolder> = saved
        .iter()
        .map(|f| RemoteFolder {
            remote_id: f.remote_id.clone(),
            name: f.name.clone(),
            role: f.role,
        })
        .collect();
    let mut changed = false;
    for w in wanted {
        match all.iter_mut().find(|f| f.remote_id == w.remote_id) {
            Some(held) if held.role.is_none() && w.role.is_some() => {
                held.role = w.role;
                changed = true;
            }
            Some(_) => {}
            None => {
                all.push(w.clone());
                changed = true;
            }
        }
    }
    if changed {
        store.set_folders(account, &all)
    } else {
        Ok(saved)
    }
}

/// The start sweep. It removes the temporary files, and the files with no row that a cut import
/// or delete left (their [`Journal`]s name them). After [`LocalMailbox::give_up`] with no
/// Account on this computer in `store`, it removes every file. It never removes a file that a
/// row names, nor a file that nothing gave up: with no Account it keeps them all, and with one
/// it returns them in [`Swept::found`].
pub fn sweep(mailbox: &LocalMailbox, store: &dyn Store) -> Result<Swept> {
    let local = store.accounts()?.into_iter().find(Account::is_local);
    let given_up = mailbox.given_up();
    let Listing {
        messages,
        temporary,
    } = mailbox.listing()?;
    let (journaled, journals) = mailbox.journals()?;
    let mut gone: Vec<&Path> = temporary.iter().map(PathBuf::as_path).collect();
    let mut found = Vec::new();
    match &local {
        None if given_up => gone.extend(messages.iter().map(|(_, path)| path.as_path())),
        None => {}
        Some(account) => {
            let keep: HashSet<String> = store.remote_ids(account.id)?.into_iter().collect();
            for (id, path) in &messages {
                if keep.contains(id) {
                    continue;
                }
                if journaled.contains(id) {
                    gone.push(path);
                } else {
                    found.push(id.clone());
                }
            }
        }
    }
    let removed = mailbox.remove_all(&gone)?;
    // With no Account and no mark, nothing is decided: the journals stay with their files.
    if local.is_some() || given_up {
        let journals: Vec<&Path> = journals.iter().map(PathBuf::as_path).collect();
        mailbox.remove_all(&journals)?;
    }
    if given_up {
        mailbox.remove_all(&[&mailbox.dir.join(GIVEN_UP)])?;
    }
    found.sort();
    Ok(Swept { removed, found })
}

/// The items that add the Messages `ids` back from their files, into the Folder [`RECOVERED`] and
/// marked read: their Folders and flags were in the lost store. A missing file is left out.
pub fn recovered(mailbox: &LocalMailbox, ids: &[String]) -> Result<Vec<ImportItem>> {
    let mut items = Vec::with_capacity(ids.len());
    for id in ids {
        match mailbox.read(id) {
            Ok(raw) => items.push(ImportItem {
                folder: vec![RECOVERED.to_owned()],
                role: None,
                raw,
                flags: Flags {
                    seen: true,
                    ..Flags::default()
                },
            }),
            Err(Error::NotFound(_)) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(items)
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
