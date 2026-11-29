//! iTIP REQUEST, REPLY and CANCEL (RFC 5546): built in the engine's order (the scope edit,
//! then the message about its target), read back.

use hyperbox_core::contract::calendar::{Change, EventEdit, Scope};
use hyperbox_ical::itip::{self, Answer, ItipError, Method, Target, read, reply};
use hyperbox_ical::scope::{Action, ObjectEdit, Outcome, apply};
use hyperbox_ical::{Object, PartStat, Status, parse};

const STAMP: i64 = 1_795_082_400_000; // 2026-11-19T10:00:00Z

fn sync() -> Object {
    let path = format!("{}/tests/fixtures/google.ics", env!("CARGO_MANIFEST_DIR"));
    let parsed = parse(&std::fs::read(path).unwrap(), "UTC").unwrap();
    parsed
        .objects
        .into_iter()
        .find(|o| o.uid == "5k2b9q1v7r4m8n3p0s6tqwerty@google.com")
        .unwrap()
}

fn lines(text: &str) -> Vec<String> {
    text.replace("\r\n ", "")
        .split("\r\n")
        .map(str::to_owned)
        .collect()
}

/// The organizer's action on an occurrence (`id`) or the whole event.
fn act(object: &Object, id: Option<&str>, scope: Scope, change: Change) -> Outcome {
    let action = Action {
        occurrence: id.map(str::to_owned),
        scope,
        change,
        request: "r1@example.com".into(),
        account: "alex@example.com".into(),
    };
    apply(object, &action).unwrap()
}

fn rename(title: &str) -> Change {
    Change::Edit(EventEdit {
        title: Some(title.into()),
        when: None,
        guests: Vec::new(),
        removed_guests: Vec::new(),
        add_meet: false,
    })
}

/// The object the edit writes.
fn written(outcome: &Outcome) -> &Object {
    match outcome.edits.as_slice() {
        [ObjectEdit::Put(object)] => object,
        other => panic!("one Put: {other:?}"),
    }
}

/// The lines inside VEVENTs that start with `start`.
fn count(text: &str, start: &str) -> usize {
    let mut inside = false;
    let mut found = 0;
    for line in lines(text) {
        match line.as_str() {
            "BEGIN:VEVENT" => inside = true,
            "END:VEVENT" => inside = false,
            _ => {}
        }
        found += usize::from(inside && line.starts_with(start));
    }
    found
}

#[test]
fn a_request_carries_every_event_without_the_senders_alarms_and_reads_back() {
    let object = sync();
    let renamed = act(&object, None, Scope::All, rename("Weekly sync"));
    let text = itip::message(&renamed.targets[0], STAMP).unwrap();
    assert!(text.contains("\r\nMETHOD:REQUEST\r\n"), "{text}");
    assert!(!text.contains("BEGIN:VALARM"), "{text}");
    assert_eq!(count(&text, "BEGIN:VEVENT"), 2);
    assert_eq!(count(&text, "DTSTAMP:20261119T100000Z"), 2);
    assert_eq!(count(&text, "DTSTAMP:"), 2);
    let message = read(text.as_bytes(), "UTC").unwrap();
    assert_eq!(message.method, Method::Request);
    let back = &message.objects[0];
    let (master, original) = (
        back.master.as_ref().unwrap(),
        object.master.as_ref().unwrap(),
    );
    assert_eq!(master.title, "Weekly sync");
    assert_eq!(master.when, original.when);
    assert_eq!(master.recurrence, original.recurrence);
    assert_eq!(master.attendees, original.attendees);
    assert_eq!(back.overrides.len(), 1);
    assert!(message.answers().is_empty());
    // An edit of one occurrence sends that override alone.
    let one = act(
        &object,
        Some("20261019T073000Z"),
        Scope::This,
        rename("Moved"),
    );
    let text = itip::message(&one.targets[0], STAMP).unwrap();
    assert_eq!(count(&text, "BEGIN:VEVENT"), 1);
    assert_eq!(count(&text, "RECURRENCE-ID"), 1);
    assert_eq!(count(&text, "SUMMARY:Moved"), 1);
}

#[test]
fn a_reply_holds_only_the_answering_attendee() {
    let object = sync();
    let text = reply(&object, None, "SAM@example.org", PartStat::Accepted, STAMP).unwrap();
    assert!(text.contains("\r\nMETHOD:REPLY\r\n"), "{text}");
    assert_eq!(count(&text, "BEGIN:VEVENT"), 1);
    assert_eq!(count(&text, "ATTENDEE"), 1);
    assert_eq!(count(&text, "ORGANIZER"), 1);
    assert_eq!(count(&text, "SEQUENCE:2"), 1);
    assert!(!text.contains("BEGIN:VALARM"), "{text}");
    let attendee = lines(&text)
        .into_iter()
        .find(|l| l.starts_with("ATTENDEE"))
        .unwrap();
    assert!(attendee.contains("PARTSTAT=ACCEPTED"), "{attendee}");
    assert!(attendee.ends_with(":mailto:sam@example.org"), "{attendee}");
    let answers = read(text.as_bytes(), "UTC").unwrap().answers();
    assert_eq!(answers.len(), 1);
    let Answer {
        uid,
        occurrence,
        attendee,
        sequence,
    } = &answers[0];
    assert_eq!(uid, &object.uid);
    assert_eq!(occurrence, &None);
    assert_eq!(attendee.person.email, "sam@example.org");
    assert_eq!(attendee.status, PartStat::Accepted);
    assert_eq!(*sequence, 2);

    // One occurrence, which has no override yet: the reply names it by RECURRENCE-ID.
    let one = reply(
        &object,
        Some("20261012T073000Z"),
        "sam@example.org",
        PartStat::Declined,
        STAMP,
    )
    .unwrap();
    assert!(
        one.contains("RECURRENCE-ID;TZID=Europe/Berlin:20261012T093000"),
        "{one}"
    );
    assert_eq!(count(&one, "RRULE"), 0);
    let answers = read(one.as_bytes(), "UTC").unwrap().answers();
    assert_eq!(answers[0].occurrence.as_deref(), Some("20261012T073000Z"));
    assert_eq!(answers[0].attendee.status, PartStat::Declined);

    assert_eq!(
        reply(
            &object,
            None,
            "nobody@example.net",
            PartStat::Accepted,
            STAMP
        ),
        None
    );
    assert_eq!(
        reply(
            &object,
            Some("20261102T083000Z"), // excluded
            "sam@example.org",
            PartStat::Accepted,
            STAMP
        ),
        None
    );
}

#[test]
fn a_cancel_names_one_occurrence_or_the_whole_event() {
    let object = sync();
    let deleted = act(
        &object,
        Some("20261019T073000Z"),
        Scope::This,
        Change::Delete,
    );
    let one = itip::message(&deleted.targets[0], STAMP).unwrap();
    assert!(one.contains("\r\nMETHOD:CANCEL\r\n"), "{one}");
    assert_eq!(count(&one, "BEGIN:VEVENT"), 1);
    assert_eq!(count(&one, "STATUS:CANCELLED"), 1);
    assert_eq!(count(&one, "RRULE"), 0);
    assert_eq!(count(&one, "ATTENDEE"), 2);
    let message = read(one.as_bytes(), "UTC").unwrap();
    assert_eq!(message.method, Method::Cancel);
    let cancelled = &message.objects[0].overrides[0];
    assert_eq!(cancelled.status, Status::Cancelled);
    assert_eq!(cancelled.recurrence_id.as_deref(), Some("20261019T073000Z"));

    let gone = act(&object, None, Scope::All, Change::Delete);
    assert!(matches!(gone.edits.as_slice(), [ObjectEdit::Delete { .. }]));
    let all = itip::message(&gone.targets[0], STAMP).unwrap();
    assert_eq!(count(&all, "BEGIN:VEVENT"), 1);
    assert_eq!(count(&all, "RECURRENCE-ID"), 0);
    assert_eq!(count(&all, "STATUS:CANCELLED"), 1);
    let master = read(all.as_bytes(), "UTC").unwrap().objects.remove(0);
    assert_eq!(master.master.unwrap().status, Status::Cancelled);
}

#[test]
fn an_event_without_an_organizer_is_no_meeting() {
    let text = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:solo@example.com\r\n\
        DTSTART:20261201T100000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let object = parse(text.as_bytes(), "UTC").unwrap().objects.remove(0);
    for method in [Method::Request, Method::Cancel] {
        let target = Target {
            method,
            object: object.clone(),
        };
        assert_eq!(itip::message(&target, STAMP), None);
    }
}

#[test]
fn texts_that_are_no_supported_message_are_refused() {
    let calendar = |method: &str| {
        format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{method}BEGIN:VEVENT\r\nUID:m@example.com\r\n\
             DTSTART:20261201T100000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        )
    };
    assert_eq!(read(b"", "UTC"), Err(ItipError::NotCalendar));
    assert_eq!(read(b"hello", "UTC"), Err(ItipError::NotCalendar));
    assert_eq!(
        read(calendar("").as_bytes(), "UTC"),
        Err(ItipError::Method(None))
    );
    assert_eq!(
        read(calendar("METHOD:PUBLISH\r\n").as_bytes(), "UTC"),
        Err(ItipError::Method(Some("PUBLISH".into())))
    );
    assert_eq!(
        read(calendar("METHOD:COUNTER\r\n").as_bytes(), "UTC"),
        Err(ItipError::Method(Some("COUNTER".into())))
    );
    // A REPLY event with two attendees answers nothing.
    let two = calendar("METHOD:REPLY\r\n").replace(
        "END:VEVENT",
        "ATTENDEE;PARTSTAT=ACCEPTED:mailto:a@example.com\r\n\
         ATTENDEE;PARTSTAT=DECLINED:mailto:b@example.com\r\nEND:VEVENT",
    );
    assert!(read(two.as_bytes(), "UTC").unwrap().answers().is_empty());
}

/// The HB-184 review's series: daily at 09:00 UTC, ten times; from 3 November at 12:00.
fn ranged() -> Object {
    let text = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:ranged@example.com\r\n\
        DTSTART:20261101T090000Z\r\nDTEND:20261101T100000Z\r\nRRULE:FREQ=DAILY;COUNT=10\r\n\
        SEQUENCE:4\r\nORGANIZER:mailto:alex@example.com\r\n\
        ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:sam@example.org\r\nEND:VEVENT\r\n\
        BEGIN:VEVENT\r\nUID:ranged@example.com\r\n\
        RECURRENCE-ID;RANGE=THISANDFUTURE:20261103T090000Z\r\n\
        DTSTART:20261103T120000Z\r\nDTEND:20261103T130000Z\r\nSEQUENCE:4\r\n\
        ORGANIZER:mailto:alex@example.com\r\n\
        ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:sam@example.org\r\n\
        END:VEVENT\r\nBEGIN:VEVENT\r\nUID:ranged@example.com\r\n\
        RECURRENCE-ID:20261108T090000Z\r\nDTSTART:20261108T150000Z\r\n\
        DTEND:20261108T160000Z\r\nSEQUENCE:7\r\nORGANIZER:mailto:alex@example.com\r\n\
        ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:sam@example.org\r\nEND:VEVENT\r\n\
        END:VCALENDAR\r\n";
    parse(text.as_bytes(), "UTC").unwrap().objects.remove(0)
}

#[test]
fn messages_about_a_shifted_occurrence_carry_its_shifted_start() {
    let object = ranged();
    let answer = reply(
        &object,
        Some("20261105T090000Z"),
        "sam@example.org",
        PartStat::Accepted,
        STAMP,
    )
    .unwrap();
    assert!(
        answer.contains("\r\nDTSTART:20261105T120000Z\r\n"),
        "{answer}"
    );
    let deleted = act(
        &object,
        Some("20261105T090000Z"),
        Scope::This,
        Change::Delete,
    );
    let cancelled = itip::message(&deleted.targets[0], STAMP).unwrap();
    assert!(
        cancelled.contains("\r\nDTSTART:20261105T120000Z\r\n"),
        "{cancelled}"
    );
    assert!(!cancelled.contains("RANGE=THISANDFUTURE"), "{cancelled}");
    // The THISANDFUTURE override itself: the CANCEL names its occurrence only.
    let deleted = act(
        &object,
        Some("20261103T090000Z"),
        Scope::This,
        Change::Delete,
    );
    let cancelled = itip::message(&deleted.targets[0], STAMP).unwrap();
    assert!(
        cancelled.contains("\r\nRECURRENCE-ID:20261103T090000Z\r\n"),
        "{cancelled}"
    );
    assert!(!cancelled.contains("RANGE=THISANDFUTURE"), "{cancelled}");
}

#[test]
fn the_engine_cancels_a_deleted_occurrence_at_the_time_guests_saw_with_a_higher_sequence() {
    let object = ranged();
    // 1. The edit; 2. the write of the edited object; 3. the CANCEL built from its target.
    for (id, start, sequence) in [
        // Moved by the THISANDFUTURE override to 12:00.
        ("20261105T090000Z", "20261105T120000Z", "SEQUENCE:5"),
        // A moved override, SEQUENCE 7: its own time, and a SEQUENCE above it.
        ("20261108T090000Z", "20261108T150000Z", "SEQUENCE:8"),
    ] {
        let deleted = act(&object, Some(id), Scope::This, Change::Delete);
        let message = itip::message(&deleted.targets[0], STAMP).unwrap();
        assert!(message.contains("STATUS:CANCELLED"), "{message}");
        assert!(
            message.contains(&format!("\r\nRECURRENCE-ID:{id}\r\n")),
            "{message}"
        );
        assert!(
            message.contains(&format!("\r\nDTSTART:{start}\r\n")),
            "{message}"
        );
        assert!(
            message.contains(&format!("\r\n{sequence}\r\n")),
            "{message}"
        );
        let master = written(&deleted).master.as_ref().unwrap();
        assert_eq!(format!("SEQUENCE:{}", master.sequence), sequence);
    }
    // The whole event: above every SEQUENCE of the object (master 4, overrides 4 and 7).
    let gone = act(&object, None, Scope::All, Change::Delete);
    let whole = itip::message(&gone.targets[0], STAMP).unwrap();
    assert!(whole.contains("\r\nSEQUENCE:8\r\n"), "{whole}");
    // An edit of the range override itself: its REQUEST names that occurrence only.
    let one = act(
        &object,
        Some("20261103T090000Z"),
        Scope::This,
        rename("Tempo"),
    );
    let text = itip::message(&one.targets[0], STAMP).unwrap();
    assert!(
        text.contains("\r\nRECURRENCE-ID:20261103T090000Z\r\n"),
        "{text}"
    );
    // The carrier of its former shift goes in the same message.
    assert_eq!(text.matches("RANGE=THISANDFUTURE").count(), 1, "{text}");
    assert!(
        text.contains("\r\nRECURRENCE-ID;RANGE=THISANDFUTURE:20261104T090000Z\r\n"),
        "{text}"
    );
    // A REPLY never answers an occurrence that the organizer removed.
    let deleted = act(
        &object,
        Some("20261105T090000Z"),
        Scope::This,
        Change::Delete,
    );
    assert_eq!(
        reply(
            written(&deleted),
            Some("20261105T090000Z"),
            "sam@example.org",
            PartStat::Accepted,
            STAMP
        ),
        None
    );
}

/// HB-184 fix round 6b (CTO): no message that Hyperbox makes carries its own state: no
/// `X-HYPERBOX-` line or parameter (nor `X-HUSHBOX-`, the name before the rename), no
/// `X-CALENDARSERVER-DTSTAMP` of a stored answer.
#[test]
fn no_message_carries_hyperbox_state() {
    no_message_carries_state("X-HYPERBOX-");
    no_message_carries_state("X-HUSHBOX-");
}

fn no_message_carries_state(prefix: &str) {
    let event = |lines: &str| {
        format!(
            "BEGIN:VEVENT\r\nUID:own@example.com\r\nDTSTAMP:20261110T000000Z\r\nSEQUENCE:1\r\n\
             SUMMARY:Run\r\nORGANIZER;X-HYPERBOX-A=1:mailto:alex@example.com\r\n\
             ATTENDEE;PARTSTAT=ACCEPTED;X-CALENDARSERVER-DTSTAMP=20261111T000000Z;\
             X-HYPERBOX-B=2:mailto:sam@example.org\r\n\
             X-HYPERBOX-UNCONFIRMED:TRUE\r\nx-hyperbox-note:mine\r\n{lines}END:VEVENT\r\n"
        )
    };
    let text = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nX-HYPERBOX-STATE:1\r\n{}{}{}END:VCALENDAR\r\n",
        event(
            "DTSTART:20261101T090000Z\r\nDTEND:20261101T100000Z\r\nRRULE:FREQ=DAILY;COUNT=10\r\n\
             EXDATE:20261102T090000Z\r\n\
             X-HYPERBOX-CANCELLED;SEQUENCE=1;DTSTAMP=20261110T000000Z:20261102T090000Z\r\n"
        ),
        event(
            "RECURRENCE-ID;RANGE=THISANDFUTURE:20261104T090000Z\r\nDTSTART:20261104T120000Z\r\n\
             DTEND:20261104T130000Z\r\nX-HYPERBOX-CARRIER:TRUE\r\n"
        ),
        event(
            "RECURRENCE-ID:20261103T090000Z\r\nDTSTART:20261103T150000Z\r\n\
             DTEND:20261103T160000Z\r\n"
        ),
    );
    let text = text
        .replace("X-HYPERBOX-", prefix)
        .replace("x-hyperbox-", &prefix.to_ascii_lowercase());
    let object = parse(text.as_bytes(), "UTC").unwrap().objects.remove(0);
    let mut messages = Vec::new();
    let organizer = [
        (Some("20261103T090000Z"), Scope::This, rename("Tempo")),
        (Some("20261104T090000Z"), Scope::This, rename("Tempo")),
        (Some("20261104T090000Z"), Scope::This, Change::Delete),
        (Some("20261105T090000Z"), Scope::This, Change::Delete),
        (Some("20261106T090000Z"), Scope::Following, rename("Tempo")),
        (Some("20261106T090000Z"), Scope::Following, Change::Delete),
        (None, Scope::All, rename("Tempo")),
        (None, Scope::All, Change::Delete),
    ];
    for (id, scope, change) in organizer {
        for target in &act(&object, id, scope, change).targets {
            messages.push(itip::message(target, STAMP).unwrap());
        }
    }
    for (id, scope) in [
        (None, Scope::All),
        (Some("20261103T090000Z"), Scope::This),
        (Some("20261107T090000Z"), Scope::This),
    ] {
        let action = Action {
            occurrence: id.map(str::to_owned),
            scope,
            change: Change::Answer(hyperbox_core::contract::calendar::Rsvp::Yes),
            request: String::new(),
            account: "sam@example.org".into(),
        };
        for target in &apply(&object, &action).unwrap().targets {
            messages.push(itip::message(target, STAMP).unwrap());
        }
        messages.push(reply(&object, id, "sam@example.org", PartStat::Accepted, STAMP).unwrap());
    }
    let methods = ["REQUEST", "CANCEL", "REPLY"];
    for method in methods {
        let sent = format!("METHOD:{method}");
        assert!(messages.iter().any(|m| m.contains(&sent)), "no {method}");
    }
    for message in &messages {
        let upper = message.to_ascii_uppercase();
        assert!(!upper.contains("X-HYPERBOX"), "{message}");
        assert!(!upper.contains("X-HUSHBOX"), "{message}");
        assert!(!upper.contains("X-CALENDARSERVER-DTSTAMP"), "{message}");
    }
}
