//! Which Thread a Message joins (docs/adr/0006), and the list values each Thread keeps.
//!
//! A Message with a provider thread joins the Thread of the other Messages with that provider
//! thread. Any other Message joins, in its Account, the Threads of:
//!
//! - the Messages it references (In-Reply-To, References) and its copies (same Message-ID);
//! - the Messages that reference it;
//! - the Messages that reference a Message it references, so two replies to a parent that is
//!   not saved (yet) share a Thread.
//!
//! When it links more than one Thread, they merge into the oldest. Threads never split, so a
//! Message that is saved again keeps its Thread. Empty or blank Message-IDs link nothing.
//!
//! Limit: the two rules meet only in arrival order. A Message without a provider thread joins
//! the Thread of a provider-thread Message it references or that references it. But a
//! provider-thread Message that arrives later does not pull in Messages saved before it, so
//! the result can depend on the order. This does not occur when an Account has provider threads
//! on all of its Messages (Gmail) or on none (IMAP).

use std::collections::BTreeSet;

use hyperbox_core::contract::Result;
use hyperbox_core::contract::model::{Address, MessageMeta, ThreadId, Timestamp};
use rusqlite::{Connection, params};

use crate::Db;
use crate::codec::{Json, json};

/// The Threads of the other Messages (`?2` is the Message's own id, or 0) in Account `?1` with
/// provider thread `?3`.
const BY_PROVIDER_THREAD: &str = "SELECT thread FROM messages
    WHERE account = ?1 AND id != ?2 AND provider_thread = ?3";

/// The Threads of the other Messages in Account `?1` that are named in `?3` (a JSON list of the
/// Message's own Message-ID and its references), or that name one of them. `CROSS JOIN` makes
/// SQLite start from the references index, not from every Message in the Account.
const BY_REFERENCES: &str = "SELECT thread FROM messages
    WHERE account = ?1 AND id != ?2 AND message_id IN (SELECT value FROM json_each(?3))
    UNION
    SELECT m.thread FROM message_refs r CROSS JOIN messages m ON m.id = r.message
    WHERE r.ref IN (SELECT value FROM json_each(?3)) AND m.account = ?1 AND m.id != ?2";

/// The Message-IDs that `meta` names in In-Reply-To and References, without empty ones.
pub fn references(meta: &MessageMeta) -> impl Iterator<Item = &String> {
    meta.in_reply_to
        .iter()
        .chain(&meta.references)
        .filter(|id| usable(id))
}

/// An empty or blank Message-ID would link every Message that has one.
fn usable(id: &str) -> bool {
    !id.trim().is_empty()
}

/// The Thread for `meta`, after merging the Threads it links. `own` is the Message's id and
/// Thread when it is already saved.
pub fn place(
    conn: &Connection,
    meta: &MessageMeta,
    own: Option<(i64, ThreadId)>,
) -> Result<ThreadId> {
    let own_id = own.map_or(0, |(id, _)| id);
    let (sql, key) = match &meta.provider_thread {
        Some(provider_thread) => (BY_PROVIDER_THREAD, provider_thread.clone()),
        None => {
            let ids: Vec<&String> = meta
                .message_id
                .iter()
                .filter(|id| usable(id))
                .chain(references(meta))
                .collect();
            (BY_REFERENCES, json(&ids)?)
        }
    };
    let mut linked: BTreeSet<i64> = own.map(|(_, t)| t.0).into_iter().collect();
    let mut stmt = conn.prepare_cached(sql).db()?;
    for t in stmt
        .query_map(params![meta.account.0, own_id, key], |r| r.get(0))
        .db()?
    {
        linked.insert(t.db()?);
    }

    let mut linked = linked.into_iter();
    let Some(target) = linked.next() else {
        return conn
            .query_row(
                "INSERT INTO threads (account) VALUES (?) RETURNING id",
                [meta.account.0],
                |r| r.get(0).map(ThreadId),
            )
            .db();
    };
    for other in linked {
        conn.execute(
            "UPDATE messages SET thread = ? WHERE thread = ?",
            [target, other],
        )
        .db()?;
        conn.execute("DELETE FROM threads WHERE id = ?", [other])
            .db()?;
    }
    Ok(ThreadId(target))
}

/// Makes the Thread's list values match its Messages, or removes it when it has none. A draft gives
/// no title, unless the Thread has only drafts.
pub fn refresh(conn: &Connection, thread: ThreadId) -> Result<()> {
    struct Row {
        subject: String,
        sender: Address,
        snippet: String,
        date: Timestamp,
        seen: bool,
        starred: bool,
        automated: bool,
        has_attachments: bool,
        draft: bool,
    }
    let mut stmt = conn
        .prepare_cached(
            "SELECT subject, sender, snippet, date, seen, starred, automated, has_attachments,
                 draft OR EXISTS (SELECT 1 FROM message_folders mf JOIN folders f ON f.id = mf.folder
                     WHERE mf.message = messages.id AND f.role = 'drafts')
             FROM messages WHERE thread = ? ORDER BY date, id",
        )
        .db()?;
    let rows = stmt
        .query_map([thread.0], |r| {
            Ok(Row {
                subject: r.get(0)?,
                sender: r.get::<_, Json<_>>(1)?.0,
                snippet: r.get(2)?,
                date: r.get(3)?,
                seen: r.get(4)?,
                starred: r.get(5)?,
                automated: r.get(6)?,
                has_attachments: r.get(7)?,
                draft: r.get(8)?,
            })
        })
        .db()?
        .collect::<rusqlite::Result<Vec<_>>>()
        .db()?;

    let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
        conn.execute("DELETE FROM threads WHERE id = ?", [thread.0])
            .db()?;
        return Ok(());
    };
    let titled = rows.iter().find(|r| !r.draft).unwrap_or(first);
    let mut senders: Vec<&Address> = Vec::new();
    for row in rows.iter().rev() {
        if !senders
            .iter()
            .any(|s| s.email.eq_ignore_ascii_case(&row.sender.email))
        {
            senders.push(&row.sender);
        }
    }
    conn.prepare_cached(
        "UPDATE threads SET date = ?, subject = ?, senders = ?, snippet = ?, count = ?,
         unread = ?, starred = ?, automated = ?, has_attachments = ? WHERE id = ?",
    )
    .db()?
    .execute(params![
        last.date,
        titled.subject,
        json(&senders)?,
        last.snippet,
        rows.len() as i64,
        rows.iter().any(|r| !r.seen),
        rows.iter().any(|r| r.starred),
        rows.iter().all(|r| r.automated),
        rows.iter().any(|r| r.has_attachments),
        thread.0,
    ])
    .db()?;
    Ok(())
}
