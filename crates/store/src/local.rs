//! The Messages of the Account on this computer (contract v19), folder by folder, for an
//! export. The bytes are not here: they are the files of `hyperbox_backends::local`.

use hyperbox_core::contract::Result;
use hyperbox_core::contract::model::{AccountId, Flags, FolderId, MessageId};

use crate::{Db, SqliteStore};

/// One Message in one Folder. A Message in two Folders comes once for each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderMessage {
    pub folder: FolderId,
    pub message: MessageId,
    pub remote_id: String,
    pub flags: Flags,
}

impl SqliteStore {
    /// At most `limit` Messages of the Account after `after`, ordered by Folder (in the order the
    /// Folders were made) and then by Message (in the order they were saved). Give the last
    /// one's `(folder, message)` as `after` for the next page; an empty page is the end.
    pub fn folder_messages(
        &self,
        account: AccountId,
        after: Option<(FolderId, MessageId)>,
        limit: u32,
    ) -> Result<Vec<FolderMessage>> {
        let (folder, message) = after.map_or((0, 0), |(f, m)| (f.0, m.0));
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT mf.folder, m.id, m.remote_id, m.seen, m.starred, m.answered, m.draft
                 FROM message_folders mf JOIN messages m ON m.id = mf.message
                 WHERE m.account = ?1 AND (mf.folder, m.id) > (?2, ?3)
                 ORDER BY mf.folder, m.id LIMIT ?4",
            )
            .db()?;
        stmt.query_map(rusqlite::params![account.0, folder, message, limit], |r| {
            Ok(FolderMessage {
                folder: FolderId(r.get(0)?),
                message: MessageId(r.get(1)?),
                remote_id: r.get(2)?,
                flags: Flags {
                    seen: r.get(3)?,
                    starred: r.get(4)?,
                    answered: r.get(5)?,
                    draft: r.get(6)?,
                },
            })
        })
        .db()?
        .collect::<rusqlite::Result<_>>()
        .db()
    }
}
