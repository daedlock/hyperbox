//! Why the mail store did not open. The app then tells the person what happened and what to do;
//! it never shows the demo in place of their mail. The check only reads the files: it never
//! changes, moves or deletes the person's data.

use std::path::{Path, PathBuf};

use hyperbox_core::contract::Error;
use rusqlite::{Connection, ErrorCode, OpenFlags};

/// What stopped the store from opening.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// SQLite cannot read the file, or its check finds damage.
    Corrupt,
    /// A newer Hyperbox wrote the file (a downgrade).
    TooNew,
    /// The file needs a newer schema, and the update stopped.
    MigrationFailed,
    /// Another program holds a lock on the store.
    Locked,
    /// Anything else, such as permissions or a full disk.
    Other,
}

impl Problem {
    /// The name that QML reads.
    pub fn key(self) -> &'static str {
        match self {
            Problem::Corrupt => "corrupt",
            Problem::TooNew => "tooNew",
            Problem::MigrationFailed => "migrationFailed",
            Problem::Locked => "locked",
            Problem::Other => "other",
        }
    }
}

/// The store in `folder` did not open. `file` is the database with the problem, or the folder
/// when no one file has it (`Locked`, `Other`). `detail` is the error, for "Copy details".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenFailure {
    pub problem: Problem,
    pub file: PathBuf,
    pub folder: PathBuf,
    pub detail: String,
}

/// The two databases of the store in `folder`, each with the newest schema that this build
/// knows, in the order the store opens them.
fn databases(folder: &Path) -> [(PathBuf, u32); 2] {
    [
        (folder.join("mail.sqlite"), hyperbox_store::SCHEMA_VERSION),
        (
            folder.join("queue.sqlite"),
            hyperbox_sync::QUEUE_SCHEMA_VERSION,
        ),
    ]
}

/// Why the store in `folder` failed to open with `error`. Call it after every connection of the
/// failed start is closed.
pub fn diagnose(folder: &Path, error: &Error) -> OpenFailure {
    let detail = error.to_string();
    let (problem, file) = classify(folder, &detail);
    OpenFailure {
        problem,
        file: file.unwrap_or_else(|| folder.to_path_buf()),
        folder: folder.to_path_buf(),
        detail,
    }
}

fn classify(folder: &Path, detail: &str) -> (Problem, Option<PathBuf>) {
    // SQLite's own text for SQLITE_BUSY and SQLITE_LOCKED: the contract error keeps only the text.
    if detail.contains("database is locked") || detail.contains("table is locked") {
        return (Problem::Locked, None);
    }
    let mut versions = Vec::new();
    for (path, newest) in databases(folder) {
        match version(&path) {
            Ok(Some(version)) => versions.push((path, newest, version)),
            // Made again on the next start.
            Ok(None) => {}
            Err(code) => return (from_code(code), Some(path)),
        }
    }
    // The checks that read only the header come first: the damage check reads every page.
    if let Some((path, ..)) = versions.iter().find(|(_, newest, v)| v > newest) {
        return (Problem::TooNew, Some(path.clone()));
    }
    for (path, ..) in &versions {
        match intact(path) {
            Ok(true) => {}
            Ok(false) => return (Problem::Corrupt, Some(path.clone())),
            Err(code) => return (from_code(code), Some(path.clone())),
        }
    }
    if let Some((path, ..)) = versions.iter().find(|(_, newest, v)| v < newest) {
        return (Problem::MigrationFailed, Some(path.clone()));
    }
    (Problem::Other, None)
}

fn from_code(code: Option<ErrorCode>) -> Problem {
    match code {
        Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt) => Problem::Corrupt,
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => Problem::Locked,
        _ => Problem::Other,
    }
}

/// A connection that cannot write: the check never changes the person's files.
fn read_only(path: &Path) -> rusqlite::Result<Connection> {
    Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
}

/// The schema version of the database at `path`; `None` when there is no file.
fn version(path: &Path) -> Result<Option<u32>, Option<ErrorCode>> {
    if !path.exists() {
        return Ok(None);
    }
    read_only(path)
        .and_then(|conn| conn.query_row("PRAGMA user_version", [], |r| r.get(0)))
        .map(Some)
        .map_err(|e| e.sqlite_error_code())
}

/// SQLite's check of every page and index finds no damage.
fn intact(path: &Path) -> Result<bool, Option<ErrorCode>> {
    read_only(path)
        .and_then(|conn| conn.query_row("PRAGMA quick_check(1)", [], |r| r.get::<_, String>(0)))
        .map(|answer| answer == "ok")
        .map_err(|e| e.sqlite_error_code())
}

#[cfg(test)]
mod tests;
