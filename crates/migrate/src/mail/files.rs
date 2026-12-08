//! The stores with one file per message: Maildir, MH, `.emlx` and `.eml` folders. A folder's
//! files are listed in a fixed order, so a file index is a position that a later run finds
//! again.

use crate::found::StoreFormat;
use hyperbox_core::contract::model::Flags;
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};

/// The deepest folder walk inside one Apple Mail `.mbox` folder.
const MAX_DEPTH: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) path: PathBuf,
    pub(crate) size: u64,
    pub(crate) mark: Mark,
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

/// The files of one folder, in reading order.
pub(crate) fn list(format: StoreFormat, location: &Path) -> io::Result<Vec<Entry>> {
    match format {
        StoreFormat::Maildir { .. } => maildir(location),
        StoreFormat::Mh => mh(location),
        StoreFormat::Emlx => emlx(location),
        StoreFormat::Eml => eml(location),
        StoreFormat::Mbox => Ok(Vec::new()),
    }
}

/// The size of a regular file, `None` for anything else. Links are not followed: a folder of
/// another app never sends the reader out of it.
fn regular(entry: &std::fs::DirEntry) -> Option<u64> {
    let kind = entry.file_type().ok()?;
    kind.is_file()
        .then(|| entry.metadata().map(|m| m.len()).unwrap_or(0))
}

fn sorted_names(dir: &Path) -> io::Result<Vec<(String, PathBuf, u64)>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let Some(size) = regular(&entry) else {
            continue;
        };
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        out.push((name, entry.path(), size));
    }
    out.sort();
    Ok(out)
}

fn maildir(dir: &Path) -> io::Result<Vec<Entry>> {
    let mut out = Vec::new();
    for sub in ["cur", "new"] {
        let path = dir.join(sub);
        if !path.is_dir() {
            continue;
        }
        for (name, path, size) in sorted_names(&path)? {
            let mark = match name.rsplit_once(":2,") {
                Some((_, info)) if info.contains('T') => Mark::Deleted,
                Some((_, info)) => Mark::Flags(Flags {
                    seen: info.contains('S'),
                    starred: info.contains('F'),
                    answered: info.contains('R'),
                    draft: info.contains('D'),
                }),
                None => Mark::None,
            };
            let mark = match (sub, mark) {
                // A message in `new/` was never seen by any app.
                ("new", Mark::None) => Mark::Flags(Flags::default()),
                (_, mark) => mark,
            };
            out.push(Entry { path, size, mark });
        }
    }
    Ok(out)
}

fn mh(dir: &Path) -> io::Result<Vec<Entry>> {
    let mut numbered: Vec<(u32, PathBuf, u64)> = sorted_names(dir)?
        .into_iter()
        .filter_map(|(name, path, size)| Some((name.parse().ok()?, path, size)))
        .collect();
    numbered.sort();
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
            Entry { path, size, mark }
        })
        .collect())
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
        let size = std::fs::metadata(dir)?.len();
        return Ok(vec![Entry {
            path: dir.to_path_buf(),
            size,
            mark: Mark::None,
        }]);
    }
    let mut found = Vec::new();
    walk_emlx(dir, 0, &mut found)?;
    found.sort_by_key(|entry| emlx_key(&entry.path));
    Ok(found)
}

fn walk_emlx(dir: &Path, depth: usize, out: &mut Vec<Entry>) -> io::Result<()> {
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
                walk_emlx(&entry.path(), depth + 1, out)?;
            }
        } else if kind.is_file() && name.ends_with(".emlx") && !name.starts_with('.') {
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            out.push(Entry {
                path: entry.path(),
                size,
                mark: Mark::None,
            });
        }
    }
    Ok(())
}

/// Apple Mail numbers its messages: sort by the number, then by the path.
fn emlx_key(path: &Path) -> (u64, PathBuf) {
    let number = path
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.split('.').next())
        .and_then(|n| n.parse().ok())
        .unwrap_or(u64::MAX);
    (number, path.to_path_buf())
}

fn eml(location: &Path) -> io::Result<Vec<Entry>> {
    if location.is_file() {
        let size = std::fs::metadata(location)?.len();
        return Ok(vec![Entry {
            path: location.to_path_buf(),
            size,
            mark: Mark::None,
        }]);
    }
    Ok(sorted_names(location)?
        .into_iter()
        .filter(|(name, _, _)| is_eml_name(name))
        .map(|(_, path, size)| Entry {
            path,
            size,
            mark: Mark::None,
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
