//! Maildir++: the root is the Inbox, the folder `A/B` is `.A.B/`, and the flags are in each
//! file name after `:2,`. Each message goes to `tmp/`, is synced, and moves to `cur/`, as the
//! Maildir rules say. KMail and Evolution add such a folder as a local folder.

use super::{MailWriter, Names, create_new, finished, sanitize, sync_dir};
use hyperbox_core::contract::model::Flags;
use std::collections::HashSet;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub struct MaildirWriter {
    root: PathBuf,
    names: Names,
    /// The folders made so far, by their disk folder.
    made: HashSet<PathBuf>,
    /// For unique file names.
    sequence: u64,
    stamp: u64,
    done: bool,
}

impl MaildirWriter {
    /// A writer into `root`, which it makes (with `cur`, `new` and `tmp`) when it is not there.
    pub fn create(root: &Path) -> io::Result<MaildirWriter> {
        let mut writer = MaildirWriter {
            root: root.to_path_buf(),
            names: Names::default(),
            made: HashSet::new(),
            sequence: 0,
            stamp: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
            done: false,
        };
        writer.make(root.to_path_buf(), false)?;
        Ok(writer)
    }

    fn make(&mut self, dir: PathBuf, subfolder: bool) -> io::Result<()> {
        if self.made.contains(&dir) {
            return Ok(());
        }
        for sub in ["cur", "new", "tmp"] {
            std::fs::create_dir_all(dir.join(sub))?;
        }
        if subfolder {
            let marker = dir.join("maildirfolder");
            if !marker.exists() {
                create_new(&marker)?;
            }
        }
        self.made.insert(dir);
        Ok(())
    }

    /// The disk folder of a folder: the root for a top Inbox, else `.A.B`.
    fn folder_dir(&mut self, folder: &[String]) -> (PathBuf, bool) {
        if let [top] = folder
            && top.eq_ignore_ascii_case("inbox")
        {
            return (self.root.clone(), false);
        }
        let disk = self.names.resolve(folder, &clean);
        (self.root.join(format!(".{}", disk.join("."))), true)
    }
}

/// `.` separates Maildir++ levels, so it cannot be in a name.
fn clean(name: &str) -> String {
    sanitize(name).replace('.', "_")
}

/// The `:2,` letters, in ASCII order as the Maildir rules ask.
fn info(flags: Flags) -> String {
    let mut out = String::from(":2,");
    for (on, letter) in [
        (flags.draft, 'D'),
        (flags.starred, 'F'),
        (flags.answered, 'R'),
        (flags.seen, 'S'),
    ] {
        if on {
            out.push(letter);
        }
    }
    out
}

impl MailWriter for MaildirWriter {
    fn add(&mut self, folder: &[String], raw: &[u8], flags: Flags) -> io::Result<()> {
        if self.done {
            return Err(finished());
        }
        let (dir, subfolder) = self.folder_dir(folder);
        self.make(dir.clone(), subfolder)?;
        let (raw, _) = crate::mail::headers::strip_status(raw);
        loop {
            self.sequence += 1;
            let name = format!(
                "{}.M{}P{}.hyperbox",
                self.stamp,
                self.sequence,
                std::process::id()
            );
            let temp = dir.join("tmp").join(&name);
            let target = dir.join("cur").join(format!("{name}{}", info(flags)));
            if target.exists() {
                continue;
            }
            let mut file = match create_new(&temp) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                other => other?,
            };
            let written = file.write_all(&raw).and_then(|()| file.sync_all());
            let result = written.and_then(|()| {
                if target.exists() {
                    return Err(io::Error::new(
                        io::ErrorKind::AlreadyExists,
                        "the file is there",
                    ));
                }
                std::fs::rename(&temp, &target)
            });
            if result.is_err() {
                let _ = std::fs::remove_file(&temp);
            }
            return result;
        }
    }

    fn finish(&mut self) -> io::Result<()> {
        if self.done {
            return Err(finished());
        }
        for dir in &self.made {
            sync_dir(&dir.join("cur"));
            sync_dir(dir);
        }
        sync_dir(&self.root);
        self.done = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_letters() {
        assert_eq!(info(Flags::default()), ":2,");
        assert_eq!(
            info(Flags {
                seen: true,
                starred: true,
                answered: true,
                draft: true
            }),
            ":2,DFRS"
        );
    }
}
