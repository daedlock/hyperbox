//! The folder trees of the local stores: which files and folders are mail folders, their
//! names and their sizes. Listings only: no message is read here.

use crate::found::{LocalFolder, MaildirFlavor};
use hyperbox_core::contract::model::FolderRole;
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::Path;

/// The deepest folder tree Hyperbox follows. Deeper is a loop or a mistake.
const MAX_DEPTH: usize = 24;

/// The role of a top folder, by its name in the apps that Hyperbox reads.
pub(crate) fn role_for(name: &str) -> Option<FolderRole> {
    Some(match name.to_lowercase().as_str() {
        "inbox" => FolderRole::Inbox,
        "sent" | "sent mail" | "sent messages" | "sent items" | "sent-mail" => FolderRole::Sent,
        "drafts" | "draft" => FolderRole::Drafts,
        "trash" | "deleted messages" | "deleted items" | "bin" => FolderRole::Trash,
        "archive" | "archives" => FolderRole::Archive,
        "junk" | "spam" | "junk e-mail" | "junk mail" => FolderRole::Spam,
        _ => return None,
    })
}

fn folder(path: Vec<String>, location: &Path, bytes: u64) -> LocalFolder {
    let role = match path.as_slice() {
        [top] => role_for(top),
        _ => None,
    };
    LocalFolder {
        path,
        role,
        bytes,
        location: location.to_path_buf(),
    }
}

/// The child folders and files of `dir`, sorted, without links, each with its name as text.
/// A name that is not UTF-8 shows with a replacement character; its entry keeps the real
/// name, which every path is made from.
fn children(dir: &Path) -> Vec<(String, std::fs::DirEntry)> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<_> = read
        .filter_map(Result::ok)
        .map(|e| (e.file_name(), e))
        .collect();
    out.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    out.into_iter()
        .map(|(name, e)| (name.to_string_lossy().into_owned(), e))
        .collect()
}

/// `prefix`, the real name, then `suffix`: a path of a name that need not be UTF-8.
fn around(prefix: &str, name: &OsStr, suffix: &str) -> OsString {
    let mut out = prefix.as_bytes().to_vec();
    out.extend_from_slice(name.as_bytes());
    out.extend_from_slice(suffix.as_bytes());
    OsString::from_vec(out)
}

fn is_dir(entry: &std::fs::DirEntry) -> bool {
    entry.file_type().is_ok_and(|t| t.is_dir())
}

fn file_size(entry: &std::fs::DirEntry) -> Option<u64> {
    let kind = entry.file_type().ok()?;
    kind.is_file()
        .then(|| entry.metadata().map(|m| m.len()).unwrap_or(0))
}

/// Thunderbird's own names for a folder file: `%XX` escapes.
fn unescape_name(name: &str) -> String {
    let bytes = name.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(byte) = bytes
                .get(i + 1..i + 3)
                .and_then(|h| std::str::from_utf8(h).ok())
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| name.to_owned())
}

/// Files beside the mbox files that are not folders: Thunderbird's own files. Any other file
/// is a folder when it starts with a `From ` line, whatever its name ("Logs.txt" can be one).
fn is_mbox_side_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let own = [
        "msgfilterrules.dat",
        "popstate.dat",
        "foldertree.json",
        "panacea.dat",
        "filterlog.html",
        "junklog.html",
    ];
    lower.starts_with('.')
        || lower.ends_with(".msf")
        || lower.ends_with(".sbd")
        || lower.ends_with(".mozlz4")
        || own.contains(&lower.as_str())
}

/// An mbox file starts with `From `, or is empty.
pub(crate) fn is_mbox_file(path: &Path) -> bool {
    use std::io::Read;
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    let mut start = [0u8; 5];
    let mut taken = file.take(5);
    let mut read = 0;
    while read < 5 {
        match taken.read(&mut start[read..]) {
            Ok(0) => break,
            Ok(n) => read += n,
            Err(_) => return false,
        }
    }
    read == 0 || &start[..read] == b"From "
}

/// Thunderbird's layout: each mbox file is a folder, its subfolders in `<name>.sbd/`.
pub(crate) fn mbox_tree(root: &Path) -> Vec<LocalFolder> {
    let mut out = Vec::new();
    mbox_level(root, &mut Vec::new(), 0, &mut out);
    out
}

fn mbox_level(dir: &Path, prefix: &mut Vec<String>, depth: usize, out: &mut Vec<LocalFolder>) {
    if depth > MAX_DEPTH {
        return;
    }
    let entries = children(dir);
    let mut sbd: Vec<OsString> = entries
        .iter()
        .filter(|(name, e)| is_dir(e) && name.ends_with(".sbd"))
        .map(|(_, e)| {
            let name = e.file_name();
            let stem = &name.as_bytes()[..name.len() - ".sbd".len()];
            OsStr::from_bytes(stem).to_owned()
        })
        .collect();
    for (name, entry) in &entries {
        let Some(size) = file_size(entry) else {
            continue;
        };
        if is_mbox_side_file(name) || !is_mbox_file(&entry.path()) {
            continue;
        }
        prefix.push(unescape_name(name));
        out.push(folder(prefix.clone(), &entry.path(), size));
        let real = entry.file_name();
        if let Some(i) = sbd.iter().position(|s| *s == real) {
            sbd.remove(i);
            mbox_level(&dir.join(around("", &real, ".sbd")), prefix, depth + 1, out);
        }
        prefix.pop();
    }
    // A `.sbd` folder whose mbox file is gone still holds folders.
    for stem in sbd {
        prefix.push(unescape_name(&stem.to_string_lossy()));
        mbox_level(&dir.join(around("", &stem, ".sbd")), prefix, depth + 1, out);
        prefix.pop();
    }
}

/// A Maildir folder has `cur/` or `new/`.
pub(crate) fn is_maildir(dir: &Path) -> bool {
    dir.join("cur").is_dir() || dir.join("new").is_dir()
}

/// The bytes of a Maildir's messages.
fn maildir_size(dir: &Path) -> u64 {
    ["cur", "new"]
        .iter()
        .flat_map(|sub| children(&dir.join(sub)))
        .filter_map(|(_, e)| file_size(&e))
        .sum()
}

pub(crate) fn maildir_tree(root: &Path, flavor: MaildirFlavor) -> Vec<LocalFolder> {
    let mut out = Vec::new();
    match flavor {
        MaildirFlavor::Plus => maildir_plus(root, false, &mut out),
        MaildirFlavor::Kde => kde_level(root, &mut Vec::new(), 0, &mut out),
        MaildirFlavor::Thunderbird => thunderbird_maildir(root, &mut Vec::new(), 0, &mut out),
        MaildirFlavor::Plain => plain_level(root, &mut Vec::new(), 0, &mut out),
    }
    out
}

/// Evolution's own local store escapes `.` and `_` in folder names as `_2E` and `_5F`.
pub(crate) fn evolution_tree(root: &Path) -> Vec<LocalFolder> {
    let mut out = Vec::new();
    maildir_plus(root, true, &mut out);
    out
}

/// Maildir++: the root is the Inbox, `.A.B` is `A/B`, `..B` is `Inbox/B` (Evolution).
fn maildir_plus(root: &Path, evolution: bool, out: &mut Vec<LocalFolder>) {
    if is_maildir(root) {
        out.push(folder(vec!["Inbox".into()], root, maildir_size(root)));
    }
    for (name, entry) in children(root) {
        let Some(rest) = name.strip_prefix('.') else {
            continue;
        };
        if rest.is_empty() || rest == "." || !is_dir(&entry) || !is_maildir(&entry.path()) {
            continue;
        }
        let mut path: Vec<String> = rest
            .split('.')
            .map(|part| {
                if evolution {
                    evolution_name(part)
                } else {
                    part.to_owned()
                }
            })
            .collect();
        if path.first().is_some_and(String::is_empty) {
            path[0] = "Inbox".into();
        }
        if path.iter().any(String::is_empty) {
            continue;
        }
        out.push(folder(path, &entry.path(), maildir_size(&entry.path())));
    }
}

fn evolution_name(part: &str) -> String {
    part.replace("_2E", ".").replace("_5F", "_")
}

/// KMail: `A/` is a Maildir, its subfolders in `.A.directory/`.
fn kde_level(dir: &Path, prefix: &mut Vec<String>, depth: usize, out: &mut Vec<LocalFolder>) {
    if depth > MAX_DEPTH {
        return;
    }
    for (name, entry) in children(dir) {
        if name.starts_with('.') || !is_dir(&entry) || !is_maildir(&entry.path()) {
            continue;
        }
        prefix.push(name.clone());
        out.push(folder(
            prefix.clone(),
            &entry.path(),
            maildir_size(&entry.path()),
        ));
        let sub = dir.join(around(".", &entry.file_name(), ".directory"));
        if sub.is_dir() {
            kde_level(&sub, prefix, depth + 1, out);
        }
        prefix.pop();
    }
}

/// Thunderbird's maildir store: `A/` is a Maildir, its subfolders in `A.sbd/`.
fn thunderbird_maildir(
    dir: &Path,
    prefix: &mut Vec<String>,
    depth: usize,
    out: &mut Vec<LocalFolder>,
) {
    if depth > MAX_DEPTH {
        return;
    }
    for (name, entry) in children(dir) {
        if name.starts_with('.') || name.ends_with(".sbd") || !is_dir(&entry) {
            continue;
        }
        if !is_maildir(&entry.path()) {
            continue;
        }
        prefix.push(unescape_name(&name));
        out.push(folder(
            prefix.clone(),
            &entry.path(),
            maildir_size(&entry.path()),
        ));
        let sub = dir.join(around("", &entry.file_name(), ".sbd"));
        if sub.is_dir() {
            thunderbird_maildir(&sub, prefix, depth + 1, out);
        }
        prefix.pop();
    }
}

/// Folders as folders: every folder with `cur/` or `new/` is a Maildir.
fn plain_level(dir: &Path, prefix: &mut Vec<String>, depth: usize, out: &mut Vec<LocalFolder>) {
    if depth > MAX_DEPTH {
        return;
    }
    for (name, entry) in children(dir) {
        if name.starts_with('.')
            || !is_dir(&entry)
            || matches!(name.as_str(), "cur" | "new" | "tmp")
        {
            continue;
        }
        prefix.push(name.clone());
        let path = entry.path();
        if is_maildir(&path) {
            out.push(folder(prefix.clone(), &path, maildir_size(&path)));
        }
        plain_level(&path, prefix, depth + 1, out);
        prefix.pop();
    }
}

/// MH: a folder of numbered files, subfolders as folders. `root` itself is a folder, named
/// after it and holding the others, when it holds messages.
pub(crate) fn mh_tree(root: &Path) -> Vec<LocalFolder> {
    let mut out = Vec::new();
    mh_level(root, &[], 0, &mut out);
    out
}

fn mh_size(dir: &Path) -> Option<u64> {
    let mut any = false;
    let mut total = 0;
    for (name, entry) in children(dir) {
        if name.bytes().all(|b| b.is_ascii_digit())
            && let Some(size) = file_size(&entry)
        {
            any = true;
            total += size;
        }
    }
    any.then_some(total)
}

fn mh_level(dir: &Path, prefix: &[String], depth: usize, out: &mut Vec<LocalFolder>) {
    if depth > MAX_DEPTH {
        return;
    }
    let mut base = prefix.to_vec();
    if let Some(size) = mh_size(dir) {
        if base.is_empty() {
            base.push(dir_name(dir));
        }
        out.push(folder(base.clone(), dir, size));
    }
    for (name, entry) in children(dir) {
        if name.starts_with('.') || !is_dir(&entry) {
            continue;
        }
        base.push(name);
        mh_level(&entry.path(), &base, depth + 1, out);
        base.pop();
    }
}

/// The size of one MH folder, for a folder that Claws Mail lists.
pub(crate) fn mh_folder(path: Vec<String>, dir: &Path, role: Option<FolderRole>) -> LocalFolder {
    LocalFolder {
        path,
        role,
        bytes: mh_size(dir).unwrap_or(0),
        location: dir.to_path_buf(),
    }
}

/// Apple Mail: each `Name.mbox` folder is a folder, its subfolders inside it.
pub(crate) fn emlx_tree(root: &Path) -> Vec<LocalFolder> {
    let mut out = Vec::new();
    emlx_level(root, &mut Vec::new(), 0, &mut out);
    out
}

fn emlx_level(dir: &Path, prefix: &mut Vec<String>, depth: usize, out: &mut Vec<LocalFolder>) {
    if depth > MAX_DEPTH {
        return;
    }
    for (name, entry) in children(dir) {
        let Some(stem) = name.strip_suffix(".mbox") else {
            continue;
        };
        if !is_dir(&entry) {
            continue;
        }
        let path = entry.path();
        prefix.push(stem.to_owned());
        out.push(folder(prefix.clone(), &path, emlx_size(&path, 0)));
        emlx_level(&path, prefix, depth + 1, out);
        prefix.pop();
    }
}

fn emlx_size(dir: &Path, depth: usize) -> u64 {
    if depth > MAX_DEPTH {
        return 0;
    }
    children(dir)
        .into_iter()
        .map(|(name, entry)| {
            if is_dir(&entry) {
                if name.ends_with(".mbox") {
                    0
                } else {
                    emlx_size(&entry.path(), depth + 1)
                }
            } else if name.ends_with(".emlx") {
                file_size(&entry).unwrap_or(0)
            } else {
                0
            }
        })
        .sum()
}

/// A folder of `.eml` files: the root (named after it and holding the others, when it holds
/// some) and each folder under it that holds some.
pub(crate) fn eml_tree(root: &Path) -> Vec<LocalFolder> {
    let mut out = Vec::new();
    eml_level(root, &[], 0, &mut out);
    out
}

fn eml_level(dir: &Path, prefix: &[String], depth: usize, out: &mut Vec<LocalFolder>) {
    if depth > MAX_DEPTH {
        return;
    }
    let entries = children(dir);
    let size: Option<u64> = entries
        .iter()
        .filter(|(name, _)| crate::mail::is_eml_name(name))
        .filter_map(|(_, e)| file_size(e))
        .fold(None, |sum, s| Some(sum.unwrap_or(0) + s));
    let mut base = prefix.to_vec();
    if let Some(size) = size {
        if base.is_empty() {
            base.push(dir_name(dir));
        }
        out.push(folder(base.clone(), dir, size));
    }
    for (name, entry) in entries {
        if name.starts_with('.') || !is_dir(&entry) {
            continue;
        }
        base.push(name);
        eml_level(&entry.path(), &base, depth + 1, out);
        base.pop();
    }
}

/// The last name of a path, for a store named after its folder.
pub(crate) fn dir_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Mail".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_and_names() {
        assert_eq!(role_for("INBOX"), Some(FolderRole::Inbox));
        assert_eq!(role_for("Sent Messages"), Some(FolderRole::Sent));
        assert_eq!(role_for("Invoices"), None);
        assert_eq!(unescape_name("A%2FB%zz"), "A/B%zz");
        assert_eq!(evolution_name("a_2Eb_5Fc"), "a.b_c");
    }
}
