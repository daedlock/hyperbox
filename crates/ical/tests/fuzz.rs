//! Broken ICS bytes never panic and never hang: the provider exports and iTIP messages
//! mutated a few thousand times (seeded, so a failure repeats), plus hand-written hostile
//! input.

use chrono::NaiveDateTime;
use hyperbox_core::contract::calendar::{CalendarRange, Change, EventEdit, Rsvp, Scope, When};
use hyperbox_ical::itip::{Holder, Method, Receipt, Received};
use hyperbox_ical::scope::{Action, ObjectEdit, apply};
use hyperbox_ical::{Object, PartStat, expand, itip, parse, repeat};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const FIXTURES: [&str; 5] = [
    "google.ics",
    "apple.ics",
    "fastmail.ics",
    "nextcloud.ics",
    "outlook.ics",
];

/// Pieces that make parsers take unusual paths.
const TOKENS: &[&str] = &[
    "BEGIN:VCALENDAR\r\n",
    "BEGIN:VEVENT\r\n",
    "END:VEVENT\r\n",
    "END:VCALENDAR\r\n",
    "BEGIN:VALARM\r\n",
    "BEGIN:VTIMEZONE\r\nTZID:X\r\nBEGIN:STANDARD\r\n",
    "TZOFFSETFROM:+9999\r\n",
    "TZOFFSETTO:-2400\r\n",
    ";TZID=",
    ";TZID=\"",
    ";VALUE=DATE",
    ";VALUE=PERIOD",
    "\r\n ",
    "\n\t",
    "\\",
    "\"",
    ":",
    ";",
    ",",
    "=",
    "\u{feff}",
    "\u{0}",
    "é",
    "RRULE:FREQ=SECONDLY\r\n",
    "RRULE:FREQ=HOURLY;INTERVAL=0\r\n",
    "RRULE:FREQ=YEARLY;COUNT=4294967295;BYMONTH=2;BYMONTHDAY=30\r\n",
    "RRULE:FREQ=MONTHLY;BYDAY=-53MO;BYSETPOS=-366\r\n",
    "RRULE:FREQ=DAILY;UNTIL=00000000\r\n",
    "RDATE;VALUE=PERIOD:20261201T100000Z/PT1H,20261202T100000Z/20261201T000000Z\r\n",
    "EXDATE:99991231T235960Z\r\n",
    "DTSTART:00000101T000000Z\r\n",
    "DTSTART;VALUE=DATE:99991231\r\n",
    "DTEND:19700101T000000Z\r\n",
    "DURATION:-P9999999W\r\n",
    "RECURRENCE-ID;RANGE=THISANDFUTURE:20261201T100000Z\r\n",
    "SEQUENCE:-1\r\n",
    "SEQUENCE:4294967295\r\n",
    "SEQUENCE:2147483647\r\n",
    "SEQUENCE:2147483648\r\n",
    "SEQUENCE:99999999999999999999\r\n",
    "SEQUENCE:\r\n",
    "METHOD:REQUEST\r\n",
    "METHOD:REPLY\r\n",
    "METHOD:CANCEL\r\n",
    "RECURRENCE-ID:20261202T100000Z\r\n",
    "ORGANIZER;SENT-BY=\"mailto:\":mailto:alex@example.com\r\n",
    "ORGANIZER:mailto:kim@example.com\r\n",
    "ATTENDEE;PARTSTAT=ACCEPTED;SENT-BY=\"\":mailto:kim@example.com\r\n",
    "X-HYPERBOX-CARRIER:TRUE\r\n",
    "X-HYPERBOX-UNCONFIRMED:TRUE\r\n",
    // Attacks on Hyperbox's own state (fix round 6b): a sender sets or clears a mark, or
    // brings a CANCEL record or parameters; each holds ATTACK, which no copy may keep.
    "x-hyperbox-carrier:ATTACK\r\n",
    "X-HYPERBOX-UNCONFIRMED;X-ATTACK=1:FALSE\r\n",
    "X-HYPERBOX-CANCELLED;SEQUENCE=2147483647;X-ATTACK=1:20261202T100000Z\r\n",
    "X-HYPERBOX-ENDED;SEQUENCE=2147483647;X-ATTACK=1:20261201T100000Z\r\n",
    "X-HYPERBOX-HEARD:ATTACK\r\n",
    // The same state under the name before the rename (Hushbox): still the receiver's own.
    "X-HUSHBOX-HEARD:ATTACK\r\n",
    "X-HUSHBOX-CANCELLED;SEQUENCE=2147483647;X-ATTACK=1:20261203T100000Z\r\n",
    ";X-HUSHBOX-ATTACK=TRUE",
    "DTSTAMP:99991231T235959Z\r\n",
    ";X-HYPERBOX-ATTACK=TRUE;X-CALENDARSERVER-DTSTAMP=99991231T235959Z",
    "ORGANIZER;X-HYPERBOX-ATTACK=TRUE:mailto:alex@example.com\r\n",
    "ATTENDEE;PARTSTAT=X-ODD;CN=\"a\\\"b\":urn:uuid:1\r\n",
    "CONFERENCE;VALUE=URI:data:text/plain;base64,QUJD\r\n",
];

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

fn mutate(rng: &mut Rng, mut bytes: Vec<u8>) -> Vec<u8> {
    for _ in 0..=rng.below(6) {
        let at = rng.below(bytes.len() + 1);
        match rng.below(7) {
            0 if !bytes.is_empty() => {
                let last = bytes.len() - 1;
                bytes[at.min(last)] = rng.next() as u8;
            }
            1 => {
                let end = (at + rng.below(64)).min(bytes.len());
                bytes.drain(at..end);
            }
            2 => {
                let token = TOKENS[rng.below(TOKENS.len())].as_bytes();
                bytes.splice(at..at, token.iter().copied());
            }
            3 => {
                // Repeat a line: a second DTSTART, master or VTIMEZONE.
                let start = bytes[..at]
                    .iter()
                    .rposition(|b| *b == b'\n')
                    .map_or(0, |p| p + 1);
                let end = bytes[at..]
                    .iter()
                    .position(|b| *b == b'\n')
                    .map_or(bytes.len(), |p| at + p + 1);
                let line = bytes[start..end].to_vec();
                bytes.splice(end..end, line);
            }
            4 => bytes.truncate(at),
            5 => bytes.retain(|b| *b != b'\r'),
            _ => {
                let digit = bytes.iter().skip(at).position(u8::is_ascii_digit);
                if let Some(p) = digit {
                    bytes[at + p] = b'0' + rng.below(10) as u8;
                }
            }
        }
    }
    bytes
}

fn window() -> CalendarRange {
    CalendarRange {
        start_ms: 1_767_225_600_000, // 2026-01-01
        end_ms: 1_861_920_000_000,   // 2029-01-01
        start_date: "2026-01-01".into(),
        end_date: "2029-01-01".into(),
    }
}

/// What the crate does with untrusted bytes on every sync: parse, expand, write.
fn exercise(bytes: &[u8]) {
    let Ok(parsed) = parse(bytes, "Europe/Berlin") else {
        return;
    };
    let range = window();
    for object in &parsed.objects {
        if let Some(master) = &object.master {
            let _ = expand(master, &object.overrides, &range);
        }
        if let Some(text) = object.to_ics() {
            let again = parse(text.as_bytes(), "Europe/Berlin").expect("own output parses");
            assert_eq!(again.objects.len(), 1, "own output is one object:\n{text}");
        }
    }
}

/// Messages that `receive` read as iTIP and applied to a copy: the fuzz reaches it.
static RECEIVED: AtomicUsize = AtomicUsize::new(0);

/// What the crate does with untrusted bytes on a person's action: an invitation read and
/// applied to the stored copy (`stored`, the unmutated seed) by every method and sender, and
/// every scope action on the first occurrence with the iTIP messages about it.
fn act(bytes: &[u8], stored: &[Object]) {
    if let Ok(message) = itip::read(bytes, "Europe/Berlin") {
        for incoming in &message.objects {
            let copy = stored.iter().find(|o| o.uid == incoming.uid);
            let organizer = incoming
                .master
                .iter()
                .chain(&incoming.overrides)
                .find_map(|e| e.organizer.as_ref())
                .map(|o| o.email.clone())
                .unwrap_or_default();
            let senders = [organizer.as_str(), "mailto:KIM@example.com", "", "mailto:"];
            let methods = [Method::Request, Method::Reply, Method::Cancel];
            let receipts = [Holder::Organizer, Holder::Attendee].map(|holder| Receipt {
                holder,
                now_ms: NOW,
            });
            for (method, receipt) in methods.into_iter().flat_map(|m| receipts.map(|r| (m, r))) {
                for sender in senders {
                    let received = itip::receive(copy, method, incoming, sender, receipt);
                    if let Received::Updated { object, .. } = &received {
                        RECEIVED.fetch_add(1, Ordering::Relaxed);
                        let text = object.to_ics().expect("a received copy writes");
                        parse(text.as_bytes(), "Europe/Berlin").expect("a received copy parses");
                        keeps_no_attack(&text);
                        stamps_by_now(&text, copy);
                        one_stamp_per_event(&text);
                        match method {
                            Method::Reply => answers_by_now(&text, copy),
                            _ => keeps_answer_times(&text, copy),
                        }
                    }
                    let _ = itip::receive(None, method, incoming, sender, receipt);
                }
            }
        }
    }
    let Ok(parsed) = parse(bytes, "Europe/Berlin") else {
        return;
    };
    for object in &parsed.objects {
        let first = object.master.as_ref().and_then(|master| {
            let expansion = expand(master, &object.overrides, &window());
            expansion.occurrences.into_iter().next()
        });
        let later = first.as_ref().map(|o| match &o.when {
            When::Timed {
                start,
                end,
                timezone,
            } => When::Timed {
                start: start + 3_600_000,
                end: end + 3_600_000,
                timezone: timezone.clone(),
            },
            day => day.clone(),
        });
        let first = first.map(|o| o.recurrence_id);
        let edit = |when: Option<When>| {
            Change::Edit(EventEdit {
                title: Some("Edited".into()),
                when,
                guests: vec!["kim@example.com".into()],
                removed_guests: Vec::new(),
                add_meet: false,
            })
        };
        let changes = [
            edit(None),
            edit(later),
            Change::Delete,
            Change::Answer(Rsvp::Yes),
        ];
        let pairs = [Scope::This, Scope::Following, Scope::All]
            .into_iter()
            .flat_map(|scope| changes.iter().map(move |change| (scope, change.clone())));
        for (scope, change) in pairs {
            let action = Action {
                occurrence: first.clone(),
                scope,
                change,
                request: "fuzz@example.com".into(),
                account: "kim@example.com".into(),
            };
            let Ok(outcome) = apply(object, &action) else {
                continue;
            };
            for target in &outcome.targets {
                if let Some(text) = itip::message(target, 0) {
                    sends_no_state(&text);
                }
            }
            for edit in outcome.edits {
                if let ObjectEdit::Put(made) | ObjectEdit::Create(made) = edit
                    && let Some(text) = made.to_ics()
                {
                    parse(text.as_bytes(), "Europe/Berlin").expect("an edit parses");
                }
            }
        }
        let reply = itip::reply(
            object,
            first.as_deref(),
            "kim@example.com",
            PartStat::Accepted,
            0,
        );
        if let Some(text) = reply {
            sends_no_state(&text);
        }
    }
}

/// The name and the parameters of each line, in upper case: the text before the first `:`
/// outside quotes. A value can hold any text.
fn heads(text: &str) -> Vec<String> {
    let text = text.replace("\r\n ", "").to_ascii_uppercase();
    let head = |line: &str| {
        let mut quoted = false;
        for (at, c) in line.char_indices() {
            match c {
                '"' => quoted = !quoted,
                ':' if !quoted => return line[..at].to_owned(),
                _ => {}
            }
        }
        line.to_owned()
    };
    text.split("\r\n").map(head).collect()
}

/// The prefixes of the receiver's own state: Hyperbox's, and Hushbox's before the rename.
const OWN: [&str; 2] = ["X-HYPERBOX-", "X-HUSHBOX-"];

/// A received copy keeps no own-state parameter and no own-state line of a sender.
fn keeps_no_attack(text: &str) {
    for head in heads(text) {
        for own in OWN {
            assert!(
                !head.contains(&format!(";{own}")),
                "a parameter came in: {head}\n{text}"
            );
            let attack = head.starts_with(own) && head.contains("ATTACK");
            assert!(!attack, "a line came in: {head}\n{text}");
        }
    }
}

/// The `X-CALENDARSERVER-DTSTAMP` values of each line.
fn answer_times(text: &str) -> Vec<String> {
    let mut times: Vec<String> = heads(text)
        .iter()
        .flat_map(|head| head.split(';').skip(1))
        .filter_map(|param| param.strip_prefix("X-CALENDARSERVER-DTSTAMP="))
        .map(str::to_owned)
        .collect();
    times.sort();
    times.dedup();
    times
}

/// A REQUEST or CANCEL sets no answer time: each one of the received copy is the stored
/// copy's.
fn keeps_answer_times(text: &str, copy: Option<&Object>) {
    let stored = copy
        .and_then(Object::to_ics)
        .map(|t| answer_times(&t))
        .unwrap_or_default();
    for time in answer_times(text) {
        assert!(
            stored.contains(&time),
            "an answer time came in: {time}\n{text}"
        );
    }
}

/// The receive time of the fuzz: 20 November 2026, 00:00 UTC.
const NOW: i64 = 1_795_132_800_000;

const RECEIPT: Receipt = Receipt {
    holder: Holder::Organizer,
    now_ms: NOW,
};

/// A REPLY sets no answer time later than a day after the receive time: each new one is at
/// most 21 November 2026, 00:00 UTC.
fn answers_by_now(text: &str, copy: Option<&Object>) {
    let stored = copy
        .and_then(Object::to_ics)
        .map(|t| answer_times(&t))
        .unwrap_or_default();
    for time in answer_times(text) {
        let new = !stored.contains(&time);
        assert!(
            !new || time.as_str() <= "20261121T000000Z",
            "a future answer time: {time}\n{text}"
        );
    }
}

/// The DTSTAMP values that the crate reads: each DTSTAMP line and each DTSTAMP parameter (of
/// the CANCEL records) of a top-level VEVENT that is a UTC time. A nested
/// component is the sender's data, which the crate keeps and never compares.
fn stamps(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut depth = 0usize;
    for line in text.replace("\r\n ", "").split("\r\n") {
        let line = line.to_ascii_uppercase();
        if line.starts_with("BEGIN:") {
            depth += 1;
        } else if line.starts_with("END:") {
            depth = depth.saturating_sub(1);
        }
        if depth != 2 {
            continue;
        }
        if let Some(value) = line.strip_prefix("DTSTAMP:") {
            found.push(value.to_owned());
        }
        let head = line.split(':').next().unwrap_or_default();
        for param in head.split(';').skip(1) {
            if let Some(value) = param.strip_prefix("DTSTAMP=") {
                found.push(value.to_owned());
            }
        }
    }
    found.retain(|v| NaiveDateTime::parse_from_str(v, "%Y%m%dT%H%M%SZ").is_ok());
    found
}

/// Each top-level VEVENT of a received copy has at most one DTSTAMP line (RFC 5545 3.6.1).
fn one_stamp_per_event(text: &str) {
    let mut depth = 0usize;
    let mut count = 0;
    for line in text.replace("\r\n ", "").split("\r\n") {
        let line = line.to_ascii_uppercase();
        if line.starts_with("BEGIN:") {
            depth += 1;
            count = if depth == 2 { 0 } else { count };
        } else if line.starts_with("END:") {
            depth = depth.saturating_sub(1);
        } else if depth == 2 && line.split([';', ':']).next() == Some("DTSTAMP") {
            count += 1;
            assert!(count == 1, "a second DTSTAMP line: {line}\n{text}");
        }
    }
}

/// A received copy has no DTSTAMP later than a day after the receive time (21 November
/// 2026, 00:00 UTC) that the stored copy did not have.
fn stamps_by_now(text: &str, copy: Option<&Object>) {
    let stored = copy
        .and_then(Object::to_ics)
        .map(|t| stamps(&t))
        .unwrap_or_default();
    for stamp in stamps(text) {
        let new = !stored.contains(&stamp);
        assert!(
            !new || stamp.as_str() <= "20261121T000000Z",
            "a future DTSTAMP came in: {stamp}\n{text}"
        );
    }
}

/// An outgoing message carries none of Hyperbox's own state.
fn sends_no_state(text: &str) {
    for head in heads(text) {
        let mut parts = head.split(';');
        let name = parts.next().unwrap_or_default();
        let own = |name: &str| OWN.iter().any(|own| name.starts_with(own));
        let state = own(name)
            || parts.any(|param| {
                let name = param.split('=').next().unwrap_or_default();
                own(name) || name == "X-CALENDARSERVER-DTSTAMP"
            });
        assert!(!state, "sent: {head}\n{text}");
    }
}

fn check(case: &str, bytes: &[u8], stored: &[Object]) {
    let started = Instant::now();
    let result = catch_unwind(AssertUnwindSafe(|| {
        exercise(bytes);
        act(bytes, stored);
    }));
    let input = String::from_utf8_lossy(bytes);
    let shown: String = input.chars().take(2_000).collect();
    assert!(result.is_ok(), "{case} panicked on:\n{shown:?}");
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "{case} took {:?} on:\n{shown:?}",
        started.elapsed()
    );
}

/// The fastest of five runs: other builds share the machine, and their busy moments are not
/// the time of this code.
fn fastest(run: impl Fn()) -> Duration {
    (0..5)
        .map(|_| {
            let started = Instant::now();
            run();
            started.elapsed()
        })
        .min()
        .unwrap_or_default()
}

/// HB-184 third re-review: one parse groups VEVENTs by UID in linear time (50,000 UIDs took
/// 7 s in a debug build when each UID was looked up in a list).
#[test]
fn fifty_thousand_uids_parse_in_linear_time() {
    let mut text = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n");
    for i in 0..50_000 {
        text.push_str(&format!(
            "BEGIN:VEVENT\r\nUID:a{i}\r\nDTSTART:20261101T090000Z\r\nEND:VEVENT\r\n"
        ));
    }
    // Other components of the same UIDs are found by UID too.
    for i in 0..50_000 {
        text.push_str(&format!("BEGIN:VTODO\r\nUID:a{i}\r\nEND:VTODO\r\n"));
    }
    text.push_str("END:VCALENDAR\r\n");
    let took = fastest(|| {
        let parsed = parse(text.as_bytes(), "UTC").unwrap();
        assert_eq!(parsed.objects.len(), 50_000);
    });
    assert!(took < Duration::from_secs(3), "{took:?}");
}

/// The costly inputs of the HB-183 review: 17 s, 5 s and 29 s before their limits.
#[test]
fn costly_rules_and_zones_end_within_100_ms() {
    let list =
        |range: std::ops::Range<u32>| range.map(|n| n.to_string()).collect::<Vec<_>>().join(",");
    let event = |lines: &str| {
        format!(
            "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:x@example.com\r\n{lines}END:VEVENT\r\nEND:VCALENDAR\r\n"
        )
    };
    let daily = event(&format!(
        "DTSTART:20200101T000000Z\r\nRRULE:FREQ=DAILY;BYHOUR={};BYMINUTE={};BYSECOND={}\r\n",
        list(0..24),
        list(0..60),
        list(0..60)
    ));
    let yearly = event(&format!(
        "DTSTART:19000101T000000Z\r\nRRULE:FREQ=YEARLY;BYMONTH={};BYMONTHDAY={};BYHOUR={};BYMINUTE={}\r\n",
        list(1..13),
        list(1..32),
        list(0..24),
        list(0..60)
    ));
    // RFC 5545 allows one RRULE; 50 copies share the budget of one series.
    let copies = event(&format!(
        "DTSTART:20260101T000000Z\r\n{}",
        format!(
            "RRULE:FREQ=DAILY;BYHOUR={};BYMINUTE={}\r\n",
            list(0..24),
            list(0..60)
        )
        .repeat(50)
    ));
    let costliest = event(&format!(
        "DTSTART:19720101T000000Z\r\nRRULE:FREQ=DAILY;BYHOUR={}\r\n",
        list(0..24)
    ));
    let observances = |zone: usize| {
        (0..20)
            .map(|n| {
                format!(
                    "BEGIN:STANDARD\r\nDTSTART:18{:02}0101T000000\r\nTZOFFSETFROM:+0{}00\r\n\
                     TZOFFSETTO:+0{}00\r\nRRULE:FREQ=DAILY\r\nEND:STANDARD\r\n",
                    n,
                    zone % 9,
                    (zone + n) % 9
                )
            })
            .collect::<String>()
    };
    let zones = |count: usize, body: &dyn Fn(usize) -> String| {
        let mut text = String::from("BEGIN:VCALENDAR\r\n");
        for zone in 0..count {
            text.push_str(&format!(
                "BEGIN:VTIMEZONE\r\nTZID:Zone {zone}\r\n{}END:VTIMEZONE\r\n",
                body(zone)
            ));
        }
        for zone in 0..count {
            text.push_str(&format!(
                "BEGIN:VEVENT\r\nUID:{zone}@example.com\r\n\
                 DTSTART;TZID=Zone {zone}:20261201T100000\r\nEND:VEVENT\r\n"
            ));
        }
        text + "END:VCALENDAR\r\n"
    };
    let daily_zones = zones(50, &observances);
    // 300 zones with real yearly rules, each one different: only a few are matched.
    let yearly_zones = zones(300, &|zone| {
        format!(
            "BEGIN:STANDARD\r\nDTSTART:16011028T030000\r\nTZOFFSETFROM:+0200\r\n\
             TZOFFSETTO:+0100\r\nRRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH={}\r\nEND:STANDARD\r\n\
             BEGIN:DAYLIGHT\r\nDTSTART:16010325T020000\r\nTZOFFSETFROM:+0100\r\n\
             TZOFFSETTO:+0200\r\nRRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH={}\r\nEND:DAYLIGHT\r\n",
            9 + zone % 3,
            2 + zone % 4
        )
    });
    for (case, text) in [
        ("daily rule with time lists", daily),
        ("yearly rule with lists from 1900", yearly),
        ("50 zones with 20 daily observances", daily_zones),
        ("50 copies of one rule", copies),
        ("the costliest rule that is expanded", costliest.clone()),
    ] {
        check(case, text.as_bytes(), &[]);
        let took = fastest(|| exercise(text.as_bytes()));
        assert!(took < Duration::from_millis(100), "{case} took {took:?}");
    }
    // The costliest case is expanded, not refused: 20,822 days × 24 hours is just under the
    // budget of one series (a DTSTART in December 1971 is over it).
    let parsed = parse(costliest.as_bytes(), "UTC").unwrap();
    let master = parsed.objects[0].master.as_ref().unwrap();
    assert_eq!(expand(master, &[], &window()).refused, None);
    // One parse matches a few of the 300 zones (all of them took 1.4 s). The system zone list
    // loads once per process, here before the clock starts.
    let nextcloud = format!(
        "{}/tests/fixtures/nextcloud.ics",
        env!("CARGO_MANIFEST_DIR")
    );
    parse(&std::fs::read(nextcloud).unwrap(), "UTC").unwrap();
    assert_eq!(
        parse(yearly_zones.as_bytes(), "UTC").unwrap().objects.len(),
        300
    );
    let took = fastest(|| {
        parse(yearly_zones.as_bytes(), "UTC").unwrap();
    });
    assert!(
        took < Duration::from_millis(100),
        "300 custom zones took {took:?}"
    );
}

/// iTIP messages that `receive` takes from alex for the stored copy of `seed`: a series with
/// an override above the master and a THISANDFUTURE override, a REPLY of kim and a CANCEL,
/// at ordinary and extreme SEQUENCE values.
fn messages() -> Vec<(String, String)> {
    let event = |sequence: &str, lines: &str| {
        format!(
            "BEGIN:VEVENT\r\nUID:seed@example.com\r\nDTSTAMP:20261120T000000Z\r\n\
             SEQUENCE:{sequence}\r\nORGANIZER:mailto:alex@example.com\r\n\
             ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:kim@example.com\r\n{lines}END:VEVENT\r\n"
        )
    };
    let calendar = |method: Option<&str>, events: &str| {
        let method = method
            .map(|m| format!("METHOD:{m}\r\n"))
            .unwrap_or_default();
        format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{method}{events}END:VCALENDAR\r\n")
    };
    let series = |sequence: &str| {
        event(
            sequence,
            "DTSTART:20261201T100000Z\r\nDTEND:20261201T110000Z\r\nRRULE:FREQ=DAILY;COUNT=20\r\n",
        ) + &event(
            "7",
            "RECURRENCE-ID:20261203T100000Z\r\nDTSTART:20261203T150000Z\r\n\
             DTEND:20261203T160000Z\r\n",
        ) + &event(
            sequence,
            "RECURRENCE-ID;RANGE=THISANDFUTURE:20261205T100000Z\r\n\
             DTSTART:20261205T120000Z\r\nDTEND:20261205T130000Z\r\n",
        )
    };
    let stored = calendar(None, &series("3"));
    let mut seeds = Vec::new();
    // A REQUEST that sets Hyperbox's own state everywhere (fix round 6b).
    let attack = "X-HYPERBOX-CARRIER:ATTACK\r\nX-HYPERBOX-UNCONFIRMED;X-ATTACK=1:FALSE\r\n\
        X-HYPERBOX-ENDED;SEQUENCE=9;X-ATTACK=1:20261206T100000Z\r\nEND:VEVENT";
    let attacked = calendar(Some("REQUEST"), &series("4"))
        .replace("END:VEVENT", attack)
        .replace(
            "ATTENDEE;",
            "ATTENDEE;X-HYPERBOX-ATTACK=1;X-CALENDARSERVER-DTSTAMP=99991231T235959Z;",
        )
        .replacen(
            "VERSION:2.0\r\n",
            "VERSION:2.0\r\nX-HYPERBOX-ATTACK:1\r\n",
            1,
        );
    seeds.push(attacked.clone());
    seeds.push(attacked.replace("METHOD:REQUEST", "METHOD:CANCEL"));
    // A REQUEST and a CANCEL from an organizer client with a wrong clock (fix round 8, R3).
    let future = calendar(Some("REQUEST"), &series("4"))
        .replace("DTSTAMP:20261120T000000Z", "DTSTAMP:99991231T235959Z");
    seeds.push(future.clone());
    seeds.push(future.replace("METHOD:REQUEST", "METHOD:CANCEL"));
    // An event with two DTSTAMP lines, the second one far ahead (fix round 9, N4).
    seeds.push(calendar(Some("REQUEST"), &series("4")).replace(
        "DTSTAMP:20261120T000000Z\r\n",
        "DTSTAMP:20261120T000000Z\r\nDTSTAMP:99991231T235959Z\r\n",
    ));
    // REPLYs from a guest client with a wrong clock (fix round 7, N3).
    for lines in [
        "DTSTART:20261201T100000Z\r\n",
        "RECURRENCE-ID:20261208T100000Z\r\nDTSTART:20261208T120000Z\r\n",
    ] {
        let future = event("4", lines)
            .replace("NEEDS-ACTION", "ACCEPTED")
            .replace("DTSTAMP:20261120T000000Z", "DTSTAMP:99991231T235959Z");
        seeds.push(calendar(Some("REPLY"), &future));
    }
    for sequence in ["4", "0", "2147483647", "4294967295", "-1"] {
        seeds.push(calendar(Some("REQUEST"), &series(sequence)));
        seeds.push(calendar(
            Some("REPLY"),
            &event(
                sequence,
                "RECURRENCE-ID:20261208T100000Z\r\nDTSTART:20261208T120000Z\r\n",
            )
            .replace("NEEDS-ACTION", "ACCEPTED"),
        ));
        seeds.push(calendar(
            Some("CANCEL"),
            &event(
                sequence,
                "RECURRENCE-ID;RANGE=THISANDFUTURE:20261210T100000Z\r\n\
                 DTSTART:20261210T120000Z\r\n",
            ),
        ));
    }
    let mut pairs: Vec<(String, String)> = seeds
        .into_iter()
        .map(|seed| (seed, stored.clone()))
        .collect();
    // A REQUEST or CANCEL that sets or clears the answer time of kim, whose last answer
    // the organizer's copy keeps (fix round 6c).
    let answered = stored.replace(
        "ATTENDEE;",
        "ATTENDEE;X-CALENDARSERVER-DTSTAMP=20261115T000000Z;",
    );
    let later = calendar(Some("REQUEST"), &series("4")).replace(
        "ATTENDEE;",
        "ATTENDEE;X-CALENDARSERVER-DTSTAMP=99991231T235959Z;",
    );
    for seed in [
        later.clone(),
        later.replace("METHOD:REQUEST", "METHOD:CANCEL"),
        calendar(Some("REQUEST"), &series("4")),
    ] {
        pairs.push((seed, answered.clone()));
    }
    // A copy that a self-named delegate brought (fix round 9, R4): the organizer's messages,
    // also without a master, and a REQUEST that claims the sign of the organizer's message.
    let unconfirmed = stored.replace(
        "SEQUENCE:3\r\n",
        "SEQUENCE:3\r\nX-HYPERBOX-UNCONFIRMED:TRUE\r\n",
    );
    let one = event(
        "4",
        "RECURRENCE-ID:20261208T100000Z\r\nDTSTART:20261208T120000Z\r\n",
    );
    for seed in [
        calendar(Some("REQUEST"), &series("4")),
        calendar(Some("REQUEST"), &one),
        calendar(Some("CANCEL"), &one),
        calendar(
            Some("REQUEST"),
            &one.replace("END:VEVENT", "X-HYPERBOX-HEARD:ATTACK\r\nEND:VEVENT"),
        ),
    ] {
        pairs.push((seed, unconfirmed.clone()));
    }
    pairs
}

#[test]
fn mutated_provider_exports_and_messages_never_panic_or_hang() {
    let fixtures = FIXTURES.iter().map(|name| {
        let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        String::from_utf8(std::fs::read(path).unwrap()).unwrap()
    });
    // Each export as it is and as each iTIP method, so that mutations stay iTIP.
    let mut seeds: Vec<(String, String)> = Vec::new();
    for fixture in fixtures {
        let plain = fixture.replace("METHOD:PUBLISH\r\n", "");
        for method in ["REQUEST", "REPLY", "CANCEL"] {
            let message = plain.replacen(
                "VERSION:2.0\r\n",
                &format!("VERSION:2.0\r\nMETHOD:{method}\r\n"),
                1,
            );
            seeds.push((message, plain.clone()));
        }
        seeds.push((fixture, plain));
    }
    seeds.extend(messages());
    let seeds: Vec<(String, Vec<Object>)> = seeds
        .into_iter()
        .map(|(seed, stored)| {
            let stored = parse(stored.as_bytes(), "Europe/Berlin").unwrap().objects;
            (seed, stored)
        })
        .collect();
    let mut rng = Rng(0x5eed_1ca1_c0de_2026);
    for round in 0..3_000 {
        let (seed, stored) = &seeds[round % seeds.len()];
        let bytes = mutate(&mut rng, seed.clone().into_bytes());
        check(&format!("round {round}"), &bytes, stored);
    }
    // The fuzz reaches `receive`: many mutations are still messages that change a copy.
    let received = RECEIVED.load(Ordering::Relaxed);
    assert!(received > 500, "only {received} received copies");
}

#[test]
fn mutated_repeat_drafts_never_panic() {
    let drafts = [
        r#"{"frequency":"WEEKLY","interval":1,"weekdays":[2,4],"count":10}"#,
        r#"{"frequency":"MONTHLY","interval":2,"ordinal":-1,"until":"2027-06-30"}"#,
        r#"{"frequency":"YEARLY","interval":65535,"count":65535}"#,
        r#"{"frequency":"DAILY","interval":0,"weekdays":[-128,127],"ordinal":5}"#,
    ];
    let whens = [
        When::Timed {
            start: 1_796_032_800_000,
            end: 1_796_036_400_000,
            timezone: "Europe/Berlin".into(),
        },
        When::AllDay {
            start: "2026-12-01".into(),
            end: "2026-12-02".into(),
        },
    ];
    let mut rng = Rng(7);
    for round in 0..3_000 {
        let draft = mutate(&mut rng, drafts[round % drafts.len()].as_bytes().to_vec());
        let draft = String::from_utf8_lossy(&draft);
        for when in &whens {
            let result = catch_unwind(AssertUnwindSafe(|| repeat::rule(&draft, when)));
            assert!(result.is_ok(), "round {round} panicked on {draft}");
        }
    }
}

#[test]
fn hostile_input_never_panics_or_hangs() {
    let event = |lines: &str| {
        format!(
            "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:x@example.com\r\n{lines}END:VEVENT\r\nEND:VCALENDAR\r\n"
        )
    };
    let deep = format!(
        "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:d\r\nDTSTART:20261201T100000Z\r\n{}",
        "BEGIN:VALARM\r\n".repeat(10_000)
    );
    let cases = [
        String::new(),
        "BEGIN:VCALENDAR".into(),
        "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\n".into(),
        "END:VCALENDAR\r\nBEGIN:VCALENDAR\r\n".into(),
        deep,
        "BEGIN:VCALENDAR\r\n".repeat(5_000),
        event("DTSTART:20261201T100000Z\r\nRRULE:FREQ=SECONDLY\r\n"),
        event("DTSTART:00010101T000000Z\r\nRRULE:FREQ=HOURLY\r\n"),
        event(
            "DTSTART:00010101T000000Z\r\nRRULE:FREQ=DAILY;BYHOUR=0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23;BYMINUTE=0,15,30,45\r\n",
        ),
        event("DTSTART:20261201T100000Z\r\nRRULE:FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=30\r\n"),
        event("DTSTART:20261201T100000Z\r\nRRULE:FREQ=WEEKLY;UNTIL=20200101T000000Z\r\n"),
        event("DTSTART;VALUE=DATE:20261201\r\nRRULE:FREQ=DAILY;UNTIL=20261205T100000\r\n"),
        event("DTSTART;TZID=Nowhere/Never:20261301T250000\r\n"),
        event("DTSTART:99991231T235959Z\r\nDTEND:99991231T235959Z\r\nRRULE:FREQ=YEARLY\r\n"),
        event("DTSTART;VALUE=DATE:20261201\r\nDURATION:P4294967295W\r\n"),
        event(&format!(
            "DTSTART:20261201T100000Z\r\n{}",
            "RRULE:FREQ=DAILY\r\n".repeat(200)
        )),
        event(&format!(
            "DTSTART:20261201T100000Z\r\nRRULE:FREQ=DAILY\r\nEXDATE:{}\r\n",
            vec!["20261202T100000Z"; 5_000].join(",")
        )),
        format!(
            "BEGIN:VCALENDAR\r\nBEGIN:VTIMEZONE\r\nTZID:Loop\r\nBEGIN:STANDARD\r\nDTSTART:00010101T000000\r\n\
             TZOFFSETFROM:+0100\r\nTZOFFSETTO:+0100\r\nRRULE:FREQ=HOURLY\r\nEND:STANDARD\r\n\
             BEGIN:DAYLIGHT\r\nDTSTART:16010101T000000\r\nTZOFFSETFROM:+0000\r\nTZOFFSETTO:+0200\r\n\
             RRULE:FREQ=DAILY;BYMONTH=13\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\n{}",
            &event("DTSTART;TZID=Loop:20261201T100000\r\n")["BEGIN:VCALENDAR\r\n".len()..]
        ),
    ];
    for (index, case) in cases.iter().enumerate() {
        check(&format!("case {index}"), case.as_bytes(), &[]);
    }
    let mut rng = Rng(42);
    for round in 0..500 {
        let noise: Vec<u8> = (0..rng.below(400)).map(|_| rng.next() as u8).collect();
        check(&format!("noise {round}"), &noise, &[]);
    }
}

/// A daily series from 1 January 2020 with an override (an hour later) on each of its first
/// `overrides` days.
fn grown(overrides: i64) -> String {
    let event =
        |lines: String| format!("BEGIN:VEVENT\r\nUID:h@example.com\r\n{lines}END:VEVENT\r\n");
    let mut text = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n");
    text.push_str(&event(format!(
        "DTSTAMP:20261110T000000Z\r\nDTSTART:20200101T090000Z\r\nDTEND:20200101T100000Z\r\n\
         RRULE:FREQ=DAILY;COUNT={}\r\nSEQUENCE:1\r\nSUMMARY:Run\r\n\
         ORGANIZER:mailto:alex@example.com\r\n\
         ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:kim@example.com\r\n",
        overrides + 10
    )));
    for i in 0..overrides {
        let day = day(i);
        text.push_str(&event(format!(
            "DTSTAMP:20261110T000000Z\r\nRECURRENCE-ID:{day}T090000Z\r\n\
             DTSTART:{day}T100000Z\r\nDTEND:{day}T110000Z\r\nSEQUENCE:1\r\nSUMMARY:Run\r\n\
             ORGANIZER:mailto:alex@example.com\r\n\
             ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:kim@example.com\r\n"
        )));
    }
    text.push_str("END:VCALENDAR\r\n");
    text
}

fn day(i: i64) -> String {
    let first = chrono::NaiveDate::from_ymd_opt(2020, 1, 1).unwrap();
    (first + chrono::Duration::days(i))
        .format("%Y%m%d")
        .to_string()
}

/// HB-184 fourth re-review: an organizer can grow a guest's copy with override-only
/// REQUESTs; one This delete took 16 s at 20,000 overrides in a debug build.
#[test]
fn an_action_on_twenty_thousand_overrides_is_linear() {
    let object = parse(grown(20_000).as_bytes(), "UTC")
        .unwrap()
        .objects
        .remove(0);
    let started = Instant::now();
    let action = Action {
        occurrence: Some(format!("{}T090000Z", day(10_000))),
        scope: Scope::This,
        change: Change::Delete,
        request: "fuzz@example.com".into(),
        account: "alex@example.com".into(),
    };
    apply(&object, &action).unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
}

/// HB-184 fourth re-review: a REPLY with 500 answers for far occurrences walked the rule
/// once for each (10 s), and a CANCEL with 500 THISANDFUTURE ids split the series 500 times
/// (25 s).
#[test]
fn many_answers_or_range_cancels_in_one_message_end_quickly() {
    let open = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:h@example.com\r\n\
        DTSTAMP:20261110T000000Z\r\nDTSTART:19000101T090000Z\r\nDTEND:19000101T100000Z\r\n\
        RRULE:FREQ=DAILY\r\nSEQUENCE:1\r\nSUMMARY:Run\r\n\
        ORGANIZER:mailto:alex@example.com\r\n\
        ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:kim@example.com\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let copy = parse(open.as_bytes(), "UTC").unwrap().objects.remove(0);
    let mut text = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nMETHOD:REPLY\r\n");
    for i in 0..500 {
        let id = format!("2099{:02}{:02}", 1 + i / 28 % 12, 1 + i % 28);
        text.push_str(&format!(
            "BEGIN:VEVENT\r\nUID:h@example.com\r\nDTSTAMP:20261111T000000Z\r\n\
             RECURRENCE-ID:{id}T090000Z\r\nDTSTART:{id}T090000Z\r\nSEQUENCE:1\r\n\
             ORGANIZER:mailto:alex@example.com\r\n\
             ATTENDEE;PARTSTAT=ACCEPTED:mailto:kim@example.com\r\nEND:VEVENT\r\n"
        ));
    }
    text.push_str("END:VCALENDAR\r\n");
    let reply = itip::read(text.as_bytes(), "UTC").unwrap();
    let started = Instant::now();
    let _ = itip::receive(
        Some(&copy),
        reply.method,
        &reply.objects[0],
        "kim@example.com",
        RECEIPT,
    );
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "REPLY {:?}",
        started.elapsed()
    );

    let copy = parse(grown(2_000).as_bytes(), "UTC")
        .unwrap()
        .objects
        .remove(0);
    let mut text = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nMETHOD:CANCEL\r\n");
    for i in (1_000..1_500).rev() {
        text.push_str(&format!(
            "BEGIN:VEVENT\r\nUID:h@example.com\r\nDTSTAMP:20261111T000000Z\r\n\
             RECURRENCE-ID;RANGE=THISANDFUTURE:{0}T090000Z\r\nDTSTART:{0}T100000Z\r\n\
             SEQUENCE:2\r\nORGANIZER:mailto:alex@example.com\r\nEND:VEVENT\r\n",
            day(i)
        ));
    }
    text.push_str("END:VCALENDAR\r\n");
    let cancel = itip::read(text.as_bytes(), "UTC").unwrap();
    let started = Instant::now();
    let received = itip::receive(
        Some(&copy),
        cancel.method,
        &cancel.objects[0],
        "alex@example.com",
        RECEIPT,
    );
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "CANCEL {:?}",
        started.elapsed()
    );
    let itip::Received::Updated { object, .. } = received else {
        panic!("{received:?}");
    };
    // The series ends before the earliest one.
    assert_eq!(object.overrides.len(), 1_000);
}
