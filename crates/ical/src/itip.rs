//! iTIP messages for events (RFC 5546): REQUEST, REPLY and CANCEL, built from an object and
//! read from the text of an invitation (an iMIP mail part, RFC 6047, or a scheduling inbox).
//! A message carries no alarms of the sender. `scope::apply` gives the [`Target`]s of an
//! action, with the SEQUENCE of the change; [`message`] writes each one, and [`receive`]
//! applies a message to the receiver's copy. `stamp` is the DTSTAMP, the time of the
//! message.

use crate::calendar::{Object, ParseError, documents, parse};
use crate::event::{
    Attendee, Cancelled, Event, MAX_SEQUENCE, Mark, OWN_PREFIXES, PartStat, Person, Status,
};
use crate::expand::{next_after, occurs};
use crate::scope::{Action, ObjectEdit, answered, apply, highest, made_override, own_occurrence};
use crate::time::Key;
use calcard::icalendar::{ICalendarMethod, ICalendarProperty, ICalendarValue};
use hyperbox_core::contract::Error;
use hyperbox_core::contract::calendar::{Change, Scope};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Request,
    Reply,
    Cancel,
}

/// One message that an action needs: its method and the events it carries, with the
/// VTIMEZONEs of their object.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub method: Method,
    pub object: Object,
}

/// A message read from its text.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub method: Method,
    pub objects: Vec<Object>,
}

/// One attendee's answer in a REPLY.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub uid: String,
    /// The occurrence answered; `None` for the whole series or a single event.
    pub occurrence: Option<String>,
    pub attendee: Attendee,
    /// A REPLY to an older REQUEST has a lower SEQUENCE than the stored event.
    pub sequence: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItipError {
    /// The text holds no VCALENDAR.
    NotCalendar,
    /// No METHOD, or one that Hyperbox does not handle (PUBLISH, COUNTER…).
    Method(Option<String>),
}

impl std::fmt::Display for ItipError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotCalendar => f.write_str("The invitation is not an iCalendar object."),
            Self::Method(_) => f.write_str("Hyperbox cannot read this kind of invitation."),
        }
    }
}

impl std::error::Error for ItipError {}

impl From<ParseError> for ItipError {
    fn from(_: ParseError) -> Self {
        Self::NotCalendar
    }
}

/// Reads a REQUEST, REPLY or CANCEL. Times are read as [`parse`] reads them.
pub fn read(bytes: &[u8], floating: &str) -> Result<Message, ItipError> {
    let text = String::from_utf8_lossy(bytes);
    let documents = documents(&text);
    if documents.is_empty() {
        return Err(ItipError::NotCalendar);
    }
    let method = documents
        .first()
        .and_then(|document| document.components.first())
        .and_then(|root| {
            root.entries
                .iter()
                .find(|entry| entry.name == ICalendarProperty::Method)
        })
        .and_then(|entry| entry.values.first())
        .cloned();
    let method = match method {
        Some(ICalendarValue::Method(ICalendarMethod::Request)) => Method::Request,
        Some(ICalendarValue::Method(ICalendarMethod::Reply)) => Method::Reply,
        Some(ICalendarValue::Method(ICalendarMethod::Cancel)) => Method::Cancel,
        other => {
            let name = other.as_ref().and_then(ICalendarValue::as_text);
            return Err(ItipError::Method(name.map(str::to_owned)));
        }
    };
    Ok(Message {
        method,
        objects: parse(bytes, floating)?.objects,
    })
}

impl Message {
    /// The answers of a REPLY: each event with exactly one attendee (RFC 5546 3.2.3). Empty
    /// for another method.
    pub fn answers(&self) -> Vec<Answer> {
        if self.method != Method::Reply {
            return Vec::new();
        }
        self.objects
            .iter()
            .flat_map(|object| object.master.iter().chain(&object.overrides))
            .filter_map(|event| match event.attendees.as_slice() {
                [attendee] => Some(Answer {
                    uid: event.uid.clone(),
                    occurrence: event.recurrence_id.clone(),
                    attendee: attendee.clone(),
                    sequence: event.sequence,
                }),
                _ => None,
            })
            .collect()
    }
}

/// The text of a [`Target`]. A CANCEL marks its events STATUS:CANCELLED. `None` when an
/// event has no organizer or does not build.
pub fn message(target: &Target, stamp: i64) -> Option<String> {
    let prepare = |event: &Event| -> Option<Event> {
        event.organizer.as_ref()?;
        let mut event = event.clone().without_children();
        if target.method == Method::Cancel {
            event.status = Status::Cancelled;
        }
        event.set_stamp(stamp)?;
        Some(event)
    };
    let object = &target.object;
    let master = match &object.master {
        Some(master) => Some(prepare(master)?),
        None => None,
    };
    let overrides = object
        .overrides
        .iter()
        .map(prepare)
        .collect::<Option<Vec<_>>>()?;
    let method = match target.method {
        Method::Request => ICalendarMethod::Request,
        Method::Reply => ICalendarMethod::Reply,
        Method::Cancel => ICalendarMethod::Cancel,
    };
    sent(object.with_events(master, overrides), method)
}

/// Whether a property or parameter is Hyperbox's own state on a stored copy, under the current
/// or the old prefix.
fn own_state(name: &str) -> bool {
    OWN_PREFIXES.iter().any(|own| {
        name.get(..own.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(own))
    })
}

/// Whether a parameter is the DTSTAMP of an attendee's last answer that the organizer took.
fn answer_time(name: &str) -> bool {
    name.eq_ignore_ascii_case("X-CALENDARSERVER-DTSTAMP")
}

/// The text of an outgoing message: without Hyperbox's own state and the answer times.
fn sent(mut object: Object, method: ICalendarMethod) -> Option<String> {
    object.strip(&|name| own_state(name) || answer_time(name));
    object.write(Some(method))
}

/// Whose copy a received message goes to. The caller knows it from the account and the
/// stored ORGANIZER.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holder {
    /// The organizer's own copy: only each attendee's REPLY sets that attendee's answer, until
    /// the organizer raises the SEQUENCE. The caller never gives it for a copy that still has
    /// the Unconfirmed mark: a self-named delegate can name the account as ORGANIZER.
    /// `receive` treats such a copy as an attendee's copy all the same.
    Organizer,
    /// An attendee's copy: the organizer's REQUEST sets the answers it shows.
    Attendee,
}

/// What the caller knows when a message comes in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub holder: Holder,
    /// The receive time (ms since the epoch). A message dated more than [`CLOCK_SKEW_MS`]
    /// after it counts as sent at this time.
    pub now_ms: i64,
}

/// How far in the future a message's DTSTAMP may be: a client with a wrong clock must not
/// make every later message of the organizer, or answer of a guest, look older.
pub const CLOCK_SKEW_MS: i64 = 24 * 3_600_000;

/// What a received message does to the receiver's copy of its object.
#[derive(Clone, Debug, PartialEq)]
pub enum Received {
    /// Store this copy. `organizer_changed`: the stored organizer named a new one (RFC 5546
    /// 6.1.3); the app tells the person. `sent_by`: the delegate (SENT-BY) who sent the
    /// message for the organizer; the app shows "sent by … for …".
    Updated {
        object: Box<Object>,
        organizer_changed: bool,
        sent_by: Option<String>,
    },
    /// Keep the copy as it is.
    Unchanged(Ignored),
    /// Delete the copy: a valid CANCEL of the whole event, or of every event the copy holds.
    Removed,
}

/// Why a message changes nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ignored {
    /// Older than the copy (RFC 5546 2.1.5: SEQUENCE, then DTSTAMP) or than a CANCEL it
    /// took, or a REPLY to an older SEQUENCE than the guest saw, or older than the guest's
    /// last answer.
    Older,
    /// A REQUEST or CANCEL from another address than the stored ORGANIZER and its stored
    /// SENT-BY.
    NotFromOrganizer,
    /// A REPLY from someone who is not the guest it names, nor that guest's stored SENT-BY.
    NotAGuest,
    /// No copy, another UID, an occurrence the copy does not have, or no event.
    Unknown,
    /// More events than one message may change, or more answers for occurrences without an
    /// override than one REPLY may make.
    TooLarge,
    /// A CANCEL of this and the later occurrences of a series too long to end there; the
    /// copy keeps them, and the caller knows.
    TooLong,
    /// A SEQUENCE that is no INTEGER from 0 to 2147483647 (RFC 5545), or a change that needs
    /// one past it.
    Sequence,
    /// A REQUEST or CANCEL from another organizer for a UID that the copy has under its own
    /// organizer. Never merged: the app keeps the two events apart.
    OtherOrganizer,
}

fn updated(object: Object, sent_by: Option<String>) -> Received {
    Received::Updated {
        object: Box::new(object),
        organizer_changed: false,
        sent_by,
    }
}

/// Whether `sender` (an [`address`]) is the address `text`. An empty sender is no one.
fn is(text: &str, sender: &str) -> bool {
    !sender.is_empty() && address(text) == sender
}

/// Whether `sender` may send for `person`: the person, or its SENT-BY.
fn sends(person: &Person, sender: &str) -> bool {
    is(&person.email, sender) || person.sent_by().is_some_and(|s| is(s, sender))
}

/// The events one message may change: a series with its overrides fits.
const MAX_EVENTS: usize = 500;

/// The answers of one REPLY for occurrences without an override: each walks the series.
const MAX_NEW_ANSWERS: usize = 20;

/// A calendar address for comparison: without `mailto:`, in lowercase.
fn address(text: &str) -> String {
    let text = text.trim();
    let bare = match text.get(..7) {
        Some(scheme) if scheme.eq_ignore_ascii_case("mailto:") => &text[7..],
        _ => text,
    };
    bare.trim().to_lowercase()
}

/// The order of an event's versions (RFC 5546 2.1.5): SEQUENCE, then DTSTAMP.
fn version(event: &Event) -> (u32, Option<i64>) {
    (event.sequence, event.stamp())
}

/// The version of a whole object: its newest event. Each event has its own SEQUENCE (RFC
/// 5545 3.8.7.4), so an override can be above the master.
fn newest<'a>(events: impl Iterator<Item = &'a Event>) -> (u32, Option<i64>) {
    events.map(version).max().unwrap_or_default()
}

/// The receiver's copy of one object (`copy`, `None` when it has none) after a message about
/// it (`incoming`, one object of a [`Message`]) that `sender` sent (the address the
/// transport vouches for). Untrusted input: only a valid CANCEL removes the copy.
///
/// - A SEQUENCE outside RFC 5545's INTEGER range makes the message unreadable.
/// - Every `X-HYPERBOX-` property and parameter of the message is removed first: it is the
///   receiver's own state, and no sender sets or clears it. A DTSTAMP more than
///   [`CLOCK_SKEW_MS`] after `receipt.now_ms` counts as `now_ms` (a wrong clock).
/// - A REQUEST or CANCEL must come from the stored ORGANIZER or its stored SENT-BY (a
///   SENT-BY in the message is the sender's own claim); a first REQUEST from its ORGANIZER
///   or that ORGANIZER's SENT-BY, and then `sent_by` names the delegate. Only the
///   organizer's own message changes the ORGANIZER or its SENT-BY; an event without one
///   keeps the stored one. Another organizer's message for the UID is kept apart.
/// - A message with a master is not older than the copy as a whole (its newest event) and
///   its master not older than the stored master (the last one the organizer sent), and it
///   brings back no occurrence that a newer CANCEL removed; each event of one without a
///   master is not older than its stored event or a CANCEL of its occurrence, and a CANCEL
///   with RANGE=THISANDFUTURE not older than the master (RFC 5546 2.1.5).
/// - Provenance (a copy that a delegate brought first, until the organizer confirms it).
///   Each stored piece keeps who sent it: an event that a delegate sent has the Unconfirmed
///   mark, and a CANCEL record that a delegate sent has `FROM=DELEGATE`. Only the message
///   that brings a piece sets this: a full message marks every event (the organizer's
///   unmarks them), a message without a master marks or unmarks only the events it brings,
///   and a CANCEL of one occurrence marks none. Ordering ("older", the CANCEL records that a
///   REQUEST must not undo) compares a message of the organizer with the organizer's pieces
///   only, so a delegate that the organizer has not confirmed never blocks it; a delegate's
///   message is compared with every piece. The organizer's first own message drops the
///   delegate's CANCEL records and answer times, one time (the sign `X-HYPERBOX-HEARD`). Its
///   full message confirms the copy: it replaces the events and drops the delegate's
///   records, and from then on a delegate's pieces count as the organizer's (it acts for the
///   organizer). Known gap (HB-211): an unconfirmed delegate can still replace or remove the
///   organizer's own events and records.
/// - A REQUEST with a master replaces the copy, one with overrides only replaces or adds
///   them; a plain event for a stored THISANDFUTURE override carries its shift on first, and
///   a new THISANDFUTURE override replaces the shifts that this calendar carried on after it.
///   The sender's VALARMs (at any depth), client properties and other top-level components
///   never come in; the receiver's alarms, client properties (such as `X-MOZ-…`; other X-
///   properties follow the organizer) and components stay.
/// - A CANCEL of the master removes the copy; one of an override removes it and excludes its
///   occurrence (only one the copy has); with RANGE=THISANDFUTURE, the later occurrences too
///   (the earliest such CANCEL only; `TooLong` when the series is too long to end there). A
///   message without a master never changes the master's SEQUENCE or DTSTAMP: the master
///   keeps each CANCEL (`X-HYPERBOX-CANCELLED`, `X-HYPERBOX-ENDED`) with its SEQUENCE and
///   DTSTAMP, the newest 50, until a master from the organizer is as new.
/// - A REPLY must come from the one guest it names or that guest's stored SENT-BY, for a
///   SEQUENCE not below the one of the event the guest saw (a guest answers at the SEQUENCE
///   of the newest message it took, also a CANCEL), and not older than the guest's last
///   answer (its DTSTAMP is kept on the ATTENDEE; only that REPLY sets it, a REQUEST keeps
///   the stored one, a first REQUEST starts with none). On the organizer's own copy
///   ([`Holder::Organizer`]; never a copy with the Unconfirmed mark), a REQUEST at the
///   SEQUENCE of the event shown also keeps each attendee's stored PARTSTAT, on the master
///   and on each occurrence that has its own answer; a raised SEQUENCE takes the REQUEST's
///   PARTSTATs (RFC 5545 3.8.7.4). Its
///   PARTSTAT goes on the occurrence's override (a THISANDFUTURE one is limited to its
///   occurrence first, unless the answer has RANGE too), or on one made for an occurrence
///   without one.
///
/// The caller keeps what a removed copy was (UID, SEQUENCE, DTSTAMP): a replayed REQUEST
/// after a CANCEL has no copy to compare with (HB-199).
pub fn receive(
    copy: Option<&Object>,
    method: Method,
    incoming: &Object,
    sender: &str,
    receipt: Receipt,
) -> Received {
    let count = incoming.master.iter().chain(&incoming.overrides).count();
    if count == 0 || copy.is_some_and(|c| c.uid != incoming.uid) {
        return Received::Unchanged(Ignored::Unknown);
    }
    if count > MAX_EVENTS {
        return Received::Unchanged(Ignored::TooLarge);
    }
    // Hyperbox's own state is the receiver's: a sender never sets or clears it. The answer
    // times come only from each attendee's own REPLY.
    let mut incoming = incoming.clone();
    incoming.strip(&|name| own_state(name) || answer_time(name));
    // One DTSTAMP per event; one far in the future (a wrong clock) counts as sent now.
    let limit = receipt.now_ms.saturating_add(CLOCK_SKEW_MS);
    for event in incoming.master.iter_mut().chain(&mut incoming.overrides) {
        event.keep_one_stamp();
        if event.stamp().is_some_and(|ms| ms > limit) {
            let _ = event.set_stamp(receipt.now_ms);
        }
    }
    let incoming = &incoming;
    let events: Vec<&Event> = incoming.master.iter().chain(&incoming.overrides).collect();
    if events.iter().any(|e| !e.sequence_readable()) {
        return Received::Unchanged(Ignored::Sequence);
    }
    let sender = address(sender);
    let theirs = events.iter().find_map(|e| e.organizer.as_ref());
    let Some(copy) = copy else {
        return match (method, theirs) {
            (Method::Request, Some(organizer)) if sends(organizer, &sender) => {
                let delegate = !is(&organizer.email, &sender);
                let mut object = first(incoming);
                mark_all(&mut object, Mark::Unconfirmed, delegate);
                updated(object, delegate.then_some(sender))
            }
            (Method::Request, _) => Received::Unchanged(Ignored::NotFromOrganizer),
            _ => Received::Unchanged(Ignored::Unknown),
        };
    };
    if method == Method::Reply {
        return reply_into(copy, &events, &sender);
    }
    let stored_events = || copy.master.iter().chain(&copy.overrides);
    let Some(organizer) = stored_events().find_map(|e| e.organizer.as_ref()) else {
        return Received::Unchanged(Ignored::NotFromOrganizer);
    };
    let sent_by = if is(&organizer.email, &sender) {
        None
    } else if organizer.sent_by().is_some_and(|s| is(s, &sender)) {
        Some(sender)
    } else {
        let other = theirs.is_some_and(|t| address(&t.email) != address(&organizer.email))
            && theirs.is_some_and(|t| sends(t, &sender));
        return Received::Unchanged(match other {
            true => Ignored::OtherOrganizer,
            false => Ignored::NotFromOrganizer,
        });
    };
    let unconfirmed = stored_events().any(|e| e.marked(Mark::Unconfirmed));
    let heard = stored_events().any(|e| e.marked(Mark::Heard));
    // On a copy that a self-named delegate brought, the organizer's first own message drops
    // the CANCELs and answer times that the delegate let in, and takes that message whatever
    // its SEQUENCE: one time. Later messages of the organizer are compared with its own
    // events only: the events that still have the mark are the delegate's.
    let from_organizer = unconfirmed && sent_by.is_none();
    let confirmed = from_organizer && !heard;
    let delegates = |event: &Event| from_organizer && event.marked(Mark::Unconfirmed);
    let compared = || stored_events().filter(|e| !delegates(e));
    let unmarked;
    let copy = match confirmed {
        true => {
            unmarked = without_delegate_state(copy);
            &unmarked
        }
        false => copy,
    };
    let older = match &incoming.master {
        _ if confirmed => false,
        Some(master) => {
            newest(events.iter().copied()) < newest(compared())
                || copy
                    .master
                    .as_ref()
                    .filter(|m| !delegates(m))
                    .is_some_and(|m| version(master) < version(m))
                || brings_back(copy, incoming, from_organizer)
        }
        None => events.iter().any(|event| {
            let ended = method == Method::Cancel && event.this_and_future();
            let cancelled = method == Method::Request
                && event
                    .recurrence_id
                    .as_deref()
                    .is_some_and(|id| cancelled_after(copy, id, version(event), from_organizer));
            stored(copy, event)
                .filter(|s| !delegates(s))
                .is_some_and(|s| version(event) < version(s))
                || cancelled
                || (ended
                    && copy
                        .master
                        .as_ref()
                        .filter(|m| !delegates(m))
                        .is_some_and(|m| version(event) < version(m)))
        }),
    };
    if older {
        return Received::Unchanged(Ignored::Older);
    }
    let mut received = match method {
        Method::Request => {
            // A copy that a delegate brought is not the organizer's own until confirmed, and
            // what the delegate let in is not an answer of the organizer's guests.
            let statuses = receipt.holder == Holder::Organizer && !unconfirmed;
            request_into(copy, incoming, organizer, sent_by, statuses)
        }
        _ => {
            let delegate = unconfirmed && sent_by.is_some();
            cancel_into(copy, incoming, sent_by, delegate)
        }
    };
    if let Received::Updated {
        object, sent_by, ..
    } = &mut received
    {
        // Who sent each event: only the message that brings an event sets its mark.
        let on = unconfirmed && sent_by.is_some();
        match &incoming.master {
            // A full message replaces the copy: the organizer's confirms it.
            Some(_) => mark_all(object, Mark::Unconfirmed, on),
            // A message without a master marks the events it brings only (a CANCEL brings
            // none that stays).
            None => {
                let brought = |event: &Event| {
                    let id = &event.recurrence_id;
                    incoming.overrides.iter().any(|i| &i.recurrence_id == id)
                };
                for event in object.overrides.iter_mut().filter(|e| brought(e)) {
                    event.mark(Mark::Unconfirmed, on);
                }
            }
        }
        let still = object
            .master
            .iter()
            .chain(&object.overrides)
            .any(|e| e.marked(Mark::Unconfirmed));
        mark_all(object, Mark::Heard, still && (heard || sent_by.is_none()));
    }
    received
}

fn mark_all(object: &mut Object, mark: Mark, on: bool) {
    for event in object.master.iter_mut().chain(&mut object.overrides) {
        event.mark(mark, on);
    }
}

/// The copy without what a self-named delegate let in: its CANCELs and the answer times.
fn without_delegate_state(copy: &Object) -> Object {
    let mut copy = copy.clone();
    if let Some(master) = copy.master.as_mut() {
        master.set_cancelled(Vec::new());
    }
    for event in copy.master.iter_mut().chain(&mut copy.overrides) {
        for attendee in &mut event.attendees {
            attendee.person.keep_answered_at(None);
        }
    }
    copy
}

/// Whether `key` is an occurrence that `record` cancelled.
fn covers(record: &Cancelled, key: Key) -> bool {
    Key::parse(&record.id).is_some_and(|from| match record.range {
        true => key >= from,
        false => key == from,
    })
}

/// The CANCEL records that a message is compared with: for the organizer's message, not the
/// ones of a delegate that it has not confirmed.
fn records(copy: &Object, organizer: bool) -> impl Iterator<Item = Cancelled> {
    let records = copy.master.iter().flat_map(Event::cancelled);
    records.filter(move |record| !(organizer && record.delegate))
}

/// Whether a CANCEL that the copy took, newer than `version`, removed the occurrence `id`.
fn cancelled_after(copy: &Object, id: &str, version: (u32, Option<i64>), organizer: bool) -> bool {
    let Some(key) = Key::parse(id) else {
        return false;
    };
    records(copy, organizer).any(|record| record.version > version && covers(&record, key))
}

/// Whether a message with a master brings back an occurrence that a newer CANCEL removed: a
/// delayed or replayed REQUEST. The CANCEL did not raise the stored master.
fn brings_back(copy: &Object, incoming: &Object, organizer: bool) -> bool {
    let Some(master) = &incoming.master else {
        return false;
    };
    records(copy, organizer).any(|record| {
        let mut replaced = false;
        for event in &incoming.overrides {
            let key = event.recurrence_id.as_deref().and_then(Key::parse);
            if !key.is_some_and(|key| covers(&record, key)) {
                continue;
            }
            if event.status != Status::Cancelled && version(event) < record.version {
                return true;
            }
            replaced |= event.recurrence_id.as_deref() == Some(record.id.as_str());
        }
        version(master) < record.version
            && ((!replaced && occurs(master, &[], &record.id))
                || (record.range && next_after(master, &record.id).is_some()))
    })
}

/// A first copy: the organizer's events without the sender's alarms, client properties and
/// other top-level components.
fn first(incoming: &Object) -> Object {
    let mut object = incoming.with_events(incoming.master.clone(), incoming.overrides.clone());
    for event in object.master.iter_mut().chain(&mut object.overrides) {
        event.take_alarms(None);
        event.keep_client_lines(None);
    }
    object
}

/// The stored event an incoming one is compared with: the override of its RECURRENCE-ID,
/// else the master.
fn stored<'a>(copy: &'a Object, event: &Event) -> Option<&'a Event> {
    let exact = copy
        .overrides
        .iter()
        .find(|o| event.recurrence_id.is_some() && o.recurrence_id == event.recurrence_id);
    exact.or(copy.master.as_ref())
}

/// The event an attendee saw: the master for `None`, else the override of the occurrence,
/// or the occurrence as `expand` shows it (also inside a THISANDFUTURE shift).
fn shown(copy: &Object, id: Option<&str>) -> Option<Event> {
    let Some(id) = id else {
        return copy.master.clone();
    };
    let found = copy
        .overrides
        .iter()
        .find(|o| o.recurrence_id.as_deref() == Some(id));
    match found {
        Some(found) => Some(found.clone()),
        None => copy
            .master
            .as_ref()
            .filter(|m| occurs(m, &copy.overrides, id))
            .and_then(|m| made_override(m, &copy.overrides, id)),
    }
}

/// Each attendee's answer time as `shown` (the event the attendee saw) has it: a REQUEST
/// never sets or changes one. With `statuses`, the PARTSTAT too, unless the REQUEST raises
/// the SEQUENCE: a raise makes the old answers invalid (RFC 5545 3.8.7.4).
fn keep_answers(event: &mut Event, shown: Option<&Event>, statuses: bool) {
    let statuses = statuses && shown.is_some_and(|s| event.sequence <= s.sequence);
    for attendee in &mut event.attendees {
        let email = address(&attendee.person.email);
        let theirs = shown
            .into_iter()
            .flat_map(|s| &s.attendees)
            .find(|a| address(&a.person.email) == email);
        attendee.person.keep_answered_at(theirs.map(|a| &a.person));
        if let (true, Some(theirs)) = (statuses, theirs) {
            attendee.status = theirs.status;
        }
    }
}

/// On the organizer's own copy: each stored override that a full REQUEST left out, and that
/// holds an answer of its own, comes back as its occurrence of the new master with that
/// answer (its PARTSTAT only when the SEQUENCE did not go up).
fn keep_occurrence_answers(object: &mut Object, copy: &Object) {
    for old in &copy.overrides {
        let Some(id) = old.recurrence_id.as_deref() else {
            continue;
        };
        if object
            .overrides
            .iter()
            .any(|o| o.recurrence_id.as_deref() == Some(id))
        {
            continue;
        }
        let made = object
            .master
            .as_ref()
            .filter(|m| occurs(m, &object.overrides, id))
            .and_then(|m| made_override(m, &object.overrides, id));
        let Some(mut made) = made else {
            continue;
        };
        let before = made.attendees.clone();
        keep_answers(&mut made, Some(old), true);
        if made.attendees != before {
            object.overrides.push(made);
        }
    }
}

/// The ORGANIZER of an incoming event: its own when the organizer sent it, else the stored
/// one (a delegate changes neither the organizer nor its SENT-BY). Whether it names a new
/// organizer.
fn organizer_of(event: &mut Event, stored: &Person, delegate: bool) -> bool {
    match &event.organizer {
        Some(theirs) if !delegate => address(&theirs.email) != address(&stored.email),
        _ => {
            event.organizer = Some(stored.clone());
            false
        }
    }
}

fn request_into(
    copy: &Object,
    incoming: &Object,
    organizer: &Person,
    sent_by: Option<String>,
    statuses: bool,
) -> Received {
    let delegate = sent_by.is_some();
    let mut organizer_changed = false;
    let mut object = match incoming.master {
        Some(_) => {
            let mut object = incoming.clone();
            object.keep_own(copy);
            object.overrides.clear();
            object
        }
        None => copy.clone(),
    };
    if incoming.master.is_some()
        && let Some(master) = object.master.as_mut()
    {
        master.take_alarms(copy.master.as_ref());
        master.keep_client_lines(copy.master.as_ref());
        // The stored CANCELs that this master is not as new as; the organizer's full message
        // confirms the copy and drops a delegate's.
        let newer = copy.master.iter().flat_map(Event::cancelled);
        let newer = newer
            .filter(|record| record.version > version(master))
            .filter(|record| delegate || !record.delegate)
            .collect();
        master.set_cancelled(newer);
        keep_answers(master, copy.master.as_ref(), statuses);
        organizer_changed |= organizer_of(master, organizer, delegate);
    }
    for event in &incoming.overrides {
        let mut event = event.clone();
        let exact = copy
            .overrides
            .iter()
            .find(|o| o.recurrence_id == event.recurrence_id);
        event.take_alarms(exact.or(copy.master.as_ref()));
        event.keep_client_lines(exact);
        let seen = shown(copy, event.recurrence_id.as_deref());
        keep_answers(&mut event, seen.as_ref(), statuses);
        organizer_changed |= organizer_of(&mut event, organizer, delegate);
        let index = object
            .overrides
            .iter()
            .position(|o| o.recurrence_id == event.recurrence_id);
        let shifted = match (&event.recurrence_id, index) {
            (Some(id), _) if event.this_and_future() => {
                drop_local_carriers(&mut object, id);
                true
            }
            // A plain event for a stored THISANDFUTURE override: its shift goes on.
            (Some(_), Some(index)) => own_occurrence(&mut object, index, true).is_ok(),
            _ => true,
        };
        if !shifted {
            return Received::Unchanged(Ignored::Unknown);
        }
        object
            .overrides
            .retain(|o| o.recurrence_id != event.recurrence_id);
        object.overrides.push(event);
    }
    if statuses && incoming.master.is_some() {
        keep_occurrence_answers(&mut object, copy);
    }
    Received::Updated {
        object: Box::new(object),
        organizer_changed,
        sent_by,
    }
}

/// Removes the THISANDFUTURE overrides that this calendar made after `id` to carry a shift on
/// (`scope::own_occurrence`), up to the next one of the organizer: a THISANDFUTURE override
/// at `id` from the organizer replaces the shift they carried.
fn drop_local_carriers(object: &mut Object, id: &str) {
    let Some(from) = Key::parse(id) else {
        return;
    };
    let key = |event: &Event| event.recurrence_id.as_deref().and_then(Key::parse);
    let organizers = object
        .overrides
        .iter()
        .filter(|o| o.this_and_future() && !o.is_local_carrier())
        .filter_map(key)
        .filter(|k| *k > from)
        .min();
    object.overrides.retain(|o| {
        let carried = o.is_local_carrier()
            && key(o).is_some_and(|k| k > from && organizers.is_none_or(|end| k < end));
        !carried
    });
}

/// `delegate`: the sender is a delegate on a copy that the organizer has not confirmed; its
/// CANCEL records say so.
fn cancel_into(
    copy: &Object,
    incoming: &Object,
    sent_by: Option<String>,
    delegate: bool,
) -> Received {
    if incoming.master.is_some() {
        return Received::Removed;
    }
    let mut object = copy.clone();
    let mut changed = false;
    // The copy keeps each CANCEL, so a delayed older REQUEST cannot undo it. A message
    // without a master never raises the master's SEQUENCE: the master stays as the
    // organizer last sent it.
    let mut records = Vec::new();
    for event in incoming.overrides.iter().filter(|e| !e.this_and_future()) {
        let Some(id) = event.recurrence_id.as_deref() else {
            continue;
        };
        let had = object
            .master
            .as_ref()
            .is_some_and(|m| occurs(m, &object.overrides, id));
        let found = object
            .overrides
            .iter()
            .position(|o| o.recurrence_id.as_deref() == Some(id));
        if let Some(index) = found {
            // A stored THISANDFUTURE override: its shift goes on after this occurrence.
            if own_occurrence(&mut object, index, true).is_err() {
                return Received::Unchanged(Ignored::Unknown);
            }
            object.overrides.remove(index);
            changed = true;
        }
        let recurrence = object.master.as_mut().and_then(|m| m.recurrence.as_mut());
        if let (true, Some(recurrence)) = (had, recurrence) {
            if !recurrence.exdate.iter().any(|e| e == id) {
                recurrence.exdate.push(id.to_owned());
            }
            changed = true;
        }
        records.push(Cancelled {
            id: id.to_owned(),
            range: false,
            version: version(event),
            delegate,
        });
    }
    // This and every later occurrence: the copy ends before the earliest one.
    let earliest = incoming
        .overrides
        .iter()
        .filter(|e| e.this_and_future())
        .filter_map(|e| Some((Key::parse(e.recurrence_id.as_deref()?)?, e)))
        .min_by_key(|(key, _)| *key);
    if let Some((_, event)) = earliest {
        if highest(&object) >= MAX_SEQUENCE {
            return Received::Unchanged(Ignored::Sequence);
        }
        let before = object.master.clone();
        let action = Action {
            occurrence: event.recurrence_id.clone(),
            scope: Scope::Following,
            change: Change::Delete,
            request: String::new(),
            account: String::new(),
        };
        match apply(&object, &action).map(|o| o.edits.into_iter().next()) {
            Ok(Some(ObjectEdit::Put(ended))) => {
                object = ended;
                // The organizer's SEQUENCE and time, not the receiver's split.
                if let (Some(master), Some(before)) = (object.master.as_mut(), before) {
                    master.sequence = before.sequence;
                    if let Some(ms) = before.stamp() {
                        master.set_stamp(ms);
                    }
                }
                if let Some(id) = &event.recurrence_id {
                    records.push(Cancelled {
                        id: id.clone(),
                        range: true,
                        version: version(event),
                        delegate,
                    });
                }
                changed = true;
            }
            Ok(Some(ObjectEdit::Delete { .. })) => return Received::Removed,
            // The series is too long to end there: the caller must know.
            Err(Error::Rejected(_)) => return Received::Unchanged(Ignored::TooLong),
            _ => {}
        }
    }
    if let Some(master) = object.master.as_mut() {
        records.extend(master.cancelled());
        master.set_cancelled(records);
    }
    match (
        changed,
        object.master.is_none() && object.overrides.is_empty(),
    ) {
        (false, _) => Received::Unchanged(Ignored::Unknown),
        (true, true) => Received::Removed,
        (true, false) => updated(object, sent_by),
    }
}

fn reply_into(copy: &Object, events: &[&Event], sender: &str) -> Received {
    // Every answer is checked before anything changes; strangers before any costly work.
    let stored_events = || copy.master.iter().chain(&copy.overrides);
    let ids: HashSet<&str> = copy
        .overrides
        .iter()
        .filter_map(|o| o.recurrence_id.as_deref())
        .collect();
    let mut new_answers = 0;
    for event in events {
        let [answer] = event.attendees.as_slice() else {
            return Received::Unchanged(Ignored::NotAGuest);
        };
        let email = address(&answer.person.email);
        let known = stored_events()
            .flat_map(|e| &e.attendees)
            .any(|a| address(&a.person.email) == email && sends(&a.person, sender));
        if !known {
            return Received::Unchanged(Ignored::NotAGuest);
        }
        let id = event.recurrence_id.as_deref();
        new_answers += usize::from(id.is_some_and(|id| !ids.contains(id)));
    }
    if new_answers > MAX_NEW_ANSWERS {
        return Received::Unchanged(Ignored::TooLarge);
    }
    let mut answers = Vec::new();
    for event in events {
        let email = address(&event.attendees[0].person.email);
        let Some(shown) = shown(copy, event.recurrence_id.as_deref()) else {
            return Received::Unchanged(Ignored::Unknown);
        };
        let guest = shown
            .attendees
            .iter()
            .find(|a| address(&a.person.email) == email && sends(&a.person, sender));
        let Some(guest) = guest else {
            return Received::Unchanged(Ignored::NotAGuest);
        };
        // A guest answers at the SEQUENCE of the newest message it took, which can be above
        // every event of this copy: a CANCEL from another client of the organizer.
        if event.sequence < shown.sequence {
            return Received::Unchanged(Ignored::Older);
        }
        let stamp = event.stamp();
        let last = guest.person.answered_at();
        if last.is_some_and(|last| stamp.is_none_or(|s| s < last)) {
            return Received::Unchanged(Ignored::Older);
        }
        answers.push((event, email, event.attendees[0].status, stamp));
    }
    let mut object = copy.clone();
    for (event, email, status, stamp) in answers {
        let index = match &event.recurrence_id {
            None => None,
            Some(id) => {
                let found = object
                    .overrides
                    .iter()
                    .position(|o| o.recurrence_id.as_deref() == Some(id));
                match found {
                    Some(index) => {
                        // An answer without RANGE is for that occurrence only.
                        let own = event.this_and_future()
                            || own_occurrence(&mut object, index, true).is_ok();
                        if !own {
                            return Received::Unchanged(Ignored::Unknown);
                        }
                        Some(index)
                    }
                    None => {
                        let Some(made) = object
                            .master
                            .as_ref()
                            .and_then(|m| made_override(m, &object.overrides, id))
                        else {
                            return Received::Unchanged(Ignored::Unknown);
                        };
                        object.overrides.push(made);
                        Some(object.overrides.len() - 1)
                    }
                }
            }
        };
        let target = match index {
            Some(index) => object.overrides.get_mut(index),
            None => object.master.as_mut(),
        };
        let attendee = target.and_then(|e| {
            e.attendees
                .iter_mut()
                .find(|a| address(&a.person.email) == email)
        });
        if let Some(attendee) = attendee {
            attendee.status = status;
            if let Some(ms) = stamp {
                attendee.person.set_answered_at(ms);
            }
        }
    }
    updated(object, None)
}

/// The REPLY of the attendee `account` with `answer`, for the whole event or one occurrence.
/// It holds that attendee only. `None` when the account is not a guest of the event.
pub fn reply(
    object: &Object,
    occurrence: Option<&str>,
    account: &str,
    answer: PartStat,
    stamp: i64,
) -> Option<String> {
    let mut event = target(object, occurrence)?.without_children();
    event.organizer.as_ref()?;
    let mut me = event
        .attendees
        .iter()
        .find(|a| a.person.email.eq_ignore_ascii_case(account.trim()))?
        .clone();
    me.status = answer;
    event.attendees = vec![me];
    event.sequence = answered(object, &event);
    event.set_stamp(stamp)?;
    let message = match occurrence {
        Some(_) => object.with_events(None, vec![event]),
        None => object.with_events(Some(event), Vec::new()),
    };
    sent(message, ICalendarMethod::Reply)
}

/// The event a REPLY is about: the master (or the only event), or the occurrence's
/// override, made as `expand` shows the occurrence when there is none.
fn target(object: &Object, occurrence: Option<&str>) -> Option<Event> {
    match occurrence {
        None => object
            .master
            .clone()
            .or_else(|| match object.overrides.as_slice() {
                [only] => Some(only.clone()),
                _ => None,
            }),
        Some(id) => {
            let found = object
                .overrides
                .iter()
                .find(|o| o.recurrence_id.as_deref() == Some(id));
            match (found, &object.master) {
                (Some(event), _) => Some(event.clone()),
                (None, Some(master)) if occurs(master, &object.overrides, id) => {
                    made_override(master, &object.overrides, id)
                }
                _ => None,
            }
        }
    }
}

/// The order of an object's versions (RFC 5546 2.1.5): SEQUENCE, then DTSTAMP.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    pub sequence: u32,
    /// The DTSTAMP in milliseconds; `None` sorts first.
    pub stamp: Option<i64>,
}

/// The version of an object's newest event, as [`receive`] compares it: a DTSTAMP more than
/// [`CLOCK_SKEW_MS`] after `now_ms` counts as `now_ms`. The caller keeps it when a copy is
/// removed, so that a replayed or late REQUEST is older than the CANCEL (HB-199).
pub fn version_of(object: &Object, now_ms: i64) -> Version {
    let limit = now_ms.saturating_add(CLOCK_SKEW_MS);
    let (sequence, stamp) = newest(object.master.iter().chain(&object.overrides));
    Version {
        sequence,
        stamp: stamp.map(|ms| if ms > limit { now_ms } else { ms }),
    }
}

/// The calendar address of the object's ORGANIZER, in the form [`receive`] compares (no
/// `mailto:`, lowercase). `None`: no event names one.
pub fn organizer_of_object(object: &Object) -> Option<String> {
    let mut events = object.master.iter().chain(&object.overrides);
    events
        .find_map(|e| e.organizer.as_ref())
        .map(|o| address(&o.email))
}

/// Whether `account` is an attendee of any event of the object. After an updated REQUEST, an
/// account that is not one any more was removed by the organizer: for it, the REQUEST is a
/// cancellation (HB-199).
pub fn attends(object: &Object, account: &str) -> bool {
    let account = address(account);
    let mut events = object.master.iter().chain(&object.overrides);
    events.any(|e| e.attendees.iter().any(|a| is(&a.person.email, &account)))
}

/// The copy with only the trusted delegate as its ORGANIZER's SENT-BY (`None`: no delegate).
/// A delegate is trusted only when the first accepted message came from it; a SENT-BY that a
/// later message names adds no trust (HB-184 re-review 4). The caller passes this to
/// [`receive`].
pub fn trust(copy: &Object, delegate: Option<&str>) -> Object {
    let mut copy = copy.clone();
    for event in copy.master.iter_mut().chain(&mut copy.overrides) {
        if let Some(organizer) = event.organizer.as_mut() {
            organizer.set_sent_by(delegate.map(address).as_deref());
        }
    }
    copy
}

/// The result of [`receive`] on a copy that [`trust`] changed, with the copy's ORGANIZER
/// SENT-BY back on each event that keeps that ORGANIZER and names no SENT-BY of its own: a
/// write of the result keeps the provider's delegate (HB-199).
pub fn keep_delegate(result: &Object, copy: &Object) -> Object {
    let mut result = result.clone();
    let mut events = copy.master.iter().chain(&copy.overrides);
    let Some((organizer, delegate)) = events.find_map(|e| {
        let organizer = e.organizer.as_ref()?;
        Some((address(&organizer.email), address(organizer.sent_by()?)))
    }) else {
        return result;
    };
    for event in result.master.iter_mut().chain(&mut result.overrides) {
        if let Some(person) = event.organizer.as_mut()
            && address(&person.email) == organizer
            && person.sent_by().is_none()
        {
            person.set_sent_by(Some(&delegate));
        }
    }
    result
}

/// Sets the account's own PARTSTAT on every event of the copy that has it as an attendee.
/// `false`: the account is no attendee.
pub fn set_own_answer(object: &mut Object, account: &str, answer: PartStat) -> bool {
    let account = address(account);
    let mut found = false;
    for event in object.master.iter_mut().chain(&mut object.overrides) {
        for attendee in &mut event.attendees {
            if is(&attendee.person.email, &account) {
                attendee.status = answer;
                found = true;
            }
        }
    }
    found
}
