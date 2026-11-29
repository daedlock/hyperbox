//! iTIP messages from mail on the account's calendar (contract v16d, P-19, HB-199): a REPLY
//! or CANCEL that came by mail, and the account's own answer to an invitation that Hyperbox
//! writes to its calendar. Only a server without scheduling (`Scheduling::Imip`) needs this:
//! another server or provider applies the message itself, and the action ends with nothing
//! sent. While the source does not know yet who schedules (`None`: CalDAV asks at its first
//! list and write, ADR 0006 v16c), the action waits and is tried again.
//!
//! The message goes through `hyperbox_ical::itip::receive` into the provider's copy as the
//! changes sent so far left it (`ObjectCopy::Sent`; the copy's ORGANIZER keeps no SENT-BY for
//! the check, and the written result gets it back: `itip::keep_delegate`), and the result is
//! written at that copy's revision. A newer copy (CalDAV 412) takes the message again, at most
//! [`TRIES`] times; then the action waits as a server fault.
//! A result that does not change the copy is not written, so a replay after a cut writes
//! nothing twice. An answer of No (PARTSTAT=DECLINED) removes the account's copy. A guest's
//! REPLY changes only a copy that the account organizes, never its own guest copy. When the
//! calendar takes nothing of the account's answer (its server schedules itself, or the copy
//! there is not the invitation's), the queue file says so (`Invitation::calendar`).

use hyperbox_core::contract::calendar::{
    CalendarObject, CalendarSource, ItipMethod, QueuedAction, Scheduling, WriteResult,
};
use hyperbox_core::contract::store::ObjectCopy;
use hyperbox_core::contract::{Error, Result};
use hyperbox_ical::itip::{self, Holder, Method, Receipt, Received};
use hyperbox_ical::{Object, PartStat};

use super::{Taken, address, build, object};
use crate::account::Worker;

/// How many newer copies one send takes the message into before it waits.
const TRIES: usize = 3;

/// Floating times of a message are read in UTC, as `invitations.rs` reads them.
const FLOATING: &str = "UTC";

/// What one copy needs after the message.
enum Next {
    /// The message changes nothing.
    Nothing,
    /// The copy holds the result already.
    Same,
    Put(String),
    Delete,
}

pub(super) async fn send(
    worker: &Worker,
    source: &dyn CalendarSource,
    queued: &QueuedAction,
    method: ItipMethod,
    ics: &str,
    sender: &str,
) -> Result<Taken> {
    match source.capabilities().scheduling {
        Scheduling::Imip => {}
        Scheduling::None => {
            return Err(Error::Server {
                message: "Hyperbox does not know yet who sends this calendar's invitations.".into(),
                retry_after: None,
            });
        }
        Scheduling::Provider | Scheduling::Server => {
            not_written(worker, queued, method, sender).await?;
            return Ok(Taken::Applied(None));
        }
    }
    let incoming = message(method, ics)?;
    let own = address(worker).await?;
    let mut copy = stored(worker, queued).await?;
    let (calendar, request) = (
        queued.action.calendar.as_str(),
        queued.action.request.as_str(),
    );
    for _ in 0..TRIES {
        let now_ms = worker.clock.now_ms();
        let written = match next(copy.as_ref(), method, &incoming, sender, &own, now_ms)? {
            Next::Same => return Ok(Taken::Applied(None)),
            Next::Nothing => {
                not_written(worker, queued, method, sender).await?;
                return Ok(Taken::Applied(None));
            }
            Next::Put(text) => {
                let object = match &copy {
                    Some(copy) => CalendarObject {
                        raw: Some(text),
                        ..copy.clone()
                    },
                    None => CalendarObject {
                        uid: incoming.uid.clone(),
                        revision: None,
                        handle: String::new(),
                        raw: Some(text),
                        master: None,
                        overrides: Vec::new(),
                    },
                };
                source.put(calendar, &object, copy.as_ref(), request).await
            }
            Next::Delete => {
                let copy = copy.as_ref().expect("a delete has a copy");
                let revision = copy.revision.as_deref().unwrap_or_default();
                source.delete(calendar, &copy.uid, revision).await
            }
        };
        // A copy that is gone takes nothing.
        match written {
            Err(Error::NotFound(_)) => return Ok(Taken::Applied(None)),
            Ok(WriteResult::Applied(written)) => return Ok(Taken::Applied(Some(written))),
            Ok(WriteResult::Conflict(newer)) => copy = Some(*newer),
            Err(error) => return Err(error),
        }
    }
    Err(Error::Server {
        message: "The event changed again while Hyperbox wrote it.".into(),
        retry_after: None,
    })
}

/// The account's answer (a REQUEST that Hyperbox queued) left nothing on the calendar.
async fn not_written(
    worker: &Worker,
    queued: &QueuedAction,
    method: ItipMethod,
    sender: &str,
) -> Result<()> {
    if method != ItipMethod::Request {
        return Ok(());
    }
    let account = worker.account;
    let (uid, organizer) = (queued.action.uid.clone(), sender.to_owned());
    let calendar = queued.action.calendar.clone();
    (worker.db)
        .call(move |s| {
            s.queue
                .invitation_not_written(account, &uid, &organizer, &calendar)
        })
        .await
}

/// The queued message. Hyperbox wrote it, so text it cannot read is refused for good.
fn message(method: ItipMethod, ics: &str) -> Result<Object> {
    let unusable = || Error::Rejected("Hyperbox cannot read this invitation.".into());
    let mut message = itip::read(ics.as_bytes(), FLOATING).map_err(|_| unusable())?;
    if message.method != method_of(method) || message.objects.len() != 1 {
        return Err(unusable());
    }
    Ok(message.objects.remove(0))
}

fn method_of(method: ItipMethod) -> Method {
    match method {
        ItipMethod::Request => Method::Request,
        ItipMethod::Reply => Method::Reply,
        ItipMethod::Cancel => Method::Cancel,
    }
}

/// The provider's copy after the changes sent so far; `None` when there is none.
async fn stored(worker: &Worker, queued: &QueuedAction) -> Result<Option<CalendarObject>> {
    let (calendar, uid) = (queued.calendar, queued.key.uid.clone());
    let stored = worker
        .db
        .call(move |db| db.store.calendar_object(calendar, &uid, ObjectCopy::Sent))
        .await?;
    stored.map(|(info, items)| build(info, items)).transpose()
}

/// What `copy` needs after the message `incoming` from `sender`.
fn next(
    copy: Option<&CalendarObject>,
    method: ItipMethod,
    incoming: &Object,
    sender: &str,
    own: &str,
    now_ms: i64,
) -> Result<Next> {
    let unwritable = || Error::Rejected("Hyperbox cannot write this event.".into());
    let parsed = match copy {
        Some(copy) => Some(object::parsed(copy).ok_or_else(unwritable)?),
        None => None,
    };
    let trusted = parsed.as_ref().map(|c| itip::trust(c, None));
    let organizer = trusted.as_ref().and_then(itip::organizer_of_object);
    let holder = match organizer {
        Some(organizer) if same(&organizer, own) => Holder::Organizer,
        _ => Holder::Attendee,
    };
    // A guest's answer goes to the organizer's copy only (HB-199 review 1, L1).
    if method == ItipMethod::Reply && holder != Holder::Organizer {
        return Ok(Next::Nothing);
    }
    let receipt = Receipt { holder, now_ms };
    let method = method_of(method);
    let gone = || match copy {
        Some(_) => Next::Delete,
        None => Next::Nothing,
    };
    Ok(
        match itip::receive(trusted.as_ref(), method, incoming, sender, receipt) {
            Received::Updated { object, .. } => {
                if method == Method::Request && own_answer(&object, own) == Some(PartStat::Declined)
                {
                    return Ok(gone());
                }
                let text = object.to_ics().ok_or_else(unwritable)?;
                match trusted.and_then(|t| t.to_ics()) {
                    Some(before) if before == text => Next::Same,
                    _ => match &parsed {
                        Some(copy) => {
                            let kept = itip::keep_delegate(&object, copy);
                            Next::Put(kept.to_ics().ok_or_else(unwritable)?)
                        }
                        None => Next::Put(text),
                    },
                }
            }
            Received::Removed => gone(),
            Received::Unchanged(_) => Next::Nothing,
        },
    )
}

/// The account's own answer on the copy.
fn own_answer(object: &Object, own: &str) -> Option<PartStat> {
    let mut attendees = (object.master.iter().chain(&object.overrides)).flat_map(|e| &e.attendees);
    attendees
        .find(|a| same(&a.person.email, own))
        .map(|a| a.status)
}

/// Whether two calendar addresses are one (`mailto:` and case do not count).
fn same(a: &str, b: &str) -> bool {
    let bare = |text: &str| {
        let text = text.trim();
        match text.get(..7) {
            Some(scheme) if scheme.eq_ignore_ascii_case("mailto:") => text[7..].trim().to_owned(),
            _ => text.to_owned(),
        }
    };
    bare(a).eq_ignore_ascii_case(&bare(b))
}
