//! Invitations from mail (iMIP in, RFC 6047). The `text/calendar` part of each
//! received mail goes through `hyperbox_ical::itip::receive` into the account's copy of the
//! event, in the queue file, once per mail (by its Message-ID). The sender is the address
//! that the account's receiving server vouches for (`hyperbox_mime::Authentication`), never the
//! ORGANIZER text.
//!
//! - A copy is kept by (account, UID, organizer address): a stranger's REQUEST with the UID of
//!   another organizer's event gets its own row, and never changes the real one.
//! - A removed copy is a tombstone for [`TOMBSTONE_DAYS`]: its UID, organizer, SEQUENCE and
//!   DTSTAMP. A replayed or late REQUEST at or below it is older, not a first REQUEST. A
//!   CANCEL from the organizer for a copy the account does not have yet (a full sync reads
//!   the newest mail first) leaves one too.
//! - The only SENT-BY that may send for the organizer is the delegate of the first accepted
//!   message; a SENT-BY that a later message names adds no trust.
//! - After an updated REQUEST the account must still be an attendee; if not, the REQUEST is a
//!   cancellation for it.
//! - A REPLY is recorded with its answers for the reader.
//!
//! The account's receiving server: only the topmost Authentication-Results
//! header whose authserv-id is exactly the server's counts (`hyperbox_mime::Authentication`), and
//! for Email Routing only when it is the first one of all.
//! The id comes only from the provider ([`trusted_server`]), when it documents it (an id learned from the mails, which senders write, can be taught by a burst
//! of mails). Without it the engine fails closed: the From address names the sender of the
//! copy for the reader (`Invitation::verified` is false), and no mail changes the account's
//! calendar; the person acts on the invitation.
//!
//! The account's calendar (contract v16d): a REPLY from the vouched attendee it names, and a
//! CANCEL from a vouched sender, for an event that one of the account's calendars holds with
//! its iCalendar text (CalDAV), queue a [`Change::Itip`] there, before the mail is recorded,
//! once per mail. The drain applies it only on a server without scheduling (`received.rs`).
//! The mail can be here before the calendar has its event (another computer made it, and the
//! refresh waits for the end of power-saver). The change then waits for the refresh that brings
//! the event ([`place_waiting`]).
//!
//! The answer ([`Engine::answer_invitation`](crate::Engine::answer_invitation)) picks its path:
//! an event that Hyperbox wrote to a calendar on an earlier Yes takes the copy with the new
//! PARTSTAT there (No removes it); an event that a calendar holds otherwise is answered there
//! (`Change::Answer`); else Yes and Maybe write the copy to the account's primary writable
//! calendar. Except on the `Change::Answer` path, the iMIP REPLY goes through the Outbox, once
//! per request (the mark of `imip_sent`).

use std::time::{SystemTime, UNIX_EPOCH};

use hyperbox_core::contract::calendar::{
    Change, EventAction, GuestStatus, ItemKind, ItipMethod, LocalChange, Scope,
};
use hyperbox_core::contract::model::{AccountId, Draft, MailBackend};
use hyperbox_core::contract::store::{ObjectCopy, Store};
use hyperbox_core::contract::{Error, Result};
use hyperbox_ical::itip::{self, Holder, Ignored, Method, Receipt, Received, Version};
use hyperbox_ical::{Object, PartStat};
use hyperbox_providers::cloudflare;
use rusqlite::{OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};

use crate::OutboxId;
use crate::db::State;
use crate::outcomes::Ending;
use crate::queue::{Db, IMIP_MARK_DAYS, NewOutbox, Queue, insert_outbox, json, parse};
pub(crate) use answer::{Answering, answer, own_event};

mod answer;

/// Version 9 of the queue file.
pub(crate) const SCHEMA: &str = "
CREATE TABLE invitations (
    id INTEGER PRIMARY KEY,
    account INTEGER NOT NULL,
    uid TEXT NOT NULL,
    -- The organizer's calendar address in lowercase.
    organizer TEXT NOT NULL,
    -- The account's copy as iCalendar text. NULL: removed (a tombstone).
    ics TEXT,
    -- The SENT-BY that may send for the organizer: the delegate of the first accepted message.
    delegate TEXT,
    -- A tombstone's SEQUENCE, DTSTAMP and removal time (ms).
    sequence INTEGER,
    stamp INTEGER,
    removed_at INTEGER,
    -- The remote id of the account's calendar that Hyperbox wrote the copy to on a Yes.
    calendar TEXT,
    UNIQUE (account, uid, organizer)
);
CREATE TABLE invitation_mails (
    account INTEGER NOT NULL,
    -- The Message-ID header, else 'remote:' and the provider id.
    mail TEXT NOT NULL,
    invitation INTEGER REFERENCES invitations (id) ON DELETE SET NULL,
    method TEXT NOT NULL,
    outcome TEXT NOT NULL,
    organizer_changed INTEGER NOT NULL,
    sent_by TEXT,
    -- The sender was checked against the account's receiving server.
    verified INTEGER NOT NULL,
    -- A REPLY's answers as JSON: [address, answer] pairs.
    answers TEXT NOT NULL,
    PRIMARY KEY (account, mail)
);
";

/// Version 11 of the queue file: the card's event when no copy is left, and the held
/// answer.
pub(crate) const SCHEMA_11: &str = "
-- The mail's own event as iCalendar text (a CANCEL, a REPLY): the card's title and time.
ALTER TABLE invitation_mails ADD COLUMN event TEXT;
-- The Outbox ids of the account's last answer by mail, as JSON; '[]' when the calendar answered.
-- NULL: Hyperbox never answered.
ALTER TABLE invitations ADD COLUMN replies TEXT;
";

/// Version 18 of the queue file.
pub(crate) const SCHEMA_18: &str = "
-- What a mail (a REPLY, a CANCEL) asks of an event that no calendar of the account has yet.
CREATE TABLE IF NOT EXISTS invitation_waits (
    id INTEGER PRIMARY KEY,
    account INTEGER NOT NULL,
    mail TEXT NOT NULL,
    uid TEXT NOT NULL,
    -- A calendar `Change` as JSON.
    change TEXT NOT NULL,
    at INTEGER NOT NULL,
    UNIQUE (account, mail)
);
";

/// How long a removed copy stays a tombstone.
const TOMBSTONE_DAYS: i64 = 90;

/// A change waits this long for an event that the refreshes do not bring: a refresh that began
/// before the mail came can miss it, and a later one does not.
const WAIT_MS: i64 = 86_400_000;

/// Floating times of an invitation are read in UTC: the copy is parsed the same way each time.
const FLOATING: &str = "UTC";

/// What one mail did to the account's copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    /// The copy took it.
    Taken,
    /// The organizer cancelled the event, or removed the account from it.
    Cancelled,
    /// Older than the copy, or than a cancellation it took.
    Older,
    /// The receiving server does not vouch for the sender as the organizer, its trusted
    /// delegate, or the attendee who answers.
    NotVouched,
    /// The account is not a guest of the event.
    NotInvited,
    /// Hyperbox cannot use it: unreadable, too large, an occurrence the copy does not have.
    Unusable,
    /// A guest's answer (a REPLY) to the account's own event: see [`Invitation::answers`].
    Answer,
}

/// What the reader shows for one mail with an invitation.
#[derive(Clone, Debug, PartialEq)]
pub struct Invitation {
    /// The account's copy that the mail named (`None` for a REPLY, or when it named none):
    /// [`Engine::answer_invitation`](crate::Engine::answer_invitation) answers it.
    pub id: Option<i64>,
    pub method: Method,
    pub outcome: Outcome,
    /// The message named a new organizer (RFC 5546 6.1.3): the reader tells the person.
    pub organizer_changed: bool,
    /// The delegate who sent it for the organizer: "sent by … on behalf of …".
    pub sent_by: Option<String>,
    /// The account's receiving server vouched for the sender, or did not (`NotVouched`).
    /// `false`: Hyperbox does not know the account's receiving server yet; the From address
    /// names the sender, and the reader says it is not verified.
    pub verified: bool,
    /// The copy as it is now. `None`: cancelled, or the mail named no copy.
    pub copy: Option<Object>,
    /// The remote id of the account's calendar that Hyperbox writes the copy to after a Yes.
    /// `None` again when that calendar's server schedules itself (it writes nothing there), or
    /// the calendar refused the copy.
    pub calendar: Option<String>,
    /// A REPLY's answers: each attendee address and its answer.
    pub answers: Vec<(String, PartStat)>,
    /// The event the card shows: the copy; else, for a REPLY, the account's own event from its
    /// calendar (the guests' answers); else the mail's own event (a CANCEL, a REPLY). Its UID
    /// names the event.
    pub event: Option<Object>,
    /// The account's last answer from Hyperbox: the Outbox ids of its REPLY mails (empty: the
    /// calendar took it). `None`: Hyperbox never answered this copy.
    pub replies: Option<Vec<OutboxId>>,
}

/// One received mail: its Authentication-Results and its iMIP part.
pub(crate) struct Mail {
    key: String,
    /// The From address, in lowercase: the account's own mail is not an invitation to it.
    from: String,
    auth: hyperbox_mime::Authentication,
    invitation: hyperbox_mime::Invitation,
}

impl Mail {
    /// The iMIP part of `raw`; `None` when it has none.
    pub(crate) fn of(
        raw: &[u8],
        message_id: Option<&str>,
        from: &str,
        remote_id: &str,
    ) -> Option<Self> {
        Some(Self {
            invitation: hyperbox_mime::invitation(raw)?,
            auth: hyperbox_mime::authentication(raw),
            from: from.trim().to_lowercase(),
            key: key(message_id, remote_id),
        })
    }

    /// The sender, and whether it was checked: the address that the account's receiving
    /// server `trusted` vouches for; while that server is unknown, the From address.
    fn sender(&self, trusted: Option<&str>) -> (Option<&str>, bool) {
        match trusted {
            Some(id @ cloudflare::AUTHSERV_ID) => (self.auth.vouched_first(id), true),
            Some(id) => (self.auth.vouched(id), true),
            None => (self.auth.from(), false),
        }
    }
}

/// The authserv-id of the account's receiving server, when its provider documents it. By the
/// profile id only: a generic account's mail can reach it through any server, so no provider's
/// authserv-id is trusted for it by its address or host. A mailbox on Cloudflare is known by its
/// session, and gets mail from one server only (docs/adr/0031).
pub(crate) fn trusted_server(
    account: &hyperbox_core::contract::model::Account,
) -> Option<&'static str> {
    match &account.mail.backend {
        MailBackend::Jmap { session } if cloudflare::mailbox_host(session).is_some() => {
            Some(cloudflare::AUTHSERV_ID)
        }
        _ => hyperbox_providers::by_id(account.profile).authserv_id,
    }
}

/// How the queue file names a mail: by its Message-ID, so one mail in two folders is one.
pub(crate) fn key(message_id: Option<&str>, remote_id: &str) -> String {
    match message_id.filter(|id| !id.is_empty()) {
        Some(id) => id.to_owned(),
        None => format!("remote:{remote_id}"),
    }
}

/// Wall time in ms, for the hooks that run without the engine's clock.
pub(crate) fn wall_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// One stored copy.
struct Row {
    id: i64,
    ics: Option<String>,
    delegate: Option<String>,
    tombstone: Option<Version>,
}

/// What one mail did, as the queue file keeps it.
struct Record {
    invitation: Option<i64>,
    method: Method,
    outcome: Outcome,
    organizer_changed: bool,
    sent_by: Option<String>,
    answers: Vec<(String, PartStat)>,
    /// The mail's own event as iCalendar text, for a CANCEL or a REPLY.
    event: Option<String>,
}

impl Record {
    fn of(method: Method, outcome: Outcome) -> Self {
        Self {
            invitation: None,
            method,
            outcome,
            organizer_changed: false,
            sent_by: None,
            answers: Vec::new(),
            event: None,
        }
    }
}

impl Queue {
    /// Applies the invitation of one received mail to the account `own`'s copy, once per
    /// mail; `trusted` is the authserv-id of the account's receiving server. `true` when this
    /// mail was new.
    pub(crate) fn take_invitation(
        &mut self,
        account: AccountId,
        own: &str,
        mail: &Mail,
        trusted: Option<&str>,
        now_ms: i64,
    ) -> Result<bool> {
        let invitation = &mail.invitation;
        if mail.from == own.trim().to_lowercase() {
            return Ok(false);
        }
        let tx = self.conn.transaction().db()?;
        tx.execute(
            "DELETE FROM invitations WHERE ics IS NULL AND removed_at < ?",
            [now_ms - TOMBSTONE_DAYS * 86_400_000],
        )
        .db()?;
        let seen = tx
            .query_row(
                "SELECT 1 FROM invitation_mails WHERE account = ? AND mail = ?",
                params![account.0, mail.key],
                |_| Ok(()),
            )
            .optional()
            .db()?
            .is_some();
        if seen {
            return Ok(false);
        }
        let (sender, verified) = mail.sender(trusted);
        let mut record = take(
            &tx,
            account,
            own,
            invitation,
            sender.unwrap_or_default(),
            now_ms,
        )?;
        if record.method != Method::Request {
            record.event = (itip::read(&invitation.ics, FLOATING).ok())
                .and_then(|m| m.objects.into_iter().next())
                .and_then(|o| o.to_ics());
        }
        let answers: Vec<(&str, &str)> = (record.answers.iter())
            .map(|(who, answer)| (who.as_str(), partstat_name(*answer)))
            .collect();
        tx.execute(
            "INSERT INTO invitation_mails (account, mail, invitation, method, outcome,
                 organizer_changed, sent_by, verified, answers, event)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                account.0,
                mail.key,
                record.invitation,
                method_name(record.method),
                json(&record.outcome)?,
                record.organizer_changed,
                record.sent_by,
                verified,
                json(&answers)?,
                record.event,
            ],
        )
        .db()?;
        tx.commit().db()?;
        Ok(true)
    }

    /// What the mail `key` did, and the copy it named as it is now.
    pub(crate) fn invitation(&self, account: AccountId, key: &str) -> Result<Option<Invitation>> {
        let found = self
            .conn
            .query_row(
                "SELECT m.invitation, m.method, m.outcome, m.organizer_changed, m.sent_by,
                     m.answers, i.ics, m.verified, i.calendar, m.event, i.replies
                 FROM invitation_mails m LEFT JOIN invitations i ON i.id = m.invitation
                 WHERE m.account = ? AND m.mail = ?",
                params![account.0, key],
                |r| {
                    Ok((
                        r.get::<_, Option<i64>>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, bool>(3)?,
                        r.get::<_, Option<String>>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, Option<String>>(6)?,
                        r.get::<_, bool>(7)?,
                        r.get::<_, Option<String>>(8)?,
                        r.get::<_, Option<String>>(9)?,
                        r.get::<_, Option<String>>(10)?,
                    ))
                },
            )
            .optional()
            .db()?;
        let Some((
            id,
            method,
            outcome,
            organizer_changed,
            sent_by,
            answers,
            ics,
            verified,
            calendar,
            event,
            replies,
        )) = found
        else {
            return Ok(None);
        };
        let answers: Vec<(String, String)> = parse(&answers)?;
        let replies: Option<Vec<i64>> = replies.as_deref().map(parse).transpose()?;
        let copy = ics.as_deref().and_then(copy);
        Ok(Some(Invitation {
            id,
            method: method_of(&method)?,
            outcome: parse(&outcome)?,
            organizer_changed,
            sent_by,
            verified,
            event: copy
                .clone()
                .or_else(|| event.as_deref().and_then(self::copy)),
            replies: replies.map(|ids| ids.into_iter().map(OutboxId).collect()),
            copy,
            calendar,
            answers: answers
                .into_iter()
                .filter_map(|(who, answer)| Some((who, partstat_of(&answer)?)))
                .collect(),
        }))
    }

    /// The calendar `calendar` holds nothing that Hyperbox wrote of the copy (`uid`,
    /// `organizer`) after a Yes: its server schedules itself, or it took nothing of the copy.
    pub(crate) fn invitation_not_written(
        &mut self,
        account: AccountId,
        uid: &str,
        organizer: &str,
        calendar: &str,
    ) -> Result<()> {
        self.conn
            .execute(
                "UPDATE invitations SET calendar = NULL
                 WHERE account = ? AND uid = ? AND organizer = ? AND calendar = ?",
                params![account.0, uid, organizer, calendar],
            )
            .db()
            .map(drop)
    }

    /// Whether the mail `key` was taken already.
    fn invitation_seen(&self, account: AccountId, key: &str) -> Result<bool> {
        self.conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM invitation_mails WHERE account = ? AND mail = ?)",
                params![account.0, key],
                |r| r.get(0),
            )
            .db()
    }

    /// Keeps what the mail `key` asks until a calendar has the event.
    fn wait_for_event(
        &mut self,
        account: AccountId,
        key: &str,
        asked: &Asked,
        now_ms: i64,
    ) -> Result<()> {
        // An account without a calendar has no refresh that ends the wait.
        self.conn
            .execute(
                "DELETE FROM invitation_waits WHERE at < ?",
                [now_ms - TOMBSTONE_DAYS * 86_400_000],
            )
            .db()?;
        self.conn
            .execute(
                "INSERT OR IGNORE INTO invitation_waits (account, mail, uid, change, at)
                 VALUES (?, ?, ?, ?, ?)",
                params![account.0, key, asked.uid, json(&asked.change)?, now_ms],
            )
            .db()
            .map(drop)
    }

    /// What the account's mails ask of events that no calendar had: the mail, the change, and
    /// when it came.
    fn waits(&self, account: AccountId) -> Result<Vec<(String, Asked, i64)>> {
        let mut found = self
            .conn
            .prepare(
                "SELECT mail, uid, change, at FROM invitation_waits WHERE account = ? ORDER BY id",
            )
            .db()?;
        let rows = found
            .query_map([account.0], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })
            .db()?;
        rows.map(|row| {
            let (mail, uid, change, at) = row.db()?;
            let change = parse(&change)?;
            Ok((mail, Asked { uid, change }, at))
        })
        .collect()
    }

    /// The change of the mail `key` waits no longer.
    fn end_wait(&mut self, account: AccountId, key: &str) -> Result<()> {
        self.conn
            .execute(
                "DELETE FROM invitation_waits WHERE account = ? AND mail = ?",
                params![account.0, key],
            )
            .db()
            .map(drop)
    }

    /// The account's copy `id`.
    fn invitation_copy(&self, account: AccountId, id: i64) -> Result<Stored> {
        let found = self
            .conn
            .query_row(
                "SELECT uid, organizer, ics, calendar FROM invitations WHERE id = ? AND account = ?",
                params![id, account.0],
                |r| {
                    Ok(Stored {
                        uid: r.get(0)?,
                        organizer: r.get(1)?,
                        object: r.get::<_, Option<String>>(2)?.as_deref().and_then(copy),
                        calendar: r.get(3)?,
                    })
                },
            )
            .optional()
            .db()?;
        found.ok_or_else(|| Error::NotFound("This invitation is gone.".into()))
    }

    /// The account's answer to its copy `id`: the REPLY mails that `build` makes from the
    /// copy with the answer enter the Outbox, held for `hold_ms`, and the copy keeps the
    /// answer, once per `request` (a replay queues nothing again). The REPLY mails of an
    /// earlier answer that are still held leave the Outbox: a changed answer sends one mail.
    /// Returns the queued and the dropped Outbox ids.
    pub(crate) fn answer_invitation(
        &mut self,
        account: AccountId,
        id: i64,
        answering: &Answering<'_>,
        build: impl FnOnce(&Object) -> Result<Vec<NewOutbox>>,
    ) -> Result<(Vec<OutboxId>, Vec<OutboxId>)> {
        let Answering {
            own,
            answer,
            request,
            now_ms,
            ..
        } = *answering;
        let tx = self.conn.transaction().db()?;
        let row: Option<(Option<String>, Option<String>)> = tx
            .query_row(
                "SELECT ics, replies FROM invitations WHERE id = ? AND account = ?",
                params![id, account.0],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .db()?;
        let (ics, earlier) =
            row.ok_or_else(|| Error::NotFound("This invitation is gone.".into()))?;
        let mut object = ics
            .as_deref()
            .and_then(copy)
            .ok_or_else(|| Error::Rejected("The organizer cancelled this event.".into()))?;
        if !itip::set_own_answer(&mut object, own, answer) {
            return Err(Error::Rejected("You are not a guest of this event.".into()));
        }
        tx.execute(
            "DELETE FROM imip_sent WHERE at < ?",
            [now_ms - IMIP_MARK_DAYS * 86_400_000],
        )
        .db()?;
        let marked = tx
            .execute(
                "INSERT OR IGNORE INTO imip_sent (account, request, at) VALUES (?, ?, ?)",
                params![account.0, request, now_ms],
            )
            .db()?;
        let mut ids = Vec::new();
        let mut dropped = Vec::new();
        if marked == 1 {
            let mails = build(&object)?;
            if mails.is_empty() {
                return Err(Error::Rejected(
                    "Hyperbox cannot write an answer to this invitation.".into(),
                ));
            }
            dropped = drop_held(&tx, account, earlier.as_deref(), now_ms)?;
            for mut mail in mails {
                mail.send_at = now_ms + answering.hold_ms;
                ids.push(insert_outbox(&tx, mail)?);
            }
            let text = object.to_ics().ok_or_else(|| {
                Error::Rejected("Hyperbox cannot write an answer to this invitation.".into())
            })?;
            let replies: Vec<i64> = ids.iter().map(|i| i.0).collect();
            tx.execute(
                "UPDATE invitations SET ics = ?, calendar = coalesce(?, calendar), replies = ?
                 WHERE id = ?",
                params![text, answering.calendar, json(&replies)?, id],
            )
            .db()?;
        }
        tx.commit().db()?;
        Ok((ids, self.record_drops(dropped)))
    }

    /// The calendar took the account's answer to its copy `id` (`Change::Answer`): the copy
    /// keeps it, and the held REPLY mails of an earlier answer by mail leave the Outbox, so a
    /// changed answer sends one answer. Returns the dropped Outbox ids.
    fn invitation_answered(
        &mut self,
        account: AccountId,
        id: i64,
        copy: &Object,
        now_ms: i64,
    ) -> Result<Vec<OutboxId>> {
        let text = copy.to_ics().ok_or_else(|| {
            Error::Rejected("Hyperbox cannot write an answer to this invitation.".into())
        })?;
        let tx = self.conn.transaction().db()?;
        let earlier: Option<String> = tx
            .query_row(
                "SELECT replies FROM invitations WHERE id = ? AND account = ?",
                params![id, account.0],
                |r| r.get(0),
            )
            .optional()
            .db()?
            .flatten();
        let dropped = drop_held(&tx, account, earlier.as_deref(), now_ms)?;
        tx.execute(
            "UPDATE invitations SET ics = ?, replies = '[]' WHERE id = ? AND account = ?",
            params![text, id, account.0],
        )
        .db()?;
        tx.commit().db()?;
        Ok(self.record_drops(dropped))
    }

    /// Records the dropped REPLY mails as undone, once their drop is committed.
    fn record_drops(&mut self, dropped: Vec<Ending>) -> Vec<OutboxId> {
        (dropped.into_iter())
            .map(|ending| {
                let id = ending.id;
                self.outcomes.undone(ending);
                id
            })
            .collect()
    }
}

/// Drops the REPLY mails `earlier` (a JSON list of Outbox ids) that are still held: one that is
/// sending or sent stays.
fn drop_held(
    tx: &Transaction<'_>,
    account: AccountId,
    earlier: Option<&str>,
    now_ms: i64,
) -> Result<Vec<Ending>> {
    let mut dropped = Vec::new();
    for earlier in earlier
        .map(parse::<Vec<i64>>)
        .transpose()?
        .unwrap_or_default()
    {
        let held: Option<(String, String)> = tx
            .query_row(
                "DELETE FROM outbox WHERE id = ? AND account = ? AND state = 'queued'
                 AND send_at > ? RETURNING message_id, draft",
                params![earlier, account.0, now_ms],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .db()?;
        if let Some((message_id, draft)) = held {
            dropped.push(Ending {
                id: OutboxId(earlier),
                account,
                message_id,
                replied_message_id: parse::<Draft>(&draft)?.in_reply_to,
            });
        }
    }
    Ok(dropped)
}

/// One stored copy, for the answer.
struct Stored {
    uid: String,
    organizer: String,
    /// `None`: cancelled (a tombstone), or text that no longer parses.
    object: Option<Object>,
    /// The remote id of the calendar Hyperbox wrote it to on a Yes.
    calendar: Option<String>,
}

/// Takes the invitation of one received mail (`Queue::take_invitation`), and first queues the
/// write it asks of the account's calendar ([`asked`]), or lets it wait for its event: a cut
/// between the two queues nothing twice (the request is the mail's), and the mail is recorded
/// only after.
/// `true` when it queued a calendar write.
/// `trusted`: the authserv-id of the account's receiving server ([`trusted_server`]); while
/// it is unknown, no mail changes the calendar.
pub(crate) fn receive(
    s: &mut State,
    account: AccountId,
    own: &str,
    trusted: Option<&str>,
    mail: &Mail,
    now_ms: i64,
) -> Result<bool> {
    if s.queue.invitation_seen(account, &mail.key)? {
        return Ok(false);
    }
    let asked = match mail.sender(trusted) {
        (Some(sender), true) => asked(own, mail, sender),
        _ => None,
    };
    let mut queued = false;
    if let Some(asked) = asked {
        match holder(s.store.as_ref(), account, &asked.uid) {
            Some(held) => queued = place(s, account, &mail.key, asked, held)?,
            None => (s.queue).wait_for_event(account, &mail.key, &asked, now_ms)?,
        }
    }
    s.queue
        .take_invitation(account, own, mail, trusted, now_ms)?;
    Ok(queued)
}

/// After a refresh of the account's calendars: queues the changes that waited for an event that
/// a calendar has now. A change whose event did not come within [`WAIT_MS`] ends, but only when the
/// refresh was `whole`: a calendar that did not answer can have the event.
pub(crate) fn place_waiting(
    s: &mut State,
    account: AccountId,
    now_ms: i64,
    whole: bool,
) -> Result<()> {
    for (mail, asked, at) in s.queue.waits(account)? {
        match holder(s.store.as_ref(), account, &asked.uid) {
            Some(held) => {
                place(s, account, &mail, asked, held)?;
            }
            None if !whole || now_ms - at < WAIT_MS => continue,
            None => {}
        }
        s.queue.end_wait(account, &mail)?;
    }
    Ok(())
}

/// What a mail asks of the event `uid` in the account's calendar.
struct Asked {
    uid: String,
    change: Change,
}

/// What a received REPLY (from the vouched attendee it names) or CANCEL (from a vouched
/// sender; the drain checks it is the organizer) asks. A REQUEST is written only when the
/// person answers it.
fn asked(own: &str, mail: &Mail, sender: &str) -> Option<Asked> {
    let invitation = &mail.invitation;
    if mail.from == own.trim().to_lowercase() {
        return None;
    }
    let message = itip::read(&invitation.ics, FLOATING).ok()?;
    let named = invitation.method.as_deref();
    if named.is_some_and(|m| m != method_name(message.method)) {
        return None;
    }
    let [object] = message.objects.as_slice() else {
        return None;
    };
    let method = match message.method {
        Method::Reply => {
            let answers = message.answers();
            let vouched = (answers.iter())
                .all(|a| a.attendee.person.email.trim().eq_ignore_ascii_case(sender));
            if answers.is_empty() || !vouched {
                return None;
            }
            ItipMethod::Reply
        }
        Method::Cancel => ItipMethod::Cancel,
        Method::Request => return None,
    };
    Some(Asked {
        uid: object.uid.clone(),
        change: Change::Itip {
            method,
            ics: String::from_utf8_lossy(&invitation.ics).into_owned(),
            sender: sender.to_owned(),
        },
    })
}

/// Queues what the mail `key` asks of the calendar that holds the event. `false` when that
/// calendar keeps no iCalendar text: its provider applies the mail itself.
fn place(
    s: &mut State,
    account: AccountId,
    key: &str,
    asked: Asked,
    held: Holding,
) -> Result<bool> {
    if !held.text {
        return Ok(false);
    }
    let action = EventAction {
        request: format!("imip-in:{}:{key}", account.0),
        calendar: held.remote,
        uid: asked.uid,
        etag: held.revision,
        series: None,
        scope: Scope::All,
        change: asked.change,
    };
    (s.store).queue_calendar_action(held.calendar, &action, LocalChange::Save(&[]))?;
    Ok(true)
}

/// The account's calendar that holds an event.
struct Holding {
    calendar: i64,
    remote: String,
    revision: String,
    /// The provider keeps the event's iCalendar text (CalDAV).
    text: bool,
    /// The event's ORGANIZER address, from its iCalendar text, else from the organizer guest
    /// of its items (Google, Graph).
    organizer: Option<String>,
    /// The id of the event's master or single event, as the week names it.
    item: String,
    series: bool,
}

/// The account's calendar that holds the event `uid`, a writable one first. A calendar whose
/// rows do not read is passed over: a mail is never held up by it.
fn holder(store: &dyn Store, account: AccountId, uid: &str) -> Option<Holding> {
    let mut calendars = store.account_calendars(account).ok()?;
    calendars.sort_by_key(|(_, info)| !info.writable);
    calendars.into_iter().find_map(|(calendar, info)| {
        let (object, items) = store
            .calendar_object(calendar, uid, ObjectCopy::Local)
            .ok()??;
        let master = items.iter().find(|i| i.key.recurrence_id.is_none());
        Some(Holding {
            calendar,
            remote: info.remote_id,
            revision: object.revision.unwrap_or_default(),
            text: object.raw.is_some(),
            organizer: (object.raw.as_deref())
                .and_then(copy)
                .and_then(|o| itip::organizer_of_object(&o))
                .or_else(|| {
                    (items.iter().flat_map(|i| &i.event.details.guests))
                        .find(|g| g.status == GuestStatus::Organizer)
                        .map(|g| g.email.trim().to_lowercase())
                }),
            item: (master.and_then(|m| m.instance.clone())).unwrap_or_else(|| uid.to_owned()),
            series: master.is_some_and(|m| matches!(m.kind, ItemKind::Master { .. })),
        })
    })
}

fn copy(ics: &str) -> Option<Object> {
    let mut parsed = hyperbox_ical::parse(ics.as_bytes(), FLOATING).ok()?;
    (!parsed.objects.is_empty()).then(|| parsed.objects.remove(0))
}

/// What one mail does: read, checked, and applied to the stored copy.
fn take(
    tx: &Transaction<'_>,
    account: AccountId,
    own: &str,
    invitation: &hyperbox_mime::Invitation,
    sender: &str,
    now_ms: i64,
) -> Result<Record> {
    let Ok(message) = itip::read(&invitation.ics, FLOATING) else {
        return Ok(Record::of(Method::Request, Outcome::Unusable));
    };
    let method = message.method;
    // RFC 6047 2.4: the part's method is the object's METHOD.
    if (invitation.method.as_deref()).is_some_and(|m| m != method_name(method)) {
        return Ok(Record::of(method, Outcome::Unusable));
    }
    if method == Method::Reply {
        let answers = message.answers();
        let vouched = !sender.is_empty()
            && answers
                .iter()
                .all(|a| a.attendee.person.email.trim().eq_ignore_ascii_case(sender));
        let outcome = match (answers.is_empty(), vouched) {
            (true, _) => Outcome::Unusable,
            (false, true) => Outcome::Answer,
            (false, false) => Outcome::NotVouched,
        };
        let mut record = Record::of(method, outcome);
        record.answers = (answers.into_iter())
            .map(|a| {
                (
                    a.attendee.person.email.trim().to_lowercase(),
                    a.attendee.status,
                )
            })
            .collect();
        return Ok(record);
    }
    let [incoming] = message.objects.as_slice() else {
        return Ok(Record::of(method, Outcome::Unusable));
    };
    apply(tx, account, own, method, incoming, sender, now_ms)
}

fn apply(
    tx: &Transaction<'_>,
    account: AccountId,
    own: &str,
    method: Method,
    incoming: &Object,
    sender: &str,
    now_ms: i64,
) -> Result<Record> {
    let Some(organizer) = itip::organizer_of_object(incoming) else {
        return Ok(Record::of(method, Outcome::Unusable));
    };
    // The incoming ORGANIZER's copy; else the sender's own copy, whose organizer names a new
    // one (RFC 5546 6.1.3).
    let mut row = find(tx, account, &incoming.uid, &organizer)?;
    if row.is_none() && !sender.is_empty() && sender != organizer {
        row = find(tx, account, &incoming.uid, sender)?.filter(|r| r.ics.is_some());
    }
    let stored = row.as_ref().and_then(|r| r.ics.as_deref());
    let copy = match stored.map(copy) {
        Some(None) => return Ok(Record::of(method, Outcome::Unusable)),
        Some(Some(copy)) => Some(copy),
        None => None,
    };
    let delegate = row.as_ref().and_then(|r| r.delegate.clone());
    let tombstone = row.as_ref().and_then(|r| r.tombstone);
    let incoming_version = itip::version_of(incoming, now_ms);
    if copy.is_none() && tombstone.is_some_and(|t| incoming_version <= t) {
        return Ok(Record::of(method, Outcome::Older));
    }
    let trusted = copy.as_ref().map(|c| itip::trust(c, delegate.as_deref()));
    let receipt = Receipt {
        holder: Holder::Attendee,
        now_ms,
    };
    let mut record = Record::of(method, Outcome::Taken);
    match itip::receive(trusted.as_ref(), method, incoming, sender, receipt) {
        Received::Updated {
            object,
            organizer_changed,
            sent_by,
        } => {
            if !itip::attends(&object, own) {
                if copy.is_none() {
                    return Ok(Record::of(method, Outcome::NotInvited));
                }
                record.outcome = Outcome::Cancelled;
                let version = itip::version_of(&object, now_ms);
                record.invitation = Some(bury(
                    tx,
                    account,
                    row.as_ref(),
                    incoming,
                    &organizer,
                    version,
                    now_ms,
                )?);
                return Ok(record);
            }
            let Some(text) = object.to_ics() else {
                return Ok(Record::of(method, Outcome::Unusable));
            };
            let key = itip::organizer_of_object(&object).unwrap_or(organizer);
            // Only the first accepted message sets the trusted delegate.
            let delegate = match &copy {
                Some(_) => delegate,
                None => sent_by.as_deref().map(|s| s.trim().to_lowercase()),
            };
            record.invitation = Some(keep(
                tx,
                account,
                row.as_ref(),
                &object.uid,
                &key,
                &text,
                delegate.as_deref(),
            )?);
            record.organizer_changed = organizer_changed;
            record.sent_by = sent_by;
        }
        Received::Removed => {
            record.outcome = Outcome::Cancelled;
            let mut version = incoming_version;
            if let Some(copy) = &copy {
                version = version.max(itip::version_of(copy, now_ms));
            }
            record.invitation = Some(bury(
                tx,
                account,
                row.as_ref(),
                incoming,
                &organizer,
                version,
                now_ms,
            )?);
        }
        // The account has this UID from another organizer only: a message of an organizer
        // the copy no longer names.
        Received::Unchanged(Ignored::Unknown)
            if copy.is_none() && live_elsewhere(tx, account, &incoming.uid, &organizer)? =>
        {
            record.outcome = Outcome::NotVouched;
        }
        // A CANCEL of the whole event from the organizer before its REQUEST was read (a full
        // sync reads the newest mail first): the tombstone keeps the REQUEST out.
        Received::Unchanged(Ignored::Unknown)
            if copy.is_none()
                && method == Method::Cancel
                && incoming.master.is_some()
                && sender == organizer =>
        {
            record.outcome = Outcome::Cancelled;
            let version = match tombstone {
                Some(t) => t.max(incoming_version),
                None => incoming_version,
            };
            record.invitation = Some(bury(
                tx,
                account,
                row.as_ref(),
                incoming,
                &organizer,
                version,
                now_ms,
            )?);
        }
        Received::Unchanged(reason) => {
            record.outcome = match reason {
                Ignored::Older => Outcome::Older,
                Ignored::NotFromOrganizer | Ignored::OtherOrganizer | Ignored::NotAGuest => {
                    Outcome::NotVouched
                }
                Ignored::Unknown | Ignored::TooLarge | Ignored::TooLong | Ignored::Sequence => {
                    Outcome::Unusable
                }
            };
            record.invitation = row.as_ref().filter(|r| r.ics.is_some()).map(|r| r.id);
        }
    }
    Ok(record)
}

fn find(
    tx: &Transaction<'_>,
    account: AccountId,
    uid: &str,
    organizer: &str,
) -> Result<Option<Row>> {
    tx.query_row(
        "SELECT id, ics, delegate, sequence, stamp FROM invitations
         WHERE account = ? AND uid = ? AND organizer = ?",
        params![account.0, uid, organizer],
        |r| {
            let sequence: Option<i64> = r.get(3)?;
            let stamp: Option<i64> = r.get(4)?;
            Ok(Row {
                id: r.get(0)?,
                ics: r.get(1)?,
                delegate: r.get(2)?,
                tombstone: sequence.map(|s| Version {
                    sequence: u32::try_from(s).unwrap_or(u32::MAX),
                    stamp,
                }),
            })
        },
    )
    .optional()
    .db()
}

/// Whether the account has a copy of `uid` from an organizer other than `organizer`.
fn live_elsewhere(
    tx: &Transaction<'_>,
    account: AccountId,
    uid: &str,
    organizer: &str,
) -> Result<bool> {
    tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM invitations
             WHERE account = ? AND uid = ? AND organizer <> ? AND ics IS NOT NULL)",
        params![account.0, uid, organizer],
        |r| r.get(0),
    )
    .db()
}

/// Saves the copy under (UID, `organizer`); a row of a new organizer replaces the one that
/// held its key before.
fn keep(
    tx: &Transaction<'_>,
    account: AccountId,
    row: Option<&Row>,
    uid: &str,
    organizer: &str,
    ics: &str,
    delegate: Option<&str>,
) -> Result<i64> {
    let Some(row) = row else {
        return tx
            .query_row(
                "INSERT INTO invitations (account, uid, organizer, ics, delegate)
                 VALUES (?, ?, ?, ?, ?)
                 ON CONFLICT (account, uid, organizer) DO UPDATE SET ics = excluded.ics,
                     delegate = excluded.delegate, sequence = NULL, stamp = NULL,
                     removed_at = NULL
                 RETURNING id",
                params![account.0, uid, organizer, ics, delegate],
                |r| r.get(0),
            )
            .db();
    };
    tx.execute(
        "DELETE FROM invitations WHERE account = ? AND uid = ? AND organizer = ? AND id <> ?",
        params![account.0, uid, organizer, row.id],
    )
    .db()?;
    tx.execute(
        "UPDATE invitations SET organizer = ?, ics = ?, delegate = ?, sequence = NULL,
             stamp = NULL, removed_at = NULL
         WHERE id = ?",
        params![organizer, ics, delegate, row.id],
    )
    .db()?;
    Ok(row.id)
}

/// Makes the copy a tombstone at `version`.
fn bury(
    tx: &Transaction<'_>,
    account: AccountId,
    row: Option<&Row>,
    incoming: &Object,
    organizer: &str,
    version: Version,
    now_ms: i64,
) -> Result<i64> {
    let sequence = i64::from(version.sequence);
    match row {
        Some(row) => {
            tx.execute(
                "UPDATE invitations SET ics = NULL, sequence = ?, stamp = ?, removed_at = ?
                 WHERE id = ?",
                params![sequence, version.stamp, now_ms, row.id],
            )
            .db()?;
            Ok(row.id)
        }
        None => tx
            .query_row(
                "INSERT INTO invitations (account, uid, organizer, sequence, stamp, removed_at)
                 VALUES (?, ?, ?, ?, ?, ?) RETURNING id",
                params![
                    account.0,
                    incoming.uid,
                    organizer,
                    sequence,
                    version.stamp,
                    now_ms
                ],
                |r| r.get(0),
            )
            .db(),
    }
}

fn method_name(method: Method) -> &'static str {
    match method {
        Method::Request => "REQUEST",
        Method::Reply => "REPLY",
        Method::Cancel => "CANCEL",
    }
}

fn method_of(name: &str) -> Result<Method> {
    match name {
        "REQUEST" => Ok(Method::Request),
        "REPLY" => Ok(Method::Reply),
        "CANCEL" => Ok(Method::Cancel),
        _ => Err(Error::Storage(format!("queue file: no method {name}"))),
    }
}

fn partstat_name(answer: PartStat) -> &'static str {
    match answer {
        PartStat::NeedsAction => "needs-action",
        PartStat::Accepted => "accepted",
        PartStat::Declined => "declined",
        PartStat::Tentative => "tentative",
        PartStat::Delegated => "delegated",
    }
}

fn partstat_of(name: &str) -> Option<PartStat> {
    Some(match name {
        "needs-action" => PartStat::NeedsAction,
        "accepted" => PartStat::Accepted,
        "declined" => PartStat::Declined,
        "tentative" => PartStat::Tentative,
        "delegated" => PartStat::Delegated,
        _ => return None,
    })
}

#[cfg(test)]
mod tests;
