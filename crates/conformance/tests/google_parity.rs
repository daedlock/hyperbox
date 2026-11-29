//! Parity (HB-192, P-15): the local expansion of Google's series equals Google's own
//! `singleEvents=true` list, to the minute, all-day rules included. Each fixture in
//! `fixtures/google_parity` holds both reads of one calendar for one window (README.md there).
//! The series read goes through the real adapter and the store; the week rows are compared
//! with Google's instances.
use std::collections::BTreeMap;
use std::path::Path;

use hyperbox_conformance::engine::gmail_account;
use hyperbox_conformance::gmail::{FakeToken, TOKEN};
use hyperbox_core::contract::calendar::{CalendarRange, CalendarUpdate, When};
use hyperbox_core::contract::store::Store;
use hyperbox_gmail::calendar::GoogleCalendar;
use hyperbox_store::SqliteStore;
use jiff::{Timestamp, civil::DateTime, tz::TimeZone};
use serde_json::{Value, json};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const DAY_MS: i64 = 86_400_000;

#[tokio::test]
async fn local_expansion_equals_googles_single_events_list() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/google_parity");
    let mut fixtures: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    fixtures.sort();
    assert!(!fixtures.is_empty());
    for fixture in fixtures {
        parity(&fixture).await;
    }
}

/// One shown event: its provider id, and its start and end to the minute (dates for all-day).
type Shown = BTreeMap<String, (String, String)>;

async fn parity(file: &Path) {
    let name = file.file_name().unwrap().to_string_lossy().into_owned();
    let fixture: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    let zone = fixture["calendar"]["timeZone"].as_str().unwrap().to_owned();
    let instant = |key: &str| {
        fixture["window"][key]
            .as_str()
            .unwrap()
            .parse::<Timestamp>()
            .unwrap()
    };
    let (min, max) = (instant("timeMin"), instant("timeMax"));
    let window = CalendarRange {
        start_ms: min.as_millisecond(),
        end_ms: max.as_millisecond(),
        start_date: min.to_zoned(TimeZone::UTC).date().to_string(),
        end_date: max.to_zoned(TimeZone::UTC).date().to_string(),
    };

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/calendar/v3/users/me/calendarList"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "kind": "calendar#calendarList",
            "items": [{"id": "home", "primary": true, "accessRole": "owner", "timeZone": zone}]
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/calendar/v3/calendars/home/events"))
        .and(query_param("singleEvents", "false"))
        .and(query_param("showDeleted", "true"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "kind": "calendar#events", "nextSyncToken": "parity",
            "items": fixture["masters"],
        })))
        .expect(1)
        .mount(&server)
        .await;
    let google = GoogleCalendar::new(FakeToken::new(TOKEN), &server.uri()).unwrap();
    let calendar = google.calendars().await.unwrap().remove(0);
    let page = google.changes(&calendar, &window, None).await.unwrap();
    assert!(!page.more);
    assert_eq!(page.skipped, 0, "{name}: events the adapter could not read");
    let mut update = CalendarUpdate::new(
        hyperbox_core::contract::calendar::CalendarInfo {
            remote_id: calendar.id.clone(),
            name: calendar.name.clone(),
            primary: true,
            writable: true,
            ..Default::default()
        },
        1,
    );
    update.add(page);

    let mut store = SqliteStore::in_memory().unwrap();
    let account = store.add_account(&gmail_account()).unwrap();
    let mut sync = store.begin_calendar_sync(account, window.clone()).unwrap();
    sync.window = true;
    assert!(store.apply_calendar_refresh(&sync, &[update], &[]).unwrap());
    let rows = store
        .calendar_events(
            window.start_ms,
            window.end_ms,
            &window.start_date,
            &window.end_date,
        )
        .unwrap();

    // Events within a day of the window's edges are left out on both sides: Google and the
    // week query bound all-day events in different zones there.
    let inner = (window.start_ms + DAY_MS, window.end_ms - DAY_MS);
    let mut local = Shown::new();
    let mut etags = BTreeMap::new();
    for (id, event) in rows {
        if let Some(times) = times_of(&event.when, inner) {
            assert!(
                local.insert(event.uid.clone(), times).is_none(),
                "{name}: {} shown twice",
                event.uid
            );
            if id < 0 {
                etags.insert(event.uid, event.details.etag);
            }
        }
    }
    let mut expected = Shown::new();
    let mut own_etags = Vec::new();
    for instance in fixture["instances"].as_array().unwrap() {
        let id = instance["id"].as_str().unwrap().to_owned();
        let when = google_when(instance, &zone);
        if let Some(times) = times_of(&when, inner) {
            if let Some(etag) = etags.get(&id)
                && Some(etag.as_str()) != instance["etag"].as_str()
            {
                own_etags.push(id.clone());
            }
            expected.insert(id, times);
        }
    }
    let missing: Vec<_> = expected
        .iter()
        .filter(|(id, times)| local.get(*id) != Some(times))
        .collect();
    let extra: Vec<_> = local
        .iter()
        .filter(|(id, times)| expected.get(*id) != Some(times))
        .collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "{name}: {} instances, {} shown\nGoogle has, the week does not: {missing:#?}\n\
         the week has, Google does not: {extra:#?}",
        expected.len(),
        local.len(),
    );
    // Not a failure: the edit of an occurrence sends its master's etag, and the adapter takes
    // the instance's own while the series is unchanged (google_calendar_series). The count
    // says which model Google uses on real data.
    eprintln!(
        "{name}: {} instances equal; {} of {} occurrences without an exception have an etag \
         of their own, not their master's",
        expected.len(),
        own_etags.len(),
        etags.len(),
    );
}

/// An event's times to the minute (UTC) or its dates, when it lies inside `inner`.
fn times_of(when: &When, (from, to): (i64, i64)) -> Option<(String, String)> {
    let minute = |ms: i64| {
        Timestamp::from_millisecond(ms - ms.rem_euclid(60_000))
            .unwrap()
            .to_string()
    };
    match when {
        When::Timed { start, end, .. } => {
            (*start >= from && *end <= to).then(|| (minute(*start), minute(*end)))
        }
        When::AllDay { start, end } => {
            let midnight = |d: &str| {
                d.parse::<jiff::civil::Date>()
                    .unwrap()
                    .to_zoned(TimeZone::UTC)
                    .unwrap()
                    .timestamp()
                    .as_millisecond()
            };
            (midnight(start) >= from && midnight(end) <= to).then(|| (start.clone(), end.clone()))
        }
    }
}

/// The times of a Google event as Google gives them: an offset, else its own zone, else the
/// calendar's.
fn google_when(event: &Value, calendar_zone: &str) -> When {
    let at = |boundary: &Value| -> i64 {
        let text = boundary["dateTime"].as_str().unwrap();
        match text.parse::<Timestamp>() {
            Ok(t) => t.as_millisecond(),
            Err(_) => {
                let zone = boundary["timeZone"].as_str().unwrap_or(calendar_zone);
                text.parse::<DateTime>()
                    .unwrap()
                    .to_zoned(TimeZone::get(zone).unwrap())
                    .unwrap()
                    .timestamp()
                    .as_millisecond()
            }
        }
    };
    if let Some(start) = event["start"]["date"].as_str() {
        When::AllDay {
            start: start.into(),
            end: event["end"]["date"].as_str().unwrap().into(),
        }
    } else {
        When::Timed {
            start: at(&event["start"]),
            end: at(&event["end"]),
            timezone: calendar_zone.into(),
        }
    }
}
