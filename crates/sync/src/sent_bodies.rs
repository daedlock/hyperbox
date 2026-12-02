//! The body of a Message you sent, from the bytes that left. The server's copy reaches the store
//! as headers and a preview (`Change::Summary`), and the reader showed that preview, with its line
//! breaks gone, until the body came from the server. The sent bytes are that body: when the sync
//! saves the copy in the Sent Folder, the store gets them parsed as a download would parse them,
//! so the message reads the same before and after the server answers.
//!
//! Only a Message without files is kept: some servers write their own MIME of a sent Message
//! (Graph), so the part paths of files in the sent bytes may not be the server's. Such a Message
//! downloads as before.

use rusqlite::{Connection, OptionalExtension, params};

use hyperbox_core::contract::Result;
use hyperbox_core::contract::model::{AccountId, Draft, FolderId, MessageBody, MessageMeta};

use crate::queue::Db;

/// Made at each open of the queue file (`Queue::open`).
pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS sent_bodies (
    account INTEGER NOT NULL,
    message_id TEXT NOT NULL,
    raw BLOB NOT NULL,
    at INTEGER NOT NULL,
    PRIMARY KEY (account, message_id)
) WITHOUT ROWID;
";

/// The sent bytes wait this long for the server's copy (ms): a sync that is days late downloads.
const KEEP_MS: i64 = 7 * 24 * 60 * 60 * 1000;
/// A larger Message downloads as before: text alone is far smaller.
const MOST_BYTES: usize = 1024 * 1024;

/// Whether `raw`, the bytes of `draft`, are kept for its server copy: not with files.
pub(crate) fn worth_keeping(draft: &Draft, raw: &[u8]) -> bool {
    draft.attachments.is_empty() && raw.len() <= MOST_BYTES
}

/// Keeps `raw`, the bytes of a Message that leaves now, for its server copy. Older bytes go.
pub(crate) fn keep(
    db: &Connection,
    account: AccountId,
    message_id: &str,
    raw: &[u8],
    now_ms: i64,
) -> Result<()> {
    db.execute(
        "DELETE FROM sent_bodies WHERE at < ?",
        [now_ms.saturating_sub(KEEP_MS)],
    )
    .db()?;
    db.execute(
        "INSERT OR REPLACE INTO sent_bodies (account, message_id, raw, at) VALUES (?, ?, ?, ?)",
        params![account.0, message_id, raw, now_ms],
    )
    .db()?;
    Ok(())
}

/// The body of a Message that the sync saves without one: the sent bytes with its Message-ID,
/// when it is in the Account's `sent` Folder. Else `body` as it is. Only the Sent copy takes
/// them: another Message with the same Message-ID (a copy someone sent back) keeps its own.
pub(crate) fn fill(
    db: &Connection,
    account: AccountId,
    sent: Option<FolderId>,
    meta: &mut MessageMeta,
    body: MessageBody,
) -> Result<MessageBody> {
    let Some(message_id) = meta.message_id.as_deref() else {
        return Ok(body);
    };
    if !body.missing || !sent.is_some_and(|folder| meta.folders.contains(&folder)) {
        return Ok(body);
    }
    let raw: Option<Vec<u8>> = db
        .query_row(
            "SELECT raw FROM sent_bodies WHERE account = ? AND message_id = ?",
            params![account.0, message_id],
            |r| r.get(0),
        )
        .optional()
        .db()?;
    let Some(raw) = raw else {
        return Ok(body);
    };
    match hyperbox_mime::parse(&raw, account, &meta.remote_id, None) {
        Ok((parsed, sent)) => {
            meta.attachments = parsed.attachments;
            Ok(sent)
        }
        Err(e) => {
            log::warn!("account {}: the sent bytes did not parse: {e}", account.0);
            Ok(body)
        }
    }
}
