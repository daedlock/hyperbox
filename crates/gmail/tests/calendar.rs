use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use hyperbox_core::{
    contract::calendar::{
        CalendarCursor, CalendarItem, CalendarRange, Coverage, ItemKey, ItemKind, Occurrence, Role,
        Rsvp, When,
    },
    contract::{BoxFuture, Error, Result, source::TokenSource},
};
use hyperbox_gmail::calendar::{GoogleCalendar, RemoteCalendar};
use serde_json::json;
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{header, method, path, query_param, query_param_is_missing},
};

#[derive(Default)]
struct Tokens(AtomicUsize);

impl TokenSource for Tokens {
    fn access_token(&self) -> BoxFuture<'_, Result<String>> {
        Box::pin(async { Ok(format!("test-{}", self.0.load(Ordering::Relaxed))) })
    }
    fn invalidate(&self, _: &str) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

fn visible_week() -> CalendarRange {
    let instant = |s: &str| s.parse::<jiff::Timestamp>().unwrap().as_millisecond();
    CalendarRange {
        start_ms: instant("2026-11-08T22:00:00Z"),
        end_ms: instant("2026-11-15T22:00:00Z"),
        start_date: "2026-11-09".into(),
        end_date: "2026-11-16".into(),
    }
}

/// Every page of one page set, as the engine collects them.
struct Synced {
    items: Vec<CalendarItem>,
    removed: Vec<ItemKey>,
    cursor: CalendarCursor,
    coverage: Coverage,
    skipped: usize,
}

async fn sync(
    reader: &GoogleCalendar,
    calendar: &RemoteCalendar,
    window: &CalendarRange,
    cursor: Option<&CalendarCursor>,
) -> Result<Synced> {
    let mut page = reader.changes(calendar, window, cursor).await?;
    let mut all = Synced {
        items: Vec::new(),
        removed: Vec::new(),
        cursor: page.cursor.clone(),
        coverage: page.coverage,
        skipped: 0,
    };
    loop {
        all.items.append(&mut page.items);
        all.removed.append(&mut page.removed);
        all.skipped += page.skipped;
        all.cursor = page.cursor.clone();
        if !page.more {
            return Ok(all);
        }
        page = reader.changes(calendar, window, Some(&page.cursor)).await?;
    }
}

/// The parts of a Google cursor (opaque outside the adapter).
fn parts(cursor: &CalendarCursor) -> serde_json::Value {
    serde_json::from_str(&cursor.0).unwrap()
}

fn key(uid: &str) -> ItemKey {
    ItemKey {
        uid: uid.into(),
        recurrence_id: None,
    }
}

#[tokio::test]
async fn calendar_week_follows_pages_refreshes_token_and_filters_in_both_time_domains() {
    let fake = MockServer::start().await;
    let reader = GoogleCalendar::new(Arc::new(Tokens::default()), &fake.uri()).unwrap();
    let calendar_list = "/calendar/v3/users/me/calendarList";
    Mock::given(method("GET"))
        .and(path(calendar_list))
        .and(header("authorization", "Bearer test-0"))
        .respond_with(ResponseTemplate::new(401))
        .expect(1)
        .mount(&fake)
        .await;
    Mock::given(method("GET")).and(path(calendar_list)).and(header("authorization", "Bearer test-1"))
        .and(query_param("minAccessRole", "reader")).and(query_param_is_missing("pageToken"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"kind":"calendar#calendarList","items":[{
            "id":"one@example.com","summary":"Shared","accessRole":"writer","timeZone":"Pacific/Honolulu"
        }], "nextPageToken":"second"}))).expect(1).mount(&fake).await;
    Mock::given(method("GET")).and(path(calendar_list)).and(query_param("pageToken","second"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"kind":"calendar#calendarList","items":[{
            "id":"viewer@example.com","summary":"Primary","summaryOverride":"My week","primary":true,"accessRole":"owner"
        }]}))).expect(1).mount(&fake).await;
    let events = "/calendar/v3/calendars/one@example.com/events";
    Mock::given(method("GET")).and(path(events)).and(query_param_is_missing("pageToken"))
        .and(query_param("singleEvents","false")).and(query_param("showDeleted","true"))
        .and(query_param("timeMin","2026-11-08T00:00:00Z")).and(query_param("timeMax","2026-11-17T00:00:00Z"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"kind":"calendar#events","items":[{
            "id":"recurring_20261109T160000Z","recurringEventId":"recurring","summary":"Moved instance","start":{"dateTime":"2026-11-09T17:00:00Z"},
            "end":{"dateTime":"2026-11-09T17:30:00Z"}, "organizer":{"email":"one@example.com","self":true},
            "attendees":[{"email":"viewer@example.com","responseStatus":"tentative","displayName":"Viewer"}],
            "conferenceData":{"entryPoints":[{"entryPointType":"video","uri":"file:///dev/null"},{"entryPointType":"video","uri":"https://meet.example.com/room"}]}
        },{"id":"cancelled_instance","status":"cancelled"},
          {"id":"before","start":{"dateTime":"2026-11-08T21:00:00Z"},"end":{"dateTime":"2026-11-08T22:00:00Z"}}
        ], "nextPageToken":"more"}))).expect(1).mount(&fake).await;
    Mock::given(method("GET")).and(path(events)).and(query_param("pageToken","more"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"kind":"calendar#events","nextSyncToken":"seed","items":[{
            "id":"all-day","summary":"Sunday","creator":{"email":"viewer@example.com"},"organizer":{"email":"one@example.com","self":true},"start":{"date":"2026-11-15"},"end":{"date":"2026-11-16"}
        },{
            "id":"next-week","start":{"date":"2026-11-16"},"end":{"date":"2026-11-17"}
        }]}))).expect(1).mount(&fake).await;
    let calendars = reader.calendars().await.unwrap();
    assert_eq!(calendars.len(), 2);
    assert!(calendars[0].primary);
    assert_eq!(&calendars[0].name, "My week");
    let range = visible_week();
    let snapshot = sync(&reader, &calendars[1], &range, None).await.unwrap();
    assert_eq!(parts(&snapshot.cursor)["token"], "seed");
    assert_eq!(snapshot.coverage, Coverage::Window);
    assert!(snapshot.removed.is_empty());
    let items = snapshot.items;
    assert_eq!(items.len(), 2);
    let (first, second) = (&items[0].event, &items[1].event);
    assert_eq!(first.details.occurrence, Occurrence::Instance);
    assert_eq!(second.details.occurrence, Occurrence::Single);
    // No original start: the occurrence is keyed by its own id until its series is known.
    assert_eq!(items[0].key, key("recurring_20261109T160000Z"));
    assert_eq!(items[0].kind, ItemKind::ServerInstance);
    assert_eq!(
        items[0].instance.as_deref(),
        Some("recurring_20261109T160000Z")
    );
    assert_eq!(first.details.role, Role::Guest);
    assert_eq!(first.details.response, Some(Rsvp::Maybe));
    assert_eq!(
        first.details.conference.as_ref().and_then(|c| c.url()),
        Some("https://meet.example.com/room")
    );
    assert!(first.details.guests[0].is_self);
    assert_eq!(second.details.role, Role::Organizer);
    assert_eq!(items[1].kind, ItemKind::Single);
    assert!(
        matches!(&second.when, When::AllDay { start, end } if start=="2026-11-15" && end=="2026-11-16")
    );
}

#[tokio::test]
async fn disabled_calendar_api_and_quota_have_distinct_recovery_paths() {
    let fake = MockServer::start().await;
    let reader = GoogleCalendar::new(Arc::new(Tokens::default()), &fake.uri()).unwrap();
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(403).set_body_json(json!({
            "error":{"details":[{"reason":"SERVICE_DISABLED"}], "message":"private information"}
        })))
        .up_to_n_times(1)
        .mount(&fake)
        .await;
    let err = reader.calendars().await.unwrap_err();
    assert!(
        matches!(err, Error::Rejected(msg) if msg.contains("Enable Google Calendar API") && !msg.contains("private"))
    );
    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(403)
                .insert_header("Retry-After", "5")
                .set_body_json(json!({"error":{"errors":[{"reason":"userRateLimitExceeded"}]}})),
        )
        .mount(&fake)
        .await;
    assert!(matches!(
        reader.calendars().await,
        Err(Error::Server {
            retry_after: Some(5),
            ..
        })
    ));
}

#[tokio::test]
async fn incomplete_or_malformed_calendar_list_is_never_published_as_an_empty_snapshot() {
    let fake = MockServer::start().await;
    let reader = GoogleCalendar::new(Arc::new(Tokens::default()), &fake.uri()).unwrap();
    Mock::given(method("GET")).and(query_param_is_missing("pageToken"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "kind":"calendar#calendarList", "items":[{"id":"work@example.com"}], "nextPageToken":"next"
        }))).expect(1).mount(&fake).await;
    Mock::given(method("GET"))
        .and(query_param("pageToken", "next"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .expect(1)
        .mount(&fake)
        .await;
    assert!(matches!(
        reader.calendars().await,
        Err(Error::Server { .. })
    ));
}

/// A calendar of the account "home" (UTC), and the cursor of an empty first fill of the visible
/// week whose sync token is `token`.
async fn seeded(
    fake: &MockServer,
    token: &str,
) -> (GoogleCalendar, RemoteCalendar, CalendarCursor) {
    let reader = GoogleCalendar::new(Arc::new(Tokens::default()), &fake.uri()).unwrap();
    Mock::given(method("GET"))
        .and(path("/calendar/v3/users/me/calendarList"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "kind": "calendar#calendarList", "items": [{"id":"home","primary":true}]
        })))
        .expect(1)
        .mount(fake)
        .await;
    Mock::given(method("GET"))
        .and(path("/calendar/v3/calendars/home/events"))
        .and(query_param_is_missing("syncToken"))
        .and(query_param("timeMin", "2026-11-08T00:00:00Z"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "kind":"calendar#events", "nextSyncToken": token, "items":[]
        })))
        .up_to_n_times(1)
        .mount(fake)
        .await;
    let calendar = reader.calendars().await.unwrap().remove(0);
    let first = sync(&reader, &calendar, &visible_week(), None)
        .await
        .unwrap();
    (reader, calendar, first.cursor)
}

fn delta(token: &str) -> wiremock::MockBuilder {
    Mock::given(method("GET"))
        .and(path("/calendar/v3/calendars/home/events"))
        .and(query_param("singleEvents", "false"))
        .and(query_param("showDeleted", "true"))
        .and(query_param_is_missing("timeMin"))
        .and(query_param_is_missing("timeMax"))
        .and(query_param("syncToken", token))
}

#[tokio::test]
async fn incremental_requests_keep_the_sync_token_through_pagination_and_classify_moves() {
    let fake = MockServer::start().await;
    let (reader, calendar, seed) = seeded(&fake, "seed").await;
    let range = visible_week();
    delta("seed")
        .and(query_param_is_missing("pageToken"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "kind":"calendar#events", "nextPageToken":"page/+", "items":[
                {"id":"cancelled","status":"cancelled"},
                {"id":"s_20261110T070000Z","recurringEventId":"s","status":"cancelled",
                 "originalStartTime":{"dateTime":"2026-11-10T07:00:00Z"}},
                {"id":"rescheduled","start":{"date":"2026-11-16"},"end":{"date":"2026-11-17"}}
            ]
        })))
        .expect(1)
        .mount(&fake)
        .await;
    delta("seed")
        .and(query_param("pageToken", "page/+"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "kind":"calendar#events", "nextSyncToken":"next", "items":[
                {"id":"now-this-week","start":{"date":"2026-11-09"},"end":{"date":"2026-11-10"}}
            ]
        })))
        .expect(1)
        .mount(&fake)
        .await;
    let result = sync(&reader, &calendar, &range, Some(&seed)).await.unwrap();
    assert_eq!(result.coverage, Coverage::Delta);
    // A cancelled occurrence names its series and original start. An event that moved out of
    // the window is still an item with its new time: only the server removes an event.
    assert_eq!(
        result.removed,
        [
            key("cancelled"),
            ItemKey {
                uid: "s".into(),
                recurrence_id: Some("20261110T070000Z".into())
            }
        ]
    );
    let keys: Vec<_> = result.items.iter().map(|i| &i.key).collect();
    assert_eq!(keys, [&key("rescheduled"), &key("now-this-week")]);
    assert_eq!(parts(&result.cursor)["token"], "next");
    delta("next")
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "kind":"calendar#events","items":[{"id":"cancelled","status":"cancelled"}]
        })))
        .expect(1)
        .mount(&fake)
        .await;
    assert!(matches!(
        reader
            .changes(&calendar, &range, Some(&result.cursor))
            .await,
        Err(Error::Server { .. })
    ));
}

/// Google answers 410 to a sync token it no longer knows: the cursor expired, and the engine
/// reads the window as a new snapshot. A cursor that does not decode is the same.
#[tokio::test]
async fn sync_token_410_is_cursor_expired() {
    let fake = MockServer::start().await;
    let (reader, calendar, seed) = seeded(&fake, "seed").await;
    delta("seed")
        .respond_with(ResponseTemplate::new(410))
        .expect(1)
        .mount(&fake)
        .await;
    assert!(matches!(
        reader
            .changes(&calendar, &visible_week(), Some(&seed))
            .await,
        Err(Error::CursorExpired(_))
    ));
    let garbage = CalendarCursor("seed".into());
    assert!(matches!(
        reader
            .changes(&calendar, &visible_week(), Some(&garbage))
            .await,
        Err(Error::CursorExpired(_))
    ));
}

/// A cursor that decodes but holds a window that cannot be (an end before its start, a date
/// that is no date) is damaged: it expires, and the engine reads a snapshot. It is not
/// `Invalid`, which would stop the account refresh on every poll.
#[tokio::test]
async fn a_cursor_with_a_bad_window_is_expired() {
    let fake = MockServer::start().await;
    let (reader, calendar, seed) = seeded(&fake, "seed").await;
    let week = visible_week();
    let damaged = |field: &str, value: serde_json::Value| {
        let mut cursor = parts(&seed);
        cursor["window"][field] = value;
        CalendarCursor(cursor.to_string())
    };
    for cursor in [
        damaged("end_ms", json!(week.start_ms - 1)),
        damaged("start_date", json!("2026-02-30")),
        damaged("end_date", json!("2026-11-01")),
    ] {
        assert!(
            matches!(
                reader.changes(&calendar, &week, Some(&cursor)).await,
                Err(Error::CursorExpired(_))
            ),
            "{}",
            cursor.0
        );
    }
}

/// Google may refuse a stored sync token with another 4xx (a 400 "invalid sync token"). Only
/// the token can be wrong there, so it expires once: the engine drops it and reads a snapshot.
/// A snapshot has no token, and the same refusal is `Rejected`: there is no loop.
#[tokio::test]
async fn a_refused_sync_token_expires_once_and_a_refused_snapshot_is_rejected() {
    let fake = MockServer::start().await;
    let (reader, calendar, seed) = seeded(&fake, "seed").await;
    let refused = || {
        ResponseTemplate::new(400)
            .set_body_json(json!({"error":{"code":400,"message":"Invalid sync token value"}}))
    };
    delta("seed")
        .respond_with(refused())
        .expect(1)
        .mount(&fake)
        .await;
    Mock::given(method("GET"))
        .and(path("/calendar/v3/calendars/home/events"))
        .and(query_param_is_missing("syncToken"))
        .respond_with(refused())
        .expect(1)
        .mount(&fake)
        .await;
    let week = visible_week();
    assert!(matches!(
        reader.changes(&calendar, &week, Some(&seed)).await,
        Err(Error::CursorExpired(_))
    ));
    assert!(matches!(
        reader.changes(&calendar, &week, None).await,
        Err(Error::Rejected(_))
    ));
    fake.verify().await;
}

/// The cursor keeps the window of the snapshot its token continues. A window inside it goes on
/// with the token as a delta; a wider window (the year rolled on) is a new `Window` snapshot of
/// that window, and its cursor keeps the new window. A page set cannot change its window.
#[tokio::test]
async fn cursor_encodes_its_window_and_a_wider_window_is_a_snapshot() {
    let fake = MockServer::start().await;
    let (reader, calendar, seed) = seeded(&fake, "seed").await;
    let week = visible_week();
    let window = parts(&seed)["window"].clone();
    assert_eq!(window["start_ms"], week.start_ms);
    assert_eq!(window["end_date"], week.end_date.as_str());
    delta("seed")
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "kind":"calendar#events", "nextSyncToken":"seed-2", "items":[]
        })))
        .expect(1)
        .mount(&fake)
        .await;
    let inside = CalendarRange {
        start_ms: week.start_ms + 86_400_000,
        start_date: "2026-11-10".into(),
        ..week.clone()
    };
    let delta_page = reader
        .changes(&calendar, &inside, Some(&seed))
        .await
        .unwrap();
    assert_eq!(delta_page.coverage, Coverage::Delta);
    assert_eq!(parts(&delta_page.cursor)["window"], window);
    assert_eq!(parts(&delta_page.cursor)["token"], "seed-2");

    let wider = CalendarRange {
        end_ms: week.end_ms + 7 * 86_400_000,
        end_date: "2026-11-23".into(),
        ..week.clone()
    };
    Mock::given(method("GET"))
        .and(path("/calendar/v3/calendars/home/events"))
        .and(query_param_is_missing("syncToken"))
        .and(query_param("timeMin", "2026-11-08T00:00:00Z"))
        .and(query_param("timeMax", "2026-11-24T00:00:00Z"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "kind":"calendar#events", "nextPageToken":"p2", "items":[
                {"id":"new-month","start":{"date":"2026-11-20"},"end":{"date":"2026-11-21"}}
            ]
        })))
        .expect(1)
        .mount(&fake)
        .await;
    let page = reader
        .changes(&calendar, &wider, Some(&delta_page.cursor))
        .await
        .unwrap();
    assert_eq!(page.coverage, Coverage::Window);
    assert!(page.more);
    assert_eq!(page.items[0].key, key("new-month"));
    assert_eq!(parts(&page.cursor)["window"]["end_date"], "2026-11-23");
    // The window moved again between pages: the page set is gone.
    let further = CalendarRange {
        end_ms: wider.end_ms + 86_400_000,
        end_date: "2026-11-24".into(),
        ..wider.clone()
    };
    assert!(matches!(
        reader
            .changes(&calendar, &further, Some(&page.cursor))
            .await,
        Err(Error::CursorExpired(_))
    ));
    fake.verify().await;
}

/// A window that the cursor's window does not hold at the start is a snapshot too: an earlier
/// start with the same end, and the window of the next day (it starts later but ends later).
/// The snapshot asks Google for the new bounds and sends no token.
#[tokio::test]
async fn a_window_with_an_earlier_start_or_shifted_a_day_is_a_snapshot() {
    let fake = MockServer::start().await;
    let (reader, calendar, seed) = seeded(&fake, "seed").await;
    let week = visible_week();
    const DAY: i64 = 86_400_000;
    let earlier = CalendarRange {
        start_ms: week.start_ms - DAY,
        start_date: "2026-11-08".into(),
        ..week.clone()
    };
    let shifted = CalendarRange {
        start_ms: week.start_ms + DAY,
        end_ms: week.end_ms + DAY,
        start_date: "2026-11-10".into(),
        end_date: "2026-11-17".into(),
    };
    for (window, min, max) in [
        (&earlier, "2026-11-07T00:00:00Z", "2026-11-17T00:00:00Z"),
        (&shifted, "2026-11-09T00:00:00Z", "2026-11-18T00:00:00Z"),
    ] {
        Mock::given(method("GET"))
            .and(path("/calendar/v3/calendars/home/events"))
            .and(query_param_is_missing("syncToken"))
            .and(query_param("timeMin", min))
            .and(query_param("timeMax", max))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "kind":"calendar#events", "nextSyncToken": "fresh", "items":[]
            })))
            .expect(1)
            .mount(&fake)
            .await;
        let page = reader
            .changes(&calendar, window, Some(&seed))
            .await
            .unwrap();
        assert_eq!(page.coverage, Coverage::Window, "{min}");
        let cursor = parts(&page.cursor);
        assert_eq!(cursor["token"], "fresh");
        assert_eq!(cursor["window"]["start_date"], window.start_date.as_str());
    }
    fake.verify().await;
}

/// One unreadable event (a bad date, an end before its start, a retired time zone) is left out
/// and counted; the rest of the page and its sync token still arrive.
#[tokio::test]
async fn malformed_events_are_skipped_and_counted() {
    let fake = MockServer::start().await;
    let reader = GoogleCalendar::new(Arc::new(Tokens::default()), &fake.uri()).unwrap();
    Mock::given(method("GET"))
        .and(path("/calendar/v3/users/me/calendarList"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "kind": "calendar#calendarList", "items": [{"id":"home","primary":true,"timeZone":"UTC"}]
        })))
        .mount(&fake)
        .await;
    Mock::given(method("GET"))
        .and(path("/calendar/v3/calendars/home/events"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "kind":"calendar#events", "nextSyncToken":"seed", "items":[
                {"id":"bad-date","start":{"date":"2026-13-40"},"end":{"date":"2026-11-10"}},
                {"id":"backwards","start":{"dateTime":"2026-11-10T10:00:00Z"},
                 "end":{"dateTime":"2026-11-10T09:00:00Z"}},
                {"id":"retired-zone","start":{"dateTime":"2026-11-10T10:00:00","timeZone":"US/Pacific-New"},
                 "end":{"dateTime":"2026-11-10T11:00:00","timeZone":"US/Pacific-New"}},
                {"start":{"date":"2026-11-10"},"end":{"date":"2026-11-11"}},
                {"id":"good","start":{"dateTime":"2026-11-10T10:00:00Z"},
                 "end":{"dateTime":"2026-11-10T11:00:00Z"}}
            ]
        })))
        .expect(1)
        .mount(&fake)
        .await;
    let calendars = reader.calendars().await.unwrap();
    let synced = sync(&reader, &calendars[0], &visible_week(), None)
        .await
        .unwrap();
    assert_eq!(synced.skipped, 4);
    assert_eq!(synced.items.len(), 1);
    assert_eq!(synced.items[0].key, key("good"));
    assert_eq!(parts(&synced.cursor)["token"], "seed");
}

/// The RECURRENCE-ID comes from the original start, never from the moved one: two timed
/// occurrences on one day both moved to all-day keep two keys, and an all-day occurrence moved
/// to a time keeps its date.
#[tokio::test]
async fn occurrences_are_keyed_by_their_original_start() {
    let fake = MockServer::start().await;
    let reader = GoogleCalendar::new(Arc::new(Tokens::default()), &fake.uri()).unwrap();
    Mock::given(method("GET"))
        .and(path("/calendar/v3/users/me/calendarList"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "kind": "calendar#calendarList",
            "items": [{"id":"home","primary":true,"timeZone":"Europe/Berlin"}]
        })))
        .mount(&fake)
        .await;
    Mock::given(method("GET"))
        .and(path("/calendar/v3/calendars/home/events"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "kind":"calendar#events", "nextSyncToken":"seed", "items":[
                {"id":"s_20261110T070000Z","recurringEventId":"s",
                 "originalStartTime":{"dateTime":"2026-11-10T09:00:00+02:00"},
                 "start":{"date":"2026-11-10"},"end":{"date":"2026-11-11"}},
                {"id":"s_20261110T150000Z","recurringEventId":"s",
                 "originalStartTime":{"dateTime":"2026-11-10T16:00:00"},
                 "start":{"date":"2026-11-10"},"end":{"date":"2026-11-11"}},
                {"id":"d_20261112","recurringEventId":"d",
                 "originalStartTime":{"date":"2026-11-12"},
                 "start":{"dateTime":"2026-11-12T10:00:00Z"},"end":{"dateTime":"2026-11-12T11:00:00Z"}},
                {"id":"single","start":{"dateTime":"2026-11-13T10:00:00Z"},
                 "end":{"dateTime":"2026-11-13T11:00:00Z"}}
            ]
        })))
        .expect(1)
        .mount(&fake)
        .await;
    let calendars = reader.calendars().await.unwrap();
    let items = sync(&reader, &calendars[0], &visible_week(), None)
        .await
        .unwrap()
        .items;
    let keys: Vec<_> = items
        .iter()
        .map(|i| {
            (
                i.instance.as_deref().unwrap(),
                i.key.uid.as_str(),
                i.key.recurrence_id.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        keys,
        [
            ("s_20261110T070000Z", "s", Some("20261110T070000Z")),
            ("s_20261110T150000Z", "s", Some("20261110T150000Z")),
            ("d_20261112", "d", Some("20261112")),
            ("single", "single", None),
        ]
    );
}

/// A series comes as its master with its rules, a changed occurrence as an exception
/// of the series, and a deleted occurrence as a removed key, in a snapshot as in a delta. A
/// master starts before the window (Google's bounds decide which series are in it).
#[tokio::test]
async fn masters_exceptions_and_deleted_occurrences() {
    let fake = MockServer::start().await;
    let reader = GoogleCalendar::new(Arc::new(Tokens::default()), &fake.uri()).unwrap();
    Mock::given(method("GET"))
        .and(path("/calendar/v3/users/me/calendarList"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "kind": "calendar#calendarList",
            "items": [{"id":"home","primary":true,"timeZone":"Europe/Berlin"}]
        })))
        .mount(&fake)
        .await;
    let page = |items: serde_json::Value| {
        ResponseTemplate::new(200).set_body_json(json!({
            "kind":"calendar#events", "nextSyncToken":"seed", "items": items
        }))
    };
    Mock::given(method("GET"))
        .and(path("/calendar/v3/calendars/home/events"))
        .and(query_param("singleEvents", "false"))
        .and(query_param("showDeleted", "true"))
        .and(query_param_is_missing("syncToken"))
        .respond_with(page(json!([
            {"id":"weekly","etag":"\"m1\"","summary":"Standup",
             "start":{"dateTime":"2026-01-05T09:00:00+01:00","timeZone":"Europe/Berlin"},
             "end":{"dateTime":"2026-01-05T09:15:00+01:00","timeZone":"Europe/Berlin"},
             "recurrence":["RRULE:FREQ=WEEKLY;BYDAY=MO",
                           "EXDATE;TZID=Europe/Berlin:20261102T090000"]},
            {"id":"weekly_20261109T080000Z","etag":"\"e1\"","recurringEventId":"weekly",
             "summary":"Standup (moved)",
             "originalStartTime":{"dateTime":"2026-11-09T09:00:00+01:00","timeZone":"Europe/Berlin"},
             "start":{"dateTime":"2026-11-09T11:00:00+01:00"},"end":{"dateTime":"2026-11-09T11:15:00+01:00"}},
            {"id":"weekly_20261116T080000Z","status":"cancelled","recurringEventId":"weekly",
             "originalStartTime":{"dateTime":"2026-11-16T09:00:00+01:00","timeZone":"Europe/Berlin"}},
            {"id":"bad","recurrence":["RRULE:FREQ=DAILY","SUMMARY:x"],
             "start":{"dateTime":"2026-11-10T09:00:00Z"},"end":{"dateTime":"2026-11-10T10:00:00Z"}},
            {"id":"gone","status":"cancelled"}
        ])))
        .expect(1)
        .mount(&fake)
        .await;
    let calendar = reader.calendars().await.unwrap().remove(0);
    let snapshot = sync(&reader, &calendar, &visible_week(), None)
        .await
        .unwrap();
    assert_eq!(snapshot.coverage, Coverage::Window);
    // The master starts in January, outside the week: Google put it in the snapshot.
    let master = &snapshot.items[0];
    assert_eq!(master.key, key("weekly"));
    assert_eq!(master.instance.as_deref(), Some("weekly"));
    assert_eq!(
        master.kind,
        ItemKind::Master {
            recurrence: hyperbox_core::contract::calendar::Recurrence::Rule {
                rrule: vec!["FREQ=WEEKLY;BYDAY=MO".into()],
                rdate: vec![],
                exdate: vec!["20261102T080000Z".into()],
            }
        }
    );
    let exception = &snapshot.items[1];
    assert_eq!(exception.kind, ItemKind::Exception);
    assert_eq!(
        exception.key,
        ItemKey {
            uid: "weekly".into(),
            recurrence_id: Some("20261109T080000Z".into())
        }
    );
    assert_eq!(
        exception.instance.as_deref(),
        Some("weekly_20261109T080000Z")
    );
    assert_eq!(snapshot.items.len(), 2);
    // A master whose rules do not read is counted, not saved.
    assert_eq!(snapshot.skipped, 1);
    // The deleted occurrence is removed by its key; a deleted single event is not in a
    // snapshot at all.
    assert_eq!(
        snapshot.removed,
        [ItemKey {
            uid: "weekly".into(),
            recurrence_id: Some("20261116T080000Z".into())
        }]
    );
    assert_eq!(parts(&snapshot.cursor)["masters"], true);
}

/// A cursor of expanded reads (before series masters) cannot continue: its deltas would bring server
/// instances. The next read is a snapshot of masters; a page set in flight expires.
#[tokio::test]
async fn a_cursor_of_expanded_reads_starts_a_snapshot_of_masters() {
    let fake = MockServer::start().await;
    let (reader, calendar, seed) = seeded(&fake, "seed").await;
    let mut old = parts(&seed);
    old.as_object_mut().unwrap().remove("masters");
    let old = CalendarCursor(old.to_string());
    Mock::given(method("GET"))
        .and(path("/calendar/v3/calendars/home/events"))
        .and(query_param_is_missing("syncToken"))
        .and(query_param("singleEvents", "false"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "kind":"calendar#events", "nextSyncToken":"fresh", "items":[]
        })))
        .expect(1)
        .mount(&fake)
        .await;
    let read = sync(&reader, &calendar, &visible_week(), Some(&old))
        .await
        .unwrap();
    assert_eq!(read.coverage, Coverage::Window);
    assert_eq!(parts(&read.cursor)["token"], "fresh");
    let mut paging = parts(&old);
    paging["page"] = "p2".into();
    let paging = CalendarCursor(paging.to_string());
    assert!(matches!(
        reader
            .changes(&calendar, &visible_week(), Some(&paging))
            .await,
        Err(Error::CursorExpired(_))
    ));
}

#[tokio::test]
async fn calendar_list_validates_last_complete_single_page_and_exposes_server_errors() {
    let fake = MockServer::start().await;
    let reader = GoogleCalendar::new(Arc::new(Tokens::default()), &fake.uri()).unwrap();
    // One responder also detects conditions sent on an unexpected page or after a changed 200.
    let step = AtomicUsize::new(0);
    Mock::given(path("/calendar/v3/users/me/calendarList"))
        .respond_with(move |request: &wiremock::Request| {
            let step = step.fetch_add(1, Ordering::Relaxed);
            let etag = request.headers.get("if-none-match").and_then(|h| h.to_str().ok());
            let cursor = request.url.query_pairs().find(|(key, _)| key == "pageToken");
            match step {
                0 | 7 => {
                    assert_eq!(etag, None);
                    ResponseTemplate::new(200).set_body_json(json!({
                        "kind":"calendar#calendarList", "etag":"\"v1\"",
                        "items":[{"id":"one", "summary":"First"}]
                    }))
                }
                1 | 2 => {
                    assert_eq!(etag, Some("\"v1\""));
                    ResponseTemplate::new(if step == 1 {304} else {503})
                }
                3 => {
                    assert_eq!(etag, Some("\"v1\""));
                    ResponseTemplate::new(200).insert_header("ETag", "\"v2\"").set_body_json(json!({
                        "kind":"calendar#calendarList","items":[{"id":"two", "summary":"Second"}]
                    }))
                }
                4 => {
                    assert_eq!(etag, Some("\"v2\""));
                    ResponseTemplate::new(304)
                }
                5 => {
                    assert_eq!(etag, Some("\"v2\""));
                    ResponseTemplate::new(200).set_body_json(json!({
                        "kind":"calendar#calendarList", "etag":"\"first-page\"",
                        "items":[{"id":"two"}], "nextPageToken":"p2"
                    }))
                }
                6 => {
                    assert_eq!(etag, None);
                    assert!(cursor.is_some_and(|(_, value)| value == "p2"));
                    ResponseTemplate::new(200).set_body_json(json!({
                        "kind":"calendar#calendarList","etag":"\"second-page\"", "items":[{"id":"three"}]
                    }))
                }
                _ => unreachable!(),
            }
        }).expect(8).mount(&fake).await;
    assert_eq!(reader.calendars().await.unwrap()[0].name, "First");
    assert_eq!(reader.calendars().await.unwrap()[0].name, "First");
    assert!(matches!(
        reader.calendars().await,
        Err(Error::Server { .. })
    ));
    assert_eq!(reader.calendars().await.unwrap()[0].name, "Second");
    assert_eq!(reader.calendars().await.unwrap()[0].name, "Second");
    assert_eq!(reader.calendars().await.unwrap().len(), 2);
    assert_eq!(reader.calendars().await.unwrap()[0].name, "First");
}
