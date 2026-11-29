//! A guest's answer through `respond` (contract v16c): the account's own attendee entry only,
//! on the copy Google has now, by the item's key.
use hyperbox_core::contract::calendar::{CalendarSource, ItemKey, Rsvp, WriteResult};
use hyperbox_core::contract::{BoxFuture, Error, Result, source::TokenSource};
use hyperbox_gmail::calendar::{GoogleCalendar, GoogleCalendarSource};
use serde_json::{Value, json};
use std::sync::Arc;
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{body_json, header, method, path, query_param},
};

struct Token;
impl TokenSource for Token {
    fn access_token(&self) -> BoxFuture<'_, Result<String>> {
        Box::pin(async { Ok("testing".into()) })
    }
    fn invalidate(&self, _: &str) {}
}
const ME: &str = "guest@example.com";
const RID: &str = "20261107";

/// The account's calendar `cal`: its own (`owner`) or a shared one it may write (`writer`).
async fn source(server: &MockServer, role: &str) -> GoogleCalendarSource {
    Mock::given(path("/calendar/v3/users/me/calendarList"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "kind":"calendar#calendarList","items":[{"id":"cal","accessRole":role}]
        })))
        .mount(server)
        .await;
    let client = Arc::new(GoogleCalendar::new(Arc::new(Token), &server.uri()).unwrap());
    GoogleCalendarSource::new(client.clone(), client, ME)
}
fn route(id: &str) -> String {
    format!("/calendar/v3/calendars/cal/events/{id}")
}
/// The occurrence of 7 November of the series "master", or the master, from another organizer.
fn event(id: &str, tag: &str, answer: &str) -> Value {
    let mut e = json!({"id":id,"etag":tag,"start":{"date":"2026-11-07"},"end":{"date":"2026-11-08"},
        "organizer":{"email":"host@example.com"},
        "attendees":[{"email":ME,"self":true,"responseStatus":answer},
            {"email":"other@example.com","responseStatus":"accepted"}],
        "hangoutLink":"https://meet.google.com/abc-defg-hij"});
    if id != "master" {
        e["recurringEventId"] = json!("master");
        e["originalStartTime"] = json!({"date":RID});
    }
    e
}
async fn read(s: &MockServer, event: &Value) {
    Mock::given(method("GET"))
        .and(path(route(event["id"].as_str().unwrap())))
        .respond_with(ResponseTemplate::new(200).set_body_json(event))
        .mount(s)
        .await;
}
fn mine(answer: &str) -> Value {
    json!({"attendeesOmitted":true,"attendees":[{"email":ME,"responseStatus":answer}]})
}
async fn patch(s: &MockServer, e: &Value, updates: &str, status: u16, saved: Value) {
    Mock::given(method("PATCH"))
        .and(path(route(e["id"].as_str().unwrap())))
        .and(header("if-match", e["etag"].as_str().unwrap()))
        .and(query_param("sendUpdates", updates))
        .and(body_json(mine("accepted")))
        .respond_with(ResponseTemplate::new(status).set_body_json(saved))
        .expect(1)
        .mount(s)
        .await;
}
fn key(rid: Option<&str>) -> ItemKey {
    ItemKey {
        uid: "master".into(),
        recurrence_id: rid.map(Into::into),
    }
}
fn methods(requests: &[wiremock::Request]) -> Vec<String> {
    (requests.iter())
        .filter(|r| r.url.path().contains("/events"))
        .map(|r| r.method.to_string())
        .collect()
}

#[tokio::test]
async fn an_answer_sends_only_the_accounts_entry_by_the_items_key() {
    let server = MockServer::start().await;
    let google = source(&server, "owner").await;
    let id = format!("master_{RID}");
    let slot = event(&id, "\"s1\"", "needsAction");
    read(&server, &slot).await;
    patch(&server, &slot, "all", 200, event(&id, "\"s2\"", "accepted")).await;
    let written = google
        .respond("cal", &key(Some(RID)), Rsvp::Yes, true)
        .await
        .unwrap();
    let WriteResult::Applied(written) = written else {
        panic!("{written:?}")
    };
    // An occurrence leaves the series' revision and room to the next read.
    assert_eq!(written.revision, None);
    assert_eq!(written.conference, None);
    assert_eq!(written.items, [(key(Some(RID)), "\"s2\"".to_owned())]);
    server.verify().await;

    // The whole series, quietly: the master's new version and its room come back.
    server.reset().await;
    let google = source(&server, "owner").await;
    let master = event("master", "\"m1\"", "needsAction");
    read(&server, &master).await;
    patch(
        &server,
        &master,
        "none",
        200,
        event("master", "\"m2\"", "accepted"),
    )
    .await;
    let WriteResult::Applied(written) = google
        .respond("cal", &key(None), Rsvp::Yes, false)
        .await
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(written.revision.as_deref(), Some("\"m2\""));
    assert!(written.conference.is_some(), "the room stays");
    server.verify().await;
}

#[tokio::test]
async fn the_same_answer_sends_nothing_and_a_newer_copy_is_read_again() {
    let server = MockServer::start().await;
    let google = source(&server, "owner").await;
    read(&server, &event("master", "\"m1\"", "accepted")).await;
    google
        .respond("cal", &key(None), Rsvp::Yes, true)
        .await
        .unwrap();
    let sent = methods(&server.received_requests().await.unwrap());
    assert_eq!(sent, ["GET"], "already the answer");

    // Another device changed the event between the read and the PATCH, twice: the answer is
    // read again once, then waits for a retry (it never goes over a copy it did not read).
    server.reset().await;
    let google = source(&server, "owner").await;
    let master = event("master", "\"m1\"", "needsAction");
    read(&server, &master).await;
    Mock::given(method("PATCH"))
        .and(path(route("master")))
        .respond_with(ResponseTemplate::new(412))
        .expect(2)
        .mount(&server)
        .await;
    let result = google.respond("cal", &key(None), Rsvp::Yes, true).await;
    assert!(matches!(result, Err(Error::Server { .. })), "{result:?}");
    let sent = methods(&server.received_requests().await.unwrap());
    assert_eq!(sent, ["GET", "PATCH", "GET", "PATCH"]);
}

#[tokio::test]
async fn only_the_accounts_own_invitation_takes_an_answer() {
    // A guest listed on a shared writer copy cannot answer through it.
    let server = MockServer::start().await;
    let google = source(&server, "writer").await;
    read(&server, &event("master", "\"m1\"", "needsAction")).await;
    let result = google.respond("cal", &key(None), Rsvp::Yes, true).await;
    assert!(matches!(result, Err(Error::Rejected(_))), "{result:?}");
    // The organizer has no invitation to answer.
    server.reset().await;
    let google = source(&server, "owner").await;
    let mut own = event("master", "\"m1\"", "needsAction");
    own["organizer"] = json!({"email":ME,"self":true});
    read(&server, &own).await;
    let result = google.respond("cal", &key(None), Rsvp::Yes, true).await;
    assert!(matches!(result, Err(Error::Rejected(_))), "{result:?}");
    assert!(
        methods(&server.received_requests().await.unwrap())
            .iter()
            .all(|m| m == "GET")
    );
    // Gone: nothing to answer.
    server.reset().await;
    let google = source(&server, "owner").await;
    let result = google
        .respond("cal", &key(Some(RID)), Rsvp::Yes, true)
        .await;
    assert!(matches!(result, Err(Error::NotFound(_))), "{result:?}");
}
