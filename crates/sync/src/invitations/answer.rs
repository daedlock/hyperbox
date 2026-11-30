//! The account's answer to its copy of an invitation: the path the parent module text names,
//! and the REPLY it sends by mail.

use hyperbox_core::contract::calendar::{
    Change, EventAction, ItipMethod, LocalChange, Rsvp, Scope,
};
use hyperbox_core::contract::model::AccountId;
use hyperbox_core::contract::store::{ObjectCopy, Store};
use hyperbox_core::contract::{Error, Result};
use hyperbox_ical::itip::{self, Method, Target};
use hyperbox_ical::{Object, PartStat};

use super::{FLOATING, copy, holder};
use crate::OutboxId;
use crate::db::State;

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
            // An event of another organizer with the same UID is never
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
