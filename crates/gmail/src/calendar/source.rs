//! Google Calendar as a [`CalendarSource`] for one account (docs/adr/0011).
use super::{GoogleCalendar, RemoteCalendar};
use hyperbox_core::contract::{
    BoxFuture, Error, Result,
    calendar::{
        CalendarCapabilities, CalendarCursor, CalendarInfo, CalendarObject, CalendarPage,
        CalendarRange, CalendarSource, ConferenceKind, ItemKey, Rsvp, Scheduling, WriteResult,
    },
};
use std::sync::{Arc, RwLock};
use std::time::Duration;

pub struct GoogleCalendarSource {
    client: Arc<GoogleCalendar>,
    /// Reads the calendar list. The event write permission (`calendar.events`) does not
    /// cover it: with that client Google answers 403 and every change waited for a sign-in
    /// that could never help (2026-11-16).
    lookup: Arc<GoogleCalendar>,
    listed: RwLock<Option<Vec<RemoteCalendar>>>,
    /// The account's address: it decides who organizes an event.
    address: String,
}

impl GoogleCalendarSource {
    pub fn new(client: Arc<GoogleCalendar>, lookup: Arc<GoogleCalendar>, address: &str) -> Self {
        Self {
            client,
            lookup,
            listed: RwLock::default(),
            address: address.to_owned(),
        }
    }

    async fn calendar(&self, id: &str) -> Result<RemoteCalendar> {
        self.lookup
            .calendars()
            .await?
            .into_iter()
            .find(|c| c.id == id)
            .ok_or_else(|| Error::Rejected("This calendar is no longer available.".into()))
    }

    async fn listed_calendar(&self, calendar: &str) -> Result<RemoteCalendar> {
        if self
            .listed
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .is_none()
        {
            self.calendars().await?;
        }
        self.listed
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .and_then(|list| list.iter().find(|c| c.id == calendar).cloned())
            .ok_or_else(|| Error::Rejected("This calendar is no longer available.".into()))
    }

    async fn writable(&self, id: &str) -> Result<RemoteCalendar> {
        Some(self.calendar(id).await?)
            .filter(|c| c.writable)
            .ok_or_else(|| Error::Rejected("This calendar is no longer writable.".into()))
    }
}

/// What Google Calendar does (contract v15): it sends the invitations and makes Meet rooms.
pub fn capabilities() -> CalendarCapabilities {
    CalendarCapabilities {
        scheduling: Scheduling::Provider,
        conferences: vec![ConferenceKind::Meet],
        poll: Duration::from_secs(120),
        writes: true,
    }
}

impl CalendarSource for GoogleCalendarSource {
    fn capabilities(&self) -> CalendarCapabilities {
        capabilities()
    }

    fn calendars(&self) -> BoxFuture<'_, Result<Vec<CalendarInfo>>> {
        Box::pin(async move {
            let calendars = self.lookup.calendars().await?;
            *self.listed.write().unwrap_or_else(|e| e.into_inner()) = Some(calendars.clone());
            Ok(calendars
                .into_iter()
                .map(|c| CalendarInfo {
                    timezone: Some(c.timezone).filter(|z| !z.is_empty()),
                    remote_id: c.id,
                    name: c.name,
                    primary: c.primary,
                    writable: c.writable,
                    color: c.color,
                })
                .collect())
        })
    }

    fn changes<'a>(
        &'a self,
        calendar: &'a str,
        window: &'a CalendarRange,
        cursor: Option<&'a CalendarCursor>,
    ) -> BoxFuture<'a, Result<CalendarPage>> {
        Box::pin(async move {
            let calendar = self.listed_calendar(calendar).await?;
            self.client.changes(&calendar, window, cursor).await
        })
    }

    fn put<'a>(
        &'a self,
        calendar: &'a str,
        object: &'a CalendarObject,
        previous: Option<&'a CalendarObject>,
        request: &'a str,
    ) -> BoxFuture<'a, Result<WriteResult>> {
        Box::pin(async move {
            let calendar = self.writable(calendar).await?;
            self.client
                .put_object(&calendar, &self.address, object, previous, request)
                .await
        })
    }

    fn delete<'a>(
        &'a self,
        calendar: &'a str,
        uid: &'a str,
        revision: &'a str,
    ) -> BoxFuture<'a, Result<WriteResult>> {
        Box::pin(async move {
            let calendar = self.writable(calendar).await?;
            self.client
                .delete_object(&calendar, &self.address, uid, revision)
                .await
        })
    }

    fn respond<'a>(
        &'a self,
        calendar: &'a str,
        key: &'a ItemKey,
        answer: Rsvp,
        notify: bool,
    ) -> BoxFuture<'a, Result<WriteResult>> {
        Box::pin(async move {
            let calendar = self.writable(calendar).await?;
            self.client
                .respond_to(&calendar, &self.address, key, answer, notify)
                .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyperbox_core::contract::source::TokenSource;
    use serde_json::json;
    use wiremock::{Mock, MockServer, ResponseTemplate, matchers::path};

    struct Token;
    impl TokenSource for Token {
        fn access_token(&self) -> BoxFuture<'_, Result<String>> {
            Box::pin(async { Ok("fake".into()) })
        }
        fn invalidate(&self, _: &str) {}
    }

    #[tokio::test]
    async fn refresh_reads_the_calendar_list_once() {
        let server = MockServer::start().await;
        let client = Arc::new(GoogleCalendar::new(Arc::new(Token), &server.uri()).unwrap());
        let source = GoogleCalendarSource::new(client.clone(), client, "a@example.com");
        Mock::given(path("/calendar/v3/users/me/calendarList"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "kind":"calendar#calendarList","items":[
                    {"id":"a","accessRole":"owner"},{"id":"b","accessRole":"reader"}]
            })))
            .expect(1)
            .mount(&server)
            .await;
        for id in ["a", "b"] {
            Mock::given(path(format!("/calendar/v3/calendars/{id}/events")))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                    "kind":"calendar#events","items":[]
                })))
                .expect(1)
                .mount(&server)
                .await;
        }
        let range = CalendarRange {
            start_ms: 0,
            end_ms: 86400000,
            start_date: "1970-01-01".into(),
            end_date: "1970-01-02".into(),
        };
        for calendar in source.calendars().await.unwrap() {
            let page = source
                .changes(&calendar.remote_id, &range, None)
                .await
                .unwrap();
            assert!(!page.more);
        }
    }
}
