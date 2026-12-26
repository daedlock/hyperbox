//! The real service, its SQLite profile and the native week model, with Google on loopback
//! or as a [`FakeGoogle`] behind the calendar trait.
use super::*;
use crate::service::Mode;
use hyperbox_auth::{CALENDAR_EVENTS_SCOPE, CALENDAR_READONLY_SCOPE, Secrets, grants};
use hyperbox_backends::Backends;
use hyperbox_core::contract::calendar::{CalendarCapabilities, CalendarCursor, CalendarPage};
use hyperbox_core::contract::{
    BoxFuture,
    calendar::{
        CalendarInfo, CalendarItem, Coverage, Details, Event, EventAction, ItemKey, ItemKind,
        ObjectInfo, When, WriteResult,
    },
    model::{CredentialRef, MailBackend, ProfileId},
    store::Store,
};
use hyperbox_gmail::calendar::capabilities;
use hyperbox_store::SqliteStore;
use reqwest::Url;
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;
use wiremock::matchers::{
    body_string_contains, header, method, path, query_param, query_param_is_missing,
};
use wiremock::{Mock, MockServer, ResponseTemplate};

const ADDRESS: &str = "person@example.com";
const MONDAY: &str = "2026-11-09";
const EVENTS: &str = "/calendar/v3/calendars/staff/events";

fn response(body: Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(body)
}

async fn google(server: &MockServer) -> GoogleOAuth {
    let base = Url::parse(&server.uri()).unwrap();
    Mock::given(method("POST"))
        .and(path("/token"))
        .and(body_string_contains("grant_type=authorization_code"))
        .respond_with(response(json!({
            "access_token": "calendar-access", "refresh_token": "calendar-refresh",
            "expires_in": 3600, "token_type": "Bearer",
            "scope": format!("openid email {CALENDAR_READONLY_SCOPE}")
        })))
        .expect(1)
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/userinfo"))
        .and(header("Authorization", "Bearer calendar-access"))
        .respond_with(response(json!({"email": ADDRESS, "email_verified": true})))
        .expect(1)
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/calendar/v3/users/me/calendarList"))
        .and(header("Authorization", "Bearer calendar-access"))
        .respond_with(response(json!({
            "kind": "calendar#calendarList", "items": [{
                "id": "staff", "summary": "Staff", "accessRole": "reader", "timeZone": "UTC"
            }]
        })))
        .expect(1)
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path(EVENTS))
        .and(header("Authorization", "Bearer calendar-access"))
        .and(query_param_is_missing("pageToken"))
        .and(query_param("singleEvents", "false"))
        .respond_with(response(json!({
            "kind": "calendar#events", "nextPageToken": "second", "items": [{
                "id": "review", "summary": "Project review", "description": "<p>Read the draft.</p>",
                "start": {"dateTime": "2026-11-12T14:00:00Z"},
                "end": {"dateTime": "2026-11-12T14:30:00Z"}
            }]
        })))
        .expect(1)
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path(EVENTS))
        .and(header("Authorization", "Bearer calendar-access"))
        .and(query_param("pageToken", "second"))
        .respond_with(response(json!({
            "kind": "calendar#events", "nextSyncToken": "initial-cursor", "items": [{
                "id": "conference", "summary": "Conference", "start": {"date": "2026-11-11"},
                "end": {"date": "2026-11-13"}
            }]
        })))
        .expect(1)
        .mount(server)
        .await;

    oauth_for_base(base)
}

fn oauth_for_base(base: Url) -> GoogleOAuth {
    GoogleOAuth::new(
        GoogleClient::new(TEST_CLIENT, Some("test-secret".into())).unwrap(),
        Endpoints {
            authorize: base.join("/authorize").unwrap(),
            token: base.join("/token").unwrap(),
            userinfo: base.join("/userinfo").unwrap(),
            revoke: None,
        },
    )
    .unwrap()
}

async fn approve(consent: oneshot::Receiver<String>, permission: &str) {
    let consent = Url::parse(&consent.await.unwrap()).unwrap();
    let query: HashMap<_, _> = consent.query_pairs().into_owned().collect();
    assert_eq!(query["login_hint"], ADDRESS);
    assert!(query["scope"].split_whitespace().any(|s| s == permission));
    let mut redirect = Url::parse(&query["redirect_uri"]).unwrap();
    assert_eq!(redirect.host_str(), Some("127.0.0.1"));
    redirect
        .query_pairs_mut()
        .append_pair("code", "fake-code")
        .append_pair("state", &query["state"]);
    let browser = reqwest::Client::builder().no_proxy().build().unwrap();
    assert!(
        browser
            .get(redirect)
            .send()
            .await
            .unwrap()
            .status()
            .is_success()
    );
}

/// The person chose another Google account on the consent page: the typed error names both
/// addresses, the browser page says it, and nothing is saved.
#[test]
fn a_calendar_consent_with_another_google_account_is_wrong_account() {
    let dir = tempfile::tempdir().unwrap();
    let profile = Mode::Real {
        data: dir.path().to_owned(),
        offline: true,
    };
    let id = SqliteStore::open(dir.path().join("mail.sqlite"))
        .unwrap()
        .add_account(&gmail_imap(false))
        .unwrap();
    let service = Service::start(&profile).unwrap();
    service.runtime.block_on(async {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/token"))
            .respond_with(response(json!({
                "access_token": "calendar-access", "refresh_token": "calendar-refresh",
                "expires_in": 3600, "token_type": "Bearer",
                "scope": format!("openid email {CALENDAR_READONLY_SCOPE}")
            })))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/userinfo"))
            .respond_with(response(
                json!({"email": "other@example.com", "email_verified": true}),
            ))
            .expect(1)
            .mount(&server)
            .await;
        let oauth = oauth_for_base(Url::parse(&server.uri()).unwrap());
        let (_cancel, cancelled) = oneshot::channel();
        let (open, consent) = oneshot::channel();
        let base = server.uri();
        let grant = service.authorize_calendar_with(
            id,
            |url| open.send(url.to_owned()).unwrap(),
            cancelled,
            oauth,
            &base,
        );
        let (result, page) = tokio::join!(grant, redirect_page(consent));
        match result {
            Err(error @ ConsentError::WrongAccount { .. }) => {
                assert_eq!(
                    error.text(),
                    format!("You chose other@example.com. On the Google page, choose {ADDRESS}.")
                );
                assert!(!error.to_string().contains("example.com"), "a log line");
            }
            other => panic!("expected WrongAccount, got {other:?}"),
        }
        assert!(
            page.contains(&format!(
                "You signed in as other@example.com. Go back to Hyperbox and choose {ADDRESS} on \
                 the Google page."
            )),
            "{page}"
        );
        let secrets = service.secrets.as_ref().unwrap();
        let saved = secrets.load(id, SecretKind::CalendarRefreshToken).await;
        assert_eq!(saved.unwrap(), None);
        assert_eq!(service.account(id).unwrap().calendar, None);
        server.verify().await;
    });
}

/// The browser's redirect with a code; returns the page the loopback answered with.
async fn redirect_page(consent: oneshot::Receiver<String>) -> String {
    let consent = Url::parse(&consent.await.unwrap()).unwrap();
    let query: HashMap<_, _> = consent.query_pairs().into_owned().collect();
    let mut redirect = Url::parse(&query["redirect_uri"]).unwrap();
    redirect
        .query_pairs_mut()
        .append_pair("code", "fake-code")
        .append_pair("state", &query["state"]);
    let browser = reqwest::Client::builder().no_proxy().build().unwrap();
    browser
        .get(redirect)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap()
}

async fn read_week(service: &Service, account: AccountId) -> Value {
    read_week_of(service, account, MONDAY).await
}

async fn read_week_of(service: &Service, account: AccountId, start: &'static str) -> Value {
    let scope = format!("a:{}", account.0);
    let json = service
        .calendar_read(move |store| crate::calendar_week::read_week(store, start, &scope, "[]"))
        .await
        .unwrap();
    serde_json::from_str(&json).unwrap()
}

#[test]
fn calendar_grant_syncs_a_gmail_imap_account_and_the_week_reopens_offline() {
    let dir = tempfile::tempdir().unwrap();
    let profile = Mode::Real {
        data: dir.path().to_owned(),
        offline: true,
    };
    let id = SqliteStore::open(dir.path().join("mail.sqlite"))
        .unwrap()
        .add_account(&Account {
            settings: json!({"sync_days": 30}),
            ..gmail_imap(false)
        })
        .unwrap();

    let service = Service::start(&profile).unwrap();
    let week = service.runtime.block_on(async {
        let initial = read_week(&service, id).await;
        assert_eq!(initial["accounts"][0]["google"], true);
        assert_eq!(initial["accounts"][0]["connected"], false);
        let secrets = service.secrets.as_ref().unwrap();
        secrets
            .store(id, SecretKind::Password, "mail-password")
            .await
            .unwrap();

        let server = MockServer::start().await;
        let oauth = google(&server).await;
        let base = server.uri();
        let (_cancel, cancelled) = oneshot::channel();
        let (open, consent) = oneshot::channel();
        let grant = service.authorize_calendar_with(
            id,
            |url| open.send(url.to_owned()).unwrap(),
            cancelled,
            oauth,
            &base,
        );
        let (result, ()) = tokio::join!(grant, approve(consent, CALENDAR_READONLY_SCOPE));
        assert!(result.unwrap());
        let account = service.account(id).unwrap();
        // The week read's source: the read session that the grant opened on the fake.
        let source = service.backends.calendar(&account).unwrap();
        service
            .refresh_calendar_with(id, MONDAY, source.as_ref())
            .await
            .unwrap();
        assert_eq!(
            secrets
                .load(id, SecretKind::Password)
                .await
                .unwrap()
                .as_deref(),
            Some("mail-password")
        );
        assert_eq!(
            secrets
                .load(id, SecretKind::CalendarRefreshToken)
                .await
                .unwrap()
                .as_deref(),
            Some("calendar-refresh")
        );
        let account = service.account(id).unwrap();
        assert!(matches!(account.mail.backend, MailBackend::Imap(_)));
        assert_eq!(account.mail.credential, CredentialRef::Password);
        assert_eq!(account.settings, json!({"sync_days": 30}));
        // Contract v13: the typed record gets the calendar too, in memory and on disk.
        let calendar = Some(ServiceConfig::google_calendar());
        assert_eq!(account.calendar, calendar);
        let saved = SqliteStore::open(dir.path().join("mail.sqlite"))
            .unwrap()
            .accounts()
            .unwrap();
        assert_eq!(saved[0].calendar, calendar);

        let week = read_week(&service, id).await;
        assert_eq!(week["accounts"][0]["connected"], true);
        assert_eq!(week["accounts"][0]["calendars"][0]["name"], "Staff");
        let events = week["events"].as_array().unwrap();
        assert!(events.iter().any(|event| event["title"] == "Project review"
            && event["notes"].as_str().unwrap().trim() == "Read the draft."));
        assert!(events.iter().any(|event| event["title"] == "Conference"
            && event["allDay"] == true
            && event["span"] == 2));
        server.verify().await;
        // A week read is a snapshot that never sends a sync token (contract v15: the cursor
        // belongs to the engine's window); a broken read keeps the visible events.
        for available in [false, true] {
            server.reset().await;
            let list = json!({
                "kind": "calendar#calendarList",
                "items": [{"id":"staff", "summary":"Staff", "accessRole":"reader", "timeZone":"UTC"}]
            });
            // A snapshot retry reuses the list from this refresh.
            Mock::given(method("GET"))
                .and(path("/calendar/v3/users/me/calendarList"))
                .respond_with(response(list))
                .expect(1)
                .mount(&server)
                .await;
            Mock::given(method("GET"))
                .and(path(EVENTS))
                .and(query_param("syncToken", "initial-cursor"))
                .respond_with(ResponseTemplate::new(410))
                .expect(0)
                .mount(&server)
                .await;
            let full = if available {
                response(json!({
                    "kind": "calendar#events", "nextSyncToken": "recovered-cursor",
                    "items": [{
                        "id": "review", "summary": "Rescheduled review",
                        "start": {"dateTime": "2026-11-12T15:00:00Z"},
                        "end": {"dateTime": "2026-11-12T15:30:00Z"}
                    }]
                }))
            } else {
                ResponseTemplate::new(503)
            };
            Mock::given(method("GET"))
                .and(path(EVENTS))
                .and(query_param_is_missing("syncToken"))
                .respond_with(full)
                .expect(1)
                .mount(&server)
                .await;
            let outcome = service
                .refresh_calendar_with(id, MONDAY, source.as_ref())
                .await;
            if available {
                outcome.unwrap();
            } else {
                assert!(outcome.unwrap_err().is_transient());
                assert_eq!(read_week(&service, id).await, week);
            }
            server.verify().await;
        }
        let week = read_week(&service, id).await;
        assert_eq!(week["events"].as_array().unwrap().len(), 1);
        assert_eq!(week["events"][0]["title"], "Rescheduled review");
        service.engine.shutdown().await;
        week
    });
    drop(service);

    // A new runtime and a fresh in-memory keyring. The provider has already shut down.
    let restarted = Service::start(&profile).unwrap();
    assert_eq!(restarted.runtime.block_on(read_week(&restarted, id)), week);
    restarted.runtime.block_on(restarted.engine.shutdown());
}

/// Google refuses a grant of another client (`unauthorized_client`): such a grant counts as
/// missing, so the calendar asks for the permission again and Google gets no request.
#[test]
fn a_calendar_grant_of_another_client_counts_as_missing() {
    let dir = tempfile::tempdir().unwrap();
    let profile = Mode::Real {
        data: dir.path().to_owned(),
        offline: true,
    };
    let id = SqliteStore::open(dir.path().join("mail.sqlite"))
        .unwrap()
        .add_account(&gmail_imap(true))
        .unwrap();
    let service = Service::start(&profile).unwrap();
    service.runtime.block_on(async {
        let secrets = service.secrets.as_ref().unwrap();
        let old = "old-client.apps.example.com";
        for kind in [
            SecretKind::CalendarRefreshToken,
            SecretKind::CalendarWriteRefreshToken,
        ] {
            grants::keep(secrets.as_ref(), id, kind, "old-grant", old)
                .await
                .unwrap();
        }
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/token"))
            .respond_with(ResponseTemplate::new(400).set_body_json(json!({
                "error": "unauthorized_client"
            })))
            .expect(0)
            .mount(&server)
            .await;
        let base = server.uri();
        let oauth = oauth_for_base(Url::parse(&base).unwrap());
        let calendars = service.backends.calendars();
        let gone = |kind| async move { secrets.load(id, kind).await.unwrap().is_none() };
        assert!(matches!(
            calendars.reader(id, ADDRESS, oauth.clone(), &base).await,
            Err(Error::Auth(_))
        ));
        assert!(gone(SecretKind::CalendarRefreshToken).await);
        assert!(gone(SecretKind::CalendarRefreshTokenClient).await);
        // A read grant from before the client was recorded is used; the write grant is not.
        secrets
            .store(id, SecretKind::CalendarRefreshToken, "read-grant")
            .await
            .unwrap();
        assert!(matches!(
            calendars.writer(id, ADDRESS, oauth, &base).await,
            Err(Error::Auth(_))
        ));
        assert!(gone(SecretKind::CalendarWriteRefreshToken).await);
        assert!(gone(SecretKind::CalendarWriteRefreshTokenClient).await);
        assert!(!gone(SecretKind::CalendarRefreshToken).await);
        server.verify().await;
    });
}

#[test]
fn calendar_write_permission_is_requested_on_save_and_reused_without_changing_mail_or_read_access()
{
    let dir = tempfile::tempdir().unwrap();
    let profile = Mode::Real {
        data: dir.path().to_owned(),
        offline: true,
    };
    let id = SqliteStore::open(dir.path().join("mail.sqlite"))
        .unwrap()
        .add_account(&gmail_imap(true))
        .unwrap();
    let service = Service::start(&profile).unwrap();
    service.runtime.block_on(async {
        let secrets = service.secrets.as_ref().unwrap();
        for kind in [SecretKind::Password, SecretKind::CalendarRefreshToken] {
            secrets.store(id, kind, "existing-grant").await.unwrap();
        }
        let server = MockServer::start().await;
        let base = server.uri();
        let oauth = oauth_for_base(Url::parse(&base).unwrap());
        Mock::given(method("POST")).and(path("/token")).and(body_string_contains("grant_type=authorization_code")).respond_with(response(json!({
            "access_token":"write-only-events", "refresh_token":"saved-writer", "expires_in":3599,
            "scope":format!("openid email {CALENDAR_EVENTS_SCOPE}")
        }))).expect(1).mount(&server).await;
        Mock::given(method("GET"))
            .and(path("/userinfo"))
            .and(header("authorization", "Bearer write-only-events"))
            .respond_with(response(json!({"email":ADDRESS,"email_verified":true})))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path(EVENTS))
            .and(header("authorization", "Bearer write-only-events"))
            .respond_with(|req: &wiremock::Request| {
                let mut event = req.body_json::<Value>().unwrap();
                event["etag"] = json!("saved");
                response(event)
            })
            .expect(2)
            .mount(&server)
            .await;
        let create = |id: &str, title: &str| hyperbox_core::contract::calendar::CalendarObject {
            uid: id.into(),
            revision: None,
            handle: String::new(),
            raw: None,
            master: Some(CalendarItem {
                key: ItemKey {
                    uid: id.into(),
                    recurrence_id: None,
                },
                kind: ItemKind::Single,
                instance: None,
                event: Event {
                    title: title.into(),
                    when: When::Timed {
                        start: 0,
                        end: 60000,
                        timezone: "UTC".into(),
                    },
                    details: Details::default(),
                },
            }),
            overrides: Vec::new(),
        };
        // Before the permission: the queue waits for sign-in.
        assert!(matches!(
            service.backends.calendars().writer(id, ADDRESS, oauth.clone(), &base).await,
            Err(Error::Auth(_))
        ));
        let (cancel, cancelled) = oneshot::channel();
        cancel.send(()).unwrap();
        assert!(
            !service
                .authorize_calendar_writes_with(
                    id,
                    |_| panic!("already cancelled"),
                    cancelled,
                    oauth.clone(),
                    &base,
                )
                .await
                .unwrap()
        );
        let (_cancel, cancelled) = oneshot::channel();
        let (open, consent) = oneshot::channel();
        let allow = service.authorize_calendar_writes_with(
            id,
            |url| open.send(url.to_owned()).unwrap(),
            cancelled,
            oauth.clone(),
            &base,
        );
        let (result, ()) = tokio::join!(allow, approve(consent, CALENDAR_EVENTS_SCOPE));
        assert!(result.unwrap());
        // A write looks up the calendar first. The event permission does not cover the
        // calendar list (Google answers 403): the read grant reads it, the write grant writes.
        Mock::given(method("POST"))
            .and(path("/token"))
            .and(body_string_contains("grant_type=refresh_token"))
            .and(body_string_contains("existing-grant"))
            .respond_with(response(json!({"access_token":"read-access", "expires_in":3599})))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/calendar/v3/users/me/calendarList"))
            .and(header("authorization", "Bearer write-only-events"))
            .respond_with(ResponseTemplate::new(403).set_body_json(json!({"error":{"code":403,
                "errors":[{"reason":"insufficientPermissions"}]}})))
            .expect(0)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/calendar/v3/users/me/calendarList"))
            .and(header("authorization", "Bearer read-access"))
            .respond_with(response(json!({"kind":"calendar#calendarList","items":[{
                "id":"staff","summary":"Staff","accessRole":"owner","timeZone":"UTC"}]})))
            .expect(1..)
            .mount(&server)
            .await;
        let uid = "abcdefabcdefabcdefabcdefabcdefad";
        Mock::given(method("GET"))
            .and(path(format!("{EVENTS}/{uid}")))
            .and(header("authorization", "Bearer write-only-events"))
            .respond_with(response(json!({"kind":"calendar#event","id":uid,"etag":"\"7\"",
                "status":"confirmed","organizer":{"email":ADDRESS,"self":true},
                "start":{"dateTime":"2026-11-10T09:00:00Z"},"end":{"dateTime":"2026-11-10T10:00:00Z"}})))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("DELETE"))
            .and(path(format!("{EVENTS}/{uid}")))
            .and(header("authorization", "Bearer write-only-events"))
            .respond_with(ResponseTemplate::new(204))
            .expect(1)
            .mount(&server)
            .await;
        // The saved write grant is reused for every later change; each write looks up the
        // calendar with the read grant.
        for (event, title) in [
            ("abcdefabcdefabcdefabcdefabcdefab", "Review"),
            ("abcdefabcdefabcdefabcdefabcdefac", "Lunch"),
        ] {
            let writer = service
                .backends.calendars().writer(id, ADDRESS, oauth.clone(), &base)
                .await
                .unwrap();
            let made = writer.put("staff", &create(event, title), None, event).await;
            assert!(matches!(made, Ok(WriteResult::Applied(_))), "{made:?}");
        }
        let writer = service
            .backends.calendars().writer(id, ADDRESS, oauth.clone(), &base)
            .await
            .unwrap();
        let deleted = writer.delete("staff", uid, "\"7\"").await;
        assert!(matches!(deleted, Ok(WriteResult::Applied(_))), "{deleted:?}");
        assert_eq!(
            secrets
                .load(id, SecretKind::CalendarWriteRefreshToken)
                .await
                .unwrap()
                .as_deref(),
            Some("saved-writer")
        );
        for kind in [SecretKind::Password, SecretKind::CalendarRefreshToken] {
            assert_eq!(
                secrets.load(id, kind).await.unwrap().as_deref(),
                Some("existing-grant")
            );
        }
    });
}

type CalendarAnswers = HashMap<(String, Option<String>), VecDeque<Result<CalendarPage>>>;

/// Google Calendar behind the trait, for the read path. Each `changes` call takes the next
/// scripted page of its calendar and cursor.
#[derive(Default)]
struct FakeGoogle {
    calendars: Vec<CalendarInfo>,
    answers: std::sync::Mutex<CalendarAnswers>,
    /// Every `changes` call: the calendar and the cursor it was given.
    calls: std::sync::Mutex<Vec<(String, Option<String>)>>,
    delay: Duration,
}

impl FakeGoogle {
    fn new(calendars: &[&str]) -> Self {
        Self {
            calendars: calendars
                .iter()
                .enumerate()
                .map(|(i, id)| CalendarInfo {
                    remote_id: (*id).into(),
                    name: (*id).into(),
                    primary: i == 0,
                    writable: true,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    fn answer(&self, calendar: &str, cursor: Option<&str>, page: Result<CalendarPage>) {
        self.answers
            .lock()
            .unwrap()
            .entry((calendar.into(), cursor.map(Into::into)))
            .or_default()
            .push_back(page);
    }

    fn calls(&self) -> Vec<(String, Option<String>)> {
        std::mem::take(&mut self.calls.lock().unwrap())
    }
}

impl CalendarSource for FakeGoogle {
    fn capabilities(&self) -> CalendarCapabilities {
        capabilities()
    }

    fn calendars(&self) -> BoxFuture<'_, Result<Vec<CalendarInfo>>> {
        Box::pin(async { Ok(self.calendars.clone()) })
    }

    fn changes<'a>(
        &'a self,
        calendar: &'a str,
        _: &'a CalendarRange,
        cursor: Option<&'a CalendarCursor>,
    ) -> BoxFuture<'a, Result<CalendarPage>> {
        Box::pin(async move {
            tokio::time::sleep(self.delay).await;
            let key = (calendar.to_owned(), cursor.map(|c| c.0.clone()));
            self.calls.lock().unwrap().push(key.clone());
            self.answers
                .lock()
                .unwrap()
                .get_mut(&key)
                .and_then(VecDeque::pop_front)
                .unwrap_or_else(|| panic!("no answer for {key:?}"))
        })
    }
}

/// A `Window` page with these events (9:00 on Thursday of the test week). `more`: the cursor
/// of the next page; without it the page is the last, with the cursor "week".
fn page(titles: &[&str], more: Option<&str>) -> Result<CalendarPage> {
    let thursday = 1_794_474_000_000;
    let items: Vec<_> = titles
        .iter()
        .map(|title| {
            let uid = title.to_lowercase().replace(' ', "-");
            CalendarItem {
                key: ItemKey {
                    uid: uid.clone(),
                    recurrence_id: None,
                },
                kind: ItemKind::Single,
                instance: Some(uid),
                event: Event {
                    title: (*title).into(),
                    when: When::Timed {
                        start: thursday,
                        end: thursday + 1_800_000,
                        timezone: "UTC".into(),
                    },
                    details: Details::default(),
                },
            }
        })
        .collect();
    Ok(CalendarPage {
        objects: items
            .iter()
            .map(|i| ObjectInfo {
                uid: i.key.uid.clone(),
                revision: None,
                handle: i.key.uid.clone(),
                raw: None,
            })
            .collect(),
        items,
        removed: vec![],
        cursor: CalendarCursor(more.unwrap_or("week").into()),
        more: more.is_some(),
        coverage: Coverage::Window,
        skipped: 0,
    })
}

/// A service on an offline profile with one connected Google account.
fn offline_service(dir: &std::path::Path) -> (Service, AccountId) {
    let profile = Mode::Real {
        data: dir.to_owned(),
        offline: true,
    };
    let id = SqliteStore::open(dir.join("mail.sqlite"))
        .unwrap()
        .add_account(&gmail_api(true))
        .unwrap();
    (Service::start(&profile).unwrap(), id)
}

fn titles(week: &Value) -> Vec<&str> {
    let mut titles: Vec<_> = week["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| event["title"].as_str().unwrap())
        .collect();
    titles.sort_unstable();
    titles
}

/// Saves "Saved here" in `staff` on this device: a pending create that Google has not seen.
async fn save_here(service: &Service, id: AccountId) {
    let calendar = service
        .calendar_write(move |store| {
            let info = CalendarInfo {
                remote_id: "staff".into(),
                name: "Staff".into(),
                primary: true,
                writable: true,
                ..Default::default()
            };
            store.save_calendar(id, &info, 1)
        })
        .await
        .unwrap();
    service
        .calendar_write(move |store| {
            use hyperbox_core::contract::calendar::{Change, NewEvent, Scope};
            let (start, end) = (1_794_492_000_000, 1_794_493_800_000);
            let action = EventAction {
                request: "saved-here".into(),
                calendar: "staff".into(),
                uid: "saved-here".into(),
                etag: String::new(),
                series: None,
                scope: Scope::This,
                change: Change::Create(NewEvent {
                    id: "saved-here".into(),
                    title: "Saved here".into(),
                    when: hyperbox_store::calendar::When::Timed {
                        start,
                        end,
                        timezone: "UTC".into(),
                    },
                    guests: Vec::new(),
                    add_meet: false,
                    repeat: None,
                }),
            };
            let row = hyperbox_store::calendar::CalendarEvent {
                calendar,
                uid: "saved-here".into(),
                title: "Saved here".into(),
                when: hyperbox_store::calendar::When::Timed {
                    start,
                    end,
                    timezone: "UTC".into(),
                },
                details: Default::default(),
            };
            store.queue_calendar_action(
                calendar,
                &action,
                hyperbox_store::calendar_queue::LocalChange::Save(&[row]),
            )
        })
        .await
        .unwrap();
}

/// The app starts offline on the store of a schema 13 build (the events in `calendar_events`,
/// no item yet) and its week shows the same events.
#[test]
fn app_starts_offline_after_upgrade_with_its_events() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite");
    let id = {
        let mut store = SqliteStore::open(&path).unwrap();
        let id = store.add_account(&gmail_api(true)).unwrap();
        store
            .save_calendar(
                id,
                &CalendarInfo {
                    remote_id: "staff".into(),
                    name: "Staff".into(),
                    primary: true,
                    writable: true,
                    ..Default::default()
                },
                1,
            )
            .unwrap();
        id
    };
    // Back to schema 13: its events table and range tokens, as that build filled them, no
    // typed account columns (schema 16), `provider` with the old settings (schema 18), and
    // none of what a later schema adds (a migration that runs again fails on it).
    let thursday = 1_794_474_000_000;
    let occurrence = serde_json::to_string(&Details {
        occurrence: hyperbox_core::contract::calendar::Occurrence::Instance,
        series_id: "standup".into(),
        original_start_ms: Some(thursday),
        ..Details::default()
    })
    .unwrap();
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch(
        "CREATE TABLE calendar_events (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            calendar INTEGER NOT NULL REFERENCES calendars(id) ON DELETE CASCADE,
            uid TEXT NOT NULL,
            title TEXT NOT NULL,
            starts_ms INTEGER,
            ends_ms INTEGER,
            starts_date TEXT,
            ends_date TEXT,
            timezone TEXT,
            details TEXT NOT NULL DEFAULT '{}',
            UNIQUE(calendar, uid));
         DROP TABLE calendar_cursors;
         CREATE TABLE calendar_sync_tokens (
            calendar INTEGER NOT NULL REFERENCES calendars(id) ON DELETE CASCADE,
            start_ms INTEGER NOT NULL,
            end_ms INTEGER NOT NULL,
            start_date TEXT NOT NULL,
            end_date TEXT NOT NULL,
            token TEXT NOT NULL,
            PRIMARY KEY(calendar, start_ms, end_ms, start_date, end_date)
         ) WITHOUT ROWID;
         INSERT INTO calendar_sync_tokens SELECT id, 0, 1, '2026-11-09', '2026-11-16', 'tok'
            FROM calendars;
         DROP TABLE oauth_grants;
         ALTER TABLE calendar_actions DROP COLUMN recurrence_id;
         ALTER TABLE calendars DROP COLUMN picked_color;
         ALTER TABLE accounts DROP COLUMN profile;
         ALTER TABLE accounts DROP COLUMN identities;
         ALTER TABLE accounts DROP COLUMN mail;
         ALTER TABLE accounts DROP COLUMN submit;
         ALTER TABLE accounts DROP COLUMN calendar;
         ALTER TABLE accounts DROP COLUMN semantics;
         ALTER TABLE accounts ADD COLUMN provider TEXT NOT NULL DEFAULT 'gmail';
         UPDATE accounts SET settings = '{\"google_calendar\":true}';
         ALTER TABLE messages DROP COLUMN bcc_list;
         ALTER TABLE messages DROP COLUMN list_post;
         ALTER TABLE messages DROP COLUMN smime;
         ALTER TABLE threads DROP COLUMN smime;
         DROP TABLE calendar_reminders_fired;
         DROP TABLE calendar_seen;
         DROP TABLE calendar_seen_horizons;
         PRAGMA user_version = 13;",
    )
    .unwrap();
    conn.execute(
        "INSERT INTO calendar_events(calendar, uid, title, starts_ms, ends_ms, starts_date,
            ends_date, timezone, details)
         SELECT c.id, e.* FROM calendars c, (
            SELECT 'standup_20261112T090000Z', 'Standup', ?1, ?1 + 1800000, NULL, NULL, 'UTC', ?2
            UNION ALL SELECT 'review', 'Review', ?1 + 18000000, ?1 + 21600000, NULL, NULL,
                'Europe/Berlin', '{\"recurringInstance\":false}'
            UNION ALL SELECT 'offsite', 'Offsite', NULL, NULL, '2026-11-13', '2026-11-14', NULL, '{}'
            UNION ALL SELECT 'later', 'Next week', NULL, NULL, '2026-11-17', '2026-11-18', NULL, '{}'
         ) e",
        rusqlite::params![thursday, occurrence],
    )
    .unwrap();
    drop(conn);

    let profile = Mode::Real {
        data: dir.path().to_owned(),
        offline: true,
    };
    let service = Service::start(&profile).unwrap();
    service.runtime.block_on(async {
        let week = read_week(&service, id).await;
        assert_eq!(titles(&week), ["Offsite", "Review", "Standup"]);
        let standup = week["events"]
            .as_array()
            .unwrap()
            .iter()
            .find(|event| event["title"] == "Standup")
            .unwrap();
        assert_eq!(standup["startMs"], thursday);
        assert_eq!(standup["seriesId"], "standup");
        service.engine.shutdown().await;
    });
    let conn = rusqlite::Connection::open(&path).unwrap();
    let version: u32 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    let tokens: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE name = 'calendar_sync_tokens'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!((version, tokens), (hyperbox_store::SCHEMA_VERSION, 0));
    let account = &service.accounts()[0];
    assert_eq!(account.calendar, Some(ServiceConfig::google_calendar()));
    assert_eq!(account.settings, json!({}));
}

#[test]
fn one_failing_calendar_does_not_stop_the_account() {
    let dir = tempfile::tempdir().unwrap();
    let (service, id) = offline_service(dir.path());
    service.runtime.block_on(async {
        let google = FakeGoogle::new(&["staff", "denied", "gone"]);
        google.answer("staff", None, page(&["Standup"], None));
        google.answer("denied", None, Err(Error::Rejected("forbidden".into())));
        google.answer("gone", None, Err(Error::NotFound("gone".into())));
        let outcome = service.refresh_calendar_with(id, MONDAY, &google).await;
        assert_eq!(
            outcome.unwrap(),
            Refresh::Synced {
                failed: vec!["denied".into(), "gone".into()],
            }
        );
        assert_eq!(titles(&read_week(&service, id).await), ["Standup"]);
        service.engine.shutdown().await;
    });
}

/// A week outside the window is read as a snapshot (contract v15). Cut on page 2, nothing of
/// it lands; the unsent create stays; the next read replaces the week; the window's cursor is
/// never touched by a week read.
#[test]
fn a_week_read_cut_on_page_2_lands_nothing_and_keeps_the_window_cursor() {
    let dir = tempfile::tempdir().unwrap();
    let (service, id) = offline_service(dir.path());
    service.runtime.block_on(async {
        let google = FakeGoogle::new(&["staff"]);
        google.answer("staff", None, page(&["Review"], None));
        service
            .refresh_calendar_with(id, MONDAY, &google)
            .await
            .unwrap();
        let raw = rusqlite::Connection::open(dir.path().join("mail.sqlite")).unwrap();
        raw.execute(
            "INSERT INTO calendar_cursors(calendar, cursor) SELECT id, 'window' FROM calendars",
            [],
        )
        .unwrap();
        let window_cursor = || -> String {
            raw.query_row("SELECT cursor FROM calendar_cursors", [], |r| r.get(0))
                .unwrap()
        };
        save_here(&service, id).await;
        google.answer("staff", None, page(&["Half read"], Some("page-2")));
        google.answer(
            "staff",
            Some("page-2"),
            Err(Error::Server {
                message: "busy".into(),
                retry_after: None,
            }),
        );
        let outcome = service.refresh_calendar_with(id, MONDAY, &google).await;
        assert!(outcome.unwrap_err().is_transient());
        assert_eq!(
            titles(&read_week(&service, id).await),
            ["Review", "Saved here"]
        );
        google.answer("staff", None, page(&["Review moved"], None));
        assert_eq!(
            service
                .refresh_calendar_with(id, MONDAY, &google)
                .await
                .unwrap(),
            Refresh::Synced { failed: Vec::new() }
        );
        assert_eq!(
            google.calls(),
            [
                ("staff".into(), None),
                ("staff".into(), None),
                ("staff".into(), Some("page-2".into())),
                ("staff".into(), None),
            ]
        );
        assert_eq!(
            titles(&read_week(&service, id).await),
            ["Review moved", "Saved here"]
        );
        assert_eq!(window_cursor(), "window");
        service.engine.shutdown().await;
    });
}

#[test]
fn a_refresh_overtaken_by_a_save_ends_quietly() {
    let dir = tempfile::tempdir().unwrap();
    let (service, id) = offline_service(dir.path());
    service.runtime.block_on(async {
        let google = FakeGoogle {
            delay: Duration::from_millis(400),
            ..FakeGoogle::new(&["staff"])
        };
        google.answer("staff", None, page(&["Standup"], None));
        let refresh = service.refresh_calendar_with(id, MONDAY, &google);
        let save = async {
            tokio::time::sleep(Duration::from_millis(150)).await;
            save_here(&service, id).await;
        };
        let (outcome, ()) = tokio::join!(refresh, save);
        assert_eq!(outcome.unwrap(), Refresh::Superseded);
        service.engine.shutdown().await;
    });
}

/// A keyring that refuses every read, as a locked one that the person did not unlock.
struct RefusingKeyring;

impl Secrets for RefusingKeyring {
    fn store<'a>(&'a self, _: AccountId, _: SecretKind, _: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn load(&self, _: AccountId, _: SecretKind) -> BoxFuture<'_, Result<Option<String>>> {
        Box::pin(async { Err(Error::Invalid("the keyring is locked".into())) })
    }
    fn delete(&self, _: AccountId, _: SecretKind) -> BoxFuture<'_, Result<()>> {
        Box::pin(async { Ok(()) })
    }
}

/// Gmail over IMAP with an app password, its Google calendar connected or not.
fn gmail_imap(connected: bool) -> Account {
    let imap = hyperbox_imap::setup::gmail_settings(ADDRESS);
    Account {
        id: AccountId(1),
        calendar: connected.then(ServiceConfig::google_calendar),
        ..crate::service::password_account(
            ADDRESS.into(),
            "Personal".into(),
            1,
            ProfileId::Google,
            &imap,
            None,
        )
    }
}

/// Gmail on the Gmail API, its Google calendar connected or not.
fn gmail_api(connected: bool) -> Account {
    Account {
        calendar: connected.then(ServiceConfig::google_calendar),
        ..crate::service::gmail_api_account(ADDRESS, "Personal", 1)
    }
}

#[test]
fn only_an_account_with_a_connected_calendar_gets_a_calendar_loop() {
    // A Google account can connect its calendar, with a Google sign-in or an app password.
    assert!(supports_google(&gmail_imap(false)));
    assert!(supports_google(&gmail_api(false)));
    let imap = hyperbox_imap::ImapSettings {
        imap: hyperbox_imap::Server {
            host: "imap.example.com".into(),
            port: 993,
            security: hyperbox_imap::Security::Tls,
        },
        ..hyperbox_imap::setup::gmail_settings(ADDRESS)
    };
    let plain = crate::service::password_account(
        ADDRESS.into(),
        "Work".into(),
        1,
        ProfileId::Generic,
        &imap,
        None,
    );
    assert!(!supports_google(&plain));
    assert!(!connected(&gmail_imap(false)) && connected(&gmail_imap(true)));
    let backends = Backends::new(Some(Arc::new(RefusingKeyring)), None);
    assert!(backends.calendar(&gmail_imap(false)).is_none());
    assert!(backends.calendar(&gmail_imap(true)).is_some());
    assert!(
        Backends::new(None, None)
            .calendar(&gmail_imap(true))
            .is_none()
    );
}

/// The engine rolls back a refusal only: a write session that does not open is a local
/// failure, and the change waits.
#[tokio::test]
async fn a_write_session_that_does_not_open_is_a_local_failure() {
    let backends = Backends::new(Some(Arc::new(RefusingKeyring)), None);
    let source = backends.calendar(&gmail_imap(true)).unwrap();
    assert!(matches!(
        source.delete("primary", "review", "\"v1\"").await,
        Err(Error::Storage(_))
    ));
}

const TEST_CLIENT: &str = "calendar-test.apps.example.com";

/// A keyring that holds the read grant of every account, issued by the test client. Only the
/// read grant and its client record: a record of another client makes the grant count as
/// missing (`hyperbox_auth::grants`).
struct ReadGrant;

impl Secrets for ReadGrant {
    fn store<'a>(&'a self, _: AccountId, _: SecretKind, _: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn load(&self, _: AccountId, kind: SecretKind) -> BoxFuture<'_, Result<Option<String>>> {
        let value = match kind {
            SecretKind::CalendarRefreshToken => Some("read-grant"),
            SecretKind::CalendarRefreshTokenClient => Some(TEST_CLIENT),
            _ => None,
        };
        Box::pin(async move { Ok(value.map(str::to_owned)) })
    }
    fn delete(&self, _: AccountId, _: SecretKind) -> BoxFuture<'_, Result<()>> {
        Box::pin(async { Ok(()) })
    }
}

/// The engine asks for the calendars once and then for each events page. The account's read
/// source lives as long as its session, so the pages use the list it already has: one refresh
/// of 5 calendars with 3 pages each sends 1 list request, not 16.
#[tokio::test]
async fn one_refresh_lists_the_calendars_once() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .and(body_string_contains("grant_type=refresh_token"))
        .respond_with(response(
            json!({"access_token":"read-access", "expires_in":3599}),
        ))
        .mount(&server)
        .await;
    let ids: Vec<String> = (0..5).map(|i| format!("cal-{i}")).collect();
    let items: Vec<Value> = ids
        .iter()
        .map(|id| json!({"id": id, "summary": id, "accessRole": "reader", "timeZone": "UTC"}))
        .collect();
    Mock::given(method("GET"))
        .and(path("/calendar/v3/users/me/calendarList"))
        .respond_with(response(
            json!({"kind":"calendar#calendarList","items": items}),
        ))
        .expect(1)
        .mount(&server)
        .await;
    for page in ["p2", "p3"] {
        Mock::given(method("GET"))
            .and(query_param("pageToken", page))
            .respond_with(response(json!({"kind":"calendar#events","items":[],
                "nextPageToken": if page == "p2" { "p3" } else { "" },
                "nextSyncToken": if page == "p3" { Some("done") } else { None }})))
            .expect(5)
            .mount(&server)
            .await;
    }
    Mock::given(method("GET"))
        .and(query_param_is_missing("pageToken"))
        .and(query_param("singleEvents", "false"))
        .respond_with(response(
            json!({"kind":"calendar#events","items":[],"nextPageToken":"p2"}),
        ))
        .expect(5)
        .mount(&server)
        .await;
    let backends = Backends::new(Some(Arc::new(ReadGrant)), None);
    let account = gmail_imap(true);
    backends
        .calendars()
        .reader(
            account.id,
            ADDRESS,
            oauth_for_base(Url::parse(&server.uri()).unwrap()),
            &server.uri(),
        )
        .await
        .unwrap();
    let source = backends.calendar(&account).unwrap();
    let window = week(MONDAY).unwrap();
    for calendar in source.calendars().await.unwrap() {
        let mut cursor = None;
        loop {
            let page = source
                .changes(&calendar.remote_id, &window, cursor.as_ref())
                .await
                .unwrap();
            if !page.more {
                break;
            }
            cursor = Some(page.cursor);
        }
    }
    server.verify().await;
}

/// Two years after [`MONDAY`]: far outside the engine's window.
const FAR_MONDAY: &str = "2028-11-06";
/// Thursday 9 November 2028, 09:00 UTC.
const FAR_THURSDAY: i64 = 1_857_373_200_000;

/// A token endpoint on loopback that gives `access` for every refresh.
async fn token_server(access: &str) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(response(json!({
            "access_token": access, "expires_in": 3600, "token_type": "Bearer"
        })))
        .mount(&server)
        .await;
    server
}

/// A service on an offline profile with `account` saved, and its keyring.
fn service_with(
    dir: &std::path::Path,
    account: &Account,
) -> (Service, AccountId, Arc<dyn Secrets>) {
    let profile = Mode::Real {
        data: dir.to_owned(),
        offline: true,
    };
    let id = SqliteStore::open(dir.join("mail.sqlite"))
        .unwrap()
        .add_account(account)
        .unwrap();
    let service = Service::start(&profile).unwrap();
    let secrets = service.secrets.clone().unwrap();
    (service, id, secrets)
}

/// A week two years ahead reads through `Backends::calendar` for a Google account
/// (its read session on FakeGoogle).
#[test]
fn a_week_two_years_ahead_shows_the_events_of_a_google_account() {
    use hyperbox_conformance::google_calendar::{FakeGoogle, HOME};

    let dir = tempfile::tempdir().unwrap();
    let (service, id, _) = service_with(dir.path(), &gmail_api(true));
    service.runtime.block_on(async {
        let google = FakeGoogle::start().await;
        google.put_in(HOME, "launch", "Launch", FAR_THURSDAY);
        let tokens = token_server(hyperbox_conformance::gmail::TOKEN).await;
        let oauth = oauth_for_base(Url::parse(&tokens.uri()).unwrap());
        let mut readers = service.backends.calendars().lock_readers().await;
        let session = readers
            .open(
                id,
                GoogleTokens::new(oauth, "calendar-refresh".into()),
                &google.uri(),
                ADDRESS,
            )
            .unwrap();
        readers.insert(id, session);
        drop(readers);

        let outcome = service.refresh_week(id, FAR_MONDAY).await.unwrap();
        assert_eq!(outcome, Refresh::Synced { failed: vec![] });
        assert_eq!(
            titles(&read_week_of(&service, id, FAR_MONDAY).await),
            ["Launch"]
        );
        service.engine.shutdown().await;
    });
}

/// The same for a Fastmail account on FakeCalDav.
#[test]
fn a_week_two_years_ahead_shows_the_events_of_a_caldav_account() {
    use hyperbox_conformance::caldav::{FakeCalDav, PASSWORD};
    use hyperbox_core::contract::model::{CalendarBackend, Endpoint, Security};

    const USER: &str = "lina@fastmail.com";
    let mut account = hyperbox_conformance::engine::imap_account();
    account.address = USER.into();
    account.profile = ProfileId::Fastmail;
    account.mail.backend = MailBackend::Imap(Endpoint {
        host: "imap.fastmail.com".into(),
        port: 993,
        security: Security::Tls,
        user: USER.into(),
    });
    account.calendar = Some(ServiceConfig::new(
        CalendarBackend::CalDav {
            home_set: format!("https://caldav.fastmail.com/dav/calendars/user/{USER}/"),
        },
        CredentialRef::CalendarPassword,
    ));
    let dir = tempfile::tempdir().unwrap();
    let (mut service, id, secrets) = service_with(dir.path(), &account);
    let caldav = service.runtime.block_on(async {
        let caldav = Arc::new(FakeCalDav::fastmail(USER).await);
        caldav.edit("caldav.fastmail.com", "personal/", |c| {
            c.put_event("launch", "Launch", FAR_THURSDAY)
        });
        secrets
            .store(id, SecretKind::CalendarPassword, PASSWORD)
            .await
            .unwrap();
        caldav
    });
    service.backends = Backends::new(Some(secrets), None).with_caldav_net(caldav);
    service.runtime.block_on(async {
        let outcome = service.refresh_week(id, FAR_MONDAY).await.unwrap();
        assert_eq!(outcome, Refresh::Synced { failed: vec![] });
        assert_eq!(
            titles(&read_week_of(&service, id, FAR_MONDAY).await),
            ["Launch"]
        );
        service.engine.shutdown().await;
    });
}

/// A service with one Microsoft account whose Graph calendar is on a FakeGraph, and the fake
/// and its token server (both live as long as the test).
fn microsoft_service(
    dir: &std::path::Path,
) -> (
    Service,
    AccountId,
    hyperbox_conformance::graph::FakeGraph,
    MockServer,
) {
    let account = crate::service::microsoft::microsoft_account(ADDRESS.into(), "Work".into(), 1);
    let (mut service, id, secrets) = service_with(dir, &account);
    let (graph, tokens) = service.runtime.block_on(async {
        secrets
            .store(id, SecretKind::RefreshToken, "microsoft-refresh")
            .await
            .unwrap();
        let graph = hyperbox_conformance::graph::FakeGraph::start().await;
        (
            graph,
            token_server(hyperbox_conformance::graph::TOKEN).await,
        )
    });
    let base = Url::parse(&tokens.uri()).unwrap();
    let microsoft = hyperbox_backends::Microsoft {
        oauth: hyperbox_auth::OAuth::new(
            hyperbox_auth::OAuthClient::new(
                &hyperbox_auth::MICROSOFT,
                "fake-microsoft-client",
                None,
            )
            .unwrap(),
            Endpoints {
                authorize: base.join("/authorize").unwrap(),
                token: base.join("/token").unwrap(),
                userinfo: base.join("/userinfo").unwrap(),
                revoke: None,
            },
        )
        .unwrap(),
    };
    service.backends = Backends::new(Some(secrets), None)
        .with_microsoft(microsoft)
        .with_graph_origin(&graph.uri());
    (service, id, graph, tokens)
}

/// The same for a Microsoft account on FakeGraph.
#[test]
fn a_week_two_years_ahead_shows_the_events_of_a_microsoft_account() {
    use hyperbox_conformance::graph::single;

    let dir = tempfile::tempdir().unwrap();
    let (service, id, graph, _tokens) = microsoft_service(dir.path());
    graph.put(
        "cal-main",
        single(
            "launch",
            "Launch",
            "2028-11-09T09:00:00",
            "2028-11-09T10:00:00",
        ),
    );
    service.runtime.block_on(async {
        let outcome = service.refresh_week(id, FAR_MONDAY).await.unwrap();
        assert_eq!(outcome, Refresh::Synced { failed: vec![] });
        assert_eq!(
            titles(&read_week_of(&service, id, FAR_MONDAY).await),
            ["Launch"]
        );
        service.engine.shutdown().await;
    });
}

/// A week read whose answer has no master (the series has no
/// occurrence that week) keeps the series that an earlier week read saved.
#[test]
fn a_graph_week_read_without_the_master_keeps_the_series() {
    use hyperbox_conformance::graph::single;

    let dir = tempfile::tempdir().unwrap();
    let (service, id, graph, _tokens) = microsoft_service(dir.path());
    let mut master = single("pay", "Pay", "2026-11-12T09:00:00", "2026-11-12T10:00:00");
    master["type"] = "seriesMaster".into();
    master["originalStartTimeZone"] = "UTC".into();
    master["originalEndTimeZone"] = "UTC".into();
    master["recurrence"] = json!({
        "pattern": { "type": "absoluteMonthly", "interval": 1, "dayOfMonth": 12 },
        "range": {
            "type": "numbered", "numberOfOccurrences": 12,
            "startDate": "2026-11-12", "recurrenceTimeZone": "UTC"
        }
    });
    master["cancelledOccurrences"] = json!([]);
    graph.put_series("cal-main", master, jiff::civil::date(2028, 1, 1));
    service.runtime.block_on(async {
        service.refresh_week(id, MONDAY).await.unwrap();
        assert_eq!(titles(&read_week(&service, id).await), ["Pay"]);
        // The next week is inside the series but has no occurrence: Graph gives no master.
        service.refresh_week(id, "2026-11-16").await.unwrap();
        assert_eq!(titles(&read_week(&service, id).await), ["Pay"]);
        service.engine.shutdown().await;
    });
}
