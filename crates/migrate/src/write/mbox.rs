//! mboxrd in Thunderbird's layout: one file per folder, subfolders in `<name>.sbd/`, LF
//! `From ` lines, `X-Mozilla-Status` and `Status`/`X-Status` for the flags. Apple Mail,
//! Evolution, KMail and Claws Mail read it too.

use super::{MailWriter, Names, Temp, create_new, finished, sanitize, sync_dir, with_status};
use hyperbox_core::contract::model::Flags;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};

/// The mbox writer. A message that does not end with a line break gets one: the mbox format
/// has no way to keep such an end (an empty line comes before each `From ` line), and every
/// reader gives the line break back. Such a message read back has another hash, so an import
/// of this export adds it again; the Maildir and `.eml` writers keep every byte.
pub struct MboxWriter {
    dir: PathBuf,
    names: Names,
    /// Every folder written, by its disk names, with its temporary file.
    files: BTreeMap<Vec<String>, Temp>,
    /// The file being written. One at a time: an export of many folders holds one open file.
    open: Option<(Vec<String>, BufWriter<File>)>,
    done: bool,
}

impl MboxWriter {
    /// A writer into `dir`, which it makes when it is not there.
    pub fn create(dir: &Path) -> io::Result<MboxWriter> {
        std::fs::create_dir_all(dir)?;
        Ok(MboxWriter {
            dir: dir.to_path_buf(),
            names: Names::default(),
            files: BTreeMap::new(),
            open: None,
            done: false,
        })
    }

    /// The final file of a folder: `A.sbd/B.sbd/C`.
    fn target(&self, disk: &[String]) -> PathBuf {
        let mut path = self.dir.clone();
        if let Some((last, parents)) = disk.split_last() {
            for parent in parents {
                path.push(format!("{parent}.sbd"));
            }
            path.push(last);
        }
        path
    }

    fn close(&mut self) -> io::Result<()> {
        if let Some((_, writer)) = self.open.take() {
            let file = writer.into_inner().map_err(|e| e.into_error())?;
            file.sync_all()?;
        }
        Ok(())
    }

    fn writer(&mut self, disk: Vec<String>) -> io::Result<&mut BufWriter<File>> {
        if self.open.as_ref().is_none_or(|(open, _)| *open != disk) {
            self.close()?;
            let file = match self.files.get(&disk) {
                Some(temp) => File::options().append(true).open(&temp.temp)?,
                None => {
                    let target = self.target(&disk);
                    if let Some(parent) = target.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    let temp = Temp::new(target)?;
                    // A folder that is there stops the export at once, not after hours of
                    // writing.
                    temp.check_free()?;
                    let file = create_new(&temp.temp)?;
                    self.files.insert(disk.clone(), temp);
                    file
                }
            };
            self.open = Some((disk, BufWriter::with_capacity(256 * 1024, file)));
        }
        match &mut self.open {
            Some((_, writer)) => Ok(writer),
            None => Err(io::Error::other("no open file")),
        }
    }
}

/// A folder name as Thunderbird writes one: `%`, `/`, `\` and control characters as `%XX`
/// (the readers turn them back), and never a name of Thunderbird's own files.
fn clean(name: &str) -> String {
    let mut escaped = String::with_capacity(name.len());
    for c in name.chars() {
        if matches!(c, '%' | '/' | '\\') || c.is_control() {
            let mut buf = [0u8; 4];
            for byte in c.encode_utf8(&mut buf).bytes() {
                escaped.push_str(&format!("%{byte:02X}"));
            }
        } else {
            escaped.push(c);
        }
    }
    let name = sanitize(&escaped);
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".sbd") || lower.ends_with(".msf") {
        format!("{name}_")
    } else {
        name
    }
}

impl MailWriter for MboxWriter {
    fn add(&mut self, folder: &[String], raw: &[u8], flags: Flags) -> io::Result<()> {
        if self.done {
            return Err(finished());
        }
        let disk = self.names.resolve(folder, &clean);
        let message = with_status(raw, flags);
        let from = from_line(raw);
        let out = self.writer(disk)?;
        out.write_all(from.as_bytes())?;
        write_escaped(out, &message)?;
        if !message.ends_with(b"\n") {
            out.write_all(b"\n")?;
        }
        out.write_all(b"\n")
    }

    fn finish(&mut self) -> io::Result<()> {
        if self.done {
            return Err(finished());
        }
        self.close()?;
        // A folder with subfolders and no messages still needs its file, or Thunderbird does
        // not show its `.sbd` folder.
        let parents: Vec<Vec<String>> = self
            .files
            .keys()
            .flat_map(|disk| (1..disk.len()).map(|n| disk[..n].to_vec()))
            .collect();
        for parent in parents {
            if !self.files.contains_key(&parent) {
                let temp = Temp::new(self.target(&parent))?;
                temp.check_free()?;
                create_new(&temp.temp)?.sync_all()?;
                self.files.insert(parent, temp);
            }
        }
        // Every name is checked before the first rename, so a file that came after its
        // folder started stops the export with no folder renamed.
        for temp in self.files.values() {
            temp.check_free()?;
        }
        for temp in self.files.values() {
            temp.commit()?;
        }
        let mut dirs: Vec<PathBuf> = self
            .files
            .values()
            .filter_map(|t| t.target.parent().map(Path::to_path_buf))
            .collect();
        dirs.dedup();
        for dir in dirs {
            sync_dir(&dir);
        }
        self.done = true;
        Ok(())
    }
}

impl Drop for MboxWriter {
    fn drop(&mut self) {
        if !self.done {
            self.open = None;
            for temp in self.files.values() {
                let _ = std::fs::remove_file(&temp.temp);
            }
        }
    }
}

/// Each line that is `From ` after any number of `>` gets one more `>` (mboxrd).
fn write_escaped(out: &mut impl Write, message: &[u8]) -> io::Result<()> {
    let mut at = 0;
    while at < message.len() {
        let end = memchr::memchr(b'\n', &message[at..]).map_or(message.len(), |i| at + i + 1);
        let line = &message[at..end];
        let unquoted = &line[line.iter().take_while(|b| **b == b'>').count()..];
        if unquoted.starts_with(b"From ") {
            out.write_all(b">")?;
        }
        out.write_all(line)?;
        at = end;
    }
    Ok(())
}

/// `From - <date>` with the message's date in `asctime` form, as Thunderbird writes it.
fn from_line(raw: &[u8]) -> String {
    let date = date_header(raw)
        .and_then(|value| chrono::DateTime::parse_from_rfc2822(value.trim()).ok())
        .map(|date| date.to_utc().format("%a %b %e %H:%M:%S %Y").to_string())
        .unwrap_or_else(|| "Thu Jan  1 00:00:00 1970".into());
    format!("From - {date}\n")
}

/// The unfolded `Date:` header of a message.
fn date_header(raw: &[u8]) -> Option<String> {
    let mut value: Option<String> = None;
    let mut at = 0;
    while at < raw.len() {
        let end = memchr::memchr(b'\n', &raw[at..]).map_or(raw.len(), |i| at + i + 1);
        let line = crate::mail::headers::trim_line_end(&raw[at..end]);
        at = end;
        if line.is_empty() {
            break;
        }
        let text = String::from_utf8_lossy(line);
        match &mut value {
            Some(v) if matches!(line[0], b' ' | b'\t') => v.push_str(&text),
            Some(_) => break,
            None => {
                if let Some((name, rest)) = text.split_once(':')
                    && name.trim().eq_ignore_ascii_case("date")
                {
                    value = Some(rest.to_owned());
                }
            }
        }
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_lines() {
        assert_eq!(
            from_line(b"Date: Tue, 2 Jan 2024 10:00:00 +0100\nSubject: x\n\n"),
            "From - Tue Jan  2 09:00:00 2024\n"
        );
        assert_eq!(
            from_line(b"Subject: x\n\n"),
            "From - Thu Jan  1 00:00:00 1970\n"
        );
    }

    #[test]
    fn folder_names_as_thunderbird_writes_them() {
        assert_eq!(clean("Ki/ds 100%"), "Ki%2Fds 100%25");
        assert_eq!(clean("a\\b\nc"), "a%5Cb%0Ac");
        assert_eq!(clean("x.sbd"), "x.sbd_");
        assert_eq!(clean(".."), "_.");
    }

    #[test]
    fn escapes_from_lines() {
        let mut out = Vec::new();
        write_escaped(&mut out, b"a\nFrom x\n>From y\nFromage\n").unwrap();
        assert_eq!(out, b"a\n>From x\n>>From y\nFromage\n");
    }
}
