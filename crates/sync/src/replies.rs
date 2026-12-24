//! Replies to sent mail: "Remind me if no reply" and "Cancel if someone replies".
//!
//! A watch is a row in the queue file, made with its Outbox Message in one transaction:
//! - `remind`: once the Message left, its Thread is watched. When no one but the person
//!   (any address or identity of any Account) writes in it by `due`, the reminder fires: the
//!   app shows the Thread on top of the Inbox with "No reply yet" ([`Engine::reminders`]) and
//!   notifies. A reply before `due`, or after it fired, ends the watch without a word.
//! - `cancel`: a scheduled reply waits in the Outbox. When someone else writes in the Thread
//!   first, the Message never leaves: the watch keeps who wrote (`replied`), and the app takes
//!   the Message back to the Drafts ([`Event::RepliedFirst`]).
//!
//! A watch decides only on a store that has synced after its time: a reply that came while
//! Hyperbox was closed is in the store before a reminder fires or a scheduled reply leaves
//! ([`Synced`]). Automated mail (an out-of-office answer, a bounce) is no reply.
//!
//! [`Engine::reminders`]: crate::Engine::reminders
//! [`Event::RepliedFirst`]: crate::Event::RepliedFirst

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, PoisonError};

use hyperbox_core::contract::model::{
    AccountId, Address, FolderRole, MessageId, MessageMeta, ThreadId, Timestamp,
};
use hyperbox_core::contract::query::{FolderRef, Query, Term};
use hyperbox_core::contract::store::{Page, Store};
use hyperbox_core::contract::{Error, Result};
use rusqlite::{Connection, params};
use tokio::sync::Notify;

use crate::OutboxId;
use crate::db::State;
use crate::queue::{Db as _, Queue, json, parse};

/// Version 16: the watches.
/// - `outbox`: the Outbox Message while it waits; NULL once it left (`remind` only).
/// - `message_id`: the Message-ID of the sent Message (without angle brackets).
/// - `reply`: the local Message it answers; the watched Thread is that Message's Thread.
/// - `anchor`: a Message of the watched Thread once found: `reply`, or the Sent copy of a new
///   Message. The Thread is looked up through it each time, so a Thread that joins another
///   keeps its watch.
/// - `since`: wall time (ms) from which a Message of someone else is a reply; NULL until the
///   Message left (`remind`).
/// - `known`: the Message-IDs in the Thread at `since`, as JSON: they are no replies, whatever
///   their date says.
/// - `due`, `fired`: when the reminder fires, and when it did (ms).
/// - `replied`: who wrote first, as a JSON Address (`cancel`): the Message never leaves.
pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS reply_watch (
    id INTEGER PRIMARY KEY,
    account INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('remind', 'cancel')),
    outbox INTEGER,
    message_id TEXT NOT NULL,
    subject TEXT NOT NULL,
    reply INTEGER,
    anchor INTEGER,
    since INTEGER,
    known TEXT NOT NULL DEFAULT '[]',
    due INTEGER,
    fired INTEGER,
    replied TEXT
);
CREATE INDEX IF NOT EXISTS reply_watch_by_outbox ON reply_watch (outbox);
";

/// Version 17: what finds the Sent copy of a `remind` watch when its Message-ID does not.
/// - `remote_id`: the copy's `remote_id`, when the submission named one
///   ([`SentCopy::ServerKept`]): a server can give the copy a Message-ID of its own.
/// - `provider_thread`: the provider thread of the anchor: a server can put another Message in
///   the place of the copy, and the anchor is then gone.
///
/// [`SentCopy::ServerKept`]: hyperbox_core::contract::source::SentCopy::ServerKept
const SCHEMA_17: &str = "
ALTER TABLE reply_watch ADD COLUMN remote_id TEXT;
ALTER TABLE reply_watch ADD COLUMN provider_thread TEXT;
";

/// Adds the columns of [`SCHEMA_17`] once: a file can say an older version than its tables.
pub(crate) fn migrate_17(db: &Connection) -> Result<()> {
    let done: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('reply_watch')
             WHERE name = 'remote_id')",
            [],
            |r| r.get(0),
        )
        .db()?;
    if !done {
        db.execute_batch(SCHEMA_17).db()?;
    }
    Ok(())
}

/// A Message dated this much before `since` still counts: the other side's clock or its
/// server's receipt time can be a little behind ours.
const SKEW_MS: i64 = 10 * 60 * 1000;
/// How far before `since` the Sent copy of a new Message is looked for, and how many Sent
/// Threads at most.
const SENT_LOOKBACK_SECS: i64 = 2 * 86_400;
const SENT_THREADS: u32 = 200;

/// What a send asks to watch ([`Engine::send_watched`](crate::Engine::send_watched)).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Watch {
    /// Remind me if no reply by this time (Unix seconds).
    pub remind_at: Option<Timestamp>,
    /// A scheduled reply goes back to the Drafts when someone else writes in its Thread
    /// first. Only for a reply (`reply` set) sent later (`at` set); else it is ignored.
    pub cancel_on_reply: bool,
}

/// A reminder that fired and waits for the person: its Thread shows "No reply yet".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reminder {
    pub account: AccountId,
    pub thread: ThreadId,
    pub subject: String,
    /// When the Message left and when the reminder fired (Unix seconds).
    pub sent: Timestamp,
    pub fired: Timestamp,
}

/// A scheduled reply that someone else answered first ([`Event::RepliedFirst`]).
///
/// [`Event::RepliedFirst`]: crate::Event::RepliedFirst
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepliedFirst {
    pub account: AccountId,
    pub outbox: OutboxId,
    pub subject: String,
    pub from: Address,
}

/// When each Account's last good sync started (wall ms, this run only): the store has every
/// Message the server had then. A new start knows none, so nothing decides before a sync.
#[derive(Default)]
pub(crate) struct Synced {
    at: Mutex<HashMap<AccountId, i64>>,
    /// The send time for which a held reply asked its loop for a sync already.
    asked: Mutex<HashMap<AccountId, i64>>,
    pub(crate) changed: Notify,
}

impl Synced {
    pub(crate) fn set(&self, account: AccountId, started_ms: i64) {
        self.lock().insert(account, started_ms);
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&account);
        self.changed.notify_one();
    }

    pub(crate) fn get(&self, account: AccountId) -> i64 {
        self.lock().get(&account).copied().unwrap_or(0)
    }

    pub(crate) fn all(&self) -> HashMap<AccountId, i64> {
        self.lock().clone()
    }

    /// True the first time a held reply due at `send_at` asks for a sync: one sync per time,
    /// so an offline loop does not spin.
    pub(crate) fn ask(&self, account: AccountId, send_at: i64) -> bool {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        if asked.get(&account).is_some_and(|&at| at >= send_at) {
            return false;
        }
        asked.insert(account, send_at);
        true
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<AccountId, i64>> {
        self.at.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A watch to make with its Outbox Message. `known` is the Thread's Message-IDs when a
/// `cancel` watch starts.
pub(crate) struct NewWatch {
    pub watch: Watch,
    pub known: Vec<String>,
    pub now: i64,
}

/// Makes the watches of the new Outbox Message `outbox` (in the Outbox's transaction).
#[allow(clippy::too_many_arguments)]
pub(crate) fn insert(
    tx: &Connection,
    outbox: i64,
    account: AccountId,
    message_id: &str,
    subject: &str,
    reply: Option<MessageId>,
    scheduled: bool,
    new: &NewWatch,
) -> Result<()> {
    if let Some(at) = new.watch.remind_at {
        tx.execute(
            "INSERT INTO reply_watch (account, kind, outbox, message_id, subject, reply, due)
             VALUES (?, 'remind', ?, ?, ?, ?, ?)",
            params![
                account.0,
                outbox,
                message_id,
                subject,
                reply.map(|r| r.0),
                at.saturating_mul(1000)
            ],
        )
        .db()?;
    }
    if new.watch.cancel_on_reply
        && scheduled
        && let Some(reply) = reply
    {
        tx.execute(
            "INSERT INTO reply_watch (account, kind, outbox, message_id, subject, reply, anchor,
                 since, known)
             VALUES (?, 'cancel', ?, ?, ?, ?, ?, ?, ?)",
            params![
                account.0,
                outbox,
                message_id,
                subject,
                reply.0,
                reply.0,
                new.now,
                json(&new.known)?
            ],
        )
        .db()?;
    }
    Ok(())
}

/// The Message `outbox` left at `now`: its reminder starts (with the Thread's Message-IDs then,
/// and the `remote_id` of the Sent copy when the server named it), and a cancel watch has
/// nothing more to do.
pub(crate) fn sent(
    tx: &Connection,
    outbox: OutboxId,
    now: i64,
    known: &[String],
    copy: Option<&str>,
) -> Result<()> {
    tx.execute(
        "UPDATE reply_watch SET outbox = NULL, since = ?, known = ?, remote_id = ?
         WHERE outbox = ? AND kind = 'remind'",
        params![now, json(&known)?, copy, outbox.0],
    )
    .db()?;
    tx.execute(
        "DELETE FROM reply_watch WHERE outbox = ? AND kind = 'cancel'",
        [outbox.0],
    )
    .db()?;
    Ok(())
}

/// The Message `outbox` is out of the Outbox without leaving (undo, back to a draft): no watch.
pub(crate) fn taken(tx: &Connection, outbox: OutboxId) -> Result<()> {
    tx.execute("DELETE FROM reply_watch WHERE outbox = ?", [outbox.0])
        .db()
        .map(drop)
}

/// The Message-IDs in `message`'s Thread (empty when it is gone).
pub(crate) fn thread_ids(store: &dyn Store, message: MessageId) -> Result<Vec<String>> {
    let thread = match store.message(message) {
        Ok((thread, _, _)) => thread,
        Err(Error::NotFound(_)) => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    Ok(store
        .thread(thread)?
        .into_iter()
        .filter_map(|(m, _)| m.message_id)
        .collect())
}

/// One watch as stored.
struct Row {
    id: i64,
    account: AccountId,
    kind: String,
    outbox: Option<i64>,
    message_id: String,
    subject: String,
    reply: Option<i64>,
    anchor: Option<i64>,
    since: Option<i64>,
    known: Vec<String>,
    due: Option<i64>,
    fired: Option<i64>,
    replied: Option<String>,
    remote_id: Option<String>,
    provider_thread: Option<String>,
}

const COLUMNS: &str = "id, account, kind, outbox, message_id, subject, reply, anchor, since, \
                       known, due, fired, replied, remote_id, provider_thread";

fn rows(conn: &Connection, filter: &str, args: impl rusqlite::Params) -> Result<Vec<Row>> {
    let raw = conn
        .prepare(&format!(
            "SELECT {COLUMNS} FROM reply_watch {filter} ORDER BY id"
        ))
        .db()?
        .query_map(args, |r| {
            Ok((
                Row {
                    id: r.get(0)?,
                    account: AccountId(r.get(1)?),
                    kind: r.get(2)?,
                    outbox: r.get(3)?,
                    message_id: r.get(4)?,
                    subject: r.get(5)?,
                    reply: r.get(6)?,
                    anchor: r.get(7)?,
                    since: r.get(8)?,
                    known: Vec::new(),
                    due: r.get(10)?,
                    fired: r.get(11)?,
                    replied: r.get(12)?,
                    remote_id: r.get(13)?,
                    provider_thread: r.get(14)?,
                },
                r.get::<_, String>(9)?,
            ))
        })
        .db()?
        .collect::<rusqlite::Result<Vec<_>>>()
        .db()?;
    raw.into_iter()
        .map(|(mut row, known)| {
            row.known = parse(&known)?;
            Ok(row)
        })
        .collect()
}

/// Every address and identity of every Account, lower case: a Message from one is the
/// person's own.
fn own_addresses(store: &dyn Store) -> Result<HashSet<String>> {
    let mut own = HashSet::new();
    for a in store.accounts()? {
        own.insert(a.address.to_lowercase());
        for i in a.identities {
            own.insert(i.address.email.to_lowercase());
        }
    }
    Ok(own)
}

/// The watched Thread, through the anchor; finds the anchor first when there is none yet.
/// `None` while the Sent copy of a new Message is not in the store.
fn thread_of(s: &mut State, row: &mut Row) -> Result<Option<ThreadId>> {
    for anchor in [row.anchor, row.reply].into_iter().flatten() {
        match s.store.message(MessageId(anchor)) {
            Ok((thread, meta, _)) => {
                set_anchor(&s.queue, row, &meta)?;
                return Ok(Some(thread));
            }
            Err(Error::NotFound(_)) => {}
            Err(e) => return Err(e),
        }
    }
    let Some(since) = row.since else {
        return Ok(None);
    };
    // A new Message: its Sent copy, by the `remote_id` that the server named.
    if let Some(remote) = &row.remote_id
        && let Some((thread, meta, _)) =
            crate::local::by_remote(s.store.as_ref(), row.account, remote)?
    {
        set_anchor(&s.queue, row, &meta)?;
        return Ok(Some(thread));
    }
    // Else by its Message-ID; or, when the anchor is gone, what is in its provider thread now.
    let query = Query::default()
        .and(Term::Account(row.account))
        .and(Term::In(FolderRef::Role(FolderRole::Sent)))
        .and(Term::After(since / 1000 - SENT_LOOKBACK_SECS));
    let page = Page {
        before: None,
        limit: SENT_THREADS,
    };
    for thread in s.store.threads(&query, page)? {
        let found = s.store.thread(thread.id)?.into_iter().find(|(m, _)| {
            m.message_id.as_deref() == Some(row.message_id.as_str())
                || row.provider_thread.is_some() && m.provider_thread == row.provider_thread
        });
        if let Some((m, _)) = found {
            set_anchor(&s.queue, row, &m)?;
            return Ok(Some(thread.id));
        }
    }
    Ok(None)
}

/// Notes `found` as the anchor. A reminder keeps its provider thread too; a cancel watch ends
/// with the Message it answers.
fn set_anchor(queue: &Queue, row: &mut Row, found: &MessageMeta) -> Result<()> {
    let provider_thread = (found.provider_thread.clone()).filter(|_| row.kind == "remind");
    if row.anchor == Some(found.id.0) && row.provider_thread == provider_thread {
        return Ok(());
    }
    queue
        .conn
        .execute(
            "UPDATE reply_watch SET anchor = ?, provider_thread = ? WHERE id = ?",
            params![found.id.0, provider_thread, row.id],
        )
        .db()?;
    row.anchor = Some(found.id.0);
    row.provider_thread = provider_thread;
    Ok(())
}

/// The first Message in `thread` that answers the watch: from someone else, not automated, not
/// a draft, not there when the watch started, and not dated before it. For a reminder, a mailing
/// list that sends the person's own Message back as from itself gives no answer: the Message-ID
/// is that of the person's copy, which a server can have changed since Hyperbox wrote it.
fn reply_in(
    store: &dyn Store,
    thread: ThreadId,
    row: &Row,
    own: &HashSet<String>,
) -> Result<Option<Address>> {
    let Some(since) = row.since else {
        return Ok(None);
    };
    let is_own = |m: &MessageMeta| own.contains(&m.from.email.to_lowercase());
    let messages = store.thread(thread)?;
    let mut known: HashSet<&str> = row.known.iter().map(String::as_str).collect();
    if row.kind == "remind" {
        let written = messages.iter().map(|(m, _)| m).filter(|m| is_own(m));
        known.extend(written.filter_map(|m| m.message_id.as_deref()));
    }
    Ok(messages
        .iter()
        .map(|(m, _)| m)
        .find(|m| {
            !is_own(m)
                && !m.automated
                && !m.flags.draft
                && m.message_id.as_deref() != Some(row.message_id.as_str())
                && m.message_id.as_deref().is_none_or(|id| !known.contains(id))
                && m.date.saturating_mul(1000) >= since - SKEW_MS
        })
        .map(|m| m.from.clone()))
}

fn delete(queue: &Queue, id: i64) -> Result<()> {
    queue
        .conn
        .execute("DELETE FROM reply_watch WHERE id = ?", [id])
        .db()
        .map(drop)
}

/// What a check found.
#[derive(Debug, Default)]
pub(crate) struct Found {
    /// Reminders that fired now: (account, thread, subject).
    pub fired: Vec<(AccountId, ThreadId, String)>,
    pub replied_first: Vec<RepliedFirst>,
    /// Accounts whose "No reply yet" Threads changed: their lists reload.
    pub changed: HashSet<AccountId>,
}

/// Looks at every watch: a reply ends a reminder (or holds a scheduled reply), and a reminder
/// whose time came on a store synced after it fires. `synced` is [`Synced::all`].
pub(crate) fn check(s: &mut State, now: i64, synced: &HashMap<AccountId, i64>) -> Result<Found> {
    let mut found = Found::default();
    let own = own_addresses(s.store.as_ref())?;
    let watches = rows(
        &s.queue.conn,
        "WHERE kind = 'remind' AND since IS NOT NULL OR kind = 'cancel' AND replied IS NULL",
        [],
    )?;
    for mut row in watches {
        let thread = match thread_of(s, &mut row) {
            Ok(thread) => thread,
            Err(e) => {
                log::warn!("account {}: a reply watch: {e}", row.account.0);
                continue;
            }
        };
        if row.kind == "cancel" {
            if let Some(thread) = thread
                && let Some(from) = reply_in(s.store.as_ref(), thread, &row, &own)?
                && let Some(replied) = hold(&s.queue, &row, &from)?
            {
                found.replied_first.push(replied);
            }
            continue;
        }
        let reply = match thread {
            Some(thread) => reply_in(s.store.as_ref(), thread, &row, &own)?,
            None => None,
        };
        if reply.is_some() {
            delete(&s.queue, row.id)?;
            if row.fired.is_some() {
                found.changed.insert(row.account);
            }
            continue;
        }
        let synced_after = synced
            .get(&row.account)
            .is_some_and(|&at| row.due.is_some_and(|due| at >= due));
        if let (Some(thread), None, true) = (thread, row.fired, synced_after) {
            s.queue
                .conn
                .execute(
                    "UPDATE reply_watch SET fired = ? WHERE id = ?",
                    params![now, row.id],
                )
                .db()?;
            found.fired.push((row.account, thread, row.subject.clone()));
            found.changed.insert(row.account);
        }
    }
    Ok(found)
}

/// Marks a cancel watch replied, once; the Message stays queued and never leaves.
fn hold(queue: &Queue, row: &Row, from: &Address) -> Result<Option<RepliedFirst>> {
    let marked = queue
        .conn
        .execute(
            "UPDATE reply_watch SET replied = ? WHERE id = ? AND replied IS NULL",
            params![json(from)?, row.id],
        )
        .db()?;
    Ok((marked == 1).then(|| RepliedFirst {
        account: row.account,
        outbox: OutboxId(row.outbox.unwrap_or_default()),
        subject: row.subject.clone(),
        from: from.clone(),
    }))
}

/// Before the Account's Outbox claims a Message: the cancel watches of its due Messages look
/// for a reply once more, on the store as it is now. Returns the new holds.
pub(crate) fn hold_replied(
    s: &mut State,
    account: AccountId,
    now: i64,
) -> Result<Vec<RepliedFirst>> {
    let own = own_addresses(s.store.as_ref())?;
    let watches = rows(
        &s.queue.conn,
        "WHERE kind = 'cancel' AND replied IS NULL AND account = ?1 AND outbox IN
             (SELECT id FROM outbox WHERE account = ?1 AND state = 'queued' AND send_at <= ?2)",
        params![account.0, now],
    )?;
    let mut held = Vec::new();
    for mut row in watches {
        if let Some(thread) = thread_of(s, &mut row)?
            && let Some(from) = reply_in(s.store.as_ref(), thread, &row, &own)?
            && let Some(replied) = hold(&s.queue, &row, &from)?
        {
            held.push(replied);
        }
    }
    Ok(held)
}

/// The SQL test of an Outbox row (`outbox`) that may not leave yet: someone replied first, or
/// it watches for replies and the Account has not synced since its time (`?synced`).
pub(crate) fn held_sql(synced: &str) -> String {
    format!(
        "EXISTS (SELECT 1 FROM reply_watch w WHERE w.outbox = outbox.id AND w.kind = 'cancel'
             AND (w.replied IS NOT NULL OR {synced} < outbox.send_at))"
    )
}

/// The earliest due Message of the Account that waits for a sync after its time, if any.
pub(crate) fn waits_for_sync(
    conn: &Connection,
    account: AccountId,
    now: i64,
    synced: i64,
) -> Result<Option<i64>> {
    conn.query_row(
        "SELECT min(o.send_at) FROM outbox o JOIN reply_watch w ON w.outbox = o.id
         WHERE o.account = ? AND o.state = 'queued' AND o.send_at <= ? AND w.kind = 'cancel'
             AND w.replied IS NULL AND ? < o.send_at",
        params![account.0, now, synced],
        |r| r.get(0),
    )
    .db()
}

/// The next time a reminder is due that has not fired (ms).
pub(crate) fn next_due(conn: &Connection) -> Result<Option<i64>> {
    conn.query_row(
        "SELECT min(due) FROM reply_watch
         WHERE kind = 'remind' AND since IS NOT NULL AND fired IS NULL",
        [],
        |r| r.get(0),
    )
    .db()
}

/// The reminders that fired, with their Threads now; a watch whose Thread is gone goes.
pub(crate) fn reminders(s: &mut State) -> Result<Vec<Reminder>> {
    let mut out = Vec::new();
    for mut row in rows(
        &s.queue.conn,
        "WHERE kind = 'remind' AND fired IS NOT NULL",
        [],
    )? {
        match thread_of(s, &mut row)? {
            Some(thread) => out.push(Reminder {
                account: row.account,
                thread,
                subject: row.subject,
                sent: row.since.unwrap_or_default().div_euclid(1000),
                fired: row.fired.unwrap_or_default().div_euclid(1000),
            }),
            None => delete(&s.queue, row.id)?,
        }
    }
    Ok(out)
}

/// Ends the fired reminders of `thread` (archived, trashed, moved, or answered by the person).
/// Returns the Accounts whose lists change.
pub(crate) fn dismiss(s: &mut State, thread: ThreadId) -> Result<HashSet<AccountId>> {
    let mut changed = HashSet::new();
    for mut row in rows(
        &s.queue.conn,
        "WHERE kind = 'remind' AND fired IS NOT NULL",
        [],
    )? {
        if thread_of(s, &mut row)? == Some(thread) {
            delete(&s.queue, row.id)?;
            changed.insert(row.account);
        }
    }
    Ok(changed)
}

/// The scheduled replies held because someone replied first, for a new start of the app.
pub(crate) fn replied_first(conn: &Connection) -> Result<Vec<RepliedFirst>> {
    rows(
        conn,
        "WHERE kind = 'cancel' AND replied IS NOT NULL AND outbox IS NOT NULL",
        [],
    )?
    .into_iter()
    .map(|row| {
        Ok(RepliedFirst {
            account: row.account,
            outbox: OutboxId(row.outbox.unwrap_or_default()),
            subject: row.subject,
            from: parse(row.replied.as_deref().unwrap_or("{}"))?,
        })
    })
    .collect()
}

/// "Send now" on a held reply: the person sends it anyway.
pub(crate) fn release(conn: &Connection, outbox: OutboxId) -> Result<()> {
    conn.execute(
        "DELETE FROM reply_watch WHERE outbox = ? AND kind = 'cancel'",
        [outbox.0],
    )
    .db()
    .map(drop)
}
