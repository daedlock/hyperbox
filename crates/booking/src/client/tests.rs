//! The client against a fake HTTP server (wiremock): the paths, the auth, the bodies and the
//! error kinds. No real service, no real accounts.

use std::sync::Arc;

use hyperbox_core::contract::Error;
use serde_json::json;
use wiremock::matchers::{body_json, header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::wire::HttpWire;

async fn client(server: &MockServer) -> Client {
    let wire = HttpWire::insecure_for_tests(&server.uri()).unwrap();
    Client::new(Arc::new(wire)).with_key("test-key")
}

#[tokio::test]
async fn sign_up_sends_no_key_and_reads_the_new_one() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v1/hosts"))
        .and(body_json(json!({
            "slug": "hossam", "name": "Hossam", "email": "host@example.com", "timezone": "Europe/Berlin"
        })))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({
            "hostId": "h1", "apiKey": "key-1", "url": "https://book.example.com/hossam"
        })))
        .expect(1)
        .mount(&server)
        .await;
    let wire = HttpWire::insecure_for_tests(&server.uri()).unwrap();
    let anonymous = Client::new(Arc::new(wire));
    let done = anonymous
        .sign_up(&SignUp {
            slug: "hossam".into(),
            name: "Hossam".into(),
            email: "host@example.com".into(),
            timezone: "Europe/Berlin".into(),
            locale: None,
        })
        .await
        .unwrap();
    assert_eq!(done.api_key, "key-1");
    assert!(!format!("{done:?}").contains("key-1"));
    let request = &server.received_requests().await.unwrap()[0];
    assert!(request.headers.get("authorization").is_none());
}

#[tokio::test]
async fn calls_with_auth_carry_the_key_and_need_one() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/host"))
        .and(header("authorization", "Bearer test-key"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "h1", "slug": "hossam", "name": "Hossam", "email": "host@example.com",
            "timezone": "Europe/Berlin", "welcome": "", "avatarUrl": null, "brandColor": null,
            "notifyEmail": true, "url": "https://book.example.com/hossam", "locale": "en"
        })))
        .mount(&server)
        .await;
    let host = client(&server).await.host().await.unwrap();
    assert_eq!(host.slug, "hossam");
    assert!(host.notify_email);

    let wire = HttpWire::insecure_for_tests(&server.uri()).unwrap();
    let failure = Client::new(Arc::new(wire)).host().await.unwrap_err();
    assert!(matches!(failure.error, Error::Auth(_)));
}

#[tokio::test]
async fn slug_check_and_lists_read_bare_or_wrapped_answers() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/slug-check"))
        .and(query_param("slug", "hossam"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "free": false, "suggestions": ["hossam-1", "hossam-saraya"]
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/event-types"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "eventTypes": [{
                "id": "et1", "slug": "intro-call", "title": "Intro call", "description": "",
                "secret": false, "active": true, "kind": "standard", "position": 0,
                "url": "https://book.example.com/hossam/intro-call",
                "config": { "durations": [20], "defaultDuration": 20, "scheduleId": "s1" }
            }]})),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/schedules"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([{
            "id": "s1", "name": "Working hours", "timezone": "Europe/Berlin",
            "weekly": [[], [[540, 1020]], [], [], [], [], []], "overrides": { "2026-12-24": [] }
        }])))
        .mount(&server)
        .await;
    let c = client(&server).await;
    let check = c.slug_check("hossam").await.unwrap();
    assert!(!check.free);
    assert_eq!(check.suggestions.len(), 2);
    let types = c.event_types().await.unwrap();
    assert_eq!(types[0].config.default_duration, 20);
    assert_eq!(
        types[0].config.min_notice, 240,
        "missing fields take the service default"
    );
    let schedules = c.schedules().await.unwrap();
    assert_eq!(schedules[0].overrides["2026-12-24"], Vec::<Range>::new());
}

#[tokio::test]
async fn a_taken_link_comes_back_on_its_field() {
    let server = MockServer::start().await;
    Mock::given(method("PUT"))
        .and(path("/api/v1/event-types/et1"))
        .respond_with(ResponseTemplate::new(409).set_body_json(json!({
            "error": "slug_taken", "message": "The link intro-call is taken", "field": "slug"
        })))
        .mount(&server)
        .await;
    let event_type = EventType {
        id: "et1".into(),
        slug: "intro-call".into(),
        title: "Intro call".into(),
        ..Default::default()
    };
    let failure = client(&server)
        .await
        .put_event_type(&event_type)
        .await
        .unwrap_err();
    assert!(failure.is("slug_taken"));
    assert_eq!(failure.field.as_deref(), Some("slug"));
    assert_eq!(failure.text(), "The link intro-call is taken");
    assert!(!failure.retries());
}

#[tokio::test]
async fn connections_send_the_credential_and_never_echo_it_in_errors() {
    let server = MockServer::start().await;
    Mock::given(method("PUT"))
        .and(path("/api/v1/connections/7"))
        .and(body_json(json!({
            "kind": "google", "account": "host@example.com",
            "refreshToken": "events-token", "readRefreshToken": "read-token"
        })))
        .respond_with(ResponseTemplate::new(422).set_body_json(json!({
            "error": "invalid", "message": "Google did not accept this calendar access.", "field": "refreshToken"
        })))
        .mount(&server)
        .await;
    let failure = client(&server)
        .await
        .put_connection(
            "7",
            &Credential::Google {
                account: "host@example.com".into(),
                refresh_token: "events-token".into(),
                read_refresh_token: Some("read-token".into()),
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(failure.error, Error::Invalid(_)));
    assert_eq!(failure.field.as_deref(), Some("refreshToken"));
    assert!(!failure.text().contains("token"));
}

#[tokio::test]
async fn bookings_pages_actions_and_changes() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/bookings"))
        .and(query_param("view", "canceled"))
        .and(query_param("q", "lina"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "bookings": [{ "id": "b1", "status": "canceled", "name": "Lina Haddad",
                           "email": "lina@example.com", "start": "2026-11-27T13:00:00Z",
                           "end": "2026-11-27T13:30:00Z", "canceledBy": "invitee" }],
            "cursor": "next"
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/v1/bookings/b1/cancel"))
        .and(body_json(json!({ "message": "Sorry, something came up." })))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "booking": {
            "id": "b1", "status": "canceled" } })),
        )
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/v1/bookings/b1/ask-reschedule"))
        .and(body_json(json!({})))
        .respond_with(ResponseTemplate::new(204))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/changes"))
        .and(query_param("since", "41"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "changes": [{ "seq": 42, "type": "created", "bookingId": "b2", "at": "2026-11-25T10:00:00Z" }],
            "seq": 42
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/bookings.csv"))
        .and(query_param("view", "past"))
        .respond_with(
            ResponseTemplate::new(200).set_body_string("name,email\nLina,lina@example.com\n"),
        )
        .mount(&server)
        .await;
    let c = client(&server).await;
    let page = c
        .bookings(&BookingQuery {
            view: View::Canceled,
            q: "lina".into(),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(page.cursor.as_deref(), Some("next"));
    assert_eq!(page.bookings[0].canceled_by, Some(CanceledBy::Invitee));
    let canceled = c.cancel("b1", " Sorry, something came up. ").await.unwrap();
    assert_eq!(canceled.unwrap().status, BookingStatus::Canceled);
    assert_eq!(c.ask_reschedule("b1", "").await.unwrap(), None);
    let changes = c.changes(41).await.unwrap();
    assert_eq!(changes.changes[0].kind, ChangeKind::Created);
    assert_eq!(changes.seq, 42);
    let csv = c.bookings_csv(View::Past).await.unwrap();
    assert!(csv.starts_with(b"name,email"));
}

#[tokio::test]
async fn busy_and_down_services_retry_but_refusals_do_not() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/connections"))
        .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "7"))
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/api/v1/schedules/s1"))
        .respond_with(ResponseTemplate::new(409).set_body_json(json!({
            "error": "in_use", "message": "An event type uses this schedule."
        })))
        .mount(&server)
        .await;
    let c = client(&server).await;
    let busy = c.connections().await.unwrap_err();
    assert!(matches!(
        busy.error,
        Error::Server {
            retry_after: Some(7),
            ..
        }
    ));
    assert!(busy.retries());
    let refused = c.delete_schedule("s1").await.unwrap_err();
    assert_eq!(
        refused.error,
        Error::Rejected("An event type uses this schedule.".into())
    );

    // Nothing listens: offline, and the text names neither the host nor the key.
    let wire = HttpWire::insecure_for_tests("http://127.0.0.1:9").unwrap();
    let down = Client::new(Arc::new(wire))
        .with_key("test-key")
        .host()
        .await
        .unwrap_err();
    assert!(matches!(down.error, Error::Offline(_)));
    assert_eq!(down.text(), crate::error::UNREACHABLE);
}

#[tokio::test]
async fn unreadable_answers_are_server_errors_not_panics() {
    let server = MockServer::start().await;
    for (p, body) in [
        ("/api/v1/host", "not json"),
        ("/api/v1/calendars", "{\"calendars\": 5}"),
        ("/api/v1/changes", "[1,2,3]"),
    ] {
        Mock::given(method("GET"))
            .and(path(p))
            .respond_with(ResponseTemplate::new(200).set_body_string(body))
            .mount(&server)
            .await;
    }
    let c = client(&server).await;
    assert!(matches!(
        c.host().await.unwrap_err().error,
        Error::Server { .. }
    ));
    assert!(matches!(
        c.calendars().await.unwrap_err().error,
        Error::Server { .. }
    ));
    assert!(matches!(
        c.changes(0).await.unwrap_err().error,
        Error::Server { .. }
    ));
}

#[tokio::test]
async fn an_id_from_the_service_cannot_reach_another_path() {
    let server = MockServer::start().await;
    Mock::given(method("DELETE"))
        .and(path("/api/v1/event-types/..%2Fhost"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    client(&server)
        .await
        .delete_event_type("../host")
        .await
        .unwrap();
}
