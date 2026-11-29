//! The records of the attachment cache (contract v11). The files are the engine's; this table
//! says which file belongs to which attachment and when it was last used.

use hyperbox_core::contract::model::{AccountId, AttachmentInfo, MessageId, Timestamp};
use hyperbox_core::contract::store::{CachedFile, CachedKind};
use hyperbox_core::contract::{Error, Result};
use rusqlite::{Connection, ErrorCode, OptionalExtension, params};

use crate::Db;

fn kind_code(kind: CachedKind) -> i64 {
    match kind {
        CachedKind::File => 0,
        CachedKind::Thumbnail => 1,
    }
}

pub fn get(
    conn: &Connection,
    message: MessageId,
    part: &str,
    kind: CachedKind,
    now: Timestamp,
) -> Result<Option<CachedFile>> {
    let found = conn
        .prepare_cached(
            "UPDATE cached_files SET used = max(used, ?4)
             WHERE message = ?1 AND part = ?2 AND kind = ?3 RETURNING path, size",
        )
        .db()?
        .query_row(params![message.0, part, kind_code(kind), now], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })
        .optional()
        .db()?;
    Ok(found.map(|(path, size)| CachedFile {
        message,
        part: part.to_owned(),
        kind,
        path,
        size: size.max(0) as u64,
    }))
}

pub fn add(conn: &Connection, file: &CachedFile, now: Timestamp) -> Result<()> {
    let size = i64::try_from(file.size).unwrap_or(i64::MAX);
    conn.prepare_cached(
        "INSERT INTO cached_files (message, part, kind, path, size, used)
         VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT (message, part, kind) DO UPDATE SET
             path = excluded.path, size = excluded.size, used = excluded.used",
    )
    .db()?
    .execute(params![
        file.message.0,
        file.part,
        kind_code(file.kind),
        file.path,
        size,
        now
    ])
    .map(drop)
    .map_err(|e| match e.sqlite_error_code() {
        // The Message was deleted while its file downloaded.
        Some(ErrorCode::ConstraintViolation) if e.to_string().contains("FOREIGN KEY") => {
            Error::NotFound(format!("message {}", file.message.0))
        }
        _ => Error::Storage(e.to_string()),
    })
}

pub fn forget(conn: &Connection, message: MessageId, part: &str, kind: CachedKind) -> Result<()> {
    conn.prepare_cached("DELETE FROM cached_files WHERE message = ? AND part = ? AND kind = ?")
        .db()?
        .execute(params![message.0, part, kind_code(kind)])
        .map(drop)
        .db()
}

pub fn evict(conn: &Connection, cap: u64, keep: (MessageId, &str)) -> Result<Vec<String>> {
    let rows: Vec<(i64, String, String, u64)> = conn
        .prepare_cached("SELECT message, part, path, size FROM cached_files ORDER BY used, path")
        .db()?
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get::<_, i64>(3)?.max(0) as u64,
            ))
        })
        .db()?
        .collect::<rusqlite::Result<_>>()
        .db()?;
    let mut total: u64 = rows.iter().map(|r| r.3).sum();
    let mut gone = Vec::new();
    let mut delete = conn
        .prepare_cached("DELETE FROM cached_files WHERE path = ?")
        .db()?;
    for (message, part, path, size) in rows {
        if total <= cap {
            break;
        }
        if message == keep.0.0 && part == keep.1 {
            continue;
        }
        delete.execute([&path]).db()?;
        total -= size;
        gone.push(path);
    }
    Ok(gone)
}

pub fn paths(conn: &Connection) -> Result<Vec<String>> {
    conn.prepare_cached("SELECT path FROM cached_files")
        .db()?
        .query_map([], |r| r.get(0))
        .db()?
        .collect::<rusqlite::Result<_>>()
        .db()
}

pub fn uncached(
    conn: &Connection,
    account: AccountId,
    since: Timestamp,
    max_size: u64,
    limit: u32,
) -> Result<Vec<(MessageId, AttachmentInfo)>> {
    let max_size = i64::try_from(max_size).unwrap_or(i64::MAX);
    conn.prepare_cached(
        "SELECT m.id, a.value FROM messages m, json_each(m.attachments) a
         WHERE m.account = ?1 AND m.date >= ?2 AND m.has_attachments
           AND json_extract(a.value, '$.inline') = 0
           AND json_extract(a.value, '$.size') <= ?3
           AND NOT EXISTS (SELECT 1 FROM cached_files c WHERE c.message = m.id
                           AND c.part = json_extract(a.value, '$.part') AND c.kind = 0)
         ORDER BY m.date DESC, m.id DESC, a.key
         LIMIT ?4",
    )
    .db()?
    .query_map(params![account.0, since, max_size, limit], |r| {
        Ok((MessageId(r.get(0)?), r.get::<_, String>(1)?))
    })
    .db()?
    .filter_map(|row| match row {
        // A record that does not read as an attachment is skipped, never a failure.
        Ok((id, json)) => serde_json::from_str(&json).ok().map(|a| Ok((id, a))),
        Err(e) => Some(Err(e)),
    })
    .collect::<rusqlite::Result<_>>()
    .db()
}
