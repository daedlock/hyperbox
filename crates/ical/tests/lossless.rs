//! A write patches the object as the server wrote it (CTO, HB-183): an edit of one field
//! changes only that field's line, in every provider export.

use hyperbox_core::contract::calendar::When;
use hyperbox_ical::{Event, Object, PartStat, Status, parse};

const FIXTURES: [&str; 5] = [
    "google.ics",
    "apple.ics",
    "fastmail.ics",
    "nextcloud.ics",
    "outlook.ics",
];

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(path).expect("fixture")
}

fn objects(name: &str) -> Vec<Object> {
    parse(&fixture(name), "America/Chicago").unwrap().objects
}

/// The unfolded lines of a text.
fn lines(text: &str) -> Vec<String> {
    text.replace("\r\n ", "")
        .split("\r\n")
        .map(str::to_owned)
        .collect()
}

/// The lines only in `before` and the lines only in `after`, each once per copy.
fn diff(before: &str, after: &str) -> (Vec<String>, Vec<String>) {
    let (mut removed, mut added) = (lines(before), lines(after));
    removed.retain(|line| match added.iter().position(|a| a == line) {
        Some(index) => {
            added.remove(index);
            false
        }
        None => true,
    });
    (removed, added)
}

/// Every event of an object with a function that edits it there.
fn each_event(object: &Object, edit: impl Fn(&mut Event) -> bool, check: impl Fn(&str, &str)) {
    let count = object.master.iter().count() + object.overrides.len();
    for index in 0..count {
        let mut changed = object.clone();
        let event = match (&mut changed.master, index) {
            (Some(master), 0) => master,
            (Some(_), i) => &mut changed.overrides[i - 1],
            (None, i) => &mut changed.overrides[i],
        };
        if edit(event) {
            check(&object.to_ics().unwrap(), &changed.to_ics().unwrap());
        }
    }
}

#[test]
fn an_unchanged_object_keeps_its_parameters_its_duration_and_adds_no_status() {
    let text = |name: &str| -> String {
        objects(name)
            .iter()
            .map(|o| lines(&o.to_ics().unwrap()).join("\n"))
            .collect()
    };
    let outlook = text("outlook.ics");
    assert!(
        outlook.contains("SUMMARY;LANGUAGE=en-us:Design review\n"),
        "{outlook}"
    );
    assert!(outlook.contains("SUMMARY;LANGUAGE=en-us:Design review (later)"));
    let fastmail = text("fastmail.ics");
    assert!(fastmail.contains("DURATION:PT1H\n"), "{fastmail}");
    assert!(!fastmail.contains("DTEND"), "{fastmail}");
    // Apple, Nextcloud and Outlook write no STATUS and no SEQUENCE in some events.
    for name in ["apple.ics", "nextcloud.ics", "outlook.ics"] {
        assert!(!text(name).contains("\nSTATUS:"), "{name}");
    }
    assert!(!text("nextcloud.ics").contains("\nSEQUENCE:"));
}

#[test]
fn a_new_title_changes_only_the_summary_line() {
    for name in FIXTURES {
        for object in objects(name) {
            each_event(
                &object,
                |event| {
                    event.title = "Renamed".into();
                    true
                },
                |before, after| {
                    let (removed, added) = diff(before, after);
                    assert!(
                        removed.iter().all(|line| line.starts_with("SUMMARY"))
                            && removed.len() <= 1,
                        "{name}: {removed:?}"
                    );
                    assert_eq!(added.len(), 1, "{name}: {added:?}");
                    assert!(added[0].starts_with("SUMMARY"), "{name}: {added:?}");
                    assert!(added[0].ends_with(":Renamed"), "{name}: {added:?}");
                    // The language of the old title stays on the line.
                    if removed.iter().any(|l| l.contains("LANGUAGE=en-us")) {
                        assert!(added[0].contains("LANGUAGE=en-us"), "{name}: {added:?}");
                    }
                },
            );
        }
    }
}

#[test]
fn a_moved_event_changes_only_its_start_and_end_lines() {
    for name in FIXTURES {
        for object in objects(name) {
            each_event(
                &object,
                |event| {
                    event.when = match &event.when {
                        When::Timed {
                            start,
                            end,
                            timezone,
                        } => When::Timed {
                            start: start + 3_600_000,
                            end: end + 3_600_000,
                            timezone: timezone.clone(),
                        },
                        When::AllDay { .. } => return false,
                    };
                    true
                },
                |before, after| {
                    let (removed, added) = diff(before, after);
                    let times = |lines: &[String]| {
                        lines
                            .iter()
                            .all(|l| l.starts_with("DTSTART") || l.starts_with("DTEND"))
                    };
                    assert!(
                        times(&removed) && times(&added),
                        "{name}: {removed:?} {added:?}"
                    );
                    assert!(!added.is_empty() && added.len() <= 2, "{name}: {added:?}");
                    // A DURATION of one hour still fits: its line stays.
                    assert!(
                        !after.contains("\r\nDURATION") || before.contains("\r\nDURATION:PT1H")
                    );
                    // Read again, exactly one event starts and ends an hour later.
                    let whens = |text: &str| -> Vec<When> {
                        let object = parse(text.as_bytes(), "America/Chicago").unwrap().objects;
                        let object = &object[0];
                        object
                            .master
                            .iter()
                            .chain(&object.overrides)
                            .map(|e| e.when.clone())
                            .collect()
                    };
                    let moved: Vec<(When, When)> = whens(before)
                        .into_iter()
                        .zip(whens(after))
                        .filter(|(a, b)| a != b)
                        .collect();
                    let [
                        (
                            When::Timed { start, end, .. },
                            When::Timed {
                                start: s, end: e, ..
                            },
                        ),
                    ] = moved.as_slice()
                    else {
                        panic!("{name}: {moved:?}");
                    };
                    assert_eq!((s - start, e - end), (3_600_000, 3_600_000), "{name}");
                },
            );
        }
    }
}

#[test]
fn an_answer_changes_only_that_attendee_line() {
    for name in FIXTURES {
        for object in objects(name) {
            each_event(
                &object,
                |event| match event.attendees.last_mut() {
                    Some(attendee) if attendee.status != PartStat::Declined => {
                        attendee.status = PartStat::Declined;
                        true
                    }
                    _ => false,
                },
                |before, after| {
                    let (removed, added) = diff(before, after);
                    assert_eq!(removed.len(), 1, "{name}: {removed:?}");
                    assert_eq!(added.len(), 1, "{name}: {added:?}");
                    assert!(removed[0].starts_with("ATTENDEE"), "{name}: {removed:?}");
                    assert!(added[0].contains("PARTSTAT=DECLINED"), "{name}: {added:?}");
                    // Every other parameter of the line stays (RSVP, ROLE, X-NUM-GUESTS…).
                    let params = |line: &str| {
                        let head = line.split(":mailto").next().unwrap_or_default().to_owned();
                        let mut params: Vec<String> = head
                            .split(';')
                            .filter(|p| !p.starts_with("PARTSTAT"))
                            .map(str::to_owned)
                            .collect();
                        params.sort();
                        params
                    };
                    assert_eq!(params(&removed[0]), params(&added[0]), "{name}");
                },
            );
        }
    }
}

#[test]
fn status_is_written_only_when_it_was_there_or_changed() {
    for name in FIXTURES {
        for object in objects(name) {
            each_event(
                &object,
                |event| {
                    event.status = match event.status {
                        Status::Cancelled => Status::Confirmed,
                        _ => Status::Cancelled,
                    };
                    true
                },
                |before, after| {
                    let (removed, added) = diff(before, after);
                    assert!(removed.len() <= 1, "{name}: {removed:?}");
                    assert!(removed.iter().all(|l| l.starts_with("STATUS:")), "{name}");
                    assert_eq!(added.len(), 1, "{name}: {added:?}");
                    assert!(added[0].starts_with("STATUS:"), "{name}: {added:?}");
                },
            );
        }
    }
}

#[test]
fn a_changed_duration_event_keeps_duration_and_an_exdate_adds_one_line() {
    let mut book_club = objects("fastmail.ics").remove(0);
    let before = book_club.to_ics().unwrap();
    let master = book_club.master.as_mut().unwrap();
    let When::Timed { start, end, .. } = &mut master.when else {
        panic!("timed");
    };
    *end = *start + 5_400_000; // 90 minutes
    master
        .recurrence
        .as_mut()
        .unwrap()
        .exdate
        .push("20261012T230000Z".into()); // 13 October 10:00 in Melbourne
    let after = book_club.to_ics().unwrap();
    let (removed, added) = diff(&before, &after);
    assert_eq!(removed, ["DURATION:PT1H"]);
    assert_eq!(
        added,
        [
            "DURATION:PT1H30M",
            "EXDATE;TZID=Australia/Melbourne:20261013T100000"
        ]
    );
}

#[test]
fn a_range_override_keeps_its_range_when_it_moves() {
    let text = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:r@example.com\r\n\
        DTSTART:20261201T100000Z\r\nDTEND:20261201T110000Z\r\nRRULE:FREQ=DAILY;COUNT=10\r\n\
        END:VEVENT\r\nBEGIN:VEVENT\r\nUID:r@example.com\r\n\
        RECURRENCE-ID;RANGE=THISANDFUTURE:20261205T100000Z\r\nDTSTART:20261205T120000Z\r\n\
        DTEND:20261205T130000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let mut object = parse(text.as_bytes(), "UTC").unwrap().objects.remove(0);
    assert!(object.overrides[0].this_and_future());
    let before = object.to_ics().unwrap();
    assert!(before.contains("RECURRENCE-ID;RANGE=THISANDFUTURE:20261205T100000Z"));
    object.overrides[0].recurrence_id = Some("20261206T100000Z".into());
    let after = object.to_ics().unwrap();
    assert!(
        after.contains("RECURRENCE-ID;RANGE=THISANDFUTURE:20261206T100000Z"),
        "{after}"
    );
}

/// HB-184 fix round 8 (found by the fuzz): a parameter with a broken name (here a byte in
/// place of `=`) is not written. Written as it is, its quote takes the rest of the line, and
/// the written object no longer reads back.
#[test]
fn a_parameter_with_a_broken_name_is_not_written() {
    let mut text = b"BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:b@example.com\r\n\
        DTSTAMP:20261118T090000Z\r\nDTSTART;TZID"
        .to_vec();
    text.push(0xa5);
    text.extend_from_slice(
        b"\"Pacific Standard Time\":20261119T090000\r\nSUMMARY;LANGUAGE=en:Call\r\n\
        END:VEVENT\r\nEND:VCALENDAR\r\n",
    );
    let parsed = parse(&text, "UTC").unwrap();
    assert_eq!(parsed.objects.len(), 1);
    let written = parsed.objects[0].to_ics().unwrap();
    let again = parse(written.as_bytes(), "UTC").unwrap();
    assert_eq!(again.objects.len(), 1, "{written}");
    assert_eq!(again.objects[0].master.as_ref().unwrap().title, "Call");
    assert!(written.contains("SUMMARY;LANGUAGE=en:Call"), "{written}");
}

/// HB-184 fix round 9 (N5): an unknown parameter name with `_` is written back: calcard reads
/// it, and other clients write such names.
#[test]
fn a_parameter_name_with_an_underscore_is_written() {
    let text = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:u@example.com\r\n\
        DTSTAMP:20261118T090000Z\r\nDTSTART:20261119T090000Z\r\n\
        SUMMARY;X_UNDER=1;LANGUAGE=en:Call\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let parsed = parse(text.as_bytes(), "UTC").unwrap();
    let written = parsed.objects[0].to_ics().unwrap();
    assert!(written.contains("X_UNDER=1"), "{written}");
    let again = parse(written.as_bytes(), "UTC").unwrap();
    assert_eq!(again.objects[0].master.as_ref().unwrap().title, "Call");
}
