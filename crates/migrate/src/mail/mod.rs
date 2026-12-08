//! Reading the local mail of another app: one [`Item`] per message, folder by folder, each
//! with the [`Position`] after it, so a run that stops goes on at the same message.

mod detect;
mod emlx;
mod files;
pub(crate) mod headers;
mod mbox;

pub use detect::{FromPathError, UnsupportedFormat};
pub(crate) use files::is_eml_name;

use crate::found::{LocalStore, StoreFormat};
use files::{Entry, Mark};
use hyperbox_core::contract::model::{Flags, FolderRole};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{self, Seek, SeekFrom};
use std::os::unix::fs::FileExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

/// The largest message Hyperbox reads. A larger one is a problem, kept by its place in the
/// source, never held in memory.
pub const MAX_MESSAGE: usize = 256 * 1024 * 1024;

/// A place in a [`LocalStore`]: a folder index, and where to go on in that folder.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Position {
    pub folder: u32,
    /// mbox: the byte offset of the next message's `From ` line. The other formats: the
    /// number of files read in the folder, for progress only.
    pub offset: u64,
    /// What a resume checks, because the other app can change the folder between two runs.
    /// mbox: a hash of the bytes before `offset`. When they changed (the other app compacted
    /// or wrote the file again), the folder is read again from its start, and the import finds
    /// the messages it has by their hash. The other formats: the key of the last file read;
    /// the reader goes on after it. Empty at the start of a folder.
    pub guard: Vec<u8>,
}

impl Position {
    pub const START: Position = Position {
        folder: 0,
        offset: 0,
        guard: Vec::new(),
    };
}

/// One thing a reader found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Message(SourceMessage),
    /// A message that could not be read. `bytes` holds what was read, to keep; for
    /// [`ProblemReason::TooLarge`] it is empty, and the bytes stay in the source.
    Problem {
        folder: Vec<String>,
        bytes: Vec<u8>,
        reason: ProblemReason,
        next: Position,
    },
    /// A message the other app deleted and did not yet remove (Thunderbird expunged, a
    /// Maildir `T` flag), or removed while Hyperbox read the folder.
    Skipped {
        next: Position,
    },
    /// The source did not read, for a reason that can pass (a disk or network error). The
    /// reader gives nothing after it: the run pauses, and a reader from `at` tries again.
    Stopped {
        folder: Vec<String>,
        reason: String,
        at: Position,
    },
}

impl Item {
    /// The position after this item. For [`Item::Stopped`], the position to try again from.
    pub fn next(&self) -> Position {
        match self {
            Item::Message(m) => m.next.clone(),
            Item::Problem { next, .. } | Item::Skipped { next } => next.clone(),
            Item::Stopped { at, .. } => at.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceMessage {
    pub folder: Vec<String>,
    pub role: Option<FolderRole>,
    /// The message's bytes without the status headers (`Status`, `X-Status`,
    /// `X-Mozilla-Status`, `X-Mozilla-Status2`, `X-Mozilla-Keys`) and, in a file of its own,
    /// without a `From ` envelope line at its start. Nothing else is changed.
    pub raw: Vec<u8>,
    pub flags: Flags,
    pub next: Position,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProblemReason {
    /// The file or folder is gone or closed to Hyperbox.
    Io(String),
    /// Larger than [`MAX_MESSAGE`]: `length` bytes at `offset` of `file`.
    TooLarge {
        file: PathBuf,
        offset: u64,
        length: u64,
    },
    /// Bytes before the first `From ` line of an mbox file.
    NotMbox,
    /// The file holds no bytes.
    Empty,
    /// An `.emlx` file whose byte count line is wrong.
    BadEmlx,
    /// A partial `.emlx` whose attachment files are missing: these part numbers.
    MissingParts(Vec<String>),
}

/// The messages and bytes of one folder.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    /// Every message the reader gives an item for, deleted ones too.
    pub messages: u64,
    pub bytes: u64,
}

/// The items of `store` from `from` on.
pub fn read(store: &LocalStore, from: Position) -> Reader {
    Reader::new(store.clone(), from, MAX_MESSAGE)
}

/// Counts each folder's messages without reading them, for progress and the disk space check.
/// Stops with [`io::ErrorKind::Interrupted`] when `cancel` is set.
pub fn count(store: &LocalStore, cancel: &AtomicBool) -> io::Result<Vec<Counts>> {
    let interrupted = || io::Error::from(io::ErrorKind::Interrupted);
    let mut all = Vec::with_capacity(store.folders.len());
    for folder in &store.folders {
        if cancel.load(Ordering::Relaxed) {
            return Err(interrupted());
        }
        let counts = match store.format {
            StoreFormat::Mbox => {
                let file = File::open(&folder.location)?;
                let bytes = file.metadata()?.len();
                let mut mbox = mbox::Mbox::new(file, 0);
                let mut none = Vec::new();
                let mut messages = 0;
                while mbox.next(&mut none, 0)?.is_some() {
                    messages += 1;
                    if messages % 1024 == 0 && cancel.load(Ordering::Relaxed) {
                        return Err(interrupted());
                    }
                }
                Counts { messages, bytes }
            }
            format => {
                let entries = files::list(format, &folder.location)?;
                Counts {
                    messages: entries.len() as u64,
                    bytes: entries.iter().map(|e| e.size).sum(),
                }
            }
        };
        all.push(counts);
    }
    Ok(all)
}

/// An error that a second try does not fix: the folder or file is gone, closed to Hyperbox,
/// or a path that cannot be opened. Any other error (a disk or network error) stops the run,
/// which goes on from the same place when the person continues.
fn lasting(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound
            | io::ErrorKind::PermissionDenied
            | io::ErrorKind::NotADirectory
            | io::ErrorKind::IsADirectory
            | io::ErrorKind::InvalidFilename
            | io::ErrorKind::InvalidInput
            | io::ErrorKind::InvalidData
    ) || rustix::io::Errno::from_io_error(error) == Some(rustix::io::Errno::LOOP)
}

/// How many bytes before an mbox offset its guard covers.
const GUARD_SPAN: u64 = 256;

/// The guard of an mbox offset: a hash (FNV-1a, which stays the same in every build) of the
/// bytes before it.
fn mbox_guard(file: &File, offset: u64) -> io::Result<Vec<u8>> {
    let start = offset.saturating_sub(GUARD_SPAN);
    let mut bytes = vec![0; (offset - start) as usize];
    file.read_exact_at(&mut bytes, start)?;
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    });
    Ok(hash.to_be_bytes().to_vec())
}

/// The file still has, at `offset`, the message boundary that a run left: the same bytes
/// before it, then a `From ` line or the end of the file.
fn mbox_resumes(file: &File, offset: u64, guard: &[u8]) -> io::Result<bool> {
    let len = file.metadata()?.len();
    if offset > len || mbox_guard(file, offset)? != guard {
        return Ok(false);
    }
    if offset == len {
        return Ok(true);
    }
    let mut start = [0; 5];
    match file.read_exact_at(&mut start, offset) {
        Ok(()) => Ok(&start == b"From "),
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(false),
        Err(e) => Err(e),
    }
}

/// The open folder of a [`Reader`].
enum Open {
    Mbox {
        mbox: mbox::Mbox<File>,
        file: PathBuf,
        /// The same file, for the guards (read at an offset, so the stream does not move).
        window: File,
    },
    Files {
        entries: Vec<Entry>,
        next: usize,
    },
}

/// The iterator that [`read`] gives. It holds one open folder and one message at a time.
pub struct Reader {
    store: LocalStore,
    at: Position,
    open: Option<Open>,
    limit: usize,
    body: Vec<u8>,
    stopped: bool,
}

impl Reader {
    pub(crate) fn new(store: LocalStore, from: Position, limit: usize) -> Reader {
        Reader {
            store,
            at: from,
            open: None,
            limit,
            body: Vec::new(),
            stopped: false,
        }
    }

    fn next_folder(&mut self) {
        self.open = None;
        self.at = Position {
            folder: self.at.folder.saturating_add(1),
            offset: 0,
            guard: Vec::new(),
        };
    }

    /// Opens a folder at `self.at`, or at its start when the folder changed so that the
    /// position does not hold.
    fn open_folder(&mut self, index: usize) -> io::Result<Open> {
        let location = &self.store.folders[index].location;
        Ok(match self.store.format {
            StoreFormat::Mbox => {
                let mut file = File::open(location)?;
                let window = file.try_clone()?;
                if self.at.offset > 0 && !mbox_resumes(&window, self.at.offset, &self.at.guard)? {
                    self.at.offset = 0;
                    self.at.guard.clear();
                }
                file.seek(SeekFrom::Start(self.at.offset))?;
                Open::Mbox {
                    mbox: mbox::Mbox::new(file, self.at.offset),
                    file: location.clone(),
                    window,
                }
            }
            format => {
                let entries = files::list(format, location)?;
                let next = if self.at.guard.is_empty() {
                    0
                } else {
                    entries.partition_point(|e| e.key <= self.at.guard)
                };
                self.at.offset = next as u64;
                Open::Files { entries, next }
            }
        })
    }

    /// The next item of the open folder: `Ok(None)` at its end, `Err` for an error that
    /// stops the run.
    fn next_in_folder(&mut self, index: usize) -> io::Result<Option<Item>> {
        let folder = &self.store.folders[index];
        let role = folder.role;
        let path = folder.path.clone();
        let location = folder.location.clone();
        let format = self.store.format;
        let limit = self.limit;
        let here = self.at.folder;
        let Some(open) = self.open.as_mut() else {
            return Ok(None);
        };
        match open {
            Open::Mbox { mbox, file, window } => {
                let Some(span) = mbox.next(&mut self.body, limit)? else {
                    return Ok(None);
                };
                let next = Position {
                    folder: here,
                    offset: span.end,
                    guard: mbox_guard(window, span.end)?,
                };
                let body = std::mem::take(&mut self.body);
                let problem = |bytes, reason| Item::Problem {
                    folder: path.clone(),
                    bytes,
                    reason,
                    next: next.clone(),
                };
                let item = if span.overflow {
                    let reason = ProblemReason::TooLarge {
                        file: file.clone(),
                        offset: span.start,
                        length: span.end - span.start,
                    };
                    problem(Vec::new(), reason)
                } else if !span.from_line {
                    if body.iter().all(u8::is_ascii_whitespace) {
                        Item::Skipped { next: next.clone() }
                    } else {
                        problem(body, ProblemReason::NotMbox)
                    }
                } else {
                    message(body, Mark::None, path.clone(), role, next.clone())
                };
                Ok(Some(item))
            }
            Open::Files { entries, next } => {
                let Some(entry) = entries.get(*next).cloned() else {
                    return Ok(None);
                };
                let after = Position {
                    folder: here,
                    offset: *next as u64 + 1,
                    guard: entry.key.clone(),
                };
                let item = match read_file(&entry, format, limit, &path, role, &after) {
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {
                        // The other app moved or removed the file after the listing. Its key
                        // stays when it moves inside the folder (Maildir `new/` to `cur/`).
                        let fresh = match files::list(format, &location) {
                            Ok(fresh) => fresh,
                            Err(e) if lasting(&e) => Vec::new(),
                            Err(e) => return Err(e),
                        };
                        let moved = fresh
                            .iter()
                            .find(|f| f.key == entry.key && f.path != entry.path)
                            .cloned();
                        *entries = fresh;
                        *next = entries.partition_point(|f| f.key <= entry.key);
                        let again =
                            moved.map(|m| read_file(&m, format, limit, &path, role, &after));
                        match again {
                            Some(Err(e)) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                            Some(Ok(item)) => item,
                            _ => Item::Skipped { next: after },
                        }
                    }
                    other => {
                        *next += 1;
                        other?
                    }
                };
                Ok(Some(item))
            }
        }
    }

    /// Ends the reader at the current position, for an error that can pass.
    fn stop(&mut self, folder: Vec<String>, error: &io::Error) -> Item {
        self.open = None;
        self.stopped = true;
        Item::Stopped {
            folder,
            reason: error.to_string(),
            at: self.at.clone(),
        }
    }
}

impl Iterator for Reader {
    type Item = Item;

    fn next(&mut self) -> Option<Item> {
        if self.stopped {
            return None;
        }
        loop {
            let index = usize::try_from(self.at.folder).ok()?;
            let path = self.store.folders.get(index)?.path.clone();
            if self.open.is_none() {
                match self.open_folder(index) {
                    Ok(open) => self.open = Some(open),
                    Err(e) if lasting(&e) => {
                        self.next_folder();
                        return Some(Item::Problem {
                            folder: path,
                            bytes: Vec::new(),
                            reason: ProblemReason::Io(e.to_string()),
                            next: self.at.clone(),
                        });
                    }
                    Err(e) => return Some(self.stop(path, &e)),
                }
            }
            match self.next_in_folder(index) {
                Ok(Some(item)) => {
                    self.at = item.next();
                    return Some(item);
                }
                Ok(None) => self.next_folder(),
                Err(e) => return Some(self.stop(path, &e)),
            }
        }
    }
}

/// A message's item: flags from the store's mark, else from its headers, and a draft in a
/// Drafts folder.
fn message(
    bytes: Vec<u8>,
    mark: Mark,
    folder: Vec<String>,
    role: Option<FolderRole>,
    next: Position,
) -> Item {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Item::Problem {
            folder,
            bytes,
            reason: ProblemReason::Empty,
            next,
        };
    }
    let (raw, status) = headers::strip_status(&bytes);
    if mark == Mark::Deleted || status.expunged() || status.deleted() {
        return Item::Skipped { next };
    }
    let mut flags = match mark {
        Mark::Flags(flags) => flags,
        _ => status.flags().unwrap_or_default(),
    };
    flags.draft |= role == Some(FolderRole::Drafts);
    Item::Message(SourceMessage {
        folder,
        role,
        raw,
        flags,
        next,
    })
}

/// A message file without the `From ` envelope line that old Thunderbird maildir stores and
/// some delivery agents write first. Such a line is never a header, so nothing else is lost.
fn without_envelope(mut bytes: Vec<u8>) -> Vec<u8> {
    if bytes.starts_with(b"From ") {
        let end = memchr::memchr(b'\n', &bytes).map_or(bytes.len(), |i| i + 1);
        bytes.drain(..end);
    }
    bytes
}

/// The item of one message file. `Err` is an error that stops the run, or `NotFound` for a
/// file that went after the listing.
fn read_file(
    entry: &Entry,
    format: StoreFormat,
    limit: usize,
    folder: &[String],
    role: Option<FolderRole>,
    next: &Position,
) -> io::Result<Item> {
    let problem = |bytes, reason| Item::Problem {
        folder: folder.to_vec(),
        bytes,
        reason,
        next: next.clone(),
    };
    let too_large = |file: &std::path::Path, length| {
        let reason = ProblemReason::TooLarge {
            file: file.to_path_buf(),
            offset: 0,
            length,
        };
        problem(Vec::new(), reason)
    };
    if entry.size > limit as u64 {
        return Ok(too_large(&entry.path, entry.size));
    }
    let bytes = match crate::config::read_capped(&entry.path, limit as u64) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::FileTooLarge => {
            let length = std::fs::metadata(&entry.path).map_or(entry.size, |m| m.len());
            return Ok(too_large(&entry.path, length));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound || !lasting(&e) => return Err(e),
        Err(e) => return Ok(problem(Vec::new(), ProblemReason::Io(e.to_string()))),
    };
    if format != StoreFormat::Emlx {
        let raw = without_envelope(bytes);
        return Ok(message(
            raw,
            entry.mark,
            folder.to_vec(),
            role,
            next.clone(),
        ));
    }
    let Some(parsed) = emlx::split(&bytes) else {
        return Ok(problem(bytes, ProblemReason::BadEmlx));
    };
    if parsed.deleted {
        return Ok(Item::Skipped { next: next.clone() });
    }
    let mark = parsed.flags.map_or(Mark::None, Mark::Flags);
    let partial =
        emlx::partial_id(&entry.path).and_then(|id| emlx::attachments_dir(&entry.path, id));
    let Some(dir) = partial else {
        let raw = parsed.message.to_vec();
        return Ok(message(raw, mark, folder.to_vec(), role, next.clone()));
    };
    Ok(match emlx::rebuild(parsed.message, &dir, limit) {
        Ok(raw) => message(raw, mark, folder.to_vec(), role, next.clone()),
        Err(emlx::Rebuild::Missing(parts)) => problem(bytes, ProblemReason::MissingParts(parts)),
        Err(emlx::Rebuild::TooLarge { file, length }) => too_large(&file, length),
    })
}

#[cfg(test)]
pub(crate) fn parse_marks_for_fuzz(bytes: &[u8]) {
    let _ = files::parse_marks(bytes);
    let _ = files::parse_unseen(&String::from_utf8_lossy(bytes));
    let _ = emlx::split(bytes);
}

#[cfg(test)]
pub(crate) fn rebuild_for_fuzz(bytes: &[u8], dir: &std::path::Path) -> Option<Vec<u8>> {
    emlx::rebuild(bytes, dir, 1 << 20).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::found::LocalFolder;

    fn mbox_store(dir: &std::path::Path, bytes: &[u8]) -> LocalStore {
        let location = dir.join("Inbox");
        std::fs::write(&location, bytes).unwrap();
        LocalStore {
            label: "test".into(),
            format: StoreFormat::Mbox,
            root: dir.to_path_buf(),
            folders: vec![LocalFolder {
                path: vec!["Inbox".into()],
                role: Some(FolderRole::Inbox),
                bytes: bytes.len() as u64,
                location,
            }],
        }
    }

    #[test]
    fn a_message_over_the_limit_stays_in_the_source() {
        let dir = tempfile::tempdir().unwrap();
        let big = format!("Subject: big\n\n{}\n", "x".repeat(200));
        let data = format!(
            "From a 00:00\nSubject: one\n\nx\n\nFrom b 00:00\n{big}\nFrom c 00:00\nSubject: three\n\ny\n"
        );
        let store = mbox_store(dir.path(), data.as_bytes());
        let items: Vec<Item> = Reader::new(store.clone(), Position::START, 100).collect();
        assert_eq!(items.len(), 3);
        let Item::Problem { reason, bytes, .. } = &items[1] else {
            panic!("{:?}", items[1]);
        };
        assert!(bytes.is_empty());
        let ProblemReason::TooLarge {
            file,
            offset,
            length,
        } = reason
        else {
            panic!("{reason:?}");
        };
        let source = std::fs::read(file).unwrap();
        let kept = &source[*offset as usize..(*offset + *length) as usize];
        assert!(kept.starts_with(b"From b 00:00\nSubject: big"));
        assert!(matches!(&items[2], Item::Message(m) if m.raw == b"Subject: three\n\ny\n"));
        let rest: Vec<Item> = Reader::new(store, items[1].next(), 100).collect();
        assert_eq!(rest, items[2..]);
    }

    #[test]
    fn a_missing_folder_is_a_problem_and_the_rest_reads() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = mbox_store(dir.path(), b"From a 00:00\nSubject: one\n\nx\n");
        let mut gone = store.folders[0].clone();
        gone.location = dir.path().join("gone");
        gone.path = vec!["Gone".into()];
        store.folders.insert(0, gone);
        let items: Vec<Item> = read(&store, Position::START).collect();
        assert!(matches!(
            &items[0],
            Item::Problem {
                reason: ProblemReason::Io(_),
                ..
            }
        ));
        assert_eq!(
            items[0].next(),
            Position {
                folder: 1,
                offset: 0,
                guard: Vec::new(),
            }
        );
        assert!(matches!(&items[1], Item::Message(m) if m.folder == ["Inbox"]));
    }

    /// An Apple Mail folder with one partial message whose attachment file has `size` bytes.
    fn partial_store(dir: &std::path::Path, size: usize) -> LocalStore {
        let folder = dir.join("Box.mbox");
        std::fs::create_dir_all(folder.join("Messages")).unwrap();
        std::fs::create_dir_all(folder.join("Attachments/7/2")).unwrap();
        std::fs::write(folder.join("Attachments/7/2/film.mov"), vec![b'x'; size]).unwrap();
        let message = format!(
            "Content-Type: multipart/mixed; boundary=\"b\"\n\n--b\nContent-Type: text/plain\n\nhi\n\
--b\nContent-Type: video/quicktime\nContent-Transfer-Encoding: base64\n\
X-Apple-Content-Length: {size}\n\n\n--b--\n"
        );
        let emlx = format!("{}\n{message}", message.len());
        std::fs::write(folder.join("Messages/7.partial.emlx"), emlx).unwrap();
        LocalStore {
            label: "test".into(),
            format: StoreFormat::Emlx,
            root: dir.to_path_buf(),
            folders: vec![LocalFolder {
                path: vec!["Box".into()],
                role: None,
                bytes: 0,
                location: folder,
            }],
        }
    }

    #[test]
    fn an_attachment_over_the_limit_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let store = partial_store(dir.path(), 300);
        let items: Vec<Item> = Reader::new(store, Position::START, 1000).collect();
        assert!(
            matches!(&items[..], [Item::Message(m)] if m.raw.ends_with(b"eHh4\n--b--\n")),
            "{items:?}"
        );

        // Over the limit, and 700 bytes that base64 makes 936 (825 are left): neither file is
        // read. The files cannot be read here, so a reader that tried would see them missing.
        for size in [4000, 700] {
            let dir = tempfile::tempdir().unwrap();
            let store = partial_store(dir.path(), size);
            let film = store.folders[0].location.join("Attachments/7/2/film.mov");
            std::fs::set_permissions(&film, std::os::unix::fs::PermissionsExt::from_mode(0o000))
                .unwrap();
            if std::fs::File::open(&film).is_ok() {
                // Running as root: the permissions stop nothing.
                return;
            }
            let items: Vec<Item> = Reader::new(store, Position::START, 1000).collect();
            let [Item::Problem { reason, bytes, .. }] = &items[..] else {
                panic!("{items:?}");
            };
            assert!(bytes.is_empty());
            assert_eq!(
                reason,
                &ProblemReason::TooLarge {
                    file: film,
                    offset: 0,
                    length: size as u64
                }
            );
        }
    }
}
