//! One numbered `.eml` file per message, a folder per mail folder. The flags go into each
//! file as status headers (`X-Mozilla-Status`, `Status`, `X-Status`), which Hyperbox and
//! Thunderbird's ImportExportTools NG read back.

use super::{MailWriter, Names, finished, sanitize, sync_dir, with_status, write_atomic};
use hyperbox_core::contract::model::Flags;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

pub struct EmlWriter {
    dir: PathBuf,
    names: Names,
    /// The last number used in each disk folder.
    numbers: HashMap<PathBuf, u64>,
    done: bool,
}

impl EmlWriter {
    /// A writer into `dir`, which it makes when it is not there.
    pub fn create(dir: &Path) -> io::Result<EmlWriter> {
        std::fs::create_dir_all(dir)?;
        Ok(EmlWriter {
            dir: dir.to_path_buf(),
            names: Names::default(),
            numbers: HashMap::new(),
            done: false,
        })
    }
}

impl MailWriter for EmlWriter {
    fn add(&mut self, folder: &[String], raw: &[u8], flags: Flags) -> io::Result<()> {
        if self.done {
            return Err(finished());
        }
        let disk = self.names.resolve(folder, &|name: &str| sanitize(name));
        let dir = disk
            .iter()
            .fold(self.dir.clone(), |dir, name| dir.join(name));
        std::fs::create_dir_all(&dir)?;
        let number = self.numbers.entry(dir.clone()).or_insert(0);
        let message = with_status(raw, flags);
        loop {
            *number += 1;
            let target = dir.join(format!("{number:06}.eml"));
            if target.symlink_metadata().is_ok() {
                continue;
            }
            match write_atomic(&target, &[&message]) {
                // A file came between the check and the rename: take the next number.
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                other => return other,
            }
        }
    }

    fn finish(&mut self) -> io::Result<()> {
        if self.done {
            return Err(finished());
        }
        for dir in self.numbers.keys() {
            sync_dir(dir);
        }
        self.done = true;
        Ok(())
    }
}
