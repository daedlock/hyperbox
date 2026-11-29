//! Invitations from mail (iMIP in, RFC 6047; P-19, HB-199). The `text/calendar` part of each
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
//! The account's receiving server (HB-199 review 1): only the topmost Authentication-Results
//! header whose authserv-id is exactly the server's counts (`hyperbox_mime::Authentication`).
//! The id comes only from the provider profile, when the provider documents it (HB-199
//! re-review 1: an id learned from the mails, which senders write, can be taught by a burst
//! of mails). Without it the engine fails closed: the From address names the sender of the
//! copy for the reader (`Invitation::verified` is false), and no mail changes the account's
//! calendar; the person acts on the invitation.
//!
//! The account's calendar (contract v16d): a REPLY from the vouched attendee it names, and a
//! CANCEL from a vouched sender, for an event that one of the account's calendars holds with
//! its iCalendar text (CalDAV), queue a [`Change::Itip`] there, before the mail is recorded,
//! once per mail. The drain applies it only on a server without scheduling (`received.rs`).
//!
//! The answer ([`Engine::answer_invitation`](crate::Engine::answer_invitation)) picks its path:
//! an event that Hyperbox wrote to a calendar on an earlier Yes takes the copy with the new
//! PARTSTAT there (No removes it); an event that a calendar holds otherwise is answered there
//! (`Change::Answer`); else Yes and Maybe write the copy to the account's primary writable
//! calendar. Except on the `Change::Answer` path, the iMIP REPLY goes through the Outbox, once
//! per request (the mark of `imip_sent`, HB-198).

use std::time::{SystemTime, UNIX_EPOCH};

use hyperbox_core::contract::calendar::{
    Change, EventAction, GuestStatus, ItemKind, ItipMethod, LocalChange, Rsvp, Scope,
};
use hyperbox_core::contract::model::AccountId;
use hyperbox_core::contract::store::{ObjectCopy, Store};
use hyperbox_core::contract::{Error, Result};
use hyperbox_ical::itip::{self, Holder, Ignored, Method, Receipt, Received, Target, Version};
use hyperbox_ical::{Object, PartStat};
use rusqlite::{OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};

use crate::OutboxId;
use crate::db::State;
use crate::queue::{Db, IMIP_MARK_DAYS, NewOutbox, Queue, insert_outbox, json, parse};

/// Version 9 of the queue file (HB-199).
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

/// Version 11 of the queue file (HB-266): the card's event when no copy is left, and the held
/// answer.
pub(crate) const SCHEMA_11: &str = "
-- The mail's own event as iCalendar text (a CANCEL, a REPLY): the card's title and time.
ALTER TABLE invitation_mails ADD COLUMN event TEXT;
-- The Outbox ids of the account's last answer by mail, as JSON; '[]' when the calendar answered.
-- NULL: Hyperbox never answered.
ALTER TABLE invitations ADD COLUMN replies TEXT;
";

/// How long a removed copy stays a tombstone.
const TOMBSTONE_DAYS: i64 = 90;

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
            Some(id) => (self.auth.vouched(id), true),
            None => (self.auth.from(), false),
        }
    }
}

/// The authserv-id of the account's receiving server, when its provider documents it.
pub(crate) fn trusted_server(
    account: &hyperbox_core::contract::model::Account,
) -> Option<&'static str> {
    hyperbox_providers::by_id(account.profile).authserv_id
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
            for earlier in earlier
                .as_deref()
                .map(parse::<Vec<i64>>)
                .transpose()?
                .unwrap_or_default()
            {
                // Only a REPLY that is still held: one that is sending or sent stays.
                let held = tx
                    .execute(
                        "DELETE FROM outbox WHERE id = ? AND account = ? AND state = 'queued'
                         AND send_at > ?",
                        params![earlier, account.0, now_ms],
                    )
                    .db()?;
                if held == 1 {
                    dropped.push(OutboxId(earlier));
                }
            }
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
        Ok((ids, dropped))
    }

    /// The calendar took the account's answer to its copy `id` (`Change::Answer`): the copy
    /// keeps it, and the held REPLY mails of an earlier answer by mail leave the Outbox, so a
    /// changed answer sends one answer (HB-266 review M1). Returns the dropped Outbox ids.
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
        let mut dropped = Vec::new();
        for earlier in earlier
            .as_deref()
            .map(parse::<Vec<i64>>)
            .transpose()?
            .unwrap_or_default()
        {
            // Only a REPLY that is still held: one that is sending or sent stays.
            let held = tx
                .execute(
                    "DELETE FROM outbox WHERE id = ? AND account = ? AND state = 'queued'
                     AND send_at > ?",
                    params![earlier, account.0, now_ms],
                )
                .db()?;
            if held == 1 {
                dropped.push(OutboxId(earlier));
            }
        }
        tx.execute(
            "UPDATE invitations SET ics = ?, replies = '[]' WHERE id = ? AND account = ?",
            params![text, id, account.0],
        )
        .db()?;
        tx.commit().db()?;
        Ok(dropped)
    }
}

/// The account's answer to its copy.
#[derive(Clone, Copy)]
pub(crate) struct Answering<'a> {
    /// The account's address.
    pub own: &'a str,
    pub answer: PartStat,
    /// Stable across retries: a replay queues no second REPLY.
    pub request: &'a str,
    pub now_ms: i64,
    /// The remote id of the calendar that the answer writes the copy to (a Yes or a Maybe).
    pub calendar: Option<&'a str>,
    /// How long the REPLY waits in the Outbox (the undo-send time): a changed answer in that
    /// time replaces it.
    pub hold_ms: i64,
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
/// write it asks of the account's calendar ([`calendar_action`]): a cut between the two
/// queues nothing twice (the request is the mail's), and the mail is recorded only after.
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
    let invitation = &mail.invitation;
    if s.queue.invitation_seen(account, &mail.key)? {
        return Ok(false);
    }
    let action = match mail.sender(trusted) {
        (Some(sender), true) => {
            calendar_action(s.store.as_ref(), account, own, mail, invitation, sender)
        }
        _ => None,
    };
    if let Some((calendar, action)) = &action {
        (s.store).queue_calendar_action(*calendar, action, LocalChange::Save(&[]))?;
    }
    s.queue
        .take_invitation(account, own, mail, trusted, now_ms)?;
    Ok(action.is_some())
}

/// The write that a received REPLY (from the vouched attendee it names) or CANCEL (from a
/// vouched sender; the drain checks it is the organizer) asks of the account's calendar that
/// holds its event with iCalendar text (CalDAV). A REQUEST is written only when the person
/// answers it.
fn calendar_action(
    store: &dyn Store,
    account: AccountId,
    own: &str,
    mail: &Mail,
    invitation: &hyperbox_mime::Invitation,
    sender: &str,
) -> Option<(i64, EventAction)> {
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
    let held = holder(store, account, &object.uid).filter(|h| h.text)?;
    let action = EventAction {
        request: format!("imip-in:{}:{}", account.0, mail.key),
        calendar: held.remote,
        uid: object.uid.clone(),
        etag: held.revision,
        series: None,
        scope: Scope::All,
        change: Change::Itip {
            method,
            ics: String::from_utf8_lossy(&invitation.ics).into_owned(),
            sender: sender.to_owned(),
        },
    };
    Some((held.calendar, action))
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

/// What one answer queued (`answer`).
pub(crate) struct Answered {
    /// The REPLY mails it queued.
    pub queued: Vec<OutboxId>,
    /// The held REPLY mails of an earlier answer that it took out of the Outbox.
    pub dropped: Vec<OutboxId>,
    /// It queued a calendar change.
    pub calendar: bool,
}

/// The account's answer `answer` to its copy `id` (`Engine::answer_invitation`), on the path
/// the module text names; a REPLY mail waits `hold_ms` in the Outbox. Each store is written
/// once per `request`: a replay adds nothing.
pub(crate) fn answer(
    s: &mut State,
    account: AccountId,
    id: i64,
    answer: Rsvp,
    request: &str,
    now_ms: i64,
    hold_ms: i64,
) -> Result<Answered> {
    let partstat = partstat(answer)?;
    let own = crate::local::account(s.store.as_ref(), account)?.address;
    let held = s.queue.invitation_copy(account, id)?;
    let mut object = (held.object)
        .ok_or_else(|| Error::Rejected("The organizer cancelled this event.".into()))?;
    if !itip::set_own_answer(&mut object, &own, partstat) {
        return Err(Error::Rejected("You are not a guest of this event.".into()));
    }
    let calendars = s.store.account_calendars(account)?;
    let written = (held.calendar.as_deref())
        .and_then(|remote| calendars.iter().find(|(_, i)| i.remote_id == remote));
    let target = match written {
        Some(target) => Some(target),
        None => {
            // An event of another organizer with the same UID (HB-199 review 1, H2) is never
            // answered and never written over: the answer goes by mail only.
            let holding = holder(s.store.as_ref(), account, &held.uid);
            let other = holding
                .as_ref()
                .is_some_and(|h| h.organizer.as_deref() != Some(held.organizer.as_str()));
            if let Some(holder) = holding.filter(|_| !other) {
                let action = EventAction {
                    request: request.to_owned(),
                    calendar: holder.remote,
                    uid: holder.item.clone(),
                    etag: holder.revision,
                    series: holder.series.then(|| holder.item.clone()),
                    scope: Scope::All,
                    change: Change::Answer(answer),
                };
                let local = LocalChange::Series {
                    uid: &holder.item,
                    series: action.series.as_deref(),
                    following: None,
                    answer: Some(answer),
                };
                s.store
                    .queue_calendar_action(holder.calendar, &action, local)?;
                let dropped = s.queue.invitation_answered(account, id, &object, now_ms)?;
                return Ok(Answered {
                    queued: Vec::new(),
                    dropped,
                    calendar: true,
                });
            }
            let writable = || calendars.iter().filter(|(_, i)| i.writable);
            let primary = writable()
                .find(|(_, i)| i.primary)
                .or_else(|| writable().next());
            primary.filter(|_| partstat != PartStat::Declined && !other)
        }
    };
    if let Some((calendar, info)) = target {
        let stamp = itip::version_of(&object, now_ms).stamp.unwrap_or(now_ms);
        let request_target = Target {
            method: Method::Request,
            object: object.clone(),
        };
        let ics = itip::message(&request_target, stamp).ok_or_else(|| {
            Error::Rejected("Hyperbox cannot write an answer to this invitation.".into())
        })?;
        let stored = s
            .store
            .calendar_object(*calendar, &held.uid, ObjectCopy::Local)?;
        let action = EventAction {
            request: request.to_owned(),
            calendar: info.remote_id.clone(),
            uid: held.uid.clone(),
            etag: stored.and_then(|(o, _)| o.revision).unwrap_or_default(),
            series: None,
            scope: Scope::All,
            change: Change::Itip {
                method: ItipMethod::Request,
                ics,
                sender: held.organizer.clone(),
            },
        };
        (s.store).queue_calendar_action(*calendar, &action, LocalChange::Save(&[]))?;
    }
    let build = |copy: &Object| {
        let reply = reply(copy, &own, partstat, now_ms);
        let mails = crate::calendar::imip::mails(reply.as_slice(), &own, now_ms);
        Ok(crate::calendar::imip::outbox(account, &own, mails, now_ms))
    };
    let answering = Answering {
        own: &own,
        answer: partstat,
        request,
        now_ms,
        calendar: target.map(|(_, info)| info.remote_id.as_str()),
        hold_ms,
    };
    let (queued, dropped) = s.queue.answer_invitation(account, id, &answering, build)?;
    Ok(Answered {
        queued,
        dropped,
        calendar: target.is_some(),
    })
}

/// The account's own event `uid` as one of its calendars keeps it with iCalendar text: the
/// event that a guest's REPLY answers, with every guest's answer.
pub(crate) fn own_event(store: &dyn Store, account: AccountId, uid: &str) -> Option<Object> {
    let held = holder(store, account, uid)?;
    let (object, _) = store
        .calendar_object(held.calendar, uid, ObjectCopy::Local)
        .ok()??;
    object.raw.as_deref().and_then(copy)
}

/// The REPLY of `own` with `answer` to the copy `object` as a mail target.
pub(crate) fn reply(object: &Object, own: &str, answer: PartStat, now_ms: i64) -> Option<Target> {
    let text = itip::reply(object, None, own, answer, now_ms)?;
    let mut message = itip::read(text.as_bytes(), FLOATING).ok()?;
    (!message.objects.is_empty()).then(|| Target {
        method: Method::Reply,
        object: message.objects.remove(0),
    })
}

pub(crate) fn partstat(answer: Rsvp) -> Result<PartStat> {
    match answer {
        Rsvp::Yes => Ok(PartStat::Accepted),
        Rsvp::Maybe => Ok(PartStat::Tentative),
        Rsvp::No => Ok(PartStat::Declined),
        Rsvp::Unanswered => Err(Error::Invalid("Choose an answer.".into())),
    }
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
mod tests {
    use super::*;
    use hyperbox_core::contract::calendar::NextAction;

    const A: AccountId = AccountId(1);
    const OWN: &str = "omar@example.org";
    /// 22 November 2026, 16:00 UTC: after every fixture's DTSTAMP.
    const NOW: i64 = 1_795_363_200_000;
    const DAY: i64 = 86_400_000;

    const GOOGLE: &[u8] = include_bytes!("../tests/fixtures/imip/google-request.eml");
    const GOOGLE_CANCEL: &[u8] = include_bytes!("../tests/fixtures/imip/google-cancel.eml");
    const OUTLOOK: &[u8] = include_bytes!("../tests/fixtures/imip/outlook-request.eml");
    const OUTLOOK_REPLY: &[u8] = include_bytes!("../tests/fixtures/imip/outlook-reply.eml");
    const FASTMAIL: &[u8] = include_bytes!("../tests/fixtures/imip/fastmail-request.eml");
    const APPLE: &[u8] = include_bytes!("../tests/fixtures/imip/apple-request.eml");
    const APPLE_CANCEL: &[u8] = include_bytes!("../tests/fixtures/imip/apple-cancel.eml");

    fn open() -> (tempfile::TempDir, Queue) {
        let dir = tempfile::tempdir().unwrap();
        let queue = Queue::open(&dir.path().join("queue")).unwrap();
        (dir, queue)
    }

    fn mail(raw: &[u8]) -> Mail {
        let (meta, _) = hyperbox_mime::parse(raw, A, "r1", None).unwrap();
        Mail::of(raw, meta.message_id.as_deref(), &meta.from.email, "r1").unwrap()
    }

    /// The receiving servers of the fixtures and of [`crafted`]. Outlook's results name none.
    const SERVERS: [&str; 4] = [
        "mx.google.com",
        "mx4.messagingengine.com",
        "dmarc.icloud.com",
        "mx.example.org",
    ];

    /// The receiving server of the account that got `raw`: the id of its topmost
    /// Authentication-Results header, else a server that vouches for the sender.
    fn server(raw: &[u8], mail: &Mail) -> Option<&'static str> {
        let text = String::from_utf8_lossy(raw);
        let top = (text.lines()).find_map(|l| l.strip_prefix("Authentication-Results:"));
        let named = |id: &&str| top.is_some_and(|t| t.trim_start().starts_with(&format!("{id};")));
        (SERVERS.into_iter()).find(|id| named(id) || mail.auth.vouched(id).is_some())
    }

    /// What `raw` did, read back as the reader reads it.
    fn take(queue: &mut Queue, raw: &[u8], now: i64) -> Invitation {
        let mail = mail(raw);
        let trusted = server(raw, &mail);
        assert!(queue.take_invitation(A, OWN, &mail, trusted, now).unwrap());
        queue.invitation(A, &mail.key).unwrap().unwrap()
    }

    /// The same mail under a new Message-ID: a replay, or a copy the organizer sent again.
    fn again(raw: &[u8], id: &str) -> Vec<u8> {
        let text = String::from_utf8_lossy(raw);
        let lines: Vec<String> = (text.split("\r\n"))
            .map(
                |l| match l.to_ascii_lowercase().starts_with("message-id:") {
                    true => format!("Message-ID: <{id}@example.com>"),
                    false => l.to_owned(),
                },
            )
            .collect();
        lines.join("\r\n").into_bytes()
    }

    /// A single-part iMIP mail from `from`; `vouched`: the receiving server says DMARC pass.
    fn crafted(from: &str, vouched: bool, id: &str, method: &str, event: &str) -> Vec<u8> {
        let domain = from.rsplit_once('@').unwrap().1;
        let result = if vouched { "pass" } else { "fail" };
        format!(
            "Authentication-Results: mx.example.org; dmarc={result} header.from={domain}\r\n\
             From: {from}\r\nTo: {OWN}\r\nSubject: Plan\r\nMessage-ID: <{id}@example.com>\r\n\
             MIME-Version: 1.0\r\nContent-Type: text/calendar; method={method}\r\n\r\n\
             BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Example//EN\r\nMETHOD:{method}\r\n\
             BEGIN:VEVENT\r\nUID:plan@example.com\r\nDTSTART:20261210T090000Z\r\n\
             DTEND:20261210T100000Z\r\nSUMMARY:Plan\r\n{event}END:VEVENT\r\nEND:VCALENDAR\r\n"
        )
        .into_bytes()
    }

    fn event(sequence: u32, organizer: &str, attendees: &[&str]) -> String {
        let mut text = format!(
            "DTSTAMP:2026112{}T000000Z\r\nSEQUENCE:{sequence}\r\nORGANIZER{organizer}\r\n",
            sequence.min(9)
        );
        for who in attendees {
            text.push_str(&format!("ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:{who}\r\n"));
        }
        text
    }

    fn own_answer(invitation: &Invitation) -> PartStat {
        let copy = invitation.copy.as_ref().unwrap();
        let events = copy.master.iter().chain(&copy.overrides);
        let mine = events
            .flat_map(|e| &e.attendees)
            .find(|a| a.person.email == OWN);
        mine.unwrap().status
    }

    /// While the receiving server is unknown, the From address names the sender of the copy
    /// for the reader, and the invitation says it is not verified.
    #[test]
    fn an_unknown_server_shows_the_invitation_unverified() {
        let (_dir, mut queue) = open();
        let google = mail(GOOGLE);
        assert!(queue.take_invitation(A, OWN, &google, None, NOW).unwrap());
        let taken = queue.invitation(A, &google.key).unwrap().unwrap();
        assert_eq!(taken.outcome, Outcome::Taken);
        assert!(!taken.verified);
        assert!(taken.id.is_some());
        let apple = mail(APPLE);
        assert!((queue.take_invitation(A, OWN, &apple, Some("dmarc.icloud.com"), NOW)).unwrap());
        assert!(queue.invitation(A, &apple.key).unwrap().unwrap().verified);
    }

    #[test]
    fn each_provider_invitation_becomes_a_copy() {
        let (_dir, mut queue) = open();
        for (raw, title) in [
            (GOOGLE, "Design review"),
            (OUTLOOK, "Budget sync"),
            (FASTMAIL, "Team standup"),
            (APPLE, "Lunch"),
        ] {
            let taken = take(&mut queue, raw, NOW);
            assert_eq!(taken.outcome, Outcome::Taken, "{title}");
            assert_eq!(taken.method, Method::Request);
            let copy = taken.copy.as_ref().unwrap();
            assert_eq!(copy.master.as_ref().unwrap().title, title);
            assert_eq!(own_answer(&taken), PartStat::NeedsAction);
            assert!(taken.id.is_some());
            assert!(!taken.organizer_changed);
            assert_eq!(taken.sent_by, None);
        }
        // The organizer's alarm never comes in.
        let google = queue.invitation(A, &mail(GOOGLE).key).unwrap().unwrap();
        let text = google.copy.unwrap().to_ics().unwrap();
        assert!(!text.contains("VALARM"), "{text}");
    }

    #[test]
    fn a_mail_is_taken_once_and_the_accounts_own_mail_never() {
        let (_dir, mut queue) = open();
        let google = mail(GOOGLE);
        let trusted = server(GOOGLE, &google);
        assert!(
            queue
                .take_invitation(A, OWN, &google, trusted, NOW)
                .unwrap()
        );
        assert!(
            !queue
                .take_invitation(A, OWN, &google, trusted, NOW)
                .unwrap()
        );
        let mine = crafted(
            OWN,
            true,
            "own",
            "REQUEST",
            &event(0, ":mailto:omar@example.org", &["lina@example.com"]),
        );
        let mine = mail(&mine);
        assert!(!queue.take_invitation(A, OWN, &mine, trusted, NOW).unwrap());
        assert_eq!(queue.invitation(A, &mine.key).unwrap(), None);
    }

    /// A replayed or late REQUEST after the CANCEL is older, not a first REQUEST. The
    /// tombstone goes after 90 days.
    #[test]
    fn a_replayed_request_after_a_cancel_is_older() {
        let (_dir, mut queue) = open();
        let first = take(&mut queue, APPLE, NOW);
        let cancelled = take(&mut queue, APPLE_CANCEL, NOW);
        assert_eq!(cancelled.outcome, Outcome::Cancelled);
        assert_eq!(cancelled.copy, None);
        assert_eq!(cancelled.id, first.id);
        let replay = take(&mut queue, &again(APPLE, "replay"), NOW);
        assert_eq!(replay.outcome, Outcome::Older);
        assert_eq!(replay.copy, None);
        let late = take(&mut queue, &again(APPLE, "late"), NOW + 91 * DAY);
        assert_eq!(late.outcome, Outcome::Taken);
    }

    /// A full sync reads the newest mail first: the CANCEL comes before its REQUEST.
    #[test]
    fn a_cancel_read_before_its_request_keeps_the_request_out() {
        let (_dir, mut queue) = open();
        let cancelled = take(&mut queue, GOOGLE_CANCEL, NOW);
        assert_eq!(cancelled.outcome, Outcome::Cancelled);
        let request = take(&mut queue, GOOGLE, NOW);
        assert_eq!(request.outcome, Outcome::Older);
        assert_eq!(request.copy, None);
    }

    #[test]
    fn a_sender_the_server_does_not_vouch_for_changes_nothing() {
        let (_dir, mut queue) = open();
        let lina = ":mailto:lina@example.com";
        let unvouched = crafted(
            "lina@example.com",
            false,
            "u1",
            "REQUEST",
            &event(0, lina, &[OWN]),
        );
        let taken = take(&mut queue, &unvouched, NOW);
        assert_eq!(taken.outcome, Outcome::NotVouched);
        assert_eq!((taken.id, taken.copy), (None, None));
        // The ORGANIZER text names Lina, but the server vouches for Mallory.
        let claimed = crafted(
            "mallory@evil.example",
            true,
            "u2",
            "REQUEST",
            &event(0, lina, &[OWN]),
        );
        assert_eq!(take(&mut queue, &claimed, NOW).outcome, Outcome::NotVouched);
    }

    /// A stranger's REQUEST with the UID of the real organizer's event gets its own row, and
    /// a stranger cannot change or cancel the real one.
    #[test]
    fn a_stranger_with_the_same_uid_never_touches_the_real_event() {
        let (_dir, mut queue) = open();
        let lina = ":mailto:lina@example.com";
        let real = take(
            &mut queue,
            &crafted(
                "lina@example.com",
                true,
                "r1",
                "REQUEST",
                &event(1, lina, &[OWN]),
            ),
            NOW,
        );
        assert_eq!(real.outcome, Outcome::Taken);
        let mallory = ":mailto:mallory@evil.example";
        let own_row = take(
            &mut queue,
            &crafted(
                "mallory@evil.example",
                true,
                "s1",
                "REQUEST",
                &event(5, mallory, &[OWN]),
            ),
            NOW,
        );
        assert_eq!(own_row.outcome, Outcome::Taken);
        assert_ne!(own_row.id, real.id);
        let cancel = crafted(
            "mallory@evil.example",
            true,
            "s2",
            "CANCEL",
            &event(9, lina, &[OWN]),
        );
        assert_eq!(take(&mut queue, &cancel, NOW).outcome, Outcome::NotVouched);
        let still = queue
            .invitation(
                A,
                &mail(&crafted("lina@example.com", true, "r1", "REQUEST", "")).key,
            )
            .unwrap()
            .unwrap();
        assert_eq!(still.copy.unwrap().master.unwrap().sequence, 1);
    }

    /// RFC 5546 6.1.3: the organizer names a new one. The copy moves to the new organizer's
    /// key, and that organizer's later messages find it.
    #[test]
    fn a_new_organizer_takes_the_copy_and_the_reader_is_told() {
        let (_dir, mut queue) = open();
        let lina = ":mailto:lina@example.com";
        let dalia = ":mailto:dalia@example.net";
        let first = take(
            &mut queue,
            &crafted(
                "lina@example.com",
                true,
                "o1",
                "REQUEST",
                &event(0, lina, &[OWN]),
            ),
            NOW,
        );
        let moved = take(
            &mut queue,
            &crafted(
                "lina@example.com",
                true,
                "o2",
                "REQUEST",
                &event(1, dalia, &[OWN]),
            ),
            NOW,
        );
        assert_eq!(moved.outcome, Outcome::Taken);
        assert!(moved.organizer_changed);
        assert_eq!(moved.id, first.id);
        let next = take(
            &mut queue,
            &crafted(
                "dalia@example.net",
                true,
                "o3",
                "REQUEST",
                &event(2, dalia, &[OWN]),
            ),
            NOW,
        );
        assert_eq!(next.outcome, Outcome::Taken);
        assert_eq!(next.id, first.id);
        assert!(!next.organizer_changed);
        let old = take(
            &mut queue,
            &crafted(
                "lina@example.com",
                true,
                "o4",
                "CANCEL",
                &event(3, lina, &[OWN]),
            ),
            NOW,
        );
        assert_eq!(old.outcome, Outcome::NotVouched);
    }

    /// Only the delegate of the first accepted message may send for the organizer: a SENT-BY
    /// that the organizer's later message names adds no trust.
    #[test]
    fn only_the_delegate_of_the_first_message_is_trusted() {
        let (_dir, mut queue) = open();
        let by = |who: &str| format!(";SENT-BY=\"mailto:{who}\":mailto:lina@example.com");
        let first = take(
            &mut queue,
            &crafted(
                "pa@example.com",
                true,
                "d1",
                "REQUEST",
                &event(0, &by("pa@example.com"), &[OWN]),
            ),
            NOW,
        );
        assert_eq!(first.outcome, Outcome::Taken);
        assert_eq!(first.sent_by.as_deref(), Some("pa@example.com"));
        let named = take(
            &mut queue,
            &crafted(
                "lina@example.com",
                true,
                "d2",
                "REQUEST",
                &event(1, &by("eve@example.com"), &[OWN]),
            ),
            NOW,
        );
        assert_eq!(named.outcome, Outcome::Taken);
        assert_eq!(named.sent_by, None);
        let eve = take(
            &mut queue,
            &crafted(
                "eve@example.com",
                true,
                "d3",
                "REQUEST",
                &event(2, &by("eve@example.com"), &[OWN]),
            ),
            NOW,
        );
        assert_eq!(eve.outcome, Outcome::NotVouched);
        let pa = take(
            &mut queue,
            &crafted(
                "pa@example.com",
                true,
                "d4",
                "REQUEST",
                &event(3, &by("pa@example.com"), &[OWN]),
            ),
            NOW,
        );
        assert_eq!(pa.outcome, Outcome::Taken);
        assert_eq!(pa.sent_by.as_deref(), Some("pa@example.com"));
        // A copy that the organizer brought itself trusts no delegate it named.
        let (_dir, mut queue) = open();
        take(
            &mut queue,
            &crafted(
                "lina@example.com",
                true,
                "e1",
                "REQUEST",
                &event(0, &by("pa@example.com"), &[OWN]),
            ),
            NOW,
        );
        let pa = take(
            &mut queue,
            &crafted(
                "pa@example.com",
                true,
                "e2",
                "REQUEST",
                &event(1, &by("pa@example.com"), &[OWN]),
            ),
            NOW,
        );
        assert_eq!(pa.outcome, Outcome::NotVouched);
    }

    /// The organizer removed the account: for it, the REQUEST is a cancellation, and a replay
    /// of the old REQUEST is older.
    #[test]
    fn an_update_without_the_account_cancels_it_for_the_account() {
        let (_dir, mut queue) = open();
        let lina = ":mailto:lina@example.com";
        take(
            &mut queue,
            &crafted(
                "lina@example.com",
                true,
                "x1",
                "REQUEST",
                &event(0, lina, &[OWN, "kim@example.com"]),
            ),
            NOW,
        );
        let removed = take(
            &mut queue,
            &crafted(
                "lina@example.com",
                true,
                "x2",
                "REQUEST",
                &event(1, lina, &["kim@example.com"]),
            ),
            NOW,
        );
        assert_eq!(removed.outcome, Outcome::Cancelled);
        assert_eq!(removed.copy, None);
        let replay = take(
            &mut queue,
            &crafted(
                "lina@example.com",
                true,
                "x3",
                "REQUEST",
                &event(0, lina, &[OWN, "kim@example.com"]),
            ),
            NOW,
        );
        assert_eq!(replay.outcome, Outcome::Older);
        let stranger = take(
            &mut queue,
            &crafted(
                "lina@example.com",
                true,
                "x4",
                "REQUEST",
                &event(0, ":mailto:lina@example.com", &["kim@example.com"]),
            ),
            NOW,
        );
        assert_eq!(stranger.outcome, Outcome::Older);
        let (_dir, mut queue) = open();
        let other = take(
            &mut queue,
            &crafted(
                "lina@example.com",
                true,
                "y1",
                "REQUEST",
                &event(0, lina, &["kim@example.com"]),
            ),
            NOW,
        );
        assert_eq!((other.outcome, other.id), (Outcome::NotInvited, None));
    }

    #[test]
    fn a_reply_is_recorded_with_its_answer() {
        let (_dir, mut queue) = open();
        let reply = take(&mut queue, OUTLOOK_REPLY, NOW);
        assert_eq!(reply.method, Method::Reply);
        assert_eq!(reply.outcome, Outcome::Answer);
        assert_eq!(
            reply.answers,
            [("dalia@example.net".to_owned(), PartStat::Accepted)]
        );
        assert_eq!((reply.id, reply.copy), (None, None));
        let event = "DTSTAMP:20261120T000000Z\r\nORGANIZER:mailto:omar@example.org\r\n\
                     ATTENDEE;PARTSTAT=DECLINED:mailto:dalia@example.net\r\n";
        let forged = crafted("mallory@evil.example", true, "f1", "REPLY", event);
        assert_eq!(take(&mut queue, &forged, NOW).outcome, Outcome::NotVouched);
    }

    #[test]
    fn a_part_method_that_is_not_the_objects_is_unusable() {
        let (_dir, mut queue) = open();
        let text = String::from_utf8_lossy(OUTLOOK).replace(
            "text/calendar; charset=\"utf-8\"; method=REQUEST",
            "text/calendar; charset=\"utf-8\"; method=CANCEL",
        );
        assert_eq!(
            take(&mut queue, text.as_bytes(), NOW).outcome,
            Outcome::Unusable
        );
    }

    /// A store whose primary calendar holds Boss's event `plan@example.com` as Google keeps
    /// it: no iCalendar text, the organizer is a guest of the item.
    fn google_calendar() -> Box<dyn Store> {
        use hyperbox_core::contract::calendar::{
            CalendarInfo, CalendarItem, CalendarRange, CalendarUpdate, Coverage, Details, Event,
            Guest, ItemKey, ObjectInfo, When,
        };
        let mut store = hyperbox_store::SqliteStore::in_memory().unwrap();
        let account = (store.add_account(&hyperbox_conformance::engine::gmail_account())).unwrap();
        assert_eq!(account, A);
        let range = CalendarRange {
            start_ms: NOW,
            end_ms: NOW + 30 * DAY,
            start_date: "2026-11-22".into(),
            end_date: "2026-12-22".into(),
        };
        let sync = store.begin_calendar_sync(A, range).unwrap();
        let info = CalendarInfo {
            remote_id: "primary".into(),
            primary: true,
            writable: true,
            ..Default::default()
        };
        let guest = |email: &str, status, is_self| Guest {
            email: email.into(),
            name: String::new(),
            status,
            is_self,
        };
        let mut update = CalendarUpdate::new(info, 1);
        update.coverage = Some(Coverage::Window);
        update.items = vec![CalendarItem {
            key: ItemKey {
                uid: "plan@example.com".into(),
                recurrence_id: None,
            },
            kind: ItemKind::Single,
            instance: Some("g-plan".into()),
            event: Event {
                title: "Plan".into(),
                when: When::Timed {
                    start: NOW + 18 * DAY,
                    end: NOW + 18 * DAY + 3_600_000,
                    timezone: "UTC".into(),
                },
                details: Details {
                    guests: vec![
                        guest("Boss@Example.com", GuestStatus::Organizer, false),
                        guest(OWN, GuestStatus::Unanswered, true),
                    ],
                    ..Default::default()
                },
            },
        }];
        update.objects = vec![ObjectInfo {
            uid: "plan@example.com".into(),
            revision: None,
            handle: "g-plan".into(),
            raw: None,
        }];
        assert!(store.apply_calendar_sync(&sync, &[update]).unwrap());
        Box::new(store)
    }

    /// HB-199 re-review 1, H2b: on Google and Graph the organizer comes from the items. A
    /// stranger's REQUEST that reuses the UID of Boss's event, answered No, never answers
    /// Boss's event: the REPLY goes to the stranger by mail. Boss's own REQUEST is answered on
    /// the calendar (`Change::Answer`).
    #[test]
    fn a_strangers_reused_uid_never_answers_a_google_event() {
        let (_dir, mut queue) = open();
        let mallory = ":mailto:mallory@evil.example";
        let from_mallory = crafted(
            "mallory@evil.example",
            true,
            "x1",
            "REQUEST",
            &event(0, mallory, &[OWN]),
        );
        let stranger = take(&mut queue, &from_mallory, NOW).id.unwrap();
        let from_boss = crafted(
            "boss@example.com",
            true,
            "b1",
            "REQUEST",
            &event(0, ":mailto:boss@example.com", &[OWN]),
        );
        let boss = take(&mut queue, &from_boss, NOW).id.unwrap();
        let mut s = State {
            store: google_calendar(),
            queue,
        };
        let a = answer(&mut s, A, stranger, Rsvp::No, "answer-1", NOW, 0).unwrap();
        assert_eq!((a.queued.len(), a.calendar), (1, false));
        assert!(matches!(
            s.store.next_calendar_action(A, NOW).unwrap(),
            NextAction::Idle
        ));
        let claimed = s.queue.claim_due(A, NOW).unwrap().unwrap();
        assert_eq!(claimed.draft.to.len(), 1);
        assert_eq!(claimed.draft.to[0].email, "mallory@evil.example");
        let a = answer(&mut s, A, boss, Rsvp::Yes, "answer-2", NOW, 0).unwrap();
        assert_eq!((a.queued.len(), a.calendar), (0, true));
        let NextAction::Due(action) = s.store.next_calendar_action(A, NOW).unwrap() else {
            panic!("Boss's event takes the answer");
        };
        assert!(matches!(action.action.change, Change::Answer(Rsvp::Yes)));
    }

    /// The answer by mail: one REPLY to the organizer per request, and the copy keeps the
    /// answer. A cancelled copy takes no answer.
    #[test]
    fn an_answer_queues_one_reply_and_the_copy_keeps_it() {
        let (_dir, mut queue) = open();
        let id = take(&mut queue, GOOGLE, NOW).id.unwrap();
        let build = |object: &Object| {
            let reply = reply(object, OWN, PartStat::Accepted, NOW);
            let mails = crate::calendar::imip::mails(reply.as_slice(), OWN, NOW);
            Ok(crate::calendar::imip::outbox(A, OWN, mails, NOW))
        };
        let answering = |answer, request| Answering {
            own: OWN,
            answer,
            request,
            now_ms: NOW,
            calendar: None,
            hold_ms: 0,
        };
        let yes = answering(PartStat::Accepted, "answer-1");
        let (ids, _) = queue.answer_invitation(A, id, &yes, build).unwrap();
        assert_eq!(ids.len(), 1);
        let (again, _) = queue.answer_invitation(A, id, &yes, build).unwrap();
        assert!(again.is_empty());
        assert_eq!(queue.outbox().unwrap().len(), 1);
        let claimed = queue.claim_due(A, NOW).unwrap().unwrap();
        let draft = &claimed.draft;
        assert_eq!(draft.to[0].email, "lina@example.com");
        assert_eq!(draft.subject, "Accepted: Design review");
        let ics = String::from_utf8_lossy(&draft.attachments[0].data).into_owned();
        assert!(ics.contains("METHOD:REPLY"), "{ics}");
        assert!(ics.contains("PARTSTAT=ACCEPTED"), "{ics}");
        assert!(
            !ics.contains("lina@example.com;") && ics.matches("ATTENDEE").count() == 1,
            "{ics}"
        );
        let taken = queue.invitation(A, &mail(GOOGLE).key).unwrap().unwrap();
        assert_eq!(own_answer(&taken), PartStat::Accepted);
        take(&mut queue, GOOGLE_CANCEL, NOW);
        let no = answering(PartStat::Declined, "answer-2");
        let cancelled = queue.answer_invitation(A, id, &no, build);
        assert!(
            matches!(cancelled, Err(Error::Rejected(_))),
            "{cancelled:?}"
        );
        assert_eq!(queue.outbox().unwrap().len(), 1);
    }

    /// HB-266: a CANCEL and a REPLY leave no copy, but the card still names the event: the
    /// mail's own title, time and UID.
    #[test]
    fn a_cancel_and_a_reply_give_the_card_their_event() {
        let (_dir, mut queue) = open();
        let cancelled = take(&mut queue, GOOGLE_CANCEL, NOW);
        assert_eq!(
            (cancelled.outcome, cancelled.copy.is_none()),
            (Outcome::Cancelled, true)
        );
        let event = cancelled.event.expect("the cancelled event");
        assert_eq!(event.master.as_ref().unwrap().title, "Design review");
        let reply = take(&mut queue, OUTLOOK_REPLY, NOW);
        let answered = reply.event.expect("the answered event");
        assert!(!answered.uid.is_empty());
        let request = take(&mut queue, GOOGLE, NOW + 1);
        assert_eq!(request.event, request.copy);
    }

    /// HB-266: an answer waits the undo-send time in the Outbox. A changed answer in that time
    /// takes the waiting REPLY out, so Yes then No sends one mail; after that time the first
    /// REPLY is on its way and stays.
    #[test]
    fn a_changed_answer_in_the_hold_time_sends_one_mail() {
        let (_dir, mut queue) = open();
        let id = take(&mut queue, GOOGLE, NOW).id.unwrap();
        let answer = |queue: &mut Queue, partstat, request, now| {
            let build = |object: &Object| {
                let reply = reply(object, OWN, partstat, now);
                let mails = crate::calendar::imip::mails(reply.as_slice(), OWN, now);
                Ok(crate::calendar::imip::outbox(A, OWN, mails, now))
            };
            let answering = Answering {
                own: OWN,
                answer: partstat,
                request,
                now_ms: now,
                calendar: None,
                hold_ms: 10_000,
            };
            queue.answer_invitation(A, id, &answering, build).unwrap()
        };
        let (yes, _) = answer(&mut queue, PartStat::Accepted, "a1", NOW);
        assert!(queue.claim_due(A, NOW + 9_999).unwrap().is_none(), "held");
        let (no, dropped) = answer(&mut queue, PartStat::Declined, "a2", NOW + 5_000);
        assert_eq!(dropped, yes);
        let outbox = queue.outbox().unwrap();
        assert_eq!(outbox.len(), 1);
        let taken = queue.invitation(A, &mail(GOOGLE).key).unwrap().unwrap();
        assert_eq!(taken.replies.as_deref(), Some(no.as_slice()));
        let claimed = queue.claim_due(A, NOW + 15_000).unwrap().unwrap();
        assert_eq!(claimed.draft.subject, "Declined: Design review");
        let (_, dropped) = answer(&mut queue, PartStat::Accepted, "a3", NOW + 16_000);
        assert!(dropped.is_empty(), "a REPLY on its way stays");
        assert_eq!(queue.outbox().unwrap().len(), 2);
    }

    /// HB-266 review M1: No goes by mail and waits; in the hold time a calendar takes the
    /// event, and Yes goes through the calendar. The waiting No leaves the Outbox, so only the
    /// calendar's answer goes. A REPLY on its way stays.
    #[test]
    fn an_answer_through_the_calendar_takes_out_a_waiting_mail_answer() {
        let (_dir, mut queue) = open();
        let id = take(&mut queue, GOOGLE, NOW).id.unwrap();
        let answer = |queue: &mut Queue, partstat, request, now| {
            let build = |object: &Object| {
                let reply = reply(object, OWN, partstat, now);
                let mails = crate::calendar::imip::mails(reply.as_slice(), OWN, now);
                Ok(crate::calendar::imip::outbox(A, OWN, mails, now))
            };
            let answering = Answering {
                own: OWN,
                answer: partstat,
                request,
                now_ms: now,
                calendar: None,
                hold_ms: 10_000,
            };
            queue.answer_invitation(A, id, &answering, build).unwrap()
        };
        let (no, _) = answer(&mut queue, PartStat::Declined, "a1", NOW);
        let copy = queue.invitation_copy(A, id).unwrap().object.unwrap();
        let dropped = queue
            .invitation_answered(A, id, &copy, NOW + 5_000)
            .unwrap();
        assert_eq!(dropped, no);
        assert!(queue.outbox().unwrap().is_empty());

        let (no, _) = answer(&mut queue, PartStat::Declined, "a2", NOW + 6_000);
        assert!(queue.claim_due(A, NOW + 17_000).unwrap().is_some());
        let dropped = queue
            .invitation_answered(A, id, &copy, NOW + 18_000)
            .unwrap();
        assert!(dropped.is_empty(), "a REPLY on its way stays");
        assert_eq!(queue.outbox().unwrap().len(), no.len());
    }

    /// Untrusted mail and iCalendar: random changes to every fixture never panic, and text
    /// that looks like SQL is stored as text.
    #[test]
    fn untrusted_invitations_never_panic_and_never_reach_sql() {
        let (_dir, mut queue) = open();
        let lina = ":mailto:lina@example.com";
        let sql = crafted(
            "lina@example.com",
            true,
            "q1",
            "REQUEST",
            &event(0, lina, &[OWN]),
        )
        .into_iter()
        .collect::<Vec<u8>>();
        let sql = String::from_utf8(sql).unwrap().replace(
            "UID:plan@example.com",
            "UID:x'); DROP TABLE invitations; --",
        );
        let taken = take(&mut queue, sql.as_bytes(), NOW);
        assert_eq!(taken.outcome, Outcome::Taken);
        assert_eq!(taken.copy.unwrap().uid, "x'); DROP TABLE invitations; --");
        let mut seed = 0x9e37_79b9_u32;
        let mut n = 0;
        for raw in [
            GOOGLE,
            GOOGLE_CANCEL,
            OUTLOOK,
            OUTLOOK_REPLY,
            FASTMAIL,
            APPLE,
            APPLE_CANCEL,
        ] {
            for round in 0..60 {
                let mut noisy = raw.to_vec();
                for _ in 0..(1 + round % 12) {
                    seed ^= seed << 13;
                    seed ^= seed >> 17;
                    seed ^= seed << 5;
                    let at = seed as usize % noisy.len();
                    let bytes = b"\r\n:;=\"\\ ,ABZ09-";
                    noisy[at] = bytes[(seed >> 8) as usize % bytes.len()];
                }
                n += 1;
                let (meta_id, from) = match hyperbox_mime::parse(&noisy, A, "r", None) {
                    Ok((meta, _)) => (meta.message_id, meta.from.email),
                    Err(_) => continue,
                };
                let id = meta_id.map(|m| format!("{m}-{n}"));
                let Some(mail) = Mail::of(&noisy, id.as_deref(), &from, &format!("r{n}")) else {
                    continue;
                };
                for trusted in [None, Some("mx.example.org")] {
                    queue.take_invitation(A, OWN, &mail, trusted, NOW).unwrap();
                }
            }
        }
    }
}
