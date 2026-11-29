//! Scope edits (ADR 0016 D6): one action on an occurrence becomes edits of whole iCalendar
//! objects, the same for every backend. `This` writes an override (or an EXDATE), `Following`
//! ends the series before the occurrence with an UNTIL and starts a new series with a new
//! UID, `All` edits the master. An occurrence is named by its RECURRENCE-ID, so an override
//! that was moved keeps its original position: a split goes by where the occurrence was, not
//! where it is now.

use crate::calendar::{Object, parse_rule};
use crate::event::{Attendee, Event, MAX_SEQUENCE, Mark, PartStat, Person, until_value};
use crate::expand::{next_after, occurs, ranged, rule_keys, when_at};
use crate::itip::{Method, Target};
use crate::time::{Key, date_from_string, date_to_string, resolve, until_key, wall, zone};
use calcard::icalendar::{ICalendarFrequency, ICalendarValue, ICalendarWeekday};
use chrono::{Duration, NaiveDateTime, TimeDelta};
use hyperbox_core::contract::calendar::{Change, EventEdit, Rsvp, Scope, When};
use hyperbox_core::contract::{Error, Result};
use jiff::tz::TimeZone;
use std::collections::HashMap;

/// One action of the person on an object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    /// The RECURRENCE-ID key of the occurrence acted on; `None` for a single event or a
    /// series as a whole.
    pub occurrence: Option<String>,
    pub scope: Scope,
    pub change: Change,
    /// Stable across retries and unique: the UID of the series that `Following` starts, so a
    /// replay writes the same object again.
    pub request: String,
    /// The account's calendar address: whose PARTSTAT an answer sets.
    pub account: String,
}

/// A write of one whole object.
#[derive(Clone, Debug, PartialEq)]
pub enum ObjectEdit {
    /// Write the object over the stored one with the same UID.
    Put(Object),
    /// Write a new object (a new UID).
    Create(Object),
    /// Delete the stored object.
    Delete { uid: String },
}

/// What [`apply`] did.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    /// The object writes, in the order to write them.
    pub edits: Vec<ObjectEdit>,
    /// One entry per iTIP message the action needs (`itip::message` writes it), with the
    /// events after the action as `expand` showed them: a CANCEL of a deleted occurrence (its
    /// own time, a raised SEQUENCE) or of the whole event; a REQUEST of a changed override,
    /// of the override that carries a THISANDFUTURE shift on, or of a whole object (an All
    /// edit, the old and the new series of a split); a REPLY with the account's answer.
    /// Receivers who apply each one (`itip::receive`) see what the organizer sees.
    pub targets: Vec<Target>,
}

impl Outcome {
    fn put(object: Object, targets: Vec<Target>) -> Self {
        Self {
            edits: vec![ObjectEdit::Put(object)],
            targets,
        }
    }
}

/// A message with one event of `object`: an override, or a master alone.
fn one(method: Method, object: &Object, event: Event) -> Target {
    let object = match event.recurrence_id {
        Some(_) => object.with_events(None, vec![event]),
        None => object.with_events(Some(event), Vec::new()),
    };
    Target { method, object }
}

/// A REQUEST with every event of `object`.
/// Its master's SEQUENCE is raised to the highest of the object first: a receiver takes a
/// full REQUEST only when it is not older than any event it has (RFC 5546 2.1.5).
fn whole(object: &mut Object) -> Target {
    let newest = object.overrides.iter().map(|o| o.sequence).max();
    if let (Some(master), Some(newest)) = (object.master.as_mut(), newest) {
        master.sequence = master.sequence.max(newest);
    }
    Target {
        method: Method::Request,
        object: object.with_events(object.master.clone(), object.overrides.clone()),
    }
}

/// The account's REPLY about `events`: each with the account as its only attendee, at the
/// SEQUENCE of the newest message the copy took (`answered`).
fn reply<'a>(object: &Object, events: impl Iterator<Item = &'a Event>, account: &str) -> Target {
    let mine = |event: &Event| {
        let me = event
            .attendees
            .iter()
            .find(|a| a.person.email.eq_ignore_ascii_case(account.trim()))?
            .clone();
        let mut event = event.clone();
        event.attendees = vec![me];
        event.sequence = answered(object, &event);
        Some(event)
    };
    let (mut master, mut overrides) = (None, Vec::new());
    for event in events.filter_map(mine) {
        match event.recurrence_id {
            Some(_) => overrides.push(event),
            None => master = Some(event),
        }
    }
    Target {
        method: Method::Reply,
        object: object.with_events(master, overrides),
    }
}

fn invalid(message: &str) -> Error {
    Error::Invalid(message.into())
}

fn rejected(message: &str) -> Error {
    Error::Rejected(message.into())
}

fn changed() -> Error {
    Error::NotFound("This event changed on another device.".into())
}

/// The next SEQUENCE (RFC 5545 INTEGER). Refused at its end, never wrapped: guests would
/// take the event as older than what they have.
fn raise(sequence: u32) -> Result<u32> {
    sequence
        .checked_add(1)
        .filter(|s| *s <= MAX_SEQUENCE)
        .ok_or_else(|| {
            rejected("This event was changed too many times to send a change. Make a new event.")
        })
}

/// The highest SEQUENCE of an object's events: a message that replaces or ends the whole
/// object must be above it for every guest.
pub(crate) fn highest(object: &Object) -> u32 {
    let events = object.master.iter().chain(&object.overrides);
    events.map(|e| e.sequence).max().unwrap_or(0)
}

/// The SEQUENCE of a guest's answer about `event`: its own, or that of a newer CANCEL the
/// copy took. A CANCEL does not raise the guest's master, but the organizer raised its own.
pub(crate) fn answered(object: &Object, event: &Event) -> u32 {
    let cancels = object.master.iter().flat_map(Event::cancelled);
    let newest = cancels.map(|c| c.version.0).max().unwrap_or(0);
    event.sequence.max(newest)
}

/// The object edits of `action` and the event it acted on. `Invalid` for bad input,
/// `Rejected` for a change that the object cannot express, `NotFound` when the occurrence is
/// no longer in the object. Every event that the edits change or make, every event of a
/// written object that has none, and the events of the targets get DTSTAMP now (RFC 5545
/// 3.8.7.2); a guest's answer changes no stored DTSTAMP.
pub fn apply(object: &Object, action: &Action) -> Result<Outcome> {
    let mut outcome = edits(object, action)?;
    if let Change::Edit(_) = action.change {
        let cancels = removed_guests(object, &outcome.targets);
        outcome.targets.extend(cancels);
    }
    let now = chrono::Utc::now().timestamp_millis();
    for target in &mut outcome.targets {
        let events = target.object.master.iter_mut();
        for event in events.chain(&mut target.object.overrides) {
            event.set_stamp(now).ok_or_else(changed)?;
        }
    }
    // A guest's answer keeps the organizer's DTSTAMPs: they order the organizer's messages.
    let answer = matches!(action.change, Change::Answer(_));
    let before: HashMap<(&str, Option<&str>), &Event> = object
        .master
        .iter()
        .chain(&object.overrides)
        .map(|e| ((e.uid.as_str(), e.recurrence_id.as_deref()), e))
        .collect();
    for edit in outcome.edits.iter_mut() {
        let (ObjectEdit::Put(edited) | ObjectEdit::Create(edited)) = edit else {
            continue;
        };
        for event in edited.master.iter_mut().chain(&mut edited.overrides) {
            let key = (event.uid.as_str(), event.recurrence_id.as_deref());
            let changed_now = !answer && before.get(&key) != Some(&&*event);
            if changed_now || !event.has_stamp() {
                event.set_stamp(now).ok_or_else(changed)?;
            }
        }
    }
    Ok(outcome)
}

/// A CANCEL to each guest that an edit took off an event of its REQUESTs (RFC 5546 2.1.2):
/// of the whole event when the guest left the master, else of each occurrence the guest left.
/// The guest is its only attendee, at the event's new SEQUENCE. An event of a new UID (the
/// series a split starts) had no guests before: nobody left it.
fn removed_guests(before: &Object, targets: &[Target]) -> Vec<Target> {
    let stored = || before.master.iter().chain(&before.overrides);
    let mut gone: Vec<(Attendee, Vec<Event>)> = Vec::new();
    let requests = targets.iter().filter(|t| t.method == Method::Request);
    for target in requests {
        for event in target.object.master.iter().chain(&target.object.overrides) {
            // An occurrence without an override showed the master's guests.
            let was = stored()
                .find(|b| b.uid == event.uid && b.recurrence_id == event.recurrence_id)
                .or_else(|| (before.uid == event.uid).then_some(before.master.as_ref())?);
            let Some(was) = was else { continue };
            let same = |a: &Person, b: &Person| a.email.trim().eq_ignore_ascii_case(b.email.trim());
            for attendee in &was.attendees {
                let stays = event
                    .attendees
                    .iter()
                    .any(|a| same(&a.person, &attendee.person));
                let organizer = event
                    .organizer
                    .as_ref()
                    .is_some_and(|o| same(o, &attendee.person));
                if stays || organizer || attendee.person.email.trim().is_empty() {
                    continue;
                }
                let mut cancelled = event.clone();
                cancelled.attendees = vec![attendee.clone()];
                match gone
                    .iter_mut()
                    .find(|(a, _)| same(&a.person, &attendee.person))
                {
                    Some((_, events)) => events.push(cancelled),
                    None => gone.push((attendee.clone(), vec![cancelled])),
                }
            }
        }
    }
    gone.into_iter()
        .map(|(_, events)| {
            let master = events.iter().find(|e| e.recurrence_id.is_none()).cloned();
            let overrides = match master {
                Some(_) => Vec::new(),
                None => events,
            };
            Target {
                method: Method::Cancel,
                object: before.with_events(master, overrides),
            }
        })
        .collect()
}

fn edits(object: &Object, action: &Action) -> Result<Outcome> {
    match &action.change {
        Change::Create(_) | Change::Keep | Change::Itip { .. } => {
            return Err(invalid("Choose an event to change."));
        }
        Change::Edit(edit) => validate(edit)?,
        _ => {}
    }
    let series = object.master.as_ref().filter(|m| m.recurrence.is_some());
    match (&object.master, series, action.occurrence.as_deref()) {
        // An invitation to some occurrences only: each is an event of its own.
        (None, _, Some(id)) => only_overrides(object, id, action),
        (None, _, None) => Err(changed()),
        (Some(_), None, _) | (Some(_), Some(_), None) => all(object.clone(), None, action),
        (Some(master), Some(_), Some(id)) => {
            if !occurs(master, &object.overrides, id) {
                return Err(changed());
            }
            match action.scope {
                Scope::This => this(object.clone(), id, action),
                Scope::All => all(object.clone(), Some(id), action),
                Scope::Following => following(object, master, id, action),
            }
        }
    }
}

fn validate(edit: &EventEdit) -> Result<()> {
    if edit.title.as_ref().is_some_and(|t| t.trim().is_empty()) {
        return Err(invalid("Enter an event title."));
    }
    if edit.add_meet {
        return Err(rejected(
            "Hyperbox cannot add a video meeting to an event in this calendar.",
        ));
    }
    let valid = match &edit.when {
        None => true,
        Some(When::Timed {
            start,
            end,
            timezone,
        }) => start < end && zone(timezone).is_some(),
        Some(When::AllDay { start, end }) => date_from_string(start)
            .zip(date_from_string(end))
            .is_some_and(|(start, end)| start < end),
    };
    if !valid {
        return Err(invalid("Choose a valid start and end for this event."));
    }
    if edit.guests.iter().any(|g| g.trim().is_empty()) {
        return Err(invalid("Enter a guest email address."));
    }
    Ok(())
}

fn only_overrides(object: &Object, id: &str, action: &Action) -> Result<Outcome> {
    if action.scope == Scope::Following {
        return Err(rejected(
            "Hyperbox has only some occurrences of this series. Change them one at a time.",
        ));
    }
    let mut object = object.clone();
    let index = object
        .overrides
        .iter()
        .position(|o| o.recurrence_id.as_deref() == Some(id))
        .ok_or_else(changed)?;
    match &action.change {
        Change::Delete | Change::Remove => {
            let mut removed = object.overrides.remove(index);
            removed.sequence = raise(removed.sequence)?;
            let targets = vec![one(Method::Cancel, &object, removed)];
            if object.overrides.is_empty() {
                return Ok(Outcome {
                    edits: vec![ObjectEdit::Delete { uid: object.uid }],
                    targets,
                });
            }
            return Ok(Outcome::put(object, targets));
        }
        Change::Edit(edit) => edit_event(&mut object.overrides[index], edit)?,
        Change::Answer(answer) => {
            if !respond(&mut object.overrides[index], &action.account, *answer) {
                return Err(not_a_guest());
            }
        }
        Change::Create(_) | Change::Keep | Change::Itip { .. } => unreachable!("refused in apply"),
    }
    let event = &object.overrides[index];
    let target = match action.change {
        Change::Answer(_) => reply(&object, [event].into_iter(), &action.account),
        _ => one(Method::Request, &object, event.clone()),
    };
    Ok(Outcome::put(object, vec![target]))
}

/// One occurrence: its override, made as the occurrence was shown when there is none. A
/// delete is an EXDATE; it raises the master's SEQUENCE above the removed override's, and
/// the CANCEL (the occurrence as it was shown) takes that SEQUENCE, so it is newer than what
/// guests have. An action on a THISANDFUTURE override changes its own occurrence only: the
/// override loses RANGE, and its shift goes on from the next occurrence (`carry_range`).
fn this(mut object: Object, id: &str, action: &Action) -> Result<Outcome> {
    if let Change::Delete | Change::Remove = action.change {
        let master = object.master.as_ref().ok_or_else(changed)?;
        let position = object
            .overrides
            .iter()
            .position(|o| o.recurrence_id.as_deref() == Some(id));
        let mut target = match position {
            Some(index) => object.overrides[index].clone(),
            None => made_override(master, &object.overrides, id).ok_or_else(changed)?,
        };
        let removed = position.map(|index| object.overrides.remove(index));
        let carrier = match removed.as_ref().filter(|r| r.this_and_future()) {
            Some(range) => carry_range(&mut object, range, id, false)?,
            None => None,
        };
        let master = object.master.as_mut().ok_or_else(changed)?;
        let recurrence = master.recurrence.as_mut().ok_or_else(changed)?;
        if !recurrence.exdate.iter().any(|e| e == id) {
            recurrence.exdate.push(id.to_owned());
        }
        let seen = removed.map_or(0, |r| r.sequence);
        master.sequence = raise(master.sequence.max(seen))?;
        // The CANCEL names this occurrence only.
        target.set_this_and_future(false);
        target.sequence = master.sequence;
        let sequence = master.sequence;
        let mut targets = vec![one(Method::Cancel, &object, target)];
        if let Some(mut carrier) = carrier {
            // As new as the CANCEL, which the receiver applies first.
            carrier.sequence = carrier.sequence.max(sequence);
            for event in &mut object.overrides {
                if event.recurrence_id == carrier.recurrence_id {
                    event.sequence = carrier.sequence;
                }
            }
            targets.push(one(Method::Request, &object, carrier));
        }
        return Ok(Outcome::put(object, targets));
    }
    let index = match object
        .overrides
        .iter()
        .position(|o| o.recurrence_id.as_deref() == Some(id))
    {
        Some(index) => index,
        None => {
            let master = object.master.as_ref().ok_or_else(changed)?;
            let made = made_override(master, &object.overrides, id).ok_or_else(changed)?;
            object.overrides.push(made);
            object.overrides.len() - 1
        }
    };
    // A guest's own split stays the guest's: the organizer may not have its carrier.
    let answer = matches!(action.change, Change::Answer(_));
    let carrier = own_occurrence(&mut object, index, answer)?;
    let master_sequence = object.master.as_ref().map_or(0, |m| m.sequence);
    let event = &mut object.overrides[index];
    match &action.change {
        Change::Edit(edit) => {
            // As new as the master: a guest without this override compares it with its
            // master, which a delete may have raised.
            event.sequence = event.sequence.max(master_sequence);
            edit_event(event, edit)?
        }
        Change::Answer(answer) => respond(event, &action.account, *answer)
            .then_some(())
            .ok_or_else(not_a_guest)?,
        _ => {}
    }
    let event = &object.overrides[index];
    let targets = match action.change {
        // The carrier is the guest's own bookkeeping: the organizer gets the answer only.
        Change::Answer(_) => vec![reply(&object, [event].into_iter(), &action.account)],
        // One REQUEST: the override and the carrier of its former shift.
        _ => {
            let events = std::iter::once(event.clone()).chain(carrier).collect();
            vec![Target {
                method: Method::Request,
                object: object.with_events(None, events),
            }]
        }
    };
    Ok(Outcome::put(object, targets))
}

/// An override of the occurrence at `id` that changes nothing yet: the occurrence as
/// `expand` shows it. A copy of the THISANDFUTURE override that moves it, at its moved time;
/// else a copy of the master where the rules put it. It changes this occurrence only.
pub(crate) fn made_override(master: &Event, overrides: &[Event], id: &str) -> Option<Event> {
    let (mut made, when) = match ranged(master, overrides, id) {
        Some((index, when)) => (overrides[index].clone(), when),
        None => (master.clone(), when_at(master, id)?),
    };
    made.when = when;
    made.sequence = made.sequence.max(master.sequence);
    made.recurrence = None;
    made.recurrence_id = Some(id.to_owned());
    made.set_this_and_future(false);
    Some(made)
}

/// Where the person saw the occurrence at `id`: its override, the shift of a THISANDFUTURE
/// override, or where the rules put it.
fn shown_at(master: &Event, overrides: &[Event], id: &str) -> Option<When> {
    let exact = overrides
        .iter()
        .find(|o| o.recurrence_id.as_deref() == Some(id));
    match exact {
        Some(event) => Some(event.when.clone()),
        None => made_override(master, overrides, id).map(|made| made.when),
    }
}

/// Makes the override at `index` change its own occurrence only: a THISANDFUTURE override
/// loses RANGE and its shift goes on from the next occurrence. Gives the carrier it adds;
/// `local` marks one that only this calendar has (a guest's answer, a message applied), so
/// that a new shift from the organizer replaces it.
pub(crate) fn own_occurrence(
    object: &mut Object,
    index: usize,
    local: bool,
) -> Result<Option<Event>> {
    let range = object.overrides.get(index).ok_or_else(changed)?.clone();
    if !range.this_and_future() {
        return Ok(None);
    }
    let id = range.recurrence_id.clone().ok_or_else(changed)?;
    object.overrides[index].set_this_and_future(false);
    object.overrides[index].mark(Mark::Carrier, false);
    carry_range(object, &range, &id, local)
}

/// The deleted THISANDFUTURE override `range` at `id` still moves the later occurrences: its
/// shift goes to the next occurrence that has no override, as a THISANDFUTURE override there,
/// as new as the master. Nothing when a later THISANDFUTURE override comes first, or no
/// occurrence follows. Gives the carrier it adds.
pub(crate) fn carry_range(
    object: &mut Object,
    range: &Event,
    id: &str,
    local: bool,
) -> Result<Option<Event>> {
    let master = object.master.as_ref().ok_or_else(changed)?;
    let mut before = object.overrides.clone();
    before.push(range.clone());
    let mut cursor = id.to_owned();
    for _ in 0..=object.overrides.len() {
        let Some(next) = next_after(master, &cursor) else {
            return Ok(None);
        };
        match object
            .overrides
            .iter()
            .find(|o| o.recurrence_id.as_deref() == Some(next.as_str()))
        {
            Some(later) if later.this_and_future() => return Ok(None),
            Some(_) => cursor = next,
            None => {
                let (_, when) = ranged(master, &before, &next).ok_or_else(changed)?;
                let mut carrier = range.clone();
                carrier.when = when;
                carrier.recurrence_id = Some(next);
                carrier.sequence = carrier.sequence.max(master.sequence);
                carrier.mark(Mark::Carrier, local);
                object.overrides.push(carrier.clone());
                return Ok(Some(carrier));
            }
        }
    }
    Ok(None)
}

/// The whole series (or a single event). `id` names the occurrence the person acted on: a
/// change of its time moves every occurrence by the same change.
fn all(mut object: Object, id: Option<&str>, action: &Action) -> Result<Outcome> {
    match &action.change {
        Change::Delete | Change::Remove => {
            // The CANCEL is newer than every event of the object.
            let mut master = object.master.clone().ok_or_else(changed)?;
            master.sequence = raise(highest(&object))?;
            // Every guest of the event hears it, also one invited to some occurrences only.
            for attendee in object.overrides.iter().flat_map(|o| &o.attendees) {
                let email = attendee.person.email.trim();
                let known = (master.attendees.iter())
                    .any(|a| a.person.email.trim().eq_ignore_ascii_case(email));
                if !known {
                    master.attendees.push(attendee.clone());
                }
            }
            return Ok(Outcome {
                edits: vec![ObjectEdit::Delete {
                    uid: object.uid.clone(),
                }],
                targets: vec![one(Method::Cancel, &object, master)],
            });
        }
        Change::Answer(answer) => {
            let mut any = false;
            for event in object.master.iter_mut().chain(&mut object.overrides) {
                any |= respond(event, &action.account, *answer);
            }
            if !any {
                return Err(not_a_guest());
            }
        }
        Change::Edit(edit) => edit_series(&mut object, id, edit)?,
        Change::Create(_) | Change::Keep | Change::Itip { .. } => unreachable!("refused in apply"),
    }
    let target = match action.change {
        Change::Answer(_) => {
            let events = object.master.iter().chain(&object.overrides);
            reply(&object, events, &action.account)
        }
        _ => whole(&mut object),
    };
    Ok(Outcome::put(object, vec![target]))
}

/// The occurrences from `id` on: the series ends before it, and a new series with the UID
/// `action.request` starts there with its overrides, RDATEs and EXDATEs. The new series
/// starts where the occurrence was shown: a THISANDFUTURE override before the cut moves it,
/// and the new series carries that shift. The new series is written first: a stop between
/// the two writes shows the later occurrences twice, never loses them, and a replay finds
/// the new UID already written.
fn following(object: &Object, master: &Event, id: &str, action: &Action) -> Result<Outcome> {
    let cut = Key::parse(id).ok_or_else(changed)?;
    let first = key_of(&master.when).ok_or_else(changed)?;
    let recurrence = master.recurrence.clone().ok_or_else(changed)?;
    // RDATEs can come before DTSTART: the series' first occurrence is the earliest.
    let earliest = recurrence
        .rdate
        .iter()
        .filter(|r| !recurrence.exdate.contains(r))
        .filter_map(|r| Key::parse(r))
        .chain([first])
        .min()
        .unwrap_or(first);
    if cut <= earliest {
        return all(object.clone(), Some(id), action);
    }
    if let Change::Answer(answer) = action.change {
        return answer_following(object.clone(), cut, answer, action);
    }
    // Per RRULE: the instances before the cut (RFC 5545 counts DTSTART as the first), and
    // whether the rule makes the cut. A cut at or before DTSTART leaves the rule whole to
    // the new series and only RDATEs to the old one.
    let mut old_rules = Vec::new();
    let mut new_rules = Vec::new();
    let mut makes_cut = cut == first;
    for text in &recurrence.rrule {
        if cut <= first {
            new_rules.push(text.clone());
            continue;
        }
        let made = |from: Key, to: Key| {
            rule_keys(master, text, from, to).map_err(|_| {
                rejected("This series is too long to split. Change it in the app that made it.")
            })
        };
        let mut before = made(first, cut)?;
        if before.first() != Some(&first) {
            before.insert(0, first);
        }
        let after = made(cut, next(cut))?;
        makes_cut |= after.contains(&cut);
        let Some(ICalendarValue::RecurrenceRule(mut rule)) = parse_rule(text) else {
            return Err(changed());
        };
        let used = u32::try_from(before.len()).unwrap_or(u32::MAX);
        let ends_before = rule.count.is_some_and(|count| count <= used)
            || rule
                .until
                .as_ref()
                .and_then(until_key)
                .is_some_and(|until| until < cut);
        if ends_before {
            old_rules.push(text.clone());
            continue;
        }
        let mut new = rule.clone();
        new.count = rule.count.map(|count| count - used);
        new_rules.push(new.to_string());
        rule.count = None;
        rule.until = until_value(before_cut(cut)?);
        old_rules.push(rule.to_string());
    }
    let mut old = object.clone();
    let old_master = old.master.as_mut().ok_or_else(changed)?;
    let old_recurrence = old_master.recurrence.as_mut().ok_or_else(changed)?;
    old_recurrence.rrule = old_rules;
    let earlier = |key: &String| Key::parse(key).is_some_and(|k| k < cut);
    old_recurrence.rdate.retain(earlier);
    old_recurrence.exdate.retain(earlier);
    if cut <= first {
        // DTSTART is always an instance (RFC 5545); here it is after the cut.
        old_recurrence.exdate.push(first.to_string());
    }
    // Above every event of the series: guests keep the overrides after the cut until this
    // REQUEST replaces their copy.
    old_master.sequence = raise(highest(object))?;
    old.overrides
        .retain(|o| o.recurrence_id.as_ref().is_some_and(earlier));
    let edit = match &action.change {
        Change::Edit(edit) => edit,
        _ => {
            let targets = vec![whole(&mut old)];
            return Ok(Outcome::put(old, targets));
        }
    };
    if !makes_cut {
        return Err(rejected(
            "This occurrence was added to the series by date. Change it alone, or the whole series.",
        ));
    }
    if action.request.trim().is_empty() {
        return Err(invalid("Invalid edit identifier."));
    }
    // The new master: a copy of the THISANDFUTURE override at the cut (it becomes the start,
    // not an override) or of the one that moves the cut, else of the master; at the cut's
    // original position first, then moved to where the occurrence was shown.
    let at_cut = object
        .overrides
        .iter()
        .position(|o| o.recurrence_id.as_deref() == Some(id) && o.this_and_future());
    let range = match at_cut {
        Some(index) => Some((index, object.overrides[index].when.clone())),
        None => ranged(master, &object.overrides, id),
    };
    let mut start = match &range {
        Some((index, _)) => object.overrides[*index].clone(),
        None => master.clone(),
    };
    start.uid = action.request.clone();
    start.recurrence_id = None;
    start.set_this_and_future(false);
    start.when = when_at(master, id).ok_or_else(changed)?;
    start.sequence = 0;
    let later = |key: &String| !earlier(key);
    let mut new_recurrence = recurrence;
    new_recurrence.rrule = new_rules;
    new_recurrence.rdate.retain(later);
    new_recurrence.exdate.retain(later);
    start.recurrence = Some(new_recurrence);
    let overrides = object
        .overrides
        .iter()
        .enumerate()
        .filter(|(index, o)| Some(*index) != at_cut && o.recurrence_id.as_ref().is_some_and(later))
        .map(|(_, o)| o)
        .cloned()
        .map(|mut o| {
            o.uid = action.request.clone();
            o
        })
        .collect();
    let original = start.when.clone();
    let mut new = object.with_events(Some(start), overrides);
    let mut cut_id = id.to_owned();
    if let Some((_, shifted)) = &range {
        let shift = move_series(&mut new, &original, shifted, false)?;
        cut_id = shift.key_text(id)?;
    }
    // Guests have no copy of the new series yet: its SEQUENCE stays where it starts.
    change_series(&mut new, Some(&cut_id), edit)?;
    let targets = vec![whole(&mut old), whole(&mut new)];
    Ok(Outcome {
        edits: vec![ObjectEdit::Create(new), ObjectEdit::Put(old)],
        targets,
    })
}

/// At most this many occurrences take an answer to the following ones (Google's limit of a
/// finite series).
const MAX_ANSWERS: usize = 730;

/// A guest's answer from `cut` on: their own PARTSTAT on each occurrence from there, as
/// overrides. Only the organizer splits a series, so the series stays one object. A series
/// without an end has no last occurrence: the person answers it whole or one at a time.
fn answer_following(
    mut object: Object,
    cut: Key,
    answer: Rsvp,
    action: &Action,
) -> Result<Outcome> {
    let master = object.master.clone().ok_or_else(changed)?;
    let recurrence = master.recurrence.clone().ok_or_else(changed)?;
    let endless =
        || rejected("This series has no end. Answer this occurrence or the whole series.");
    let mut keys: Vec<Key> = Vec::new();
    for text in &recurrence.rrule {
        let Some(ICalendarValue::RecurrenceRule(rule)) = parse_rule(text) else {
            return Err(changed());
        };
        if rule.count.is_none() && rule.until.is_none() {
            return Err(endless());
        }
        let end = match cut {
            Key::Instant(ms) => Key::Instant(ms.saturating_add(100 * 366 * 86_400_000)),
            Key::Date(date) => Key::Date(
                date.checked_add_days(chrono::Days::new(100 * 366))
                    .ok_or_else(changed)?,
            ),
        };
        let first = key_of(&master.when).ok_or_else(changed)?;
        // A COUNT counts from DTSTART: the walk starts there.
        let made = rule_keys(&master, text, first.min(cut), end).map_err(|_| too_many())?;
        keys.extend(made.into_iter().filter(|k| *k >= cut));
    }
    keys.extend(recurrence.rdate.iter().filter_map(|r| Key::parse(r)));
    keys.extend(
        (object.overrides.iter()).filter_map(|o| o.recurrence_id.as_deref().and_then(Key::parse)),
    );
    let excluded = |k: &Key| recurrence.exdate.iter().any(|x| Key::parse(x) == Some(*k));
    keys.retain(|k| *k >= cut && !excluded(k));
    keys.sort();
    keys.dedup();
    if keys.len() > MAX_ANSWERS {
        return Err(too_many());
    }
    let mut answered = Vec::new();
    for key in keys {
        let id = key.to_string();
        let index = match (object.overrides.iter())
            .position(|o| o.recurrence_id.as_deref() == Some(id.as_str()))
        {
            Some(index) => index,
            None => {
                let made = made_override(&master, &object.overrides, &id).ok_or_else(changed)?;
                object.overrides.push(made);
                object.overrides.len() - 1
            }
        };
        if respond(&mut object.overrides[index], &action.account, answer) {
            answered.push(id);
        }
    }
    if answered.is_empty() {
        return Err(not_a_guest());
    }
    object
        .overrides
        .sort_by(|a, b| a.recurrence_id.cmp(&b.recurrence_id));
    let events = (object.overrides.iter()).filter(|o| {
        o.recurrence_id
            .as_ref()
            .is_some_and(|id| answered.contains(id))
    });
    let target = reply(&object, events, &action.account);
    Ok(Outcome::put(object, vec![target]))
}

fn too_many() -> Error {
    rejected(
        "This series has too many occurrences to answer at once. Answer it whole or one at a time.",
    )
}

/// The key of a series' start.
fn key_of(when: &When) -> Option<Key> {
    match when {
        When::Timed { start, .. } => Some(Key::Instant(*start)),
        When::AllDay { start, .. } => date_from_string(start).map(Key::Date),
    }
}

/// The smallest key after `key`.
fn next(key: Key) -> Key {
    match key {
        Key::Instant(ms) => Key::Instant(ms + 1000),
        Key::Date(date) => Key::Date(date.succ_opt().unwrap_or(date)),
    }
}

/// The inclusive UNTIL that ends a series just before `cut`: a second before it, or the day
/// before.
fn before_cut(cut: Key) -> Result<Key> {
    match cut {
        Key::Instant(ms) => Ok(Key::Instant(ms - 1000)),
        Key::Date(date) => date.pred_opt().map(Key::Date).ok_or_else(changed),
    }
}

/// An edit of one event: an override, a single event, or an override of an invitation. A
/// change raises its SEQUENCE once: guests' calendars (and a server that schedules) take an
/// update only when it is newer than what they have (RFC 5546 2.1.4, HB-196 L5).
fn edit_event(event: &mut Event, edit: &EventEdit) -> Result<()> {
    let before = event.clone();
    if let Some(title) = &edit.title {
        event.title = title.clone();
    }
    if let Some(when) = &edit.when {
        event.when = when.clone();
    }
    change_guests(event, edit);
    if *event != before {
        event.sequence = raise(before.sequence)?;
    }
    Ok(())
}

/// An edit of the master and the overrides (`change_series`). Each event that it changes
/// gets a SEQUENCE above the one it had, as in [`edit_event`].
fn edit_series(object: &mut Object, id: Option<&str>, edit: &EventEdit) -> Result<()> {
    let before: Vec<Event> = object
        .master
        .iter()
        .chain(&object.overrides)
        .cloned()
        .collect();
    change_series(object, id, edit)?;
    let after = object.master.iter_mut().chain(&mut object.overrides);
    for (event, was) in after.zip(&before) {
        if *event != *was && event.sequence == was.sequence {
            event.sequence = raise(was.sequence)?;
        }
    }
    Ok(())
}

/// A title or guest change reaches each override that had the master's value; a change of
/// time moves the series by the change of the occurrence at `id` (the master's own start
/// without one), with RDATEs, EXDATEs, UNTIL and the overrides' RECURRENCE-IDs
/// (Thunderbird's `onStartDateChange`).
fn change_series(object: &mut Object, id: Option<&str>, edit: &EventEdit) -> Result<()> {
    let master = object.master.as_mut().ok_or_else(changed)?;
    if let Some(title) = &edit.title {
        for event in object.overrides.iter_mut() {
            if event.title == master.title {
                event.title = title.clone();
            }
        }
        master.title = title.clone();
    }
    // The editor sends the master's guest list. An override that dropped a guest keeps it
    // dropped: only guests new to the series reach the overrides (HB-192).
    let invited = |guest: &String| {
        let is = |email: &str| email.eq_ignore_ascii_case(guest.trim());
        master.attendees.iter().any(|a| is(&a.person.email))
            || master.organizer.as_ref().is_some_and(|o| is(&o.email))
    };
    let added = EventEdit {
        guests: edit
            .guests
            .iter()
            .filter(|g| !invited(g))
            .cloned()
            .collect(),
        ..edit.clone()
    };
    for event in object.overrides.iter_mut() {
        change_guests(event, &added);
    }
    change_guests(master, edit);
    let Some(new) = &edit.when else {
        return Ok(());
    };
    if master.recurrence.is_none() {
        if *new != master.when {
            master.when = new.clone();
            master.sequence = raise(master.sequence)?;
        }
        return Ok(());
    }
    let shown = match id {
        Some(id) => shown_at(master, &object.overrides, id).ok_or_else(changed)?,
        None => master.when.clone(),
    };
    if *new == shown {
        return Ok(());
    }
    let shift = move_series(object, &shown, new, true)?;
    // The occurrence acted on goes where the person put it, also when it was moved alone.
    if let Some(id) = id {
        let moved = shift.key_text(id)?;
        let acted = object
            .overrides
            .iter_mut()
            .find(|o| o.recurrence_id.as_deref() == Some(moved.as_str()));
        if let Some(event) = acted.filter(|e| e.when != *new) {
            event.when = new.clone();
            event.sequence = raise(event.sequence)?;
        }
    }
    Ok(())
}

/// Moves a series by the change from `shown` to `new`, with its RDATEs, EXDATEs, UNTIL and
/// the overrides' RECURRENCE-IDs. With `follow`, an override that was where the rules put it
/// moves too, and so does a THISANDFUTURE override (its shift is relative to the series); the
/// others keep their time.
fn move_series(object: &mut Object, shown: &When, new: &When, follow: bool) -> Result<Shift> {
    let master = object.master.as_mut().ok_or_else(changed)?;
    let shift = Shift::new(shown, new, &master.when)?;
    // Only THISANDFUTURE overrides move other occurrences: one search of them for each
    // override, not of all overrides.
    let ranges: Vec<Event> = object
        .overrides
        .iter()
        .filter(|o| o.this_and_future())
        .cloned()
        .collect();
    let unmoved: Vec<bool> = object
        .overrides
        .iter()
        .map(|o| {
            // Where the series puts the occurrence without this override: a THISANDFUTURE
            // shift before it counts.
            let original = o
                .recurrence_id
                .as_deref()
                .and_then(|id| made_override(master, &ranges, id))
                .map(|made| made.when);
            // A THISANDFUTURE shift is relative: its override moves with the series.
            follow && (original.as_ref() == Some(&o.when) || o.this_and_future())
        })
        .collect();
    let recurrence = master.recurrence.as_mut().ok_or_else(changed)?;
    let mut rules = Vec::new();
    for text in &recurrence.rrule {
        rules.push(shift.rule(text)?);
    }
    recurrence.rrule = rules;
    for key in recurrence
        .rdate
        .iter_mut()
        .chain(recurrence.exdate.iter_mut())
    {
        *key = shift.key_text(key)?;
    }
    for (event, unmoved) in object.overrides.iter_mut().zip(unmoved) {
        if let Some(id) = &mut event.recurrence_id {
            *id = shift.key_text(id)?;
        }
        if unmoved {
            event.when = shift.when(&event.when)?;
            event.sequence = raise(event.sequence)?;
        }
    }
    master.when = shift.when(&master.when)?;
    master.sequence = raise(master.sequence)?;
    Ok(shift)
}

/// A move of a series: every start moves by the wall-clock change of one occurrence, in the
/// new zone, and every occurrence gets the new length.
enum Shift {
    Timed {
        from: TimeZone,
        to: TimeZone,
        zone: String,
        change: TimeDelta,
        /// The change of the wall-clock date, also for less than a day (23:00 to 01:00).
        days: i64,
        length: i64,
    },
    Dates {
        days: i64,
        length: i64,
    },
}

impl Shift {
    fn new(shown: &When, new: &When, series: &When) -> Result<Self> {
        let kind = |when: &When| matches!(when, When::Timed { .. });
        if kind(shown) != kind(new) || kind(new) != kind(series) {
            return Err(rejected(
                "Hyperbox cannot change a repeating event between whole-day and timed. Change one occurrence, or make a new event.",
            ));
        }
        let bad = || invalid("Choose a valid start and end for this event.");
        match (shown, new, series) {
            (
                When::Timed { start: was, .. },
                When::Timed {
                    start,
                    end,
                    timezone,
                },
                When::Timed { timezone: old, .. },
            ) => {
                let from = zone(old).ok_or_else(bad)?;
                let to = zone(timezone).ok_or_else(bad)?;
                let (before, after) = (
                    wall(*was, &from).ok_or_else(bad)?,
                    wall(*start, &to).ok_or_else(bad)?,
                );
                Ok(Self::Timed {
                    from,
                    to,
                    zone: timezone.clone(),
                    change: after - before,
                    days: (after.date() - before.date()).num_days(),
                    length: end - start,
                })
            }
            (When::AllDay { start: was, .. }, When::AllDay { start, end }, When::AllDay { .. }) => {
                let date = |text: &str| date_from_string(text).ok_or_else(bad);
                Ok(Self::Dates {
                    days: (date(start)? - date(was)?).num_days(),
                    length: (date(end)? - date(start)?).num_days(),
                })
            }
            _ => Err(bad()),
        }
    }

    fn key(&self, key: Key) -> Option<Key> {
        match (self, key) {
            (
                Self::Timed {
                    from, to, change, ..
                },
                Key::Instant(ms),
            ) => {
                let moved: NaiveDateTime = wall(ms, from)?.checked_add_signed(*change)?;
                Some(Key::Instant(resolve(moved, to)?))
            }
            (Self::Dates { days, .. }, Key::Date(date)) => Some(Key::Date(
                date.checked_add_signed(Duration::try_days(*days)?)?,
            )),
            _ => None,
        }
    }

    fn key_text(&self, text: &str) -> Result<String> {
        Key::parse(text)
            .and_then(|key| self.key(key))
            .map(|key| key.to_string())
            .ok_or_else(changed)
    }

    /// `when` moved, with the new length.
    fn when(&self, when: &When) -> Result<When> {
        let moved = match (self, when) {
            (Self::Timed { zone, length, .. }, When::Timed { start, .. }) => {
                match self.key(Key::Instant(*start)) {
                    Some(Key::Instant(start)) => Some(When::Timed {
                        start,
                        end: start + length,
                        timezone: zone.clone(),
                    }),
                    _ => None,
                }
            }
            (Self::Dates { length, .. }, When::AllDay { start, .. }) => {
                let first = date_from_string(start).map(Key::Date);
                match first.and_then(|key| self.key(key)) {
                    Some(Key::Date(first)) => first
                        .checked_add_signed(Duration::try_days(*length).unwrap_or_default())
                        .map(|last| When::AllDay {
                            start: date_to_string(first),
                            end: date_to_string(last),
                        }),
                    _ => None,
                }
            }
            _ => None,
        };
        moved.ok_or_else(changed)
    }

    /// An RRULE for the moved series: its UNTIL moves too, and a weekly rule's weekdays move
    /// with a move to another day. A rule with other day or time lists cannot follow a move.
    fn rule(&self, text: &str) -> Result<String> {
        let Some(ICalendarValue::RecurrenceRule(mut rule)) = parse_rule(text) else {
            return Err(changed());
        };
        let (days, time) = match self {
            Self::Timed { days, change, .. } => (*days, change.num_seconds() % 86_400 != 0),
            Self::Dates { days, .. } => (*days, false),
        };
        let time_lists =
            !(rule.byhour.is_empty() && rule.byminute.is_empty() && rule.bysecond.is_empty());
        let day_lists = !(rule.bymonthday.is_empty()
            && rule.byyearday.is_empty()
            && rule.byweekno.is_empty()
            && rule.bymonth.is_empty()
            && rule.bysetpos.is_empty());
        let weekly = rule.freq == ICalendarFrequency::Weekly
            && rule.byday.iter().all(|day| day.ordwk.is_none());
        let refuse = (time && time_lists)
            || (days != 0 && (day_lists || (!rule.byday.is_empty() && !weekly)));
        if refuse {
            return Err(rejected(
                "This series repeats by a pattern that a move would break. Change its repeat rule, or change one occurrence.",
            ));
        }
        for day in &mut rule.byday {
            day.weekday = weekday_after(day.weekday, days);
        }
        if let Some(until) = &rule.until {
            let moved = until_key(until)
                .and_then(|key| self.key(key))
                .ok_or_else(changed)?;
            rule.until = until_value(moved);
        }
        Ok(rule.to_string())
    }
}

fn weekday_after(day: ICalendarWeekday, days: i64) -> ICalendarWeekday {
    use ICalendarWeekday::*;
    const WEEK: [ICalendarWeekday; 7] = [
        Sunday, Monday, Tuesday, Wednesday, Thursday, Friday, Saturday,
    ];
    let index = WEEK.iter().position(|d| *d == day).unwrap_or(0) as i64;
    WEEK[(index + days).rem_euclid(7) as usize]
}

/// Adds the editor's guests and removes the ones it removed; never the organizer.
fn change_guests(event: &mut Event, edit: &EventEdit) {
    let organizer = event.organizer.as_ref().map(|o| o.email.to_lowercase());
    let is = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    event.attendees.retain(|attendee| {
        let email = &attendee.person.email;
        let removed = edit.removed_guests.iter().any(|r| is(r.trim(), email))
            && !edit.guests.iter().any(|g| is(g.trim(), email));
        !removed || organizer.as_deref().is_some_and(|o| is(o, email))
    });
    for guest in &edit.guests {
        let guest = guest.trim();
        let known = event.attendees.iter().any(|a| is(&a.person.email, guest));
        let own = organizer.as_deref().is_some_and(|o| is(o, guest));
        if !known && !own {
            event
                .attendees
                .push(Attendee::new(Person::new(guest, ""), PartStat::NeedsAction));
        }
    }
}

/// Sets the account's answer; `false` when the account is not a guest of the event.
fn respond(event: &mut Event, account: &str, answer: Rsvp) -> bool {
    let me = event
        .attendees
        .iter_mut()
        .find(|a| a.person.email.eq_ignore_ascii_case(account.trim()));
    match me {
        Some(attendee) => {
            attendee.status = match answer {
                Rsvp::Yes => PartStat::Accepted,
                Rsvp::Maybe => PartStat::Tentative,
                Rsvp::No => PartStat::Declined,
                Rsvp::Unanswered => PartStat::NeedsAction,
            };
            true
        }
        None => false,
    }
}

fn not_a_guest() -> Error {
    rejected("This account is not a guest of this event.")
}
