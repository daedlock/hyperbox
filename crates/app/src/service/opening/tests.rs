use std::path::Path;

use rusqlite::Connection;

use super::*;
use crate::service::{Mode, Service};

/// Opens the store in `folder` as the app does, without the keyring or a server.
fn open(folder: &Path) -> std::result::Result<Service, OpenFailure> {
    Service::open(&Mode::Real {
        data: folder.to_path_buf(),
        offline: true,
    })
}

/// A store that opened once, then closed: both files at this build's schema.
fn opened_once(folder: &Path) {
    let service = open(folder).unwrap();
    service.runtime.block_on(service.engine.shutdown());
}

fn set_version(path: &Path, version: u32) {
    Connection::open(path)
        .unwrap()
        .pragma_update(None, "user_version", version)
        .unwrap();
}

#[test]
fn a_new_folder_opens() {
    let dir = tempfile::tempdir().unwrap();
    opened_once(dir.path());
    opened_once(dir.path());
}

/// A file that is not a database is corrupt; the check leaves it as it was.
#[test]
fn a_damaged_mail_file_is_corrupt_and_stays() {
    let dir = tempfile::tempdir().unwrap();
    let mail = dir.path().join("mail.sqlite");
    let bytes = b"not a database, but the person's file all the same".repeat(200);
    std::fs::write(&mail, &bytes).unwrap();

    let failure = open(dir.path()).err().unwrap();

    assert_eq!(failure.problem, Problem::Corrupt);
    assert_eq!(failure.file, mail);
    assert_eq!(failure.folder, dir.path());
    assert!(!failure.detail.is_empty());
    assert_eq!(std::fs::read(&mail).unwrap(), bytes);
}

/// A downgrade: a newer Hyperbox wrote the file.
#[test]
fn a_newer_schema_is_too_new() {
    let dir = tempfile::tempdir().unwrap();
    opened_once(dir.path());
    let mail = dir.path().join("mail.sqlite");
    set_version(&mail, hyperbox_store::SCHEMA_VERSION + 1);

    let failure = open(dir.path()).err().unwrap();

    assert_eq!((failure.problem, failure.file), (Problem::TooNew, mail));
}

#[test]
fn a_newer_queue_is_too_new() {
    let dir = tempfile::tempdir().unwrap();
    opened_once(dir.path());
    let queue = dir.path().join("queue.sqlite");
    set_version(&queue, hyperbox_sync::QUEUE_SCHEMA_VERSION + 1);

    let failure = open(dir.path()).err().unwrap();

    assert_eq!((failure.problem, failure.file), (Problem::TooNew, queue));
}

/// An old schema whose update stops: the first migration finds none of the tables it changes.
#[test]
fn an_update_that_stops_is_a_failed_migration() {
    let dir = tempfile::tempdir().unwrap();
    let mail = dir.path().join("mail.sqlite");
    set_version(&mail, 1);

    let failure = open(dir.path()).err().unwrap();

    assert_eq!(
        (failure.problem, failure.file),
        (Problem::MigrationFailed, mail)
    );
}

/// SQLite's busy text names no file: the screen names the folder.
#[test]
fn a_busy_database_is_locked() {
    let dir = tempfile::tempdir().unwrap();
    opened_once(dir.path());

    let failure = diagnose(dir.path(), &Error::Storage("database is locked".into()));

    assert_eq!(failure.problem, Problem::Locked);
    assert_eq!(failure.file, dir.path());
}

/// A healthy store with an error that no check explains.
#[test]
fn an_unexplained_error_is_other() {
    let dir = tempfile::tempdir().unwrap();
    opened_once(dir.path());

    let failure = diagnose(dir.path(), &Error::Storage("disk I/O error".into()));

    assert_eq!(failure.problem, Problem::Other);
    assert_eq!(failure.file, dir.path());
}
