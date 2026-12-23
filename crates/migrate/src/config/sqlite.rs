//! An app's SQLite database, read in memory: the scan never opens the app's own file, so it
//! takes no lock and writes nothing (no journal, no shared memory file). A database in WAL mode
//! keeps its newest changes in `<name>-wal` until a checkpoint; their committed frames are
//! applied to the main file's image first, as SQLite does when it opens the file
//! (sqlite.org/fileformat2.html, "The Write-Ahead Log"). Takes untrusted bytes and never panics.

use rusqlite::{Connection, MAIN_DB, OpenFlags};

/// The largest database image the scan builds. An app's account list is a few pages.
const MAX_IMAGE: usize = 16 * 1024 * 1024;

const WAL_HEADER: usize = 32;
const FRAME_HEADER: usize = 24;

/// The database of these bytes and its WAL's committed changes, read-only in memory. `None`
/// when the bytes are no database.
pub(crate) fn database(main: &[u8], wal: Option<&[u8]>) -> Option<Connection> {
    let mut image = main.to_vec();
    if let Some(wal) = wal {
        apply_wal(&mut image, wal);
    }
    if image.len() < 100 || !image.starts_with(b"SQLite format 3\0") || image.len() > MAX_IMAGE {
        return None;
    }
    // A database in WAL mode does not open in memory: the image is the whole database now.
    image[18] = 1;
    image[19] = 1;
    let mut db = Connection::open_with_flags(
        ":memory:",
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    let len = image.len();
    db.deserialize_read_exact(MAIN_DB, image.as_slice(), len, true)
        .ok()?;
    Some(db)
}

/// The page size of a database header (`1` is 65,536), or of a WAL header.
fn page_size(value: u32) -> Option<usize> {
    let size = if value == 1 { 65_536 } else { value as usize };
    (size.is_power_of_two() && (512..=65_536).contains(&size)).then_some(size)
}

/// The WAL's checksum over `bytes`, from `start`: 32-bit words in the WAL's byte order.
fn checksum(big_endian: bool, start: (u32, u32), bytes: &[u8]) -> (u32, u32) {
    let (mut s0, mut s1) = start;
    for pair in bytes.as_chunks::<8>().0 {
        let word = |at: usize| {
            let b = [pair[at], pair[at + 1], pair[at + 2], pair[at + 3]];
            if big_endian {
                u32::from_be_bytes(b)
            } else {
                u32::from_le_bytes(b)
            }
        };
        s0 = s0.wrapping_add(word(0)).wrapping_add(s1);
        s1 = s1.wrapping_add(word(4)).wrapping_add(s0);
    }
    (s0, s1)
}

fn be32(bytes: &[u8], at: usize) -> u32 {
    bytes
        .get(at..at + 4)
        .map_or(0, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// Applies the WAL's frames up to its last valid commit to `image`. A frame of another WAL
/// generation (other salts), a checksum that does not match or a cut frame ends the log, as in
/// SQLite.
fn apply_wal(image: &mut Vec<u8>, wal: &[u8]) {
    let magic = be32(wal, 0);
    if wal.len() < WAL_HEADER || (magic != 0x377f_0682 && magic != 0x377f_0683) {
        return;
    }
    let big_endian = magic & 1 == 1;
    let Some(size) = page_size(be32(wal, 8)) else {
        return;
    };
    let salts = (be32(wal, 16), be32(wal, 20));
    let mut sum = checksum(big_endian, (0, 0), &wal[..24]);
    if sum != (be32(wal, 24), be32(wal, 28)) {
        return;
    }
    // Pages since the last commit: they count only when a commit frame follows.
    let mut pending: Vec<(usize, &[u8])> = Vec::new();
    let mut at = WAL_HEADER;
    while let Some(frame) = wal.get(at..at + FRAME_HEADER + size) {
        let (header, page) = frame.split_at(FRAME_HEADER);
        if (be32(header, 8), be32(header, 12)) != salts {
            break;
        }
        sum = checksum(big_endian, sum, &header[..8]);
        sum = checksum(big_endian, sum, page);
        if sum != (be32(header, 16), be32(header, 20)) {
            break;
        }
        let number = be32(header, 0) as usize;
        if number == 0 {
            break;
        }
        pending.push((number, page));
        let pages_after_commit = be32(header, 4) as usize;
        if pages_after_commit > 0 {
            let Some(len) = pages_after_commit
                .checked_mul(size)
                .filter(|len| *len <= MAX_IMAGE)
            else {
                break;
            };
            image.resize(len, 0);
            for (number, page) in pending.drain(..) {
                let start = (number - 1) * size;
                if let Some(slot) = image.get_mut(start..start + size) {
                    slot.copy_from_slice(page);
                }
            }
        }
        at += FRAME_HEADER + size;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A database in WAL mode with rows only in its WAL: what an app that runs (or did not
    /// checkpoint before it quit) leaves on disk.
    fn wal_database() -> (Vec<u8>, Vec<u8>, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("accounts.dat");
        let db = Connection::open(&path).unwrap();
        db.pragma_update(None, "journal_mode", "wal").unwrap();
        db.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
        db.execute_batch("CREATE TABLE t (key TEXT PRIMARY KEY, value);")
            .unwrap();
        db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .unwrap();
        for i in 0..50 {
            db.execute(
                "INSERT INTO t VALUES (?1, ?2)",
                (format!("k{i}"), "v".repeat(200)),
            )
            .unwrap();
        }
        let main = std::fs::read(&path).unwrap();
        let wal = std::fs::read(dir.path().join("accounts.dat-wal")).unwrap();
        // The connection stays open until the copies are made: closing it checkpoints.
        drop(db);
        (main, wal, dir)
    }

    fn rows(db: &Connection) -> i64 {
        db.query_row("SELECT count(*) FROM t", [], |r| r.get(0))
            .unwrap_or(-1)
    }

    #[test]
    fn the_wal_rows_are_read() {
        let (main, wal, _dir) = wal_database();
        assert_eq!(rows(&database(&main, Some(&wal)).unwrap()), 50);
        // Without its WAL the database has the table and no row yet.
        assert_eq!(rows(&database(&main, None).unwrap()), 0);
    }

    #[test]
    fn a_broken_wal_keeps_the_commits_before_the_break() {
        let (main, wal, _dir) = wal_database();
        // A frame changed in its last bytes: its commit and the ones after it do not count.
        let mut changed = wal.clone();
        let end = changed.len() - 1;
        changed[end] ^= 0xff;
        let db = database(&main, Some(&changed)).unwrap();
        assert!((0..50).contains(&rows(&db)), "{}", rows(&db));
        // A WAL of another generation counts for nothing.
        let mut other = wal.clone();
        other[16] ^= 1;
        assert_eq!(rows(&database(&main, Some(&other)).unwrap()), 0);
    }

    #[test]
    fn bytes_that_are_no_database_give_none() {
        assert!(database(b"", None).is_none());
        assert!(database(b"SQLite format 3\0", None).is_none());
        assert!(database(&[0u8; 4096], Some(&[0u8; 64])).is_none());
    }
}
