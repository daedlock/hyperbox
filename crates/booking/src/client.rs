//! The Desktop API of the booking service (`services/booking/API.md`), one method per call.
//! The client keeps no state but the API key; the app keeps the key in the keyring.

use std::sync::Arc;

use hyperbox_core::contract::Error;
use reqwest::Method;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::error::{Failure, Result, from_answer};
use crate::model::*;
use crate::wire::{Reply, Request, Wire, segment};

#[derive(Clone)]
pub struct Client {
    wire: Arc<dyn Wire>,
    key: Option<Arc<str>>,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client")
            .field("signed_up", &self.key.is_some())
            .finish_non_exhaustive()
    }
}

impl Client {
    pub fn new(wire: Arc<dyn Wire>) -> Self {
        Self { wire, key: None }
    }

    /// The same service with this API key.
    pub fn with_key(&self, key: &str) -> Self {
        Self {
            wire: self.wire.clone(),
            key: Some(key.into()),
        }
    }

    pub fn has_key(&self) -> bool {
        self.key.is_some()
    }

    async fn call(
        &self,
        method: Method,
        path: String,
        query: Vec<(String, String)>,
        body: Option<Value>,
        auth: bool,
    ) -> Result<Reply> {
        let key = if auth {
            Some(
                self.key
                    .clone()
                    .ok_or_else(|| Failure::new(Error::Auth("Turn on booking first.".into())))?,
            )
        } else {
            None
        };
        let reply = self
            .wire
            .send(Request {
                method,
                path,
                query,
                body: body.map(|b| b.to_string().into_bytes()),
                key,
            })
            .await?;
        if reply.status.is_success() {
            Ok(reply)
        } else {
            Err(from_answer(reply.status, &reply.body, reply.retry_after))
        }
    }

    async fn get<T: DeserializeOwned>(
        &self,
        path: String,
        query: Vec<(String, String)>,
    ) -> Result<T> {
        let reply = self.call(Method::GET, path, query, None, true).await?;
        parse(&reply.body)
    }

    async fn send<T: DeserializeOwned>(
        &self,
        method: Method,
        path: String,
        body: Option<Value>,
    ) -> Result<T> {
        let reply = self.call(method, path, vec![], body, true).await?;
        parse(&reply.body)
    }

    async fn act(&self, method: Method, path: String, body: Option<Value>) -> Result<Reply> {
        self.call(method, path, vec![], body, true).await
    }

    // Sign-up and recovery (no auth).

    pub async fn sign_up(&self, request: &SignUp) -> Result<SignedUp> {
        let reply = self
            .call(
                Method::POST,
                "/api/v1/hosts".into(),
                vec![],
                Some(to_json(request)?),
                false,
            )
            .await?;
        parse(&reply.body)
    }

    pub async fn slug_check(&self, slug: &str) -> Result<SlugCheck> {
        let reply = self
            .call(
                Method::GET,
                "/api/v1/slug-check".into(),
                vec![("slug".into(), slug.into())],
                None,
                false,
            )
            .await?;
        parse(&reply.body)
    }

    pub async fn recover(&self, email: &str) -> Result<()> {
        self.call(
            Method::POST,
            "/api/v1/recover".into(),
            vec![],
            Some(json!({ "email": email })),
            false,
        )
        .await
        .map(drop)
    }

    /// The new API key; the old one stops working.
    pub async fn recover_confirm(&self, email: &str, code: &str) -> Result<String> {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Key {
            api_key: String,
        }
        let reply = self
            .call(
                Method::POST,
                "/api/v1/recover/confirm".into(),
                vec![],
                Some(json!({ "email": email, "code": code })),
                false,
            )
            .await?;
        parse::<Key>(&reply.body).map(|k| k.api_key)
    }

    // The host.

    pub async fn host(&self) -> Result<Host> {
        let reply = self.act(Method::GET, "/api/v1/host".into(), None).await?;
        one(&reply.body, "host")
    }

    pub async fn update_host(&self, patch: &HostPatch) -> Result<Host> {
        let reply = self
            .act(Method::PATCH, "/api/v1/host".into(), Some(to_json(patch)?))
            .await?;
        one(&reply.body, "host")
    }

    /// Turns booking off: the service deletes the host, the copied calendar access, the event
    /// types, the schedules and the future reminders.
    pub async fn delete_host(&self) -> Result<()> {
        self.act(Method::DELETE, "/api/v1/host".into(), None)
            .await
            .map(drop)
    }

    // Calendar access.

    /// `id` is the app's account id. The service checks the credential once.
    pub async fn put_connection(&self, id: &str, credential: &Credential) -> Result<Connection> {
        let reply = self
            .act(
                Method::PUT,
                format!("/api/v1/connections/{}", segment(id)),
                Some(to_json(credential)?),
            )
            .await?;
        one(&reply.body, "connection")
    }

    pub async fn delete_connection(&self, id: &str) -> Result<()> {
        self.act(
            Method::DELETE,
            format!("/api/v1/connections/{}", segment(id)),
            None,
        )
        .await
        .map(drop)
    }

    pub async fn connections(&self) -> Result<Vec<Connection>> {
        let reply = self
            .act(Method::GET, "/api/v1/connections".into(), None)
            .await?;
        list(&reply.body, "connections")
    }

    pub async fn connection_calendars(&self, id: &str) -> Result<Vec<RemoteCalendar>> {
        let reply = self
            .act(
                Method::GET,
                format!("/api/v1/connections/{}/calendars", segment(id)),
                None,
            )
            .await?;
        list(&reply.body, "calendars")
    }

    pub async fn put_calendars(&self, calendars: &[CalendarChoice]) -> Result<Vec<CalendarChoice>> {
        let reply = self
            .act(
                Method::PUT,
                "/api/v1/calendars".into(),
                Some(json!({ "calendars": calendars })),
            )
            .await?;
        list(&reply.body, "calendars")
    }

    pub async fn calendars(&self) -> Result<Vec<CalendarChoice>> {
        let reply = self
            .act(Method::GET, "/api/v1/calendars".into(), None)
            .await?;
        list(&reply.body, "calendars")
    }

    // Schedules and event types.

    pub async fn schedules(&self) -> Result<Vec<Schedule>> {
        let reply = self
            .act(Method::GET, "/api/v1/schedules".into(), None)
            .await?;
        list(&reply.body, "schedules")
    }

    pub async fn put_schedule(&self, schedule: &Schedule) -> Result<Schedule> {
        let reply = self
            .act(
                Method::PUT,
                format!("/api/v1/schedules/{}", segment(&schedule.id)),
                Some(to_json(schedule)?),
            )
            .await?;
        one(&reply.body, "schedule")
    }

    /// A schedule that an event type uses: `409`.
    pub async fn delete_schedule(&self, id: &str) -> Result<()> {
        self.act(
            Method::DELETE,
            format!("/api/v1/schedules/{}", segment(id)),
            None,
        )
        .await
        .map(drop)
    }

    pub async fn event_types(&self) -> Result<Vec<EventType>> {
        let reply = self
            .act(Method::GET, "/api/v1/event-types".into(), None)
            .await?;
        list(&reply.body, "eventTypes")
    }

    /// Creates or replaces. A link that another event type has: `409 slug_taken`.
    pub async fn put_event_type(&self, event_type: &EventType) -> Result<EventType> {
        let reply = self
            .act(
                Method::PUT,
                format!("/api/v1/event-types/{}", segment(&event_type.id)),
                Some(to_json(event_type)?),
            )
            .await?;
        one(&reply.body, "eventType")
    }

    pub async fn delete_event_type(&self, id: &str) -> Result<()> {
        self.act(
            Method::DELETE,
            format!("/api/v1/event-types/{}", segment(id)),
            None,
        )
        .await
        .map(drop)
    }

    /// A link that books once.
    pub async fn single_use(&self, id: &str) -> Result<String> {
        let reply = self
            .act(
                Method::POST,
                format!("/api/v1/event-types/{}/single-use", segment(id)),
                None,
            )
            .await?;
        url_of(&reply.body)
    }

    /// The free times of an event type (for "Share times").
    pub async fn slots(&self, id: &str, query: &SlotQuery) -> Result<Slots> {
        let mut pairs = vec![
            ("from".to_owned(), query.from.clone()),
            ("to".to_owned(), query.to.clone()),
            ("tz".to_owned(), query.timezone.clone()),
        ];
        if let Some(duration) = query.duration {
            pairs.push(("duration".into(), duration.to_string()));
        }
        self.get(format!("/api/v1/event-types/{}/slots", segment(id)), pairs)
            .await
    }

    pub async fn one_off(&self, request: &OneOff) -> Result<OneOffLink> {
        self.send(
            Method::POST,
            "/api/v1/one-off".into(),
            Some(to_json(request)?),
        )
        .await
    }

    // Bookings.

    pub async fn bookings(&self, query: &BookingQuery) -> Result<BookingPage> {
        let mut pairs = vec![("view".to_owned(), query.view.name().to_owned())];
        if !query.q.is_empty() {
            pairs.push(("q".into(), query.q.clone()));
        }
        if !query.event_type.is_empty() {
            pairs.push(("eventType".into(), query.event_type.clone()));
        }
        if let Some(cursor) = &query.cursor {
            pairs.push(("cursor".into(), cursor.clone()));
        }
        self.get("/api/v1/bookings".into(), pairs).await
    }

    pub async fn booking(&self, id: &str) -> Result<Booking> {
        let reply = self
            .act(
                Method::GET,
                format!("/api/v1/bookings/{}", segment(id)),
                None,
            )
            .await?;
        one(&reply.body, "booking")
    }

    /// The bookings of a view as CSV bytes.
    pub async fn bookings_csv(&self, view: View) -> Result<Vec<u8>> {
        let reply = self
            .call(
                Method::GET,
                "/api/v1/bookings.csv".into(),
                vec![("view".into(), view.name().into())],
                None,
                true,
            )
            .await?;
        Ok(reply.body)
    }

    /// Cancels, with a message for the invitee.
    pub async fn cancel(&self, id: &str, message: &str) -> Result<Option<Booking>> {
        self.booking_action(id, "cancel", message_body(message))
            .await
    }

    /// Moves it to `start` (ISO). The host's limits are not enforced; busy times still are.
    pub async fn reschedule(&self, id: &str, start: &str) -> Result<Option<Booking>> {
        self.booking_action(id, "reschedule", json!({ "start": start }))
            .await
    }

    /// Emails the invitee a link to pick a new time.
    pub async fn ask_reschedule(&self, id: &str, message: &str) -> Result<Option<Booking>> {
        self.booking_action(id, "ask-reschedule", message_body(message))
            .await
    }

    pub async fn approve(&self, id: &str, message: &str) -> Result<Option<Booking>> {
        self.booking_action(id, "approve", message_body(message))
            .await
    }

    pub async fn decline(&self, id: &str, message: &str) -> Result<Option<Booking>> {
        self.booking_action(id, "decline", message_body(message))
            .await
    }

    pub async fn update_booking(
        &self,
        id: &str,
        no_show: Option<bool>,
        host_note: Option<&str>,
    ) -> Result<Option<Booking>> {
        let mut body = serde_json::Map::new();
        if let Some(no_show) = no_show {
            body.insert("noShow".into(), no_show.into());
        }
        if let Some(note) = host_note {
            body.insert("hostNote".into(), note.into());
        }
        let reply = self
            .act(
                Method::PATCH,
                format!("/api/v1/bookings/{}", segment(id)),
                Some(Value::Object(body)),
            )
            .await?;
        Ok(maybe_booking(&reply.body))
    }

    async fn booking_action(&self, id: &str, action: &str, body: Value) -> Result<Option<Booking>> {
        let reply = self
            .act(
                Method::POST,
                format!("/api/v1/bookings/{}/{action}", segment(id)),
                Some(body),
            )
            .await?;
        Ok(maybe_booking(&reply.body))
    }

    /// The changes after `since` (a sequence number; 0 for all).
    pub async fn changes(&self, since: u64) -> Result<Changes> {
        self.get(
            "/api/v1/changes".into(),
            vec![("since".into(), since.to_string())],
        )
        .await
    }

    // Webhooks and insights.

    pub async fn webhooks(&self) -> Result<Vec<Webhook>> {
        let reply = self
            .act(Method::GET, "/api/v1/webhooks".into(), None)
            .await?;
        list(&reply.body, "webhooks")
    }

    pub async fn put_webhook(&self, webhook: &Webhook) -> Result<Webhook> {
        let reply = self
            .act(
                Method::PUT,
                format!("/api/v1/webhooks/{}", segment(&webhook.id)),
                Some(to_json(webhook)?),
            )
            .await?;
        one(&reply.body, "webhook")
    }

    pub async fn delete_webhook(&self, id: &str) -> Result<()> {
        self.act(
            Method::DELETE,
            format!("/api/v1/webhooks/{}", segment(id)),
            None,
        )
        .await
        .map(drop)
    }

    pub async fn insights(&self, from: &str, to: &str) -> Result<Insights> {
        self.get(
            "/api/v1/insights".into(),
            vec![("from".into(), from.into()), ("to".into(), to.into())],
        )
        .await
    }
}

fn message_body(message: &str) -> Value {
    let message = message.trim();
    if message.is_empty() {
        json!({})
    } else {
        json!({ "message": message })
    }
}

fn to_json(value: &impl Serialize) -> Result<Value> {
    serde_json::to_value(value).map_err(|_| {
        Failure::new(Error::Invalid(
            "Hyperbox could not write this booking change.".into(),
        ))
    })
}

fn unreadable() -> Failure {
    Failure::new(Error::Server {
        message: "The booking service sent an answer Hyperbox cannot read.".into(),
        retry_after: None,
    })
}

fn parse<T: DeserializeOwned>(body: &[u8]) -> Result<T> {
    serde_json::from_slice(body).map_err(|_| unreadable())
}

/// One item: bare, or inside `{ "<key>": … }`.
fn one<T: DeserializeOwned>(body: &[u8], key: &str) -> Result<T> {
    let value: Value = parse(body)?;
    let value = match value {
        Value::Object(mut map) if map.contains_key(key) => map.remove(key).unwrap_or(Value::Null),
        other => other,
    };
    serde_json::from_value(value).map_err(|_| unreadable())
}

/// A list: bare, or inside `{ "<key>": [ … ] }`.
fn list<T: DeserializeOwned>(body: &[u8], key: &str) -> Result<Vec<T>> {
    one(body, key)
}

fn url_of(body: &[u8]) -> Result<String> {
    #[derive(serde::Deserialize)]
    struct Url {
        url: String,
    }
    parse::<Url>(body).map(|u| u.url)
}

/// The booking an action answers with, when it sends one.
fn maybe_booking(body: &[u8]) -> Option<Booking> {
    one::<Booking>(body, "booking")
        .ok()
        .filter(|b| !b.id.is_empty())
}

#[cfg(test)]
mod tests;
