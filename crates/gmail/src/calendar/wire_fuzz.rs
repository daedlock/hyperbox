//! Fuzz-style: seeded changes of a Google events page and calendar list never panic. A page is
//! read or refused as `Server`; a page that is read counts each event at most once, and a
//! snapshot holds only events of its window, series masters (Google bounds them) and removed
//! occurrences. A master's `recurrence[]` gets hostile rule lines too.
use super::wire::{CalendarEntry, Page};
use super::*;
use serde_json::{Value, json};

struct Seed(u64);

impl Seed {
    fn next(&mut self) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 as usize
    }
}

fn week() -> CalendarRange {
    CalendarRange {
        start_ms: 1_794_265_200_000,
        end_ms: 1_794_870_000_000,
        start_date: "2026-11-09".into(),
        end_date: "2026-11-16".into(),
    }
}

fn calendar() -> RemoteCalendar {
    RemoteCalendar {
        id: "home".into(),
        name: "Home".into(),
        primary: true,
        writable: true,
        color: None,
        timezone: "Europe/Berlin".into(),
        account_address: "me@example.com".into(),
        owned: true,
    }
}

fn events() -> Value {
    json!({"kind": "calendar#events", "nextSyncToken": "next", "items": [
        {"id": "timed", "etag": "\"1\"", "status": "confirmed", "summary": "Review",
         "htmlLink": "https://calendar.example.com/e/1", "visibility": "private",
         "location": "Room 1", "description": "<p>Notes</p>",
         "start": {"dateTime": "2026-11-10T10:00:00", "timeZone": "America/New_York"},
         "end": {"dateTime": "2026-11-10T11:00:00", "timeZone": "America/New_York"},
         "creator": {"email": "me@example.com"},
         "organizer": {"email": "me@example.com", "self": true},
         "attendees": [{"email": "guest@example.com", "displayName": "Guest",
                        "responseStatus": "tentative"},
                       {"email": "me@example.com", "self": true, "organizer": true,
                        "responseStatus": "accepted"}],
         "hangoutLink": "https://meet.example.com/abc",
         "conferenceData": {"entryPoints": [{"entryPointType": "video",
                                             "uri": "https://meet.example.com/abc"}],
                            "createRequest": {"status": {"statusCode": "pending"}},
                            "conferenceSolution": {"key": {"type": "hangoutsMeet"}}}},
        {"id": "trip", "start": {"date": "2026-11-11"}, "end": {"date": "2026-11-13"},
         "organizer": {"email": "other@example.com"},
         "attendees": [{"email": "me@example.com", "responseStatus": "needsAction"}]},
        {"id": "s_20261112T090000Z", "recurringEventId": "s",
         "originalStartTime": {"dateTime": "2026-11-12T09:00:00Z"},
         "start": {"dateTime": "2026-11-12T09:30:00Z"}, "end": {"dateTime": "2026-11-12T10:00:00Z"}},
        {"id": "s_20261113T090000Z", "recurringEventId": "s", "status": "cancelled",
         "originalStartTime": {"dateTime": "2026-11-13T09:00:00Z"}},
        {"id": "far", "start": {"date": "2030-01-01"}, "end": {"date": "2030-01-02"}},
        {"id": "s", "etag": "\"m\"", "summary": "Series",
         "start": {"dateTime": "2026-01-05T09:00:00", "timeZone": "Europe/Berlin"},
         "end": {"dateTime": "2026-01-05T09:30:00", "timeZone": "Europe/Berlin"},
         "recurrence": ["RRULE:FREQ=WEEKLY;BYDAY=MO,TH;UNTIL=20271231T225959Z",
                        "EXDATE;TZID=Europe/Berlin:20261112T090000,20261116T090000",
                        "RDATE;VALUE=DATE:20261224"]},
        {"id": "birthday", "start": {"date": "1990-03-14"}, "end": {"date": "1990-03-15"},
         "recurrence": ["RRULE:FREQ=YEARLY", "EXDATE;VALUE=DATE:20270314"]}
    ]})
}

fn list() -> Value {
    json!({"kind": "calendar#calendarList", "etag": "\"e\"", "items": [
        {"id": "me@example.com", "summary": "Me", "primary": true, "timeZone": "UTC",
         "accessRole": "owner", "backgroundColor": "#0b8043"},
        {"id": "team@example.com", "summary": "Team", "summaryOverride": "Mine",
         "accessRole": "reader", "backgroundColor": "#ff0000"}
    ]})
}

/// Values a hostile or broken server could send anywhere.
fn hostile(seed: &mut Seed) -> Value {
    let values = [
        Value::Null,
        json!(true),
        json!(0),
        json!(-1),
        json!(i64::MAX),
        json!(u64::MAX),
        json!(1e308),
        json!(-0.5),
        json!(""),
        json!("cancelled"),
        json!("2026-13-40"),
        json!("2026-11-10T25:00:00Z"),
        json!("-009999-01-01"),
        json!("9999-12-31T23:59:59Z"),
        json!("2026-11-10T10:00:00"),
        json!("US/Pacific-New"),
        json!("Mars/Olympus"),
        json!("javascript:alert(1)"),
        json!("\u{0}\u{7f}é☕\u{202e}"),
        json!("x".repeat(10_000)),
        json!([]),
        json!([null, 1, "a"]),
        json!({}),
        json!({"date": "2026-11-10"}),
        json!({"dateTime": "2026-11-10T10:00:00Z", "timeZone": "Mars/Olympus"}),
        json!({"email": "me@example.com", "self": true}),
        json!("RRULE:FREQ=SECONDLY"),
        json!("RRULE:FREQ=YEARLY;COUNT=4294967295;BYMONTH=2;BYMONTHDAY=30"),
        json!("RRULE:FREQ=MONTHLY;BYDAY=-53MO;BYSETPOS=-366"),
        json!("RRULE:FREQ=DAILY\r\nEND:VEVENT\r\nBEGIN:VEVENT"),
        json!("EXDATE;TZID=Mars/Olympus:20261112T090000"),
        json!("EXDATE;VALUE=DATE:00000000"),
        json!("RDATE;VALUE=PERIOD:20261201T100000Z/PT1H"),
        json!(["RRULE:FREQ=HOURLY;INTERVAL=0", "EXRULE:FREQ=DAILY"]),
    ];
    values[seed.next() % values.len()].clone()
}

/// The JSON pointer of every value in `value`.
fn pointers(value: &Value, at: String, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                pointers(child, format!("{at}/{key}"), out);
            }
        }
        Value::Array(items) => {
            for (i, child) in items.iter().enumerate() {
                pointers(child, format!("{at}/{i}"), out);
            }
        }
        _ => {}
    }
    out.push(at);
}

/// `base` with 1 to 3 values replaced or removed, then, one time in four, cut or with one
/// byte changed.
fn mutated(base: &Value, seed: &mut Seed) -> Vec<u8> {
    let mut value = base.clone();
    for _ in 0..1 + seed.next() % 3 {
        let mut all = Vec::new();
        pointers(&value, String::new(), &mut all);
        let at = all[seed.next() % all.len()].clone();
        if seed.next().is_multiple_of(4) && !at.is_empty() {
            let (parent, key) = at.rsplit_once('/').unwrap();
            match value.pointer_mut(parent) {
                Some(Value::Object(map)) => drop(map.remove(key)),
                Some(Value::Array(items)) => drop(items.remove(key.parse::<usize>().unwrap())),
                _ => {}
            }
        } else if let Some(slot) = value.pointer_mut(&at) {
            *slot = hostile(seed);
        }
    }
    let mut bytes = serde_json::to_vec(&value).unwrap();
    match seed.next() % 8 {
        0 => bytes.truncate(seed.next() % bytes.len()),
        1 => {
            let i = seed.next() % bytes.len();
            bytes[i] = seed.next() as u8;
        }
        _ => {}
    }
    bytes
}

#[test]
fn changed_server_json_never_panics_and_errors_are_server() {
    let mut seed = Seed(0x9e37_79b9_7f4a_7c15);
    let calendar = calendar();
    let window = week();
    let (base, list) = (events(), list());
    let (mut read, mut items, mut skipped) = (0, 0, 0);
    for _ in 0..3_000 {
        let body = mutated(&base, &mut seed);
        let sent = serde_json::from_slice::<Value>(&body)
            .ok()
            .and_then(|v| v["items"].as_array().map(Vec::len))
            .unwrap_or(0);
        for token in [None, Some("seed".to_owned())] {
            let delta = token.is_some();
            let position = cursor::Position {
                window: window.clone(),
                token,
                page: None,
                masters: true,
            };
            match events_page(&body, &calendar, position) {
                Err(Error::Server { .. }) => {}
                Err(other) => panic!("{other:?} for {}", String::from_utf8_lossy(&body)),
                Ok(page) => {
                    read += 1;
                    items += page.items.len();
                    skipped += page.skipped;
                    assert!(page.items.len() + page.removed.len() + page.skipped <= sent);
                    if !delta {
                        assert!(page.removed.iter().all(|k| k.recurrence_id.is_some()));
                        assert!(page.items.iter().all(|i| {
                            matches!(i.kind, ItemKind::Master { .. })
                                || overlaps(&i.event.when, &window)
                        }));
                    }
                    for item in &page.items {
                        assert!(!item.key.uid.is_empty());
                    }
                }
            }
        }
        let body = mutated(&list, &mut seed);
        if let Ok(page) = serde_json::from_slice::<Page<CalendarEntry>>(&body) {
            for entry in page.items {
                let _ = hex_color(&entry.background_color);
            }
        }
    }
    // The seed reaches every side: pages read and refused, events read and skipped.
    assert!(read > 1_000 && read < 6_000, "{read} pages read");
    assert!(
        items > 1_000 && skipped > 100,
        "{items} items, {skipped} skipped"
    );
}
