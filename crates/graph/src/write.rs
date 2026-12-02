//! Writes to one event (docs/adr/0016 D6). Every path names the calendar
//! (`/me/calendars/{calendar}/events/{id}`), so events of a calendar another person shared are
//! reached too.
//!
//! - Create: a POST with the caller's `transactionId`. Microsoft documents it only as a guard
//!   against "redundant POST operations" on client retries. ASSUMPTION, not verified on a real
//!   account (`examples/probe.rs` checks it): a create sent again after a lost answer gives
//!   the same event. Graph may instead refuse the second POST (`ErrorDuplicateTransactionId`),
//!   or forget the id after a while. So `put.rs` looks for the event that carries the
//!   `transactionId` ([`Event::transaction_id`], in a listing of the calendar's events: Graph
//!   cannot filter on it) before it sends a create again that this process sent, and after a
//!   refusal as a duplicate; it takes that event as made.
//! - Update and delete: `If-Match` on the event's `@odata.etag`. A 412 (or a 409 with
//!   `ErrorIrresolvableConflict`) is not an error: the write answers [`Write::Conflict`] with
//!   the server's copy, and the app resolves it.
//! - Delete: an event that is already gone (404, such as a second try after a lost answer) is
//!   [`Write::Applied`]: the delete's goal is reached.
//! - Answers to an invitation (`accept`, `tentativelyAccept`, `decline`) with `sendResponse`,
//!   and `cancel` for the organizer, which tells the attendees.
//! - An online meeting only when the calendar allows its provider; Graph cannot take one away.
//!
//! Graph has no "send updates" switch: a write to an event with attendees always tells them.

use reqwest::Method;
use serde_json::{Map, Value};

use crate::api::Request;
use crate::error::{self, Asked, Result};
use crate::event::{Draft, Event};
use crate::{Calendar, Graph};
use hyperbox_core::contract;

/// The longest transaction id this crate sends.
const MAX_TRANSACTION: usize = 128;

/// What a write did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Write<T> {
    Applied(T),
    /// The event changed on the server since `etag`: its copy now.
    Conflict(Box<Event>),
}

/// What a create POST did.
// It lives for one call only: a box would cost more than the size.
#[allow(clippy::large_enum_variant)]
pub(crate) enum Made {
    Event(Event),
    /// Graph refused it: an event with its `transactionId` exists. The refusal's error.
    Duplicate(error::Error),
}

/// An answer to an invitation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rsvp {
    Accept,
    Tentative,
    Decline,
}

impl Graph {
    /// Creates an event in `calendar`. `transaction`: the caller's idempotency key, the same
    /// for every try of this create (the queued action's id).
    pub async fn create(
        &self,
        calendar: &Calendar,
        draft: &Draft,
        transaction: &str,
    ) -> Result<Event> {
        match self.post(calendar, draft, transaction).await? {
            Made::Event(made) => Ok(made),
            Made::Duplicate(err) => Err(err),
        }
    }

    /// [`Graph::create`], with Graph's refusal of a known `transactionId` apart.
    pub(crate) async fn post(
        &self,
        calendar: &Calendar,
        draft: &Draft,
        transaction: &str,
    ) -> Result<Made> {
        if transaction.is_empty() || transaction.len() > MAX_TRANSACTION {
            return Err(contract::Error::Invalid("bad transaction id".into()));
        }
        meeting_allowed(calendar, draft)?;
        let mut body = draft.fields();
        body.insert("transactionId".into(), transaction.into());
        let url = self.api.url(&["me", "calendars", &calendar.id, "events"]);
        let request = Request::write(Method::POST, url, Some(Value::Object(body)));
        let answer = self.api.send(&request).await?;
        if answer.is_success() {
            let value = serde_json::from_slice(&answer.body).map_err(|_| error::unreadable())?;
            return Ok(Made::Event(event(value)?));
        }
        let duplicate = error::is_duplicate_transaction(answer.status, &answer.body);
        let err = self.api.failure(&answer, Asked::Write).await;
        if duplicate {
            return Ok(Made::Duplicate(err));
        }
        Err(err)
    }

    /// Changes event `id` of `calendar` from `previous` (the stored copy's fields) to `next`.
    /// A field that `previous` has and `next` has not is sent as Graph's empty value.
    pub async fn update(
        &self,
        calendar: &Calendar,
        id: &str,
        etag: &str,
        previous: &Draft,
        next: &Draft,
    ) -> Result<Write<Event>> {
        if previous.online_meeting.is_some() && next.online_meeting.is_none() {
            return Err(error::rejected(
                "an online meeting cannot be taken off an Outlook event",
            ));
        }
        meeting_allowed(calendar, next)?;
        let body = next
            .patch(previous)
            .ok_or_else(|| error::rejected("an Outlook event needs a start and an end"))?;
        let url = self.event_url(&calendar.id, id, None);
        let request = Request {
            if_match: Some(etag.into()),
            ..Request::write(Method::PATCH, url, Some(Value::Object(body)))
        };
        match self.conditional(&calendar.id, id, &request).await? {
            Write::Applied(value) => Ok(Write::Applied(event(value)?)),
            Write::Conflict(server) => Ok(Write::Conflict(server)),
        }
    }

    /// Deletes event `id` of `calendar` if it is still at `etag`. An event that is already
    /// gone is `Applied`.
    pub async fn delete(&self, calendar: &str, id: &str, etag: &str) -> Result<Write<()>> {
        let request = Request {
            if_match: Some(etag.into()),
            ..Request::write(Method::DELETE, self.event_url(calendar, id, None), None)
        };
        match self.conditional(calendar, id, &request).await {
            Ok(Write::Applied(_)) => Ok(Write::Applied(())),
            Ok(Write::Conflict(server)) => Ok(Write::Conflict(server)),
            Err(contract::Error::NotFound(_)) => Ok(Write::Applied(())),
            Err(err) => Err(err),
        }
    }

    /// Answers the invitation `id` of `calendar`. `notify`: the organizer gets the answer by
    /// mail.
    pub async fn respond(
        &self,
        calendar: &str,
        id: &str,
        answer: Rsvp,
        comment: Option<&str>,
        notify: bool,
    ) -> Result<()> {
        let action = match answer {
            Rsvp::Accept => "accept",
            Rsvp::Tentative => "tentativelyAccept",
            Rsvp::Decline => "decline",
        };
        let mut body = Map::new();
        body.insert("sendResponse".into(), notify.into());
        if let Some(comment) = comment {
            body.insert("comment".into(), comment.into());
        }
        self.action(calendar, id, action, body).await
    }

    /// Cancels the meeting `id` of `calendar` this person organizes: Graph removes it and
    /// tells the attendees.
    pub async fn cancel(&self, calendar: &str, id: &str, comment: Option<&str>) -> Result<()> {
        let mut body = Map::new();
        if let Some(comment) = comment {
            body.insert("comment".into(), comment.into());
        }
        self.action(calendar, id, "cancel", body).await
    }

    fn event_url(&self, calendar: &str, id: &str, action: Option<&str>) -> reqwest::Url {
        let mut segments = vec!["me", "calendars", calendar, "events", id];
        segments.extend(action);
        self.api.url(&segments)
    }

    async fn action(
        &self,
        calendar: &str,
        id: &str,
        action: &str,
        body: Map<String, Value>,
    ) -> Result<()> {
        let url = self.event_url(calendar, id, Some(action));
        let request = Request::write(Method::POST, url, Some(Value::Object(body)));
        let answer = self.api.send(&request).await?;
        if answer.is_success() {
            return Ok(());
        }
        Err(self.api.failure(&answer, Asked::Write).await)
    }

    /// A write with `If-Match`: the answer's body, or the server copy after a conflict.
    pub(crate) async fn conditional(
        &self,
        calendar: &str,
        id: &str,
        request: &Request,
    ) -> Result<Write<Value>> {
        let answer = self.api.send(request).await?;
        if answer.is_success() {
            let body = if answer.body.is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(&answer.body).map_err(|_| error::unreadable())?
            };
            return Ok(Write::Applied(body));
        }
        if error::is_conflict(answer.status, &answer.body) {
            return match self.event(calendar, id).await? {
                Some(server) => Ok(Write::Conflict(Box::new(server))),
                None => Err(contract::Error::NotFound(
                    "the event was deleted on the server".into(),
                )),
            };
        }
        Err(self.api.failure(&answer, Asked::Write).await)
    }
}

/// The draft's online meeting, if any, is one the calendar offers. Checked before sending:
/// Graph would make the event without the meeting.
fn meeting_allowed(calendar: &Calendar, draft: &Draft) -> Result<()> {
    match draft.online_meeting {
        Some(provider) if !calendar.meeting_providers.contains(&provider) => Err(error::rejected(
            "this calendar does not offer that kind of online meeting",
        )),
        _ => Ok(()),
    }
}

fn event(value: Value) -> Result<Event> {
    serde_json::from_value(value).map_err(|_| error::unreadable())
}
