//! The app's `log` logger: each record, without personal data ([`redact`]), goes to stderr (the
//! journal when the desktop starts Hyperbox) and to a log file in the profile's logs folder.
//! The file is size-capped: at [`CAP`] it becomes `hyperbox.log.1`, and the oldest of [`KEPT`]
//! old files goes.

use std::cell::Cell;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use log::{Log, Metadata, Record};

use super::redact::redact;

pub const FILE: &str = "hyperbox.log";
const CAP: u64 = 1024 * 1024;
const KEPT: usize = 3;
/// `RUST_LOG` replaces it. Velopack logs each step of its start at info. A debug build also
/// shows Qt's debug lines (QML `console.log`), as Qt printed them before they came to the log.
const DEFAULT_FILTER: &str = if hyperbox_core::profile::RELEASE {
    "info,velopack=warn"
} else {
    "info,velopack=warn,qt=debug"
};

thread_local! {
    /// This thread is inside [`Logger::log`]: a panic there must not log again (the file's lock
    /// is held).
    static WRITING: Cell<bool> = const { Cell::new(false) };
}

/// The thread is writing a log line now.
pub fn writing() -> bool {
    WRITING.get()
}

struct Logger {
    filter: env_filter::Filter,
    file: Option<Mutex<LogFile>>,
}

/// Starts the logger: stderr, and the log file in `dir` when one is given. The file is
/// optional: when it cannot open, the logger writes to stderr and says why.
pub fn init(dir: Option<&Path>) {
    let spec = std::env::var("RUST_LOG").unwrap_or_else(|_| DEFAULT_FILTER.to_owned());
    let filter = env_filter::Builder::new().parse(&spec).build();
    let (file, failed) = match dir.map(LogFile::open) {
        Some(Ok(file)) => (Some(Mutex::new(file)), None),
        Some(Err(e)) => (None, Some(e)),
        None => (None, None),
    };
    log::set_max_level(filter.filter());
    let logger = Box::leak(Box::new(Logger { filter, file }));
    if log::set_logger(logger).is_err() {
        return;
    }
    if let Some(e) = failed {
        log::warn!("no log file, only stderr: {e}");
    }
}

impl Log for Logger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        self.filter.enabled(metadata)
    }

    fn log(&self, record: &Record) {
        if !self.filter.matches(record) {
            return;
        }
        count_error(record);
        let line = line(record);
        WRITING.set(true);
        let _ = io::stderr().write_all(line.as_bytes());
        if let Some(Ok(mut file)) = self.file.as_ref().map(Mutex::lock) {
            let _ = file.write(line.as_bytes());
        }
        WRITING.set(false);
    }

    fn flush(&self) {}
}

/// An error line in our code counts for the usage report by its place (docs/adr/0026), never
/// its text. Qt's lines are counted as QML errors (`qt.rs`).
fn count_error(record: &Record) {
    if record.level() != log::Level::Error || record.target() == "qt" {
        return;
    }
    if let Some(place) = record
        .file()
        .zip(record.line())
        .and_then(|(file, line)| hyperbox_analytics::SourcePlace::of(file, line))
    {
        hyperbox_analytics::count(hyperbox_analytics::Count::LogError { place });
    }
}

/// `2026-11-30 14:03:22.123 +01:00 WARN  hyperbox::service: text`, in local time, so a person
/// can match a line with what they saw.
fn line(record: &Record) -> String {
    let time = jiff::Zoned::now().strftime("%Y-%m-%d %H:%M:%S%.3f %:z");
    format!(
        "{time} {:<5} {}: {}\n",
        record.level(),
        record.target(),
        redact(&record.args().to_string())
    )
}

struct LogFile {
    dir: PathBuf,
    file: File,
    size: u64,
}

impl LogFile {
    fn open(dir: &Path) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let path = dir.join(FILE);
        let mut log = Self {
            file: append(&path)?,
            size: fs::metadata(&path).map_or(0, |m| m.len()),
            dir: dir.to_owned(),
        };
        if log.size >= CAP {
            log.rotate()?;
        }
        Ok(log)
    }

    fn write(&mut self, line: &[u8]) -> io::Result<()> {
        if self.size > 0 && self.size + line.len() as u64 > CAP {
            self.rotate()?;
        }
        self.file.write_all(line)?;
        self.size += line.len() as u64;
        Ok(())
    }

    /// `hyperbox.log` becomes `hyperbox.log.1`, `.1` becomes `.2`, and so on; the rename over
    /// `.KEPT` drops the oldest.
    fn rotate(&mut self) -> io::Result<()> {
        for n in (1..KEPT).rev() {
            let _ = fs::rename(self.old(n), self.old(n + 1));
        }
        fs::rename(self.dir.join(FILE), self.old(1))?;
        self.file = append(&self.dir.join(FILE))?;
        self.size = 0;
        Ok(())
    }

    fn old(&self, n: usize) -> PathBuf {
        self.dir.join(format!("{FILE}.{n}"))
    }
}

fn append(path: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_rotates_at_the_cap_and_keeps_a_few() {
        let dir = tempfile::tempdir().unwrap();
        let mut log = LogFile::open(dir.path()).unwrap();
        let line = vec![b'x'; 1000];
        for _ in 0..(CAP as usize / 1000 + 1) * (KEPT + 2) {
            log.write(&line).unwrap();
        }
        let size = |name: &str| fs::metadata(dir.path().join(name)).map(|m| m.len());
        assert!(size(FILE).unwrap() <= CAP);
        for n in 1..=KEPT {
            assert!(size(&format!("{FILE}.{n}")).unwrap() <= CAP);
        }
        assert!(size(&format!("{FILE}.{}", KEPT + 1)).is_err());
    }
}
