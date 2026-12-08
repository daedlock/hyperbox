//! The mail writers of an export: mbox, Maildir and `.eml`. Each file is written to a hidden
//! temporary name in its own folder, synced, and renamed when it is complete, so a cut export
//! never leaves a half file with a final name. A writer never replaces a file that is there:
//! the rename itself refuses to (see [`rename_new`]).

mod eml;
mod maildir;
mod mbox;

pub use eml::EmlWriter;
pub use maildir::MaildirWriter;
pub use mbox::MboxWriter;

use hyperbox_core::contract::model::Flags;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// A mail export.
pub trait MailWriter {
    /// Adds one message to `folder` ("Archives", "2019"). Messages of one folder may come
    /// between messages of others.
    fn add(&mut self, folder: &[String], raw: &[u8], flags: Flags) -> io::Result<()>;
    /// Writes what is left and gives every file its final name. After `finish`, `add` fails.
    fn finish(&mut self) -> io::Result<()>;
}

/// The longest folder name on disk, in bytes: file systems allow 255.
const MAX_NAME: usize = 200;

/// A folder name that is safe as one file name: no `/`, `\`, NUL or control characters, no
/// leading `.` (so no `.`, `..` or hidden name), never empty, at most [`MAX_NAME`] bytes.
pub fn sanitize(name: &str) -> String {
    let mut out: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = out.trim();
    if trimmed.len() != out.len() {
        out = trimmed.to_owned();
    }
    if out.starts_with('.') {
        out.replace_range(..1, "_");
    }
    if out.is_empty() {
        out.push('_');
    }
    if out.len() > MAX_NAME {
        let mut end = MAX_NAME;
        while !out.is_char_boundary(end) {
            end -= 1;
        }
        out.truncate(end);
    }
    out
}

/// The disk names of the folders of one export. Two folders whose names become the same on
/// disk (after [`sanitize`], or by case on a case-insensitive disk) get " (2)", " (3)"….
#[derive(Default)]
pub(crate) struct Names {
    known: HashMap<Vec<String>, Vec<String>>,
    used: HashSet<Vec<String>>,
}

impl Names {
    /// The disk names of `folder`. `clean` makes one name safe for the format.
    pub(crate) fn resolve(
        &mut self,
        folder: &[String],
        clean: &dyn Fn(&str) -> String,
    ) -> Vec<String> {
        if let Some(known) = self.known.get(folder) {
            return known.clone();
        }
        let mut disk = match folder.split_last() {
            Some((_, parent)) if !parent.is_empty() => self.resolve(parent, clean),
            _ => Vec::new(),
        };
        let base = clean(folder.last().map_or("", String::as_str));
        let mut name = base.clone();
        let mut n = 1;
        loop {
            let mut key: Vec<String> = disk.iter().map(|s| s.to_lowercase()).collect();
            key.push(name.to_lowercase());
            if self.used.insert(key) {
                break;
            }
            n += 1;
            name = format!("{base} ({n})");
        }
        disk.push(name);
        self.known.insert(folder.to_vec(), disk.clone());
        disk
    }
}

/// A file written under a hidden name and renamed when complete.
pub(crate) struct Temp {
    pub(crate) temp: PathBuf,
    pub(crate) target: PathBuf,
}

impl Temp {
    pub(crate) fn new(target: PathBuf) -> io::Result<Temp> {
        let parent = target
            .parent()
            .ok_or_else(|| io::Error::other("no folder"))?;
        let name = target
            .file_name()
            .ok_or_else(|| io::Error::other("no file name"))?
            .to_string_lossy();
        let temp = parent.join(format!(".{name}.hb-part-{}", std::process::id()));
        Ok(Temp { temp, target })
    }

    /// Gives the file its final name, unless a file has that name.
    pub(crate) fn commit(&self) -> io::Result<()> {
        rename_new(&self.temp, &self.target)
    }

    /// An error when a file has the final name already.
    pub(crate) fn check_free(&self) -> io::Result<()> {
        if self.target.symlink_metadata().is_ok() {
            return Err(taken(&self.target));
        }
        Ok(())
    }
}

fn taken(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::AlreadyExists,
        format!("{} is there", path.display()),
    )
}

/// Renames `from` to `to` when no file has the name `to`, in one step, so a file that comes
/// between a check and the rename is never replaced (`RENAME_NOREPLACE` on Linux,
/// `RENAME_EXCL` on macOS). A file system without that rename (some network and FAT disks)
/// gets a check and a plain rename.
pub(crate) fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    use rustix::io::Errno;
    match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        Ok(()) => Ok(()),
        Err(e) if e == Errno::EXIST => Err(taken(to)),
        Err(e)
            if e == Errno::INVAL
                || e == Errno::NOSYS
                || e == Errno::NOTSUP
                || e == Errno::OPNOTSUPP =>
        {
            if to.symlink_metadata().is_ok() {
                return Err(taken(to));
            }
            std::fs::rename(from, to)
        }
        Err(e) => Err(e.into()),
    }
}

/// Writes a whole new file at `target`: under a hidden temporary name, synced, then renamed. A
/// file that has the name `target` is never replaced (an `AlreadyExists` error), and a cut write
/// never leaves a half file with that name.
pub fn write_new(target: &Path, bytes: &[u8]) -> io::Result<()> {
    write_atomic(target, &[bytes])
}

/// Writes a whole file under a temporary name, syncs it and renames it.
pub(crate) fn write_atomic(target: &Path, parts: &[&[u8]]) -> io::Result<()> {
    let temp = Temp::new(target.to_path_buf())?;
    let result = (|| {
        let mut file = create_new(&temp.temp)?;
        for part in parts {
            file.write_all(part)?;
        }
        file.sync_all()?;
        temp.commit()
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp.temp);
    }
    result
}

/// Opens a new file; one that is there already is an error.
pub(crate) fn create_new(path: &Path) -> io::Result<File> {
    File::options().write(true).create_new(true).open(path)
}

/// Syncs a folder, so the renames in it last. Some file systems do not sync folders; that is
/// not an error.
pub(crate) fn sync_dir(dir: &Path) {
    if let Ok(dir) = File::open(dir) {
        let _ = dir.sync_all();
    }
}

/// The message with its status headers replaced by these flags' (written in front).
pub(crate) fn with_status(raw: &[u8], flags: Flags) -> Vec<u8> {
    let (raw, _) = crate::mail::headers::strip_status(raw);
    let eol = crate::mail::headers::line_end(&raw);
    let mut out = crate::mail::headers::status_lines(flags, eol);
    out.extend_from_slice(&raw);
    out
}

fn finished() -> io::Error {
    io::Error::other("the export is finished")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rename_never_replaces_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("from"), dir.path().join("to"));
        std::fs::write(&from, "new").unwrap();
        std::fs::write(&to, "mine").unwrap();
        let error = rename_new(&from, &to).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "mine");
        assert!(from.is_file());
        std::fs::remove_file(&to).unwrap();
        rename_new(&from, &to).unwrap();
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "new");
    }

    #[test]
    fn sanitize_keeps_names_inside_their_folder() {
        for (name, clean) in [
            ("..", "_."),
            (".", "_"),
            ("", "_"),
            ("../../etc/passwd", "_._.._etc_passwd"),
            ("a/b\\c", "a_b_c"),
            ("nul\0here", "nul_here"),
            (".hidden", "_hidden"),
            ("  Inbox  ", "Inbox"),
            ("Ünïcode ✓", "Ünïcode ✓"),
        ] {
            assert_eq!(sanitize(name), clean, "{name:?}");
        }
        let long = "é".repeat(300);
        let cut = sanitize(&long);
        assert!(cut.len() <= MAX_NAME && cut.chars().all(|c| c == 'é'));
    }

    #[test]
    fn names_that_meet_get_a_number() {
        let mut names = Names::default();
        let clean = |s: &str| sanitize(s);
        let a = names.resolve(&["a/b".into()], &clean);
        let b = names.resolve(&["a_b".into()], &clean);
        let c = names.resolve(&["A_B".into()], &clean);
        assert_eq!(a, ["a_b"]);
        assert_eq!(b, ["a_b (2)"]);
        assert_eq!(c, ["A_B (3)"]);
        assert_eq!(names.resolve(&["a/b".into()], &clean), a);
        let child = names.resolve(&["a_b".into(), "x".into()], &clean);
        assert_eq!(child, ["a_b (2)", "x"]);
    }
}
