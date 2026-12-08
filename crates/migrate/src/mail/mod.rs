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
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

/// The largest message Hyperbox reads. A larger one is a problem, kept by its place in the
/// source, never held in memory.
pub const MAX_MESSAGE: usize = 256 * 1024 * 1024;

/// A place in a [`LocalStore`]: a folder index and, in that folder, the byte offset of a
/// message's `From ` line (mbox) or a file index (the other formats).
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct Position {
    pub folder: u32,
    pub offset: u64,
}

impl Position {
    pub const START: Position = Position {
        folder: 0,
        offset: 0,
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
    /// Maildir `T` flag).
    Skipped {
        next: Position,
    },
}

impl Item {
    /// The position after this item.
    pub fn next(&self) -> Position {
        match self {
            Item::Message(m) => m.next,
            Item::Problem { next, .. } | Item::Skipped { next } => *next,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceMessage {
    pub folder: Vec<String>,
    pub role: Option<FolderRole>,
    /// The message's bytes without the status headers (`Status`, `X-Status`,
    /// `X-Mozilla-Status`, `X-Mozilla-Status2`, `X-Mozilla-Keys`). Nothing else is changed.
    pub raw: Vec<u8>,
    pub flags: Flags,
    pub next: Position,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProblemReason {
    /// The file or folder did not read.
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

/// The open folder of a [`Reader`].
enum Open {
    Mbox {
        mbox: mbox::Mbox<File>,
        file: PathBuf,
    },
    Files(Vec<Entry>),
}

/// The iterator that [`read`] gives. It holds one open folder and one message at a time.
pub struct Reader {
    store: LocalStore,
    at: Position,
    open: Option<Open>,
    limit: usize,
    body: Vec<u8>,
}

impl Reader {
    pub(crate) fn new(store: LocalStore, from: Position, limit: usize) -> Reader {
        Reader {
            store,
            at: from,
            open: None,
            limit,
            body: Vec::new(),
        }
    }

    fn next_folder(&mut self) {
        self.open = None;
        self.at = Position {
            folder: self.at.folder.saturating_add(1),
            offset: 0,
        };
    }

    fn open_folder(&mut self, index: usize) -> io::Result<Open> {
        let location = &self.store.folders[index].location;
        Ok(match self.store.format {
            StoreFormat::Mbox => {
                let mut file = File::open(location)?;
                file.seek(SeekFrom::Start(self.at.offset))?;
                Open::Mbox {
                    mbox: mbox::Mbox::new(file, self.at.offset),
                    file: location.clone(),
                }
            }
            format => Open::Files(files::list(format, location)?),
        })
    }

    /// The next item of the open folder, `None` at its end.
    fn next_in_folder(&mut self, index: usize) -> Option<Item> {
        let folder = &self.store.folders[index];
        let role = folder.role;
        let path = folder.path.clone();
        let format = self.store.format;
        let here = self.at;
        let problem = |bytes, reason, next| Item::Problem {
            folder: path.clone(),
            bytes,
            reason,
            next,
        };
        match self.open.as_mut()? {
            Open::Mbox { mbox, file } => {
                let span = match mbox.next(&mut self.body, self.limit) {
                    Ok(Some(span)) => span,
                    Ok(None) => return None,
                    Err(e) => {
                        // The rest of this file cannot be read: the item names the error, and
                        // the run goes on at the next folder.
                        let next = Position {
                            folder: here.folder.saturating_add(1),
                            offset: 0,
                        };
                        self.open = None;
                        self.at = next;
                        return Some(problem(Vec::new(), ProblemReason::Io(e.to_string()), next));
                    }
                };
                let next = Position {
                    folder: here.folder,
                    offset: span.end,
                };
                self.at = next;
                let body = std::mem::take(&mut self.body);
                if span.overflow {
                    let reason = ProblemReason::TooLarge {
                        file: file.clone(),
                        offset: span.start,
                        length: span.end - span.start,
                    };
                    return Some(problem(Vec::new(), reason, next));
                }
                if !span.from_line {
                    if body.iter().all(u8::is_ascii_whitespace) {
                        return Some(Item::Skipped { next });
                    }
                    return Some(problem(body, ProblemReason::NotMbox, next));
                }
                Some(message(
                    body,
                    Mark::None,
                    path.clone(),
                    role,
                    next,
                    &problem,
                ))
            }
            Open::Files(entries) => {
                let index = usize::try_from(here.offset).unwrap_or(usize::MAX);
                let entry = entries.get(index)?.clone();
                let next = Position {
                    folder: here.folder,
                    offset: here.offset + 1,
                };
                self.at = next;
                Some(read_file(
                    &entry,
                    format,
                    self.limit,
                    path.clone(),
                    role,
                    next,
                ))
            }
        }
    }
}

impl Iterator for Reader {
    type Item = Item;

    fn next(&mut self) -> Option<Item> {
        loop {
            let index = usize::try_from(self.at.folder).ok()?;
            let path = self.store.folders.get(index)?.path.clone();
            if self.open.is_none() {
                match self.open_folder(index) {
                    Ok(open) => self.open = Some(open),
                    Err(e) => {
                        self.next_folder();
                        return Some(Item::Problem {
                            folder: path,
                            bytes: Vec::new(),
                            reason: ProblemReason::Io(e.to_string()),
                            next: self.at,
                        });
                    }
                }
            }
            match self.next_in_folder(index) {
                Some(item) => return Some(item),
                None => self.next_folder(),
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
    problem: &dyn Fn(Vec<u8>, ProblemReason, Position) -> Item,
) -> Item {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return problem(bytes, ProblemReason::Empty, next);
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

fn read_file(
    entry: &Entry,
    format: StoreFormat,
    limit: usize,
    folder: Vec<String>,
    role: Option<FolderRole>,
    next: Position,
) -> Item {
    let problem = |bytes, reason, next| Item::Problem {
        folder: folder.clone(),
        bytes,
        reason,
        next,
    };
    let too_large = || {
        problem(
            Vec::new(),
            ProblemReason::TooLarge {
                file: entry.path.clone(),
                offset: 0,
                length: entry.size,
            },
            next,
        )
    };
    let bytes = match crate::config::read_capped(&entry.path, limit as u64) {
        Ok(bytes) => bytes,
        Err(_) if entry.size > limit as u64 => return too_large(),
        Err(e) => return problem(Vec::new(), ProblemReason::Io(e.to_string()), next),
    };
    if format != StoreFormat::Emlx {
        return message(bytes, entry.mark, folder.clone(), role, next, &problem);
    }
    let Some(parsed) = emlx::split(&bytes) else {
        return problem(bytes, ProblemReason::BadEmlx, next);
    };
    if parsed.deleted {
        return Item::Skipped { next };
    }
    let mark = parsed.flags.map_or(Mark::None, Mark::Flags);
    let partial =
        emlx::partial_id(&entry.path).and_then(|id| emlx::attachments_dir(&entry.path, id));
    let Some(dir) = partial else {
        let raw = parsed.message.to_vec();
        return message(raw, mark, folder.clone(), role, next, &problem);
    };
    match emlx::rebuild(parsed.message, &dir, limit) {
        Ok(raw) => message(raw, mark, folder.clone(), role, next, &problem),
        Err(parts) => problem(bytes, ProblemReason::MissingParts(parts), next),
    }
}

#[cfg(test)]
pub(crate) fn parse_marks_for_fuzz(bytes: &[u8]) {
    let _ = files::parse_marks(bytes);
    let _ = files::parse_unseen(&String::from_utf8_lossy(bytes));
    let _ = emlx::split(bytes);
}

#[cfg(test)]
pub(crate) fn rebuild_for_fuzz(
    bytes: &[u8],
    dir: &std::path::Path,
) -> Result<Vec<u8>, Vec<String>> {
    emlx::rebuild(bytes, dir, 1 << 20)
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
                offset: 0
            }
        );
        assert!(matches!(&items[1], Item::Message(m) if m.folder == ["Inbox"]));
    }
}
