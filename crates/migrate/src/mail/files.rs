//! The stores with one file per message: Maildir, MH, `.emlx` and `.eml` folders. A folder's
//! files are listed in the order of a key that stays when the other app changes the folder
//! (a Maildir file that moves from `new/` to `cur/`, a new message, an expunge), so a later
//! run goes on after the key of the last file it read and skips no file.

use crate::found::StoreFormat;
use hyperbox_core::contract::model::Flags;
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::io;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

/// The deepest folder walk inside one Apple Mail `.mbox` folder.
const MAX_DEPTH: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) path: PathBuf,
    pub(crate) size: u64,
    pub(crate) mark: Mark,
    /// The reading order. Bytes compare as the order does.
    pub(crate) key: Vec<u8>,
}

/// What the store says about a file before it is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mark {
    /// Nothing: the flags come from the file.
    None,
    Flags(Flags),
    /// Deleted and not yet expunged (Maildir `T`, a Claws deleted mark).
    Deleted,
}

/// The files of one folder, in reading order (by key, then by path).
pub(crate) fn list(format: StoreFormat, location: &Path) -> io::Result<Vec<Entry>> {
    let mut entries = match format {
        StoreFormat::Maildir { .. } => maildir(location)?,
        StoreFormat::Mh => mh(location)?,
        StoreFormat::Emlx => emlx(location)?,
        StoreFormat::Eml => eml(location)?,
        StoreFormat::Mbox => Vec::new(),
    };
    entries.sort_by(|a, b| (&a.key, &a.path).cmp(&(&b.key, &b.path)));
    Ok(entries)
}

/// The size of a regular file, `None` for anything else. Links are not followed: a folder of
/// another app never sends the reader out of it.
fn regular(entry: &std::fs::DirEntry) -> Option<u64> {
    let kind = entry.file_type().ok()?;
    kind.is_file()
        .then(|| entry.metadata().map(|m| m.len()).unwrap_or(0))
}

/// The regular files of `dir` that are not hidden. A name need not be UTF-8: old exports
/// from other systems have such names, and their messages count as much as the others.
fn files_of(dir: &Path) -> io::Result<Vec<(OsString, PathBuf, u64)>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let Some(size) = regular(&entry) else {
            continue;
        };
        let name = entry.file_name();
        if name.as_bytes().starts_with(b".") {
            continue;
        }
        out.push((name, entry.path(), size));
    }
    Ok(out)
}

/// A Maildir file name's unique part: the name without its `:2,` flags.
fn unique(name: &[u8]) -> &[u8] {
    memchr::memmem::rfind(name, b":2,").map_or(name, |at| &name[..at])
}

fn maildir(dir: &Path) -> io::Result<Vec<Entry>> {
    let mut out = Vec::new();
    for sub in ["cur", "new"] {
        let path = dir.join(sub);
        if !path.is_dir() {
            continue;
        }
        for (name, path, size) in files_of(&path)? {
            let name = name.as_bytes();
            let key = unique(name).to_vec();
            let mark = match name.get(key.len() + 3..) {
                Some(info) if info.contains(&b'T') => Mark::Deleted,
                Some(info) => Mark::Flags(Flags {
                    seen: info.contains(&b'S'),
                    starred: info.contains(&b'F'),
                    answered: info.contains(&b'R'),
                    draft: info.contains(&b'D'),
                }),
                None => Mark::None,
            };
            let mark = match (sub, mark) {
                // A message in `new/` was never seen by any app.
                ("new", Mark::None) => Mark::Flags(Flags::default()),
                (_, mark) => mark,
            };
            out.push(Entry {
                path,
                size,
                mark,
                key,
            });
        }
    }
    Ok(out)
}

fn mh(dir: &Path) -> io::Result<Vec<Entry>> {
    let numbered: Vec<(u32, PathBuf, u64)> = files_of(dir)?
        .into_iter()
        .filter_map(|(name, path, size)| Some((mh_number(&name)?, path, size)))
        .collect();
    let marks = claws_marks(dir);
    let unseen = if marks.is_none() {
        mh_unseen(dir)
    } else {
        None
    };
    Ok(numbered
        .into_iter()
        .map(|(number, path, size)| {
            let mark = match (&marks, &unseen) {
                (Some(marks), _) => claws_mark(marks.get(&number).copied()),
                (None, Some(unseen)) => Mark::Flags(Flags {
                    seen: !unseen.contains(&number),
                    ..Flags::default()
                }),
                (None, None) => Mark::None,
            };
            Entry {
                path,
                size,
                mark,
                key: number.to_be_bytes().to_vec(),
            }
        })
        .collect())
}

fn mh_number(name: &OsStr) -> Option<u32> {
    let name = name.to_str()?;
    if !name.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    name.parse().ok()
}

/// Claws Mail and Sylpheed message flag bits (`procmsg.h`).
const CLAWS_NEW: u32 = 1;
const CLAWS_UNREAD: u32 = 2;
const CLAWS_MARKED: u32 = 4;
const CLAWS_DELETED: u32 = 8;
const CLAWS_REPLIED: u32 = 16;

fn claws_mark(bits: Option<u32>) -> Mark {
    // A message the mark file does not list is new and unread, as Claws shows it.
    let bits = bits.unwrap_or(CLAWS_NEW | CLAWS_UNREAD);
    if bits & CLAWS_DELETED != 0 {
        return Mark::Deleted;
    }
    Mark::Flags(Flags {
        seen: bits & (CLAWS_NEW | CLAWS_UNREAD) == 0,
        starred: bits & CLAWS_MARKED != 0,
        answered: bits & CLAWS_REPLIED != 0,
        draft: false,
    })
}

/// The marks of `.claws_mark` (or Sylpheed's `.sylpheed_mark`): a version (2), then pairs of
/// message number and flags. Claws writes little-endian; old files and Sylpheed on some
/// machines are big-endian, which the version shows.
pub(crate) fn claws_marks(dir: &Path) -> Option<HashMap<u32, u32>> {
    let bytes = [".claws_mark", ".sylpheed_mark"]
        .iter()
        .find_map(|name| crate::config::read_capped(&dir.join(name), 64 * 1024 * 1024).ok())?;
    parse_marks(&bytes)
}

pub(crate) fn parse_marks(bytes: &[u8]) -> Option<HashMap<u32, u32>> {
    let version: [u8; 4] = bytes.get(..4)?.try_into().ok()?;
    let read: fn([u8; 4]) -> u32 = if u32::from_le_bytes(version) == 2 {
        u32::from_le_bytes
    } else if u32::from_be_bytes(version) == 2 {
        u32::from_be_bytes
    } else {
        return None;
    };
    let mut marks = HashMap::new();
    for pair in bytes[4..].chunks_exact(8) {
        let number = read(pair[..4].try_into().ok()?);
        let flags = read(pair[4..].try_into().ok()?);
        marks.insert(number, flags);
    }
    Some(marks)
}

/// The `unseen` sequence of `.mh_sequences` ("unseen: 1-3 7").
fn mh_unseen(dir: &Path) -> Option<HashSet<u32>> {
    let bytes = crate::config::read_small(&dir.join(".mh_sequences"))?;
    Some(parse_unseen(&String::from_utf8_lossy(&bytes)))
}

pub(crate) fn parse_unseen(text: &str) -> HashSet<u32> {
    let mut unseen = HashSet::new();
    for line in text.lines() {
        let Some((name, list)) = line.split_once(':') else {
            continue;
        };
        if name.trim() != "unseen" {
            continue;
        }
        for item in list.split_whitespace() {
            let range = match item.split_once('-') {
                Some((a, b)) => a.parse::<u32>().ok().zip(b.parse::<u32>().ok()),
                None => item.parse::<u32>().ok().map(|n| (n, n)),
            };
            // A range is capped: a hostile file cannot make a set of four billion numbers.
            if let Some((a, b)) = range.filter(|(a, b)| a <= b && b - a < 1_000_000) {
                unseen.extend(a..=b);
            }
        }
    }
    unseen
}

/// The `.emlx` files of one Apple Mail `.mbox` folder, at any depth under it, but not those of
/// its child `.mbox` folders.
fn emlx(dir: &Path) -> io::Result<Vec<Entry>> {
    if dir.is_file() {
        return single(dir);
    }
    let mut found = Vec::new();
    walk_emlx(dir, dir, 0, &mut found)?;
    Ok(found)
}

/// A folder that is one picked file.
fn single(path: &Path) -> io::Result<Vec<Entry>> {
    let size = std::fs::metadata(path)?.len();
    Ok(vec![Entry {
        path: path.to_path_buf(),
        size,
        mark: Mark::None,
        key: path
            .file_name()
            .map_or_else(Vec::new, |n| n.as_bytes().to_vec()),
    }])
}

fn walk_emlx(top: &Path, dir: &Path, depth: usize, out: &mut Vec<Entry>) -> io::Result<()> {
    if depth > MAX_DEPTH {
        return Ok(());
    }
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            if !name.ends_with(".mbox") && name != "Attachments" {
                walk_emlx(top, &entry.path(), depth + 1, out)?;
            }
        } else if kind.is_file() && name.ends_with(".emlx") && !name.starts_with('.') {
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            let path = entry.path();
            let key = emlx_key(top, &path);
            out.push(Entry {
                path,
                size,
                mark: Mark::None,
                key,
            });
        }
    }
    Ok(())
}

/// Apple Mail numbers its messages: the number, then the path under the folder. A partial
/// message that Apple Mail downloads in full keeps its number (`7.partial.emlx`, `7.emlx`).
fn emlx_key(top: &Path, path: &Path) -> Vec<u8> {
    let number = path
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.split('.').next())
        .and_then(|n| n.parse::<u64>().ok())
        .unwrap_or(u64::MAX);
    let mut key = number.to_be_bytes().to_vec();
    key.extend_from_slice(
        path.strip_prefix(top)
            .unwrap_or(path)
            .as_os_str()
            .as_bytes(),
    );
    key
}

fn eml(location: &Path) -> io::Result<Vec<Entry>> {
    if location.is_file() {
        return single(location);
    }
    Ok(files_of(location)?
        .into_iter()
        .filter(|(name, _, _)| is_eml_name(&name.to_string_lossy()))
        .map(|(name, path, size)| Entry {
            path,
            size,
            mark: Mark::None,
            key: name.into_vec(),
        })
        .collect())
}

pub(crate) fn is_eml_name(name: &str) -> bool {
    name.len() > 4 && name[name.len() - 4..].eq_ignore_ascii_case(".eml")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_in_both_byte_orders() {
        let mut le = 2u32.to_le_bytes().to_vec();
        le.extend(7u32.to_le_bytes());
        le.extend((CLAWS_MARKED | CLAWS_REPLIED).to_le_bytes());
        let mut be = 2u32.to_be_bytes().to_vec();
        be.extend(7u32.to_be_bytes());
        be.extend((CLAWS_MARKED | CLAWS_REPLIED).to_be_bytes());
        for bytes in [le, be] {
            let marks = parse_marks(&bytes).unwrap();
            assert_eq!(marks.get(&7), Some(&(CLAWS_MARKED | CLAWS_REPLIED)));
        }
        assert!(parse_marks(&[9, 0, 0, 0]).is_none());
        assert_eq!(
            claws_mark(None),
            Mark::Flags(Flags::default()),
            "an unlisted message is unread"
        );
        assert_eq!(claws_mark(Some(CLAWS_DELETED)), Mark::Deleted);
    }

    #[test]
    fn unseen_sequence() {
        let unseen = parse_unseen("cur: 4\nunseen: 1-3 7 9-8 x\n");
        let mut list: Vec<_> = unseen.into_iter().collect();
        list.sort();
        assert_eq!(list, [1, 2, 3, 7]);
        assert!(parse_unseen("unseen: 0-4294967295").is_empty());
    }
}
