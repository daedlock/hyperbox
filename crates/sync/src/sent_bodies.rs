//! A Message you sent, as the bytes that left show it, for its server copy. The copy reaches the
//! store as headers and the server's preview (`Change::Summary`): Gmail's preview keeps the
//! quote that Hyperbox's own leaves out, and the copy lists no files until its body downloads.
//! So the thread's list row changed its preview and lost its paperclip at the sync, and the
//! reader showed that preview, with its line breaks gone, until the body came.
//!
//! - The preview and the attachment list of every Message that leaves (`sent_parts`). The sync
//!   gives its Sent copy that preview, and while the copy has no body, that list: only when the
//!   copy is the bytes that left ([`exact_parts`]), as the list names each file by its part path.
//! - The bytes of a Message without files (`sent_bodies`). When the sync saves the copy, the store
//!   gets them parsed as a download would parse them, so the message reads the same before and
//!   after the server answers. A Message with files downloads its body as before: some servers
//!   write their own MIME of a sent Message (Graph), and a body names its files by part path.
//!
//! Both are kept by the Message-ID that Hyperbox wrote. A server can give its copy another one
//! (the Cloudflare mailbox): when the submission names the copy, `sent_copies` says whose copy it
//! is ([`name_copy`]).

use rusqlite::{Connection, OptionalExtension, params};

use hyperbox_core::contract::Result;
use hyperbox_core::contract::model::{
    Account, AccountId, AttachmentInfo, Draft, FolderId, MessageBody, MessageMeta, ProfileId,
    SubmitBackend,
};

use crate::db::State;
use crate::queue::{Db, json};

/// Made at each open of the queue file (`Queue::open`).
pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS sent_bodies (
    account INTEGER NOT NULL,
    message_id TEXT NOT NULL,
    raw BLOB NOT NULL,
    at INTEGER NOT NULL,
    PRIMARY KEY (account, message_id)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS sent_parts (
    account INTEGER NOT NULL,
    message_id TEXT NOT NULL,
    snippet TEXT NOT NULL,
    -- JSON, as MessageMeta lists them.
    attachments TEXT NOT NULL,
    -- The server's copy is the bytes that left, with their part paths (`exact_parts`).
    exact_parts INTEGER NOT NULL,
    at INTEGER NOT NULL,
    PRIMARY KEY (account, message_id)
) WITHOUT ROWID;
-- The copies that a submission named, with the Message-ID that Hyperbox wrote.
CREATE TABLE IF NOT EXISTS sent_copies (
    account INTEGER NOT NULL,
    remote_id TEXT NOT NULL,
    message_id TEXT NOT NULL,
    at INTEGER NOT NULL,
    PRIMARY KEY (account, remote_id)
) WITHOUT ROWID;
";

/// What is kept waits this long for the server's copy (ms): a sync that is days late downloads.
const KEEP_MS: i64 = 7 * 24 * 60 * 60 * 1000;
/// A larger Message downloads as before: text alone is far smaller.
const MOST_BYTES: usize = 1024 * 1024;

/// The preview and the attachment list of the bytes that leave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Parts {
    pub snippet: String,
    pub attachments: Vec<AttachmentInfo>,
}

impl Parts {
    /// The parts of a parse of the bytes that leave.
    pub(crate) fn of(meta: &MessageMeta) -> Self {
        Self {
            snippet: meta.snippet.clone(),
            attachments: meta.attachments.clone(),
        }
    }
}

/// Whether the server's copy of what `account` sends is the bytes that left, so that their part
/// paths name its files. Graph's `sendMail` gives the Message to Exchange, which writes its own
/// MIME, and the parts can change their order. A Microsoft Account on SMTP sends through Graph
/// once its tenant turned SMTP AUTH off, which the engine cannot see: it counts as Graph.
pub(crate) fn exact_parts(account: &Account) -> bool {
    !matches!(account.submit.backend, SubmitBackend::Graph)
        && account.profile != ProfileId::Microsoft
}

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

/// Keeps the parts of a Message that `account` sends now, for its server copy. Older ones go.
pub(crate) fn keep_parts(
    db: &Connection,
    account: &Account,
    message_id: &str,
    parts: &Parts,
    now_ms: i64,
) -> Result<()> {
    db.execute(
        "DELETE FROM sent_parts WHERE at < ?",
        [now_ms.saturating_sub(KEEP_MS)],
    )
    .db()?;
    db.execute(
        "INSERT OR REPLACE INTO sent_parts
             (account, message_id, snippet, attachments, exact_parts, at)
         VALUES (?, ?, ?, ?, ?, ?)",
        params![
            account.id.0,
            message_id,
            parts.snippet,
            json(&parts.attachments)?,
            exact_parts(account),
            now_ms
        ],
    )
    .db()?;
    Ok(())
}

/// For a new try of a Message that `account` sends: the parts that an earlier try kept wait
/// for the server's copy from now on. Whether there are any: the parts of one Outbox Message
/// never change (its draft is fixed, and its Message-ID is its own).
pub(crate) fn renew_parts(
    db: &Connection,
    account: AccountId,
    message_id: &str,
    now_ms: i64,
) -> Result<bool> {
    let renewed = db
        .execute(
            "UPDATE sent_parts SET at = ? WHERE account = ? AND message_id = ?",
            params![now_ms, account.0, message_id],
        )
        .db()?;
    Ok(renewed > 0)
}

/// The submission named `remote_id` as the server's copy of the Message that left with
/// `message_id`. A sync can have saved that copy already (a send whose end was not known, sent
/// again): it gets the sent bytes and parts now. Returns whether the store changed.
pub(crate) fn name_copy(
    s: &mut State,
    account: AccountId,
    remote_id: &str,
    message_id: &str,
    now_ms: i64,
) -> Result<bool> {
    let db = &s.queue.conn;
    db.execute(
        "DELETE FROM sent_copies WHERE at < ?",
        [now_ms.saturating_sub(KEEP_MS)],
    )
    .db()?;
    db.execute(
        "INSERT OR REPLACE INTO sent_copies (account, remote_id, message_id, at)
         VALUES (?, ?, ?, ?)",
        params![account.0, remote_id, message_id, now_ms],
    )
    .db()?;
    let Some((_, stored, body)) = crate::local::by_remote(s.store.as_ref(), account, remote_id)?
    else {
        return Ok(false);
    };
    let (mut meta, missing) = (stored.clone(), body.missing);
    let body = as_sent(db, account, None, &mut meta, body)?;
    if meta == stored && body.missing == missing {
        return Ok(false);
    }
    s.store.upsert_message(&meta, &body)?;
    Ok(true)
}

/// Gives the Sent copy among the Messages that the sync saves what was kept of the bytes that
/// left: its body ([`fill`]), then its preview and attachment list ([`apply_parts`]). Only the
/// copy takes them: another Message with the same Message-ID (one that someone sent back) keeps
/// its own.
pub(crate) fn as_sent(
    db: &Connection,
    account: AccountId,
    sent: Option<FolderId>,
    meta: &mut MessageMeta,
    body: MessageBody,
) -> Result<MessageBody> {
    let Some(message_id) = written_id(db, account, sent, meta)? else {
        return Ok(body);
    };
    let body = fill(db, account, &message_id, meta, body)?;
    apply_parts(db, account, &message_id, meta, &body)?;
    Ok(body)
}

/// The Message-ID that Hyperbox wrote in the Message that `meta` is the Sent copy of: the
/// submission named this copy, or it is in the Account's `sent` Folder and has its own.
fn written_id(
    db: &Connection,
    account: AccountId,
    sent: Option<FolderId>,
    meta: &MessageMeta,
) -> Result<Option<String>> {
    // Every Message of a sync asks: a first sync brings thousands.
    let named = db
        .prepare_cached("SELECT message_id FROM sent_copies WHERE account = ? AND remote_id = ?")
        .db()?
        .query_row(params![account.0, meta.remote_id], |r| r.get(0))
        .optional()
        .db()?;
    Ok(named.or_else(|| {
        sent.filter(|folder| meta.folders.contains(folder))
            .and_then(|_| meta.message_id.clone())
    }))
}

/// The body of a copy without one: the bytes that left with `message_id`. Else `body` as it is.
fn fill(
    db: &Connection,
    account: AccountId,
    message_id: &str,
    meta: &mut MessageMeta,
    body: MessageBody,
) -> Result<MessageBody> {
    if !body.missing {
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

/// Gives a copy the preview of the bytes that left with `message_id`, and their attachment list
/// while the copy has no body and lists no files of its own, when it is those bytes. A body that
/// downloads brings its own list.
fn apply_parts(
    db: &Connection,
    account: AccountId,
    message_id: &str,
    meta: &mut MessageMeta,
    body: &MessageBody,
) -> Result<()> {
    // Every Sent Message of a sync asks: a first sync brings thousands.
    let kept: Option<(String, String, bool)> = db
        .prepare_cached(
            "SELECT snippet, attachments, exact_parts FROM sent_parts
             WHERE account = ? AND message_id = ?",
        )
        .db()?
        .query_row(params![account.0, message_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()
        .db()?;
    let Some((snippet, attachments, exact)) = kept else {
        return Ok(());
    };
    meta.snippet = snippet;
    if exact && body.missing && meta.attachments.is_empty() {
        match serde_json::from_str(&attachments) {
            Ok(attachments) => meta.attachments = attachments,
            // A list this version cannot read: the copy lists its files once its body comes.
            Err(e) => log::warn!(
                "account {}: a sent attachment list did not read: {e}",
                account.0
            ),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use hyperbox_core::contract::model::{
        Address, CredentialRef, Flags, GrantId, MailBackend, MessageId, ServiceConfig,
    };

    use super::*;

    const SENT: FolderId = FolderId(7);

    fn open() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(SCHEMA).unwrap();
        db
    }

    fn account() -> Account {
        hyperbox_conformance::engine::gmail_account()
    }

    fn file(name: &str, part: &str) -> AttachmentInfo {
        AttachmentInfo {
            name: name.into(),
            mime_type: "application/pdf".into(),
            size: 12,
            part: part.into(),
            inline: false,
        }
    }

    /// The server's copy as the sync saves it: in `folder`, without a body or files.
    fn copy(message_id: &str, folder: FolderId) -> MessageMeta {
        MessageMeta {
            id: MessageId(0),
            account: AccountId(0),
            remote_id: "copy".into(),
            message_id: Some(message_id.into()),
            in_reply_to: None,
            references: Vec::new(),
            provider_thread: None,
            subject: "Re: Boarding pass".into(),
            from: Address {
                name: None,
                email: "omar@example.org".into(),
            },
            reply_to: Vec::new(),
            to: Vec::new(),
            cc: Vec::new(),
            bcc: Vec::new(),
            date: 0,
            snippet: "The server's preview".into(),
            flags: Flags::default(),
            folders: vec![folder],
            attachments: Vec::new(),
            automated: false,
            list_post: None,
            size: 0,
        }
    }

    fn missing() -> MessageBody {
        MessageBody {
            missing: true,
            ..MessageBody::default()
        }
    }

    /// File names and previews come from mail the person forwards: whatever they hold is kept
    /// and given back as it was, and none of it reads as SQL or breaks the list's JSON.
    #[test]
    fn hostile_names_and_previews_are_kept_as_they_are() {
        let db = open();
        let account = account();
        let hostile = [
            "'); DROP TABLE sent_parts; --",
            "\"},{\"name\":\"injected",
            "a\u{0}b\u{7}c\r\n\tline",
            "\\\\server\\share\\..\\..\\x.pdf",
            "日本語の添付ファイル 📎.pdf",
            "\u{202e}fdp.exe",
            "",
        ];
        for (n, text) in hostile.iter().enumerate() {
            let message_id = format!("m{n}@example.org");
            let parts = Parts {
                snippet: text.repeat(50),
                attachments: vec![file(text, text), file(&text.repeat(300), "2.1")],
            };
            keep_parts(&db, &account, &message_id, &parts, 1_000).unwrap();
            let mut meta = copy(&message_id, SENT);
            as_sent(&db, account.id, Some(SENT), &mut meta, missing()).unwrap();
            assert_eq!(Parts::of(&meta), parts, "{text:?}");
        }
    }

    /// A list that another version wrote in a shape this one cannot read is not the copy's: it
    /// gets the preview, and waits for its body for its files.
    #[test]
    fn a_list_that_does_not_read_is_left_out() {
        let db = open();
        db.execute(
            "INSERT INTO sent_parts VALUES (?, 'a@example.org', 'Ours', '{\"not\": [a list', 1, 0)",
            [account().id.0],
        )
        .unwrap();
        let mut meta = copy("a@example.org", SENT);
        as_sent(&db, account().id, Some(SENT), &mut meta, missing()).unwrap();
        assert_eq!((meta.snippet.as_str(), meta.attachments.len()), ("Ours", 0));
    }

    /// The parts wait a week for their copy, as the sent bytes do.
    #[test]
    fn parts_older_than_a_week_go() {
        let db = open();
        let account = account();
        let parts = Parts {
            snippet: "Ours".into(),
            attachments: Vec::new(),
        };
        keep_parts(&db, &account, "old@example.org", &parts, 0).unwrap();
        keep_parts(&db, &account, "new@example.org", &parts, KEEP_MS + 1).unwrap();
        let kept: Vec<String> = db
            .prepare("SELECT message_id FROM sent_parts")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(kept, ["new@example.org"]);
    }

    /// Gmail, SMTP and JMAP keep the bytes that left; what Graph and a Microsoft Account send
    /// comes back in Exchange's own MIME.
    #[test]
    fn only_a_copy_of_the_bytes_that_left_is_exact() {
        let oauth = || CredentialRef::OAuth {
            grant: GrantId::Mail,
        };
        let smtp = hyperbox_conformance::engine::imap_account();
        let jmap = Account {
            profile: ProfileId::Fastmail,
            mail: ServiceConfig::new(
                MailBackend::Jmap {
                    session: "https://api.fastmail.com/jmap/session".into(),
                },
                oauth(),
            ),
            submit: ServiceConfig::new(SubmitBackend::Jmap, oauth()),
            ..smtp.clone()
        };
        let graph = Account {
            profile: ProfileId::Microsoft,
            mail: ServiceConfig::new(MailBackend::Graph, oauth()),
            submit: ServiceConfig::new(SubmitBackend::Graph, oauth()),
            ..smtp.clone()
        };
        let microsoft_smtp = Account {
            profile: ProfileId::Microsoft,
            ..smtp.clone()
        };
        for exact in [account(), smtp, jmap] {
            assert!(exact_parts(&exact), "{:?}", exact.submit.backend);
        }
        for own_mime in [graph, microsoft_smtp] {
            assert!(!exact_parts(&own_mime), "{:?}", own_mime.submit.backend);
        }
    }
}
