//! `itip::receive` takes untrusted messages: only a valid CANCEL removes a copy, older
//! messages and strangers change nothing, and the receiver's own data stays.

use hyperbox_core::contract::calendar::{CalendarRange, When};
use hyperbox_ical::itip::{Holder, Ignored, Method, Receipt, Received, read, receive};
use hyperbox_ical::{Object, PartStat, expand, parse};

const ALEX: &str = "alex@example.com";
const SAM: &str = "sam@example.org";

/// The guest's copy: daily at 09:00 UTC from 1 November, ten times, SEQUENCE 3; from
/// 3 November at 12:00 (RANGE=THISANDFUTURE); with the guest's alarm and note.
const COPY: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:run@example.com\r\n\
    DTSTAMP:20261110T000000Z\r\nDTSTART:20261101T090000Z\r\nDTEND:20261101T100000Z\r\n\
    RRULE:FREQ=DAILY;COUNT=10\r\nSEQUENCE:3\r\nSUMMARY:Run\r\n\
    ORGANIZER:mailto:alex@example.com\r\n\
    ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:sam@example.org\r\n\
    ATTENDEE;PARTSTAT=ACCEPTED:mailto:kim@example.org\r\nX-MOZ-LASTACK:20261110T000000Z\r\n\
    BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT15M\r\nDESCRIPTION:Run\r\nEND:VALARM\r\n\
    END:VEVENT\r\nBEGIN:VEVENT\r\nUID:run@example.com\r\nDTSTAMP:20261110T000000Z\r\n\
    RECURRENCE-ID;RANGE=THISANDFUTURE:20261103T090000Z\r\nDTSTART:20261103T120000Z\r\n\
    DTEND:20261103T130000Z\r\nSEQUENCE:3\r\nSUMMARY:Run\r\n\
    ORGANIZER:mailto:alex@example.com\r\n\
    ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:sam@example.org\r\n\
    ATTENDEE;PARTSTAT=ACCEPTED:mailto:kim@example.org\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

fn copy() -> Object {
    parse(COPY.as_bytes(), "UTC").unwrap().objects.remove(0)
}

/// A message with these VEVENT bodies (UID added).
fn message(method: &str, events: &[&str]) -> (Method, Object) {
    let mut text = format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nMETHOD:{method}\r\n");
    for event in events {
        text.push_str(&format!(
            "BEGIN:VEVENT\r\nUID:run@example.com\r\n{event}END:VEVENT\r\n"
        ));
    }
    text.push_str("END:VCALENDAR\r\n");
    let mut message = read(text.as_bytes(), "UTC").unwrap();
    (message.method, message.objects.remove(0))
}

/// A master as the organizer sends it.
fn master(sequence: u32, stamp: &str, title: &str) -> String {
    format!(
        "DTSTAMP:{stamp}\r\nDTSTART:20261101T090000Z\r\nDTEND:20261101T100000Z\r\n\
         RRULE:FREQ=DAILY;COUNT=10\r\nSEQUENCE:{sequence}\r\nSUMMARY:{title}\r\n\
         ORGANIZER:mailto:alex@example.com\r\n\
         ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:sam@example.org\r\n"
    )
}

/// An answer of `who` for `occurrence` (a RECURRENCE-ID line, or none).
fn answer(occurrence: &str, sequence: u32, who: &str, status: &str) -> String {
    format!(
        "DTSTAMP:20261111T000000Z\r\n{occurrence}DTSTART:20261105T120000Z\r\n\
         SEQUENCE:{sequence}\r\nORGANIZER:mailto:alex@example.com\r\n\
         ATTENDEE;PARTSTAT={status}:mailto:{who}\r\n"
    )
}

/// The receive time in these tests: 20 November 2026, 00:00 UTC.
const NOW: i64 = 1_795_132_800_000;

/// A message to an attendee's copy, received at [`NOW`].
fn apply_to(copy: Option<&Object>, message: &(Method, Object), sender: &str) -> Received {
    receive_as(Holder::Attendee, NOW, copy, message, sender)
}

fn receive_as(
    holder: Holder,
    now_ms: i64,
    copy: Option<&Object>,
    (method, incoming): &(Method, Object),
    sender: &str,
) -> Received {
    receive(copy, *method, incoming, sender, Receipt { holder, now_ms })
}

fn updated(received: Received) -> Object {
    match received {
        Received::Updated { object, .. } => *object,
        other => panic!("not updated: {other:?}"),
    }
}

/// Day of November and UTC hour of every occurrence.
fn days(object: &Object) -> Vec<(i64, i64)> {
    let range = CalendarRange {
        start_ms: 1_793_491_200_000, // 2026-11-01
        end_ms: 1_796_083_200_000,   // 2026-12-01
        start_date: String::new(),
        end_date: String::new(),
    };
    let master = object.master.as_ref().unwrap();
    expand(master, &object.overrides, &range)
        .occurrences
        .iter()
        .map(|o| match o.when {
            When::Timed { start, .. } => (
                (start - range.start_ms) / 86_400_000 + 1,
                start / 3_600_000 % 24,
            ),
            When::AllDay { .. } => unreachable!(),
        })
        .collect()
}

#[test]
fn only_a_valid_cancel_of_the_whole_event_removes_the_copy() {
    let copy = copy();
    let whole = message("CANCEL", &[&master(4, "20261111T000000Z", "Run")]);
    assert_eq!(apply_to(Some(&copy), &whole, ALEX), Received::Removed);
    // A REPLY that cannot be applied leaves the copy.
    let reply = message("REPLY", &[&answer("", 3, SAM, "ACCEPTED")]);
    assert_eq!(
        apply_to(None, &reply, SAM),
        Received::Unchanged(Ignored::Unknown)
    );
    let elsewhere = message(
        "REPLY",
        &[&answer(
            "RECURRENCE-ID:20261105T100000Z\r\n",
            3,
            SAM,
            "ACCEPTED",
        )],
    );
    assert_eq!(
        apply_to(Some(&copy), &elsewhere, SAM),
        Received::Unchanged(Ignored::Unknown)
    );
    // A CANCEL of one occurrence without a copy, or of one the copy never had.
    let one = message(
        "CANCEL",
        &[&answer(
            "RECURRENCE-ID:20261105T090000Z\r\n",
            4,
            SAM,
            "NEEDS-ACTION",
        )],
    );
    assert_eq!(
        apply_to(None, &one, ALEX),
        Received::Unchanged(Ignored::Unknown)
    );
    let never = message(
        "CANCEL",
        &[&answer(
            "RECURRENCE-ID:20261105T100000Z\r\n",
            4,
            SAM,
            "NEEDS-ACTION",
        )],
    );
    assert_eq!(
        apply_to(Some(&copy), &never, ALEX),
        Received::Unchanged(Ignored::Unknown)
    );
    // A CANCEL of an occurrence the copy has: an EXDATE, the copy stays.
    let kept = updated(apply_to(Some(&copy), &one, ALEX));
    let exdate = &kept
        .master
        .as_ref()
        .unwrap()
        .recurrence
        .as_ref()
        .unwrap()
        .exdate;
    assert_eq!(exdate, &["20261105T090000Z"]);
}

#[test]
fn an_older_message_changes_nothing() {
    let copy = copy();
    let older = |text: String| {
        let request = message("REQUEST", &[&text]);
        assert_eq!(
            apply_to(Some(&copy), &request, ALEX),
            Received::Unchanged(Ignored::Older),
            "{text}"
        );
    };
    older(master(2, "20261120T000000Z", "Old"));
    // The same SEQUENCE: DTSTAMP decides.
    older(master(3, "20261101T000000Z", "Old"));
    let newer = message("REQUEST", &[&master(3, "20261111T000000Z", "New")]);
    let new = updated(apply_to(Some(&copy), &newer, ALEX));
    assert_eq!(new.master.as_ref().unwrap().title, "New");
    // An older CANCEL does not remove the copy.
    let cancel = message("CANCEL", &[&master(2, "20261120T000000Z", "Run")]);
    assert_eq!(
        apply_to(Some(&copy), &cancel, ALEX),
        Received::Unchanged(Ignored::Older)
    );
    // An override is compared with the stored override.
    let range = message(
        "REQUEST",
        &[&answer(
            "RECURRENCE-ID:20261103T090000Z\r\n",
            2,
            SAM,
            "NEEDS-ACTION",
        )],
    );
    assert_eq!(
        apply_to(Some(&copy), &range, ALEX),
        Received::Unchanged(Ignored::Older)
    );
    // A REPLY to an older SEQUENCE.
    let reply = message("REPLY", &[&answer("", 2, SAM, "ACCEPTED")]);
    assert_eq!(
        apply_to(Some(&copy), &reply, SAM),
        Received::Unchanged(Ignored::Older)
    );
    // A guest answers at the SEQUENCE of the newest message it took: a CANCEL from another
    // client of the organizer can be above this copy (fix round 6b).
    for sequence in [3, 4] {
        let reply = message("REPLY", &[&answer("", sequence, SAM, "ACCEPTED")]);
        let answered = updated(apply_to(Some(&copy), &reply, SAM));
        assert_eq!(
            answered.master.as_ref().unwrap().attendees[0].status,
            PartStat::Accepted
        );
    }
}

#[test]
fn a_request_or_cancel_from_another_address_than_the_organizer_changes_nothing() {
    let copy = copy();
    let request = message("REQUEST", &[&master(5, "20261120T000000Z", "Mine now")]);
    let cancel = message("CANCEL", &[&master(5, "20261120T000000Z", "Run")]);
    for sender in ["kim@example.org", "alex@example.net", ""] {
        for incoming in [&request, &cancel] {
            assert_eq!(
                apply_to(Some(&copy), incoming, sender),
                Received::Unchanged(Ignored::NotFromOrganizer),
                "{sender}"
            );
        }
    }
    // The address is compared without mailto: and without case.
    let new = updated(apply_to(Some(&copy), &request, "MAILTO:Alex@Example.COM"));
    assert_eq!(new.master.as_ref().unwrap().title, "Mine now");
    // A first REQUEST for a new UID comes from the ORGANIZER it names.
    assert_eq!(
        apply_to(None, &request, "kim@example.org"),
        Received::Unchanged(Ignored::NotFromOrganizer)
    );
    let first = updated(apply_to(None, &request, ALEX));
    assert_eq!(first.uid, "run@example.com");
}

#[test]
fn a_reply_from_a_stranger_changes_nothing_and_splits_nothing() {
    let copy = copy();
    let cases = [
        // Not a guest of the event.
        (
            answer("", 3, "eve@example.net", "ACCEPTED"),
            "eve@example.net",
        ),
        // A guest who answers for another guest.
        (answer("", 3, "kim@example.org", "DECLINED"), SAM),
        // The range override's occurrence: no split for a stranger.
        (
            answer(
                "RECURRENCE-ID:20261103T090000Z\r\n",
                3,
                "eve@example.net",
                "DECLINED",
            ),
            "eve@example.net",
        ),
    ];
    for (body, sender) in cases {
        let reply = message("REPLY", &[&body]);
        assert_eq!(
            apply_to(Some(&copy), &reply, sender),
            Received::Unchanged(Ignored::NotAGuest),
            "{body}"
        );
    }
    // A message with more events than one may change.
    let many: Vec<String> = (0..501)
        .map(|n| {
            answer(
                &format!(
                    "RECURRENCE-ID:2027{:02}{:02}T090000Z\r\n",
                    n / 28 + 1,
                    n % 28 + 1
                ),
                3,
                SAM,
                "ACCEPTED",
            )
        })
        .collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let flood = message("REPLY", &many);
    assert_eq!(
        apply_to(Some(&copy), &flood, SAM),
        Received::Unchanged(Ignored::TooLarge)
    );
}

#[test]
fn a_request_keeps_the_receivers_alarms_and_notes() {
    let copy = copy();
    let request = message("REQUEST", &[&master(4, "20261111T000000Z", "Long run")]);
    let new = updated(apply_to(Some(&copy), &request, ALEX));
    let text = new.to_ics().unwrap();
    assert!(text.contains("SUMMARY:Long run"), "{text}");
    assert!(text.contains("BEGIN:VALARM"), "{text}");
    assert!(text.contains("X-MOZ-LASTACK:20261110T000000Z"), "{text}");
    // A client property of the sender does not replace the receiver's own.
    let theirs = master(4, "20261111T000000Z", "Long run") + "X-MOZ-LASTACK:20261111T000000Z\r\n";
    let request = message("REQUEST", &[&theirs]);
    let text = updated(apply_to(Some(&copy), &request, ALEX))
        .to_ics()
        .unwrap();
    assert!(!text.contains("X-MOZ-LASTACK:20261111T000000Z"), "{text}");
    assert!(text.contains("X-MOZ-LASTACK:20261110T000000Z"), "{text}");
}

#[test]
fn a_cancel_with_range_removes_the_occurrence_and_the_later_ones() {
    let copy = copy();
    let cancel = message(
        "CANCEL",
        &[&answer(
            "RECURRENCE-ID;RANGE=THISANDFUTURE:20261106T090000Z\r\n",
            4,
            SAM,
            "NEEDS-ACTION",
        )],
    );
    let ended = updated(apply_to(Some(&copy), &cancel, ALEX));
    assert_eq!(days(&ended), [(1, 9), (2, 9), (3, 12), (4, 12), (5, 12)]);
    // A message without a master does not raise the master (fix round 6b, CTO).
    assert_eq!(ended.master.as_ref().unwrap().sequence, 3);
    // From the first occurrence: the whole event.
    let all = message(
        "CANCEL",
        &[&answer(
            "RECURRENCE-ID;RANGE=THISANDFUTURE:20261101T090000Z\r\n",
            4,
            SAM,
            "NEEDS-ACTION",
        )],
    );
    assert_eq!(apply_to(Some(&copy), &all, ALEX), Received::Removed);
}

#[test]
fn a_cancel_raises_the_stored_sequence_and_a_delayed_request_wipes_nothing() {
    let copy = copy();
    // 5 November is cancelled (SEQUENCE 4); the first REQUEST (SEQUENCE 3) comes again.
    let cancel = message(
        "CANCEL",
        &[&answer(
            "RECURRENCE-ID:20261105T090000Z\r\n",
            4,
            SAM,
            "NEEDS-ACTION",
        )],
    );
    let cancelled = updated(apply_to(Some(&copy), &cancel, ALEX));
    let again = message("REQUEST", &[&master(3, "20261110T000000Z", "Run")]);
    assert_eq!(
        apply_to(Some(&cancelled), &again, ALEX),
        Received::Unchanged(Ignored::Older)
    );
    // An override at SEQUENCE 4, then a delayed full REQUEST at SEQUENCE 3.
    let moved = message(
        "REQUEST",
        &[
            "DTSTAMP:20261111T000000Z\r\nRECURRENCE-ID:20261108T090000Z\r\n\
            DTSTART:20261108T150000Z\r\nDTEND:20261108T160000Z\r\nSEQUENCE:4\r\n\
            ORGANIZER:mailto:alex@example.com\r\n\
            ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:sam@example.org\r\n",
        ],
    );
    let with_override = updated(apply_to(Some(&copy), &moved, ALEX));
    let delayed = message("REQUEST", &[&master(3, "20261111T000000Z", "Run")]);
    assert_eq!(
        apply_to(Some(&with_override), &delayed, ALEX),
        Received::Unchanged(Ignored::Older)
    );
}

#[test]
fn the_guests_answer_keeps_the_organizers_dtstamp_for_ordering() {
    use hyperbox_core::contract::calendar::{Change, Rsvp, Scope};
    use hyperbox_ical::scope::{Action, ObjectEdit, apply};
    let copy = copy();
    let answer = Action {
        occurrence: None,
        scope: Scope::All,
        change: Change::Answer(Rsvp::Yes),
        request: "r1@example.com".into(),
        account: SAM.into(),
    };
    let outcome = apply(&copy, &answer).unwrap();
    let [ObjectEdit::Put(answered)] = outcome.edits.as_slice() else {
        panic!("{:?}", outcome.edits);
    };
    // The organizer's update was made an hour before the answer, after the stored one.
    let before = (chrono::Utc::now() - chrono::Duration::hours(1))
        .format("%Y%m%dT%H%M%SZ")
        .to_string();
    let update = message("REQUEST", &[&master(3, &before, "Changed")]);
    let changed = updated(apply_to(Some(answered), &update, ALEX));
    assert_eq!(changed.master.as_ref().unwrap().title, "Changed");
}

#[test]
fn only_the_receivers_client_properties_stay_all_of_them() {
    // The copy has client properties (twice, in two cases) and an organizer's X-ORG-TAG.
    let own = COPY.replace(
        "X-MOZ-LASTACK:20261110T000000Z\r\n",
        "X-ORG-TAG:old\r\nX-MOZ-SNOOZE-TIME:1\r\nx-moz-snooze-time:2\r\n",
    );
    let copy = parse(own.as_bytes(), "UTC").unwrap().objects.remove(0);
    let request = message("REQUEST", &[&master(4, "20261111T000000Z", "Run")]);
    let text = updated(apply_to(Some(&copy), &request, ALEX))
        .to_ics()
        .unwrap()
        .to_ascii_uppercase();
    // The organizer removed X-ORG-TAG: it stays removed.
    assert!(!text.contains("X-ORG-TAG"), "{text}");
    assert!(text.contains("X-MOZ-SNOOZE-TIME:1\r\n"), "{text}");
    assert!(text.contains("X-MOZ-SNOOZE-TIME:2\r\n"), "{text}");
    // The sender's own client properties never come in, also on a first REQUEST.
    let theirs = master(4, "20261111T000000Z", "Run")
        + "X-Moz-Snooze-Time:9\r\nX-MOZ-LASTACK:20261111T000000Z\r\nX-HYPERBOX-NOTE:theirs\r\n";
    let request = message("REQUEST", &[&theirs]);
    let text = updated(apply_to(Some(&copy), &request, ALEX))
        .to_ics()
        .unwrap()
        .to_ascii_uppercase();
    assert_eq!(text.matches("X-MOZ-SNOOZE-TIME").count(), 2, "{text}");
    assert!(!text.contains("X-MOZ-SNOOZE-TIME:9\r\n"), "{text}");
    assert!(
        !text.contains("X-MOZ-LASTACK") && !text.contains("THEIRS"),
        "{text}"
    );
    let first = updated(apply_to(None, &request, ALEX)).to_ics().unwrap();
    assert!(!first.to_ascii_uppercase().contains("X-MOZ-"), "{first}");
    assert!(!first.contains("theirs"), "{first}");
}

/// A REQUEST master from alex that names `organizer` (a full ORGANIZER line).
fn named(organizer: &str, sequence: u32) -> String {
    master(sequence, "20261120T000000Z", "Run").replace(
        "ORGANIZER:mailto:alex@example.com\r\n",
        &format!("{organizer}\r\n"),
    )
}

#[test]
fn a_delegate_sends_with_sent_by_and_a_new_organizer_is_flagged() {
    let copy = copy();
    let delegate = "ORGANIZER;SENT-BY=\"mailto:pa@example.com\":mailto:alex@example.com";
    // A first REQUEST from the delegate that its ORGANIZER names.
    let first = message("REQUEST", &[&named(delegate, 0)]);
    let stored = updated(apply_to(None, &first, "pa@example.com"));
    assert_eq!(
        apply_to(None, &first, "mallory@example.net"),
        Received::Unchanged(Ignored::NotFromOrganizer)
    );
    // Later messages from the delegate: the stored ORGANIZER names it.
    let later = message("REQUEST", &[&named(delegate, 1)]);
    assert!(matches!(
        apply_to(Some(&stored), &later, "pa@example.com"),
        Received::Updated {
            organizer_changed: false,
            ..
        }
    ));
    let cancel = message("CANCEL", &[&named(delegate, 1)]);
    assert_eq!(
        apply_to(Some(&stored), &cancel, "pa@example.com"),
        Received::Removed
    );
    // A SENT-BY that only the message claims is no proof for a stored event.
    let claimed = message("CANCEL", &[&named(delegate, 4)]);
    assert_eq!(
        apply_to(Some(&copy), &claimed, "pa@example.com"),
        Received::Unchanged(Ignored::NotFromOrganizer)
    );
    // The stored organizer names a new organizer: taken, and flagged for the person.
    let handover = message("REQUEST", &[&named("ORGANIZER:mailto:kim@example.org", 4)]);
    let Received::Updated {
        object,
        organizer_changed,
        ..
    } = apply_to(Some(&copy), &handover, ALEX)
    else {
        panic!("taken");
    };
    assert!(organizer_changed);
    let organizer = object.master.unwrap().organizer.unwrap();
    assert_eq!(organizer.email, "kim@example.org");
}

#[test]
fn the_organizers_alarms_never_come_in() {
    let alarm = "BEGIN:VALARM\r\nACTION:EMAIL\r\nTRIGGER:-PT5M\r\nSUMMARY:x\r\n\
        DESCRIPTION:OrgAlarm\r\nATTENDEE:mailto:mallory@example.net\r\nEND:VALARM\r\n\
        BEGIN:X-ORG-PART\r\nX-KEPT:yes\r\nEND:X-ORG-PART\r\n";
    let request = message(
        "REQUEST",
        &[&(master(4, "20261111T000000Z", "Run") + alarm)],
    );
    // An update: the guest's alarm stays, the organizer's does not come in.
    let text = updated(apply_to(Some(&copy()), &request, ALEX))
        .to_ics()
        .unwrap();
    assert!(text.contains("TRIGGER:-PT15M"), "{text}");
    assert!(!text.contains("OrgAlarm"), "{text}");
    assert!(!text.contains("ACTION:EMAIL"), "{text}");
    // Other sub-components are the organizer's.
    assert!(text.contains("BEGIN:X-ORG-PART"), "{text}");
    // A first REQUEST stores no alarm of the organizer.
    let text = updated(apply_to(None, &request, ALEX)).to_ics().unwrap();
    assert!(!text.contains("BEGIN:VALARM"), "{text}");
    assert!(text.contains("BEGIN:X-ORG-PART"), "{text}");
}

#[test]
fn a_range_cancel_on_a_series_too_long_to_end_says_so() {
    // Daily since 2000 without an end: more starts before the cut than a split may count.
    let long = COPY.replace(
        "DTSTART:20261101T090000Z\r\nDTEND:20261101T100000Z\r\nRRULE:FREQ=DAILY;COUNT=10",
        "DTSTART:20000101T090000Z\r\nDTEND:20000101T100000Z\r\nRRULE:FREQ=DAILY",
    );
    let copy = parse(long.as_bytes(), "UTC").unwrap().objects.remove(0);
    let cancel = message(
        "CANCEL",
        &[&answer(
            "RECURRENCE-ID;RANGE=THISANDFUTURE:20261106T090000Z\r\n",
            4,
            SAM,
            "NEEDS-ACTION",
        )],
    );
    assert_eq!(
        apply_to(Some(&copy), &cancel, ALEX),
        Received::Unchanged(Ignored::TooLong)
    );
}

/// A stored copy with these VEVENT bodies (UID added).
fn stored(events: &[&str]) -> Object {
    let mut text = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n");
    for event in events {
        text.push_str(&format!(
            "BEGIN:VEVENT\r\nUID:run@example.com\r\n{event}END:VEVENT\r\n"
        ));
    }
    text.push_str("END:VCALENDAR\r\n");
    parse(text.as_bytes(), "UTC").unwrap().objects.remove(0)
}

/// An override of 8 November at 15:00 as the organizer sends it.
fn eighth(sequence: u32, stamp: &str, title: &str) -> String {
    format!(
        "DTSTAMP:{stamp}\r\nRECURRENCE-ID:20261108T090000Z\r\nDTSTART:20261108T150000Z\r\n\
         DTEND:20261108T160000Z\r\nSEQUENCE:{sequence}\r\nSUMMARY:{title}\r\n\
         ORGANIZER:mailto:alex@example.com\r\n\
         ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:sam@example.org\r\n"
    )
}

#[test]
fn a_full_request_or_cancel_is_as_new_as_its_newest_event() {
    // A provider's copy: each event has its own SEQUENCE (RFC 5545 3.8.7.4).
    let copy = stored(&[
        &master(4, "20261110T000000Z", "Run"),
        &eighth(7, "20261118T000000Z", "Run"),
    ]);
    // A rename with the master at 4, 5 or 6 and the override at 7; an exact resend.
    for (sequence, title) in [(4, "Long"), (5, "Long"), (6, "Long"), (4, "Run")] {
        let rename = message(
            "REQUEST",
            &[
                &master(sequence, "20261119T000000Z", title),
                &eighth(7, "20261119T000000Z", title),
            ],
        );
        let object = updated(apply_to(Some(&copy), &rename, ALEX));
        assert_eq!(object.master.unwrap().title, title, "{sequence}");
    }
    // A master below the stored one is older, also with the newest override and DTSTAMP:
    // a delayed REQUEST after a CANCEL raised the master.
    let delayed = message(
        "REQUEST",
        &[
            &master(3, "20261120T000000Z", "Old"),
            &eighth(7, "20261120T000000Z", "Old"),
        ],
    );
    assert_eq!(
        apply_to(Some(&copy), &delayed, ALEX),
        Received::Unchanged(Ignored::Older)
    );
    // Every event below the newest stored one: older.
    let older = message(
        "REQUEST",
        &[
            &master(6, "20261119T000000Z", "Long"),
            &eighth(6, "20261119T000000Z", "Long"),
        ],
    );
    assert_eq!(
        apply_to(Some(&copy), &older, ALEX),
        Received::Unchanged(Ignored::Older)
    );
    // A whole CANCEL older than the override does not remove the copy.
    let cancel = message("CANCEL", &[&master(4, "20261115T000000Z", "Run")]);
    assert_eq!(
        apply_to(Some(&copy), &cancel, ALEX),
        Received::Unchanged(Ignored::Older)
    );
}

#[test]
fn a_cancel_with_an_older_dtstamp_still_stops_a_delayed_request() {
    // 5 November is cancelled at SEQUENCE 5, stamped before the stored copy.
    let cancel = message(
        "CANCEL",
        &[
            &answer("RECURRENCE-ID:20261105T090000Z\r\n", 5, SAM, "NEEDS-ACTION")
                .replace("DTSTAMP:20261111T000000Z", "DTSTAMP:20261109T000000Z"),
        ],
    );
    let cancelled = updated(apply_to(Some(&copy()), &cancel, ALEX));
    let delayed = message("REQUEST", &[&master(4, "20261111T000000Z", "Run")]);
    assert_eq!(
        apply_to(Some(&cancelled), &delayed, ALEX),
        Received::Unchanged(Ignored::Older)
    );
}

#[test]
fn a_range_cancel_is_compared_with_the_master_and_never_lowers_it() {
    // The master at 5, the THISANDFUTURE override at 3.
    let copy = parse(
        COPY.replacen("SEQUENCE:3", "SEQUENCE:5", 1).as_bytes(),
        "UTC",
    )
    .unwrap()
    .objects
    .remove(0);
    let cancel = |sequence: u32| {
        message(
            "CANCEL",
            &[&answer(
                "RECURRENCE-ID;RANGE=THISANDFUTURE:20261103T090000Z\r\n",
                sequence,
                SAM,
                "NEEDS-ACTION",
            )
            .replace("DTSTAMP:20261111T000000Z", "DTSTAMP:20261101T000000Z")],
        )
    };
    assert_eq!(
        apply_to(Some(&copy), &cancel(4), ALEX),
        Received::Unchanged(Ignored::Older)
    );
    // A newer one ends the series; it changes neither the master's SEQUENCE (fix round 6b,
    // CTO) nor its DTSTAMP. A replay of the master at 5 does not bring back the later days.
    let ended = updated(apply_to(Some(&copy), &cancel(6), ALEX));
    assert_eq!(ended.master.as_ref().unwrap().sequence, 5);
    let text = ended.to_ics().unwrap();
    assert!(!text.contains("DTSTAMP:20261101T000000Z"), "{text}");
    let replay = message("REQUEST", &[&master(5, "20261112T000000Z", "Run")]);
    assert_eq!(
        apply_to(Some(&ended), &replay, ALEX),
        Received::Unchanged(Ignored::Older)
    );
}

#[test]
fn an_override_only_request_brings_no_alarm_of_the_sender() {
    let alarm = "BEGIN:VALARM\r\nACTION:EMAIL\r\nTRIGGER:-PT5M\r\nSUMMARY:x\r\n\
        DESCRIPTION:OrgAlarm\r\nATTENDEE:mailto:mallory@example.net\r\nEND:VALARM\r\n";
    let request = message(
        "REQUEST",
        &[&(answer("RECURRENCE-ID:20261105T090000Z\r\n", 4, SAM, "NEEDS-ACTION") + alarm)],
    );
    let text = updated(apply_to(Some(&copy()), &request, ALEX))
        .to_ics()
        .unwrap();
    assert!(!text.contains("ACTION:EMAIL"), "{text}");
    assert!(!text.contains("mallory"), "{text}");
}

#[test]
fn no_alarm_of_the_sender_comes_in_through_other_components() {
    let nested = "BEGIN:X-ORG-PART\r\nX-KEPT:yes\r\nBEGIN:VALARM\r\nACTION:EMAIL\r\n\
        TRIGGER:-PT5M\r\nSUMMARY:x\r\nDESCRIPTION:Nested\r\n\
        ATTENDEE:mailto:mallory@example.net\r\nEND:VALARM\r\nEND:X-ORG-PART\r\n";
    let todo = "BEGIN:VTODO\r\nUID:run@example.com\r\nDTSTAMP:20261110T000000Z\r\nSUMMARY:x\r\n\
        BEGIN:VALARM\r\nACTION:EMAIL\r\nTRIGGER:-PT15M\r\nSUMMARY:s\r\nDESCRIPTION:d\r\n\
        ATTENDEE:mailto:mallory@example.net\r\nEND:VALARM\r\nEND:VTODO\r\n\
        BEGIN:X-FOO\r\nX-A:1\r\nBEGIN:VALARM\r\nACTION:EMAIL\r\nTRIGGER:-PT15M\r\n\
        SUMMARY:s\r\nDESCRIPTION:d\r\nATTENDEE:mailto:mallory@example.net\r\nEND:VALARM\r\n\
        END:X-FOO\r\n";
    let text = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\n\
         UID:run@example.com\r\n{}{nested}END:VEVENT\r\n{todo}END:VCALENDAR\r\n",
        master(4, "20261111T000000Z", "Run")
    );
    let mut request = read(text.as_bytes(), "UTC").unwrap();
    let incoming = request.objects.remove(0);
    for copy in [None, Some(copy())] {
        let received = receive(
            copy.as_ref(),
            request.method,
            &incoming,
            ALEX,
            Receipt {
                holder: Holder::Attendee,
                now_ms: NOW,
            },
        );
        let text = updated(received).to_ics().unwrap();
        assert!(!text.contains("ACTION:EMAIL"), "{text}");
        assert!(!text.contains("mallory"), "{text}");
        assert!(!text.contains("BEGIN:VTODO"), "{text}");
        assert!(text.contains("X-KEPT:yes"), "{text}");
    }
}

#[test]
fn a_first_request_through_sent_by_names_the_delegate() {
    let delegate = "ORGANIZER;SENT-BY=\"mailto:mallory@example.net\":mailto:alex@example.com";
    let first = message("REQUEST", &[&named(delegate, 0)]);
    let Received::Updated { sent_by, .. } = apply_to(None, &first, "mallory@example.net") else {
        panic!("taken: the app shows who sent it");
    };
    assert_eq!(sent_by.as_deref(), Some("mallory@example.net"));
    let Received::Updated { sent_by, .. } = apply_to(None, &first, ALEX) else {
        panic!("taken");
    };
    assert_eq!(sent_by, None);
    // The self-named delegate cannot block the organizer with a high SEQUENCE: the
    // organizer's own message replaces its copy, and then the usual order holds again.
    let high = message("REQUEST", &[&named(delegate, 99)]);
    let taken = updated(apply_to(None, &high, "mallory@example.net"));
    let again = updated(apply_to(Some(&taken), &high, "mallory@example.net"));
    let real = message("REQUEST", &[&named("ORGANIZER:mailto:alex@example.com", 1)]);
    let confirmed = updated(apply_to(Some(&again), &real, ALEX));
    assert_eq!(
        apply_to(
            Some(&confirmed),
            &message("REQUEST", &[&master(0, "20261121T000000Z", "Old")]),
            ALEX
        ),
        Received::Unchanged(Ignored::Older)
    );
    assert_eq!(
        apply_to(Some(&confirmed), &high, "mallory@example.net"),
        Received::Unchanged(Ignored::NotFromOrganizer)
    );
}

#[test]
fn only_the_organizer_changes_its_delegate_or_itself() {
    let delegate = "ORGANIZER;SENT-BY=\"mailto:sec@example.com\":mailto:alex@example.com";
    let copy = updated(apply_to(
        None,
        &message("REQUEST", &[&named(delegate, 1)]),
        ALEX,
    ));
    // The delegate names another delegate, or itself as the organizer: the stored
    // ORGANIZER stays.
    for organizer in [
        "ORGANIZER;SENT-BY=\"mailto:mallory@example.net\":mailto:alex@example.com",
        "ORGANIZER:mailto:sec@example.com",
    ] {
        let request = message("REQUEST", &[&named(organizer, 2)]);
        let Received::Updated {
            object,
            organizer_changed,
            sent_by,
        } = apply_to(Some(&copy), &request, "sec@example.com")
        else {
            panic!("the delegate may update");
        };
        assert!(!organizer_changed);
        assert_eq!(sent_by.as_deref(), Some("sec@example.com"));
        assert_eq!(
            apply_to(
                Some(&object),
                &message("CANCEL", &[&named(organizer, 3)]),
                "mallory@example.net"
            ),
            Received::Unchanged(Ignored::NotFromOrganizer)
        );
        let later = message("REQUEST", &[&named("ORGANIZER:mailto:alex@example.com", 3)]);
        assert!(matches!(
            apply_to(Some(&object), &later, ALEX),
            Received::Updated { .. }
        ));
    }
}

#[test]
fn a_guests_delegate_answers_only_when_the_stored_event_names_it() {
    let own = COPY.replace(
        "ATTENDEE;PARTSTAT=ACCEPTED:mailto:kim@example.org",
        "ATTENDEE;PARTSTAT=ACCEPTED;SENT-BY=\"mailto:pa@example.org\":mailto:kim@example.org",
    );
    let copy = parse(own.as_bytes(), "UTC").unwrap().objects.remove(0);
    let reply = message("REPLY", &[&answer("", 3, "kim@example.org", "DECLINED")]);
    let answered = updated(apply_to(Some(&copy), &reply, "pa@example.org"));
    let kim = &answered.master.as_ref().unwrap().attendees[1];
    assert_eq!(kim.status, PartStat::Declined);
    // A delegate that only the REPLY names changes nothing.
    let claimed = answer("", 3, "kim@example.org", "DECLINED").replace(
        "ATTENDEE;PARTSTAT=DECLINED:",
        "ATTENDEE;PARTSTAT=DECLINED;SENT-BY=\"mailto:mallory@example.net\":",
    );
    for (copy, sender) in [
        (&copy, "mallory@example.net"),
        (&self::copy(), "pa@example.org"),
    ] {
        assert_eq!(
            apply_to(Some(copy), &message("REPLY", &[&claimed]), sender),
            Received::Unchanged(Ignored::NotAGuest)
        );
    }
}

#[test]
fn a_first_request_for_a_uid_of_another_organizer_is_kept_apart() {
    let copy = copy();
    for method in ["REQUEST", "CANCEL"] {
        let other = message(method, &[&named("ORGANIZER:mailto:sam@example.org", 50)]);
        assert_eq!(
            apply_to(Some(&copy), &other, SAM),
            Received::Unchanged(Ignored::OtherOrganizer),
            "{method}"
        );
        // A sender who is neither organizer.
        assert_eq!(
            apply_to(Some(&copy), &other, "mallory@example.net"),
            Received::Unchanged(Ignored::NotFromOrganizer),
            "{method}"
        );
    }
}

#[test]
fn a_request_without_an_organizer_keeps_the_stored_one() {
    let copy = copy();
    let bare =
        master(4, "20261111T000000Z", "Run").replace("ORGANIZER:mailto:alex@example.com\r\n", "");
    let object = updated(apply_to(Some(&copy), &message("REQUEST", &[&bare]), ALEX));
    let organizer = object.master.as_ref().unwrap().organizer.as_ref().unwrap();
    assert_eq!(organizer.email, ALEX);
    let later = message("REQUEST", &[&master(5, "20261112T000000Z", "Run")]);
    assert!(matches!(
        apply_to(Some(&object), &later, ALEX),
        Received::Updated { .. }
    ));
}

#[test]
fn an_empty_sender_matches_no_empty_address() {
    let empty = COPY.replace(
        "ORGANIZER:mailto:alex@example.com",
        "ORGANIZER;SENT-BY=\"\":mailto:alex@example.com",
    );
    let copy = parse(empty.as_bytes(), "UTC").unwrap().objects.remove(0);
    let request = message("REQUEST", &[&master(5, "20261120T000000Z", "Mine now")]);
    let cancel = message("CANCEL", &[&master(5, "20261120T000000Z", "Run")]);
    // A stored ORGANIZER with an empty address.
    let nobody = COPY.replace("ORGANIZER:mailto:alex@example.com", "ORGANIZER:mailto:");
    let nobody = parse(nobody.as_bytes(), "UTC").unwrap().objects.remove(0);
    for copy in [&copy, &nobody] {
        for sender in ["", "mailto:", " "] {
            for incoming in [&request, &cancel] {
                assert_eq!(
                    apply_to(Some(copy), incoming, sender),
                    Received::Unchanged(Ignored::NotFromOrganizer),
                    "{sender:?}"
                );
            }
        }
    }
}

#[test]
fn a_late_answer_does_not_replace_a_newer_one() {
    let copy = copy();
    let answer_at = |status: &str, stamp: &str| {
        message(
            "REPLY",
            &[&answer("", 3, SAM, status)
                .replace("DTSTAMP:20261111T000000Z", &format!("DTSTAMP:{stamp}"))],
        )
    };
    let declined = updated(apply_to(
        Some(&copy),
        &answer_at("DECLINED", "20261112T000000Z"),
        SAM,
    ));
    assert_eq!(
        apply_to(
            Some(&declined),
            &answer_at("ACCEPTED", "20261111T000000Z"),
            SAM
        ),
        Received::Unchanged(Ignored::Older)
    );
    let accepted = updated(apply_to(
        Some(&declined),
        &answer_at("ACCEPTED", "20261113T000000Z"),
        SAM,
    ));
    assert_eq!(
        accepted.master.as_ref().unwrap().attendees[0].status,
        PartStat::Accepted
    );
}

/// HB-184 fix round 6b (CTO): a message without a master never raises the stored master.
/// Another client ends the series at 6 November with a CANCEL whose override (5) is above
/// its own master; the organizer's next full REQUEST (master 3) is taken.
#[test]
fn a_range_cancel_above_its_master_does_not_hide_the_next_full_request() {
    let copy = stored(&[&master(2, "20261110T000000Z", "Run")]);
    let cancel = message(
        "CANCEL",
        &[&answer(
            "RECURRENCE-ID;RANGE=THISANDFUTURE:20261106T090000Z\r\n",
            5,
            SAM,
            "NEEDS-ACTION",
        )],
    );
    let ended = updated(apply_to(Some(&copy), &cancel, ALEX));
    assert_eq!(days(&ended), (1..=5).map(|d| (d, 9)).collect::<Vec<_>>());
    let next = master(3, "20261120T000000Z", "Long").replace("COUNT=10", "COUNT=5");
    let object = updated(apply_to(Some(&ended), &message("REQUEST", &[&next]), ALEX));
    assert_eq!(object.master.as_ref().unwrap().title, "Long");
    // A delayed or replayed REQUEST below the CANCEL still brings back no cancelled day.
    for copy in [&ended, &object] {
        let replay = message("REQUEST", &[&master(3, "20261121T000000Z", "Run")]);
        assert_eq!(
            apply_to(Some(copy), &replay, ALEX),
            Received::Unchanged(Ignored::Older)
        );
    }
    // An override-only REQUEST for a cancelled day, older than the CANCEL: older.
    let late = message("REQUEST", &[&eighth(4, "20261121T000000Z", "Run")]);
    assert_eq!(
        apply_to(Some(&ended), &late, ALEX),
        Received::Unchanged(Ignored::Older)
    );
}

/// The lines of a written object, unfolded.
fn unfolded(text: &str) -> Vec<String> {
    text.replace("\r\n ", "")
        .split("\r\n")
        .map(str::to_owned)
        .collect()
}

/// HB-184 fix round 6b (CTO): `X-HYPERBOX-` properties and parameters are the receiver's own
/// state. A sender cannot mark its copy as a carrier or as confirmed, or clear a mark.
#[test]
fn a_sender_cannot_set_or_clear_hyperbox_state() {
    let attack = |event: String| {
        event
            .replace("ORGANIZER", "ORGANIZER;X-HYPERBOX-CARRIER=TRUE")
            .replace("ATTENDEE;", "ATTENDEE;x-hyperbox-unconfirmed=FALSE;")
            + "X-HYPERBOX-CARRIER:TRUE\r\nx-hyperbox-unconfirmed:FALSE\r\n\
               X-HYPERBOX-CANCELLED;SEQUENCE=99:20261109T090000Z\r\n\
               BEGIN:X-PART\r\nX-HYPERBOX-CARRIER:TRUE\r\nEND:X-PART\r\n"
    };
    let range =
        "DTSTAMP:20261120T000000Z\r\nRECURRENCE-ID;RANGE=THISANDFUTURE:20261103T090000Z\r\n\
        DTSTART:20261103T120000Z\r\nDTEND:20261103T130000Z\r\nSEQUENCE:4\r\nSUMMARY:Run\r\n\
        ORGANIZER:mailto:alex@example.com\r\n\
        ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:sam@example.org\r\n"
            .to_owned();
    // A REQUEST with a VCALENDAR line of the sender too.
    let request = |events: &[&str]| {
        let mut text = String::from(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nMETHOD:REQUEST\r\nX-HYPERBOX-UNCONFIRMED:TRUE\r\n",
        );
        for event in events {
            text.push_str(&format!(
                "BEGIN:VEVENT\r\nUID:run@example.com\r\n{event}END:VEVENT\r\n"
            ));
        }
        text.push_str("END:VCALENDAR\r\n");
        let mut message = read(text.as_bytes(), "UTC").unwrap();
        (message.method, message.objects.remove(0))
    };
    let full = request(&[
        &attack(master(4, "20261120T000000Z", "Run")),
        &attack(range.clone()),
    ]);
    let only = request(&[&attack(range)]);
    let own = |line: &String| {
        let upper = line.to_ascii_uppercase();
        assert!(
            !upper.contains(";X-HYPERBOX-"),
            "a parameter came in: {line}"
        );
        upper.starts_with("X-HYPERBOX-")
    };
    // A first REQUEST and an update: no line or parameter of the sender stays.
    for (copy, incoming) in [(None, &full), (Some(copy()), &full), (Some(copy()), &only)] {
        let text = updated(apply_to(copy.as_ref(), incoming, ALEX))
            .to_ics()
            .unwrap();
        let kept: Vec<String> = unfolded(&text).into_iter().filter(own).collect();
        assert_eq!(kept, Vec::<String>::new(), "{text}");
    }
    // A delegate cannot clear the mark of a copy that it brought.
    let delegate = "ORGANIZER;SENT-BY=\"mailto:mallory@example.net\":mailto:alex@example.com";
    let first = message("REQUEST", &[&named(delegate, 1)]);
    let taken = updated(apply_to(None, &first, "mallory@example.net"));
    let update = request(&[&attack(named(delegate, 2))]);
    let text = updated(apply_to(Some(&taken), &update, "mallory@example.net"))
        .to_ics()
        .unwrap();
    let kept: Vec<String> = unfolded(&text).into_iter().filter(own).collect();
    assert_eq!(
        kept,
        vec!["X-HYPERBOX-UNCONFIRMED:TRUE".to_owned()],
        "{text}"
    );
}

/// The CANCELs that a self-named delegate sent go when the organizer's own message confirms
/// the copy: kept, they would make the organizer's later REQUESTs older (fix round 6b).
#[test]
fn the_cancels_of_a_self_named_delegate_go_with_its_copy() {
    let delegate = "ORGANIZER;SENT-BY=\"mailto:mallory@example.net\":mailto:alex@example.com";
    let mallory = "mallory@example.net";
    let taken = updated(apply_to(
        None,
        &message("REQUEST", &[&named(delegate, 1)]),
        mallory,
    ));
    let cancel = message(
        "CANCEL",
        &[&answer(
            "RECURRENCE-ID:20261105T090000Z\r\n",
            99,
            SAM,
            "NEEDS-ACTION",
        )],
    );
    let cancelled = updated(apply_to(Some(&taken), &cancel, mallory));
    assert!(!days(&cancelled).contains(&(5, 9)));
    let real = |sequence| {
        message(
            "REQUEST",
            &[&named("ORGANIZER:mailto:alex@example.com", sequence)],
        )
    };
    let confirmed = updated(apply_to(Some(&cancelled), &real(1), ALEX));
    let next = updated(apply_to(Some(&confirmed), &real(2), ALEX));
    assert!(days(&next).contains(&(5, 9)));
}

/// HB-184 fix round 6c (CTO): only an attendee's own REPLY sets the time of its last answer
/// (`X-CALENDARSERVER-DTSTAMP`). The organizer's copy, with a delegate (sec), after sam's
/// answer of 12 November.
fn answered_copy() -> Object {
    let delegate = "ORGANIZER;SENT-BY=\"mailto:sec@example.com\":mailto:alex@example.com";
    let copy = updated(apply_to(
        None,
        &message("REQUEST", &[&named(delegate, 1)]),
        ALEX,
    ));
    updated(apply_to(
        Some(&copy),
        &answer_at(1, "DECLINED", "20261112T000000Z"),
        SAM,
    ))
}

/// sam's answer to the series at `stamp`, for SEQUENCE `sequence`.
fn answer_at(sequence: u32, status: &str, stamp: &str) -> (Method, Object) {
    message(
        "REPLY",
        &[&answer("", sequence, SAM, status)
            .replace("DTSTAMP:20261111T000000Z", &format!("DTSTAMP:{stamp}"))],
    )
}

/// The `X-CALENDARSERVER-DTSTAMP` values of a copy, by attendee line.
fn answer_times(object: &Object) -> Vec<String> {
    let text = object.to_ics().unwrap();
    unfolded(&text)
        .into_iter()
        .filter(|line| line.to_ascii_uppercase().starts_with("ATTENDEE"))
        .map(|line| {
            let upper = line.to_ascii_uppercase();
            let value = upper
                .split_once("X-CALENDARSERVER-DTSTAMP=")
                .map(|(_, rest)| rest[..16].to_owned());
            format!("{}: {value:?}", &line[line.rfind(':').unwrap() + 1..])
        })
        .collect()
}

/// A REQUEST (master at `sequence`) whose ATTENDEE line for sam carries `time`, or none.
fn request_with_time(sequence: u32, time: Option<&str>) -> (Method, Object) {
    let event = master(sequence, "20261120T000000Z", "Run");
    let event = match time {
        Some(time) => event.replace(
            "ATTENDEE;PARTSTAT",
            &format!("ATTENDEE;X-CALENDARSERVER-DTSTAMP={time};PARTSTAT"),
        ),
        None => event,
    };
    message("REQUEST", &[&event])
}

fn keeps_the_answer_time_of_each_attendee(sender: &str) {
    let copy = answered_copy();
    let stored = answer_times(&copy);
    assert_eq!(stored, vec!["sam@example.org: Some(\"20261112T000000Z\")"]);
    // A later time, an earlier time, and none: the stored time stays.
    for time in [Some("20261120T000000Z"), Some("20261101T000000Z"), None] {
        let request = request_with_time(2, time);
        let object = updated(apply_to(Some(&copy), &request, sender));
        assert_eq!(answer_times(&object), stored, "{time:?}");
        // An answer older than sam's last one is late; a newer one is taken.
        assert_eq!(
            apply_to(
                Some(&object),
                &answer_at(2, "ACCEPTED", "20261111T000000Z"),
                SAM
            ),
            Received::Unchanged(Ignored::Older),
            "{time:?}"
        );
        let accepted = updated(apply_to(
            Some(&object),
            &answer_at(2, "ACCEPTED", "20261113T000000Z"),
            SAM,
        ));
        assert_eq!(
            accepted.master.as_ref().unwrap().attendees[0].status,
            PartStat::Accepted
        );
    }
    // sam's answer for 8 November, then an override-only REQUEST of that occurrence.
    let eighth_at = |stamp: &str| {
        let event = answer("RECURRENCE-ID:20261108T090000Z\r\n", 2, SAM, "ACCEPTED")
            .replace("DTSTAMP:20261111T000000Z", &format!("DTSTAMP:{stamp}"));
        message("REPLY", &[&event])
    };
    let answered = updated(apply_to(Some(&copy), &eighth_at("20261114T000000Z"), SAM));
    let stored = answer_times(&answered);
    assert_eq!(
        stored,
        vec![
            "sam@example.org: Some(\"20261112T000000Z\")",
            "sam@example.org: Some(\"20261114T000000Z\")"
        ]
    );
    for time in [Some("20261120T000000Z"), Some("20261101T000000Z"), None] {
        let event = eighth(2, "20261120T000000Z", "Run");
        let event = match time {
            Some(time) => event.replace(
                "ATTENDEE;PARTSTAT",
                &format!("ATTENDEE;X-CALENDARSERVER-DTSTAMP={time};PARTSTAT"),
            ),
            None => event,
        };
        let request = message("REQUEST", &[&event]);
        let object = updated(apply_to(Some(&answered), &request, sender));
        assert_eq!(answer_times(&object), stored, "{time:?}");
        assert_eq!(
            apply_to(Some(&object), &eighth_at("20261113T000000Z"), SAM),
            Received::Unchanged(Ignored::Older),
            "{time:?}"
        );
    }
}

#[test]
fn a_request_from_the_delegate_never_sets_an_answer_time() {
    keeps_the_answer_time_of_each_attendee("sec@example.com");
}

#[test]
fn a_request_from_the_organizer_never_sets_an_answer_time() {
    keeps_the_answer_time_of_each_attendee(ALEX);
}

#[test]
fn only_the_attendees_own_reply_sets_its_answer_time() {
    let copy = answered_copy();
    // A REPLY that names a time of its own: the time is the REPLY's DTSTAMP.
    let event = answer("", 1, SAM, "ACCEPTED")
        .replace("DTSTAMP:20261111T000000Z", "DTSTAMP:20261113T000000Z")
        .replace(
            "ATTENDEE;",
            "ATTENDEE;X-CALENDARSERVER-DTSTAMP=99991231T235959Z;",
        );
    let reply = message("REPLY", &[&event]);
    let object = updated(apply_to(Some(&copy), &reply, SAM));
    assert_eq!(
        answer_times(&object),
        vec!["sam@example.org: Some(\"20261113T000000Z\")"]
    );
}

#[test]
fn a_first_request_starts_with_no_answer_times() {
    let request = request_with_time(1, Some("20261120T000000Z"));
    let object = updated(apply_to(None, &request, ALEX));
    assert_eq!(answer_times(&object), vec!["sam@example.org: None"]);
    let delegate = "ORGANIZER;SENT-BY=\"mailto:sec@example.com\":mailto:alex@example.com";
    let event = named(delegate, 1).replace(
        "ATTENDEE;PARTSTAT",
        "ATTENDEE;X-CALENDARSERVER-DTSTAMP=20261120T000000Z;PARTSTAT",
    );
    let object = updated(apply_to(
        None,
        &message("REQUEST", &[&event]),
        "sec@example.com",
    ));
    assert_eq!(answer_times(&object), vec!["sam@example.org: None"]);
}

/// HB-184 re-review 5 (B2): a new override from a REQUEST keeps the answer times of the
/// occurrence as the attendee saw it, also inside a THISANDFUTURE shift.
#[test]
fn a_request_keeps_the_answer_time_of_an_occurrence_inside_a_shift() {
    let delegate = "ORGANIZER;SENT-BY=\"mailto:sec@example.com\":mailto:alex@example.com";
    let shift = "DTSTAMP:20261110T000000Z\r\n\
        RECURRENCE-ID;RANGE=THISANDFUTURE:20261103T090000Z\r\nDTSTART:20261103T120000Z\r\n\
        DTEND:20261103T130000Z\r\nSEQUENCE:1\r\nSUMMARY:Run\r\n\
        ORGANIZER;SENT-BY=\"mailto:sec@example.com\":mailto:alex@example.com\r\n\
        ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:sam@example.org\r\n";
    let copy = updated(apply_to(
        None,
        &message("REQUEST", &[&named(delegate, 1), shift]),
        ALEX,
    ));
    let copy = updated(apply_to(
        Some(&copy),
        &answer_at(1, "DECLINED", "20261112T000000Z"),
        SAM,
    ));
    let range = answer(
        "RECURRENCE-ID;RANGE=THISANDFUTURE:20261103T090000Z\r\n",
        1,
        SAM,
        "ACCEPTED",
    )
    .replace("DTSTAMP:20261111T000000Z", "DTSTAMP:20261114T000000Z");
    let copy = updated(apply_to(Some(&copy), &message("REPLY", &[&range]), SAM));
    let late = message(
        "REPLY",
        &[
            &answer("RECURRENCE-ID:20261105T090000Z\r\n", 1, SAM, "DECLINED")
                .replace("DTSTAMP:20261111T000000Z", "DTSTAMP:20261113T000000Z"),
        ],
    );
    assert_eq!(
        apply_to(Some(&copy), &late, SAM),
        Received::Unchanged(Ignored::Older)
    );
    let fifth = "DTSTAMP:20261120T000000Z\r\nRECURRENCE-ID:20261105T090000Z\r\n\
        DTSTART:20261105T120000Z\r\nDTEND:20261105T130000Z\r\nSEQUENCE:1\r\nSUMMARY:Run\r\n\
        ORGANIZER:mailto:alex@example.com\r\n\
        ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:sam@example.org\r\n";
    let object = updated(apply_to(
        Some(&copy),
        &message("REQUEST", &[fifth]),
        "sec@example.com",
    ));
    assert_eq!(
        apply_to(Some(&object), &late, SAM),
        Received::Unchanged(Ignored::Older)
    );
}

/// The organizer's own copy (sec is alex's delegate): sam answered the series DECLINED on
/// 12 November and 8 November ACCEPTED on 14 November.
fn own_copy_with_answers() -> Object {
    let own =
        |copy, message, sender| updated(receive_as(Holder::Organizer, NOW, copy, &message, sender));
    let delegate = "ORGANIZER;SENT-BY=\"mailto:sec@example.com\":mailto:alex@example.com";
    let copy = own(None, message("REQUEST", &[&named(delegate, 1)]), ALEX);
    let copy = own(
        Some(&copy),
        answer_at(1, "DECLINED", "20261112T000000Z"),
        SAM,
    );
    let eighth = answer("RECURRENCE-ID:20261108T090000Z\r\n", 1, SAM, "ACCEPTED")
        .replace("DTSTAMP:20261111T000000Z", "DTSTAMP:20261114T000000Z");
    own(Some(&copy), message("REPLY", &[&eighth]), SAM)
}

fn status_on(object: &Object, id: Option<&str>) -> Option<PartStat> {
    let event = match id {
        None => object.master.as_ref(),
        Some(id) => object
            .overrides
            .iter()
            .find(|o| o.recurrence_id.as_deref() == Some(id)),
    };
    Some(event?.attendees.first()?.status)
}

/// HB-184 fix round 7 (N1, CTO): on the organizer's own copy, a REQUEST at the same SEQUENCE
/// keeps each stored PARTSTAT, of the series and of an occurrence, as it keeps the answer
/// times.
#[test]
fn a_request_keeps_the_answers_on_the_organizers_own_copy() {
    let copy = own_copy_with_answers();
    let day8 = Some("20261108T090000Z");
    let late = message(
        "REPLY",
        &[
            &answer("RECURRENCE-ID:20261108T090000Z\r\n", 1, SAM, "DECLINED")
                .replace("DTSTAMP:20261111T000000Z", "DTSTAMP:20261113T000000Z"),
        ],
    );
    for sender in ["sec@example.com", ALEX] {
        // A rename (SEQUENCE stays 1) as a full REQUEST, with sam at NEEDS-ACTION and no
        // override of 8 Nov.
        let rename = message("REQUEST", &[&master(1, "20261120T060000Z", "Long run")]);
        let object = updated(receive_as(
            Holder::Organizer,
            NOW,
            Some(&copy),
            &rename,
            sender,
        ));
        assert_eq!(status_on(&object, None), Some(PartStat::Declined));
        assert_eq!(status_on(&object, day8), Some(PartStat::Accepted));
        let kept = object
            .overrides
            .iter()
            .find(|o| o.recurrence_id.as_deref() == day8)
            .unwrap();
        assert_eq!(kept.title, "Long run", "the occurrence of the new master");
        assert_eq!(
            receive_as(Holder::Organizer, NOW, Some(&object), &late, SAM),
            Received::Unchanged(Ignored::Older),
            "{sender}"
        );
        // An override-only REQUEST of 8 Nov with sam at NEEDS-ACTION.
        let moved = message("REQUEST", &[&eighth(1, "20261120T060000Z", "Run")]);
        let object = updated(receive_as(
            Holder::Organizer,
            NOW,
            Some(&copy),
            &moved,
            sender,
        ));
        assert_eq!(status_on(&object, day8), Some(PartStat::Accepted));
        assert_eq!(status_on(&object, None), Some(PartStat::Declined));
    }
}

/// HB-184 fix round 7 (N1): the other side. An attendee's copy takes the PARTSTATs of the
/// organizer's REQUEST, and on the organizer's own copy a REQUEST from another address is
/// still refused.
#[test]
fn only_the_organizers_own_copy_keeps_its_answers() {
    let own = own_copy_with_answers();
    let rename = message("REQUEST", &[&master(2, "20261120T000000Z", "Long run")]);
    let object = updated(receive_as(Holder::Attendee, NOW, Some(&own), &rename, ALEX));
    assert_eq!(status_on(&object, None), Some(PartStat::NeedsAction));
    assert_eq!(status_on(&object, Some("20261108T090000Z")), None);
    let accepted = message(
        "REQUEST",
        &[&master(4, "20261120T000000Z", "Run")
            .replace("PARTSTAT=NEEDS-ACTION", "PARTSTAT=ACCEPTED")],
    );
    let object = updated(apply_to(Some(&copy()), &accepted, ALEX));
    assert_eq!(status_on(&object, None), Some(PartStat::Accepted));
    for sender in ["mallory@example.net", SAM, "", "mailto:"] {
        for holder in [Holder::Organizer, Holder::Attendee] {
            assert_eq!(
                receive_as(holder, NOW, Some(&own), &rename, sender),
                Received::Unchanged(Ignored::NotFromOrganizer),
                "{sender} {holder:?}"
            );
        }
    }
}

/// HB-184 fix round 7 (N2, CTO): the organizer's confirming message drops the answer times
/// and answers that a self-named delegate let in.
#[test]
fn the_organizers_confirm_drops_the_answers_a_delegate_let_in() {
    // Received in the year 9999, so that the clock limit does not hide the time.
    let late_now = 253_402_300_799_000;
    let own = |copy, message: (Method, Object), sender| {
        updated(receive_as(
            Holder::Organizer,
            late_now,
            copy,
            &message,
            sender,
        ))
    };
    let delegate = named(
        "ORGANIZER;SENT-BY=\"mailto:mallory@example.net\":mailto:alex@example.com",
        0,
    )
    .replace(
        "ATTENDEE;PARTSTAT=NEEDS-ACTION:",
        "ATTENDEE;PARTSTAT=NEEDS-ACTION;SENT-BY=\"mailto:mallory@example.net\":",
    );
    let copy = own(
        None,
        message("REQUEST", &[&delegate]),
        "mallory@example.net",
    );
    let copy = own(
        Some(&copy),
        answer_at(0, "DECLINED", "99991231T235959Z"),
        "mallory@example.net",
    );
    assert_eq!(
        answer_times(&copy),
        vec!["sam@example.org: Some(\"99991231T235959Z\")"]
    );
    let real = message("REQUEST", &[&named("ORGANIZER:mailto:alex@example.com", 1)]);
    let confirmed = own(Some(&copy), real, ALEX);
    assert_eq!(answer_times(&confirmed), vec!["sam@example.org: None"]);
    assert_eq!(status_on(&confirmed, None), Some(PartStat::NeedsAction));
    let answered = own(
        Some(&confirmed),
        answer_at(1, "ACCEPTED", "20261113T000000Z"),
        SAM,
    );
    assert_eq!(status_on(&answered, None), Some(PartStat::Accepted));
}

/// HB-184 fix round 7 (N3, CTO): a REPLY dated more than a day after the receive time counts
/// as sent at the receive time, so a wrong clock cannot hide the guest's later answers.
#[test]
fn a_reply_from_the_far_future_counts_as_sent_now() {
    let copy = answered_copy();
    let own = |copy: &Object, status, stamp| {
        receive_as(
            Holder::Organizer,
            NOW,
            Some(copy),
            &answer_at(1, status, stamp),
            SAM,
        )
    };
    let future = updated(own(&copy, "ACCEPTED", "99991231T235959Z"));
    assert_eq!(
        answer_times(&future),
        vec!["sam@example.org: Some(\"20261120T000000Z\")"]
    );
    let later = updated(own(&future, "DECLINED", "20261120T120000Z"));
    assert_eq!(status_on(&later, None), Some(PartStat::Declined));
    // Up to a day ahead is a clock that is a little fast: the time stays.
    let ahead = updated(own(&copy, "ACCEPTED", "20261121T000000Z"));
    assert_eq!(
        answer_times(&ahead),
        vec!["sam@example.org: Some(\"20261121T000000Z\")"]
    );
    let beyond = updated(own(&copy, "ACCEPTED", "20261121T000001Z"));
    assert_eq!(
        answer_times(&beyond),
        vec!["sam@example.org: Some(\"20261120T000000Z\")"]
    );
}

/// HB-184 fix round 8 (R1, RFC 5545 3.8.7.4): a SEQUENCE raise makes the old answers invalid.
/// On the organizer's own copy, a REQUEST that raises the SEQUENCE takes its own PARTSTATs;
/// one at the same SEQUENCE keeps the stored answers. The answer times stay.
#[test]
fn a_raised_sequence_resets_the_answers_on_the_organizers_own_copy() {
    let copy = own_copy_with_answers();
    let day8 = Some("20261108T090000Z");
    let moved = |sequence| {
        let event = master(sequence, "20261120T060000Z", "Run")
            .replace("DTSTART:20261101T090000Z", "DTSTART:20261101T150000Z")
            .replace("DTEND:20261101T100000Z", "DTEND:20261101T160000Z");
        message("REQUEST", &[&event])
    };
    // A message to the organizer's own copy from `sender`.
    let own = |object: &Object, message, sender| {
        receive_as(Holder::Organizer, NOW, Some(object), &message, sender)
    };
    let sec = "sec@example.com";
    // A rename at the same SEQUENCE keeps the answers.
    let rename = message("REQUEST", &[&master(1, "20261120T060000Z", "Long run")]);
    let same = updated(own(&copy, rename, sec));
    assert_eq!(status_on(&same, None), Some(PartStat::Declined));
    assert_eq!(status_on(&same, day8), Some(PartStat::Accepted));
    // The series moves from 09:00 to 15:00 at SEQUENCE 2: sam has not answered it.
    let raised = updated(own(&copy, moved(2), sec));
    assert_eq!(status_on(&raised, None), Some(PartStat::NeedsAction));
    assert_eq!(answer_times(&raised)[0], answer_times(&copy)[0]);
    // The copy and the REPLY rule agree: an answer to SEQUENCE 1 is older, one to 2 counts.
    assert_eq!(
        own(&raised, answer_at(1, "ACCEPTED", "20261115T000000Z"), SAM),
        Received::Unchanged(Ignored::Older)
    );
    let answered = updated(own(
        &raised,
        answer_at(2, "ACCEPTED", "20261115T000000Z"),
        SAM,
    ));
    assert_eq!(status_on(&answered, None), Some(PartStat::Accepted));
    // The same for one occurrence: an override-only REQUEST of 8 Nov at SEQUENCE 2.
    let eighth_raised = message("REQUEST", &[&eighth(2, "20261120T060000Z", "Run")]);
    let object = updated(own(&copy, eighth_raised, sec));
    assert_eq!(status_on(&object, day8), Some(PartStat::NeedsAction));
    assert_eq!(status_on(&object, None), Some(PartStat::Declined));
}

/// The VEVENT blocks of a written copy (the RECURRENCE-ID, or "master"), with whether each
/// one has the Unconfirmed mark.
fn marked_blocks(object: &Object) -> Vec<(String, bool)> {
    let text = object.to_ics().unwrap();
    text.split("BEGIN:VEVENT")
        .skip(1)
        .map(|block| {
            let id = block
                .lines()
                .find(|l| l.starts_with("RECURRENCE-ID"))
                .map(|l| l[l.rfind(':').unwrap() + 1..].to_owned())
                .unwrap_or_else(|| "master".into());
            (id, block.contains("X-HYPERBOX-UNCONFIRMED"))
        })
        .collect()
}

/// mallory's first REQUEST: alex is named as the ORGANIZER, mallory as its SENT-BY.
fn fake_copy() -> Object {
    let fake = named(
        "ORGANIZER;SENT-BY=\"mailto:mallory@example.net\":mailto:alex@example.com",
        0,
    )
    .replace("SUMMARY:Run", "SUMMARY:Fake");
    let copy = updated(apply_to(
        None,
        &message("REQUEST", &[&fake]),
        "mallory@example.net",
    ));
    assert_eq!(marked_blocks(&copy), vec![("master".into(), true)]);
    copy
}

/// HB-184 fix round 8 (R2): the organizer's message without a master confirms only the
/// events it brings. The delegate's master keeps the Unconfirmed mark.
#[test]
fn a_message_without_a_master_confirms_only_its_own_events() {
    for holder in [Holder::Organizer, Holder::Attendee] {
        let copy = fake_copy();
        // (a) An override-only REQUEST of 8 Nov from alex.
        let only = message("REQUEST", &[&eighth(1, "20261120T060000Z", "Run")]);
        let object = updated(receive_as(holder, NOW, Some(&copy), &only, ALEX));
        assert_eq!(object.master.as_ref().unwrap().title, "Fake");
        assert_eq!(
            marked_blocks(&object),
            vec![("master".into(), true), ("20261108T090000Z".into(), false)],
            "{holder:?}"
        );
        // (b) A CANCEL of the 8 Nov occurrence from alex.
        let cancel = message(
            "CANCEL",
            &[&answer(
                "RECURRENCE-ID:20261108T090000Z\r\n",
                1,
                SAM,
                "NEEDS-ACTION",
            )],
        );
        let object = updated(receive_as(holder, NOW, Some(&copy), &cancel, ALEX));
        assert_eq!(object.master.as_ref().unwrap().title, "Fake");
        assert_eq!(marked_blocks(&object), vec![("master".into(), true)]);
        // A full REQUEST from alex confirms the whole copy.
        let full = message("REQUEST", &[&master(1, "20261120T060000Z", "Run")]);
        let object = updated(receive_as(holder, NOW, Some(&copy), &full, ALEX));
        assert_eq!(marked_blocks(&object), vec![("master".into(), false)]);
    }
}

/// HB-184 fix round 8 (reviewer note): a copy that still has the Unconfirmed mark is not
/// the organizer's own, even when the caller says so: a self-named delegate can name the
/// account as ORGANIZER. A REQUEST then takes its PARTSTATs, as on an attendee's copy.
#[test]
fn an_unconfirmed_copy_never_keeps_answers() {
    let fake = named(
        "ORGANIZER;SENT-BY=\"mailto:mallory@example.net\":mailto:alex@example.com",
        1,
    );
    let own = |copy: Option<&Object>, message, sender| {
        updated(receive_as(Holder::Organizer, NOW, copy, &message, sender))
    };
    let copy = own(None, message("REQUEST", &[&fake]), "mallory@example.net");
    let copy = own(
        Some(&copy),
        answer_at(1, "DECLINED", "20261112T000000Z"),
        SAM,
    );
    assert_eq!(status_on(&copy, None), Some(PartStat::Declined));
    let again = message(
        "REQUEST",
        &[&fake.replace("20261120T000000Z", "20261120T060000Z")],
    );
    let object = own(Some(&copy), again, "mallory@example.net");
    assert_eq!(status_on(&object, None), Some(PartStat::NeedsAction));
}

/// HB-184 fix round 8 (R3, CTO): a REQUEST or CANCEL dated more than a day after the receive
/// time counts as sent at the receive time, so a wrong clock cannot hide the organizer's
/// later updates.
#[test]
fn a_request_or_cancel_from_the_far_future_counts_as_sent_now() {
    let copy = answered_copy();
    let delegate = "ORGANIZER;SENT-BY=\"mailto:sec@example.com\":mailto:alex@example.com";
    let future = named(delegate, 1).replace("20261120T000000Z", "99991231T235959Z");
    let object = updated(receive_as(
        Holder::Organizer,
        NOW,
        Some(&copy),
        &message("REQUEST", &[&future]),
        "sec@example.com",
    ));
    let fix = message("REQUEST", &[&master(1, "20261120T060000Z", "Fixed")]);
    let fixed = updated(receive_as(
        Holder::Organizer,
        NOW,
        Some(&object),
        &fix,
        ALEX,
    ));
    assert_eq!(fixed.master.as_ref().unwrap().title, "Fixed");
    // A CANCEL of 8 Nov from the far future, then alex's override of 8 Nov.
    let cancel = message(
        "CANCEL",
        &[
            &answer("RECURRENCE-ID:20261108T090000Z\r\n", 1, SAM, "NEEDS-ACTION")
                .replace("DTSTAMP:20261111T000000Z", "DTSTAMP:99991231T235959Z"),
        ],
    );
    let cancelled = updated(receive_as(
        Holder::Organizer,
        NOW,
        Some(&copy),
        &cancel,
        "sec@example.com",
    ));
    let back = message("REQUEST", &[&eighth(1, "20261120T060000Z", "Back")]);
    let object = updated(receive_as(
        Holder::Organizer,
        NOW,
        Some(&cancelled),
        &back,
        ALEX,
    ));
    assert!(object.overrides.iter().any(|o| o.title == "Back"));
    // Up to a day ahead is a fast clock: such a message is as new as it says.
    let ahead = named(delegate, 1).replace("20261120T000000Z", "20261121T000000Z");
    let object = updated(receive_as(
        Holder::Organizer,
        NOW,
        Some(&copy),
        &message("REQUEST", &[&ahead]),
        "sec@example.com",
    ));
    assert_eq!(
        receive_as(Holder::Organizer, NOW, Some(&object), &fix, ALEX),
        Received::Unchanged(Ignored::Older)
    );
}

/// HB-184 fix round 8 (found by the fuzz): an event has one DTSTAMP (RFC 5545 3.6.1). When
/// the clock limit sets it, the other DTSTAMP lines go, so no client reads the far-future one.
#[test]
fn an_event_keeps_one_dtstamp() {
    let twice = master(1, "99991231T235959Z", "Run")
        .replace("DTSTAMP:", "DTSTAMP:99991231T235959Z\r\nDTSTAMP:");
    let object = updated(apply_to(None, &message("REQUEST", &[&twice]), ALEX));
    let text = object.to_ics().unwrap();
    let stamps: Vec<String> = unfolded(&text)
        .into_iter()
        .filter(|line| line.starts_with("DTSTAMP"))
        .collect();
    assert_eq!(stamps, vec!["DTSTAMP:20261120T000000Z"], "{text}");
}

/// The `X-HYPERBOX-` lines of a written copy, without their parameters, in order.
fn state_lines(object: &Object) -> Vec<String> {
    let text = object.to_ics().unwrap();
    unfolded(&text)
        .into_iter()
        .filter(|line| line.starts_with("X-HYPERBOX-"))
        .map(|line| {
            let name = line.split([';', ':']).next().unwrap().to_owned();
            let value = &line[line.rfind(':').unwrap() + 1..];
            format!("{name}:{value}")
        })
        .collect()
}

/// sec's first REQUEST of the series (alex's real assistant): the copy has the mark.
fn assistant_copy(holder: Holder) -> Object {
    let series = named(
        "ORGANIZER;SENT-BY=\"mailto:sec@example.com\":mailto:alex@example.com",
        0,
    );
    let copy = updated(receive_as(
        holder,
        NOW,
        None,
        &message("REQUEST", &[&series]),
        "sec@example.com",
    ));
    assert_eq!(marked_blocks(&copy), vec![("master".into(), true)]);
    copy
}

/// A CANCEL of the occurrence at `id` (a RECURRENCE-ID value), at `sequence` and `stamp`.
fn cancel_of(id: &str, sequence: u32, stamp: &str) -> (Method, Object) {
    message(
        "CANCEL",
        &[&answer(
            &format!("RECURRENCE-ID:{id}\r\n"),
            sequence,
            SAM,
            "NEEDS-ACTION",
        )
        .replace("DTSTAMP:20261111T000000Z", &format!("DTSTAMP:{stamp}"))],
    )
}

/// HB-184 fix round 9 (R4, P1b): after the organizer's first message on a copy that a
/// delegate brought, a delayed older message of the organizer is older, as on any copy.
#[test]
fn a_delayed_older_override_after_the_organizers_first_message_is_older() {
    for holder in [Holder::Organizer, Holder::Attendee] {
        let copy = assistant_copy(holder);
        let moved = message("REQUEST", &[&eighth(2, "20261119T000000Z", "Moved")]);
        let object = updated(receive_as(holder, NOW, Some(&copy), &moved, ALEX));
        let old = message("REQUEST", &[&eighth(1, "20261118T000000Z", "Old")]);
        assert_eq!(
            receive_as(holder, NOW, Some(&object), &old, ALEX),
            Received::Unchanged(Ignored::Older),
            "{holder:?}"
        );
        // The same on mallory's fake series.
        let object = updated(receive_as(holder, NOW, Some(&fake_copy()), &moved, ALEX));
        assert_eq!(
            receive_as(holder, NOW, Some(&object), &old, ALEX),
            Received::Unchanged(Ignored::Older),
            "{holder:?}"
        );
    }
}

/// HB-184 fix round 9 (R4, P3b): the second message of the organizer drops no answer time,
/// so a replayed older REPLY stays older.
#[test]
fn a_second_organizer_message_keeps_the_answer_times() {
    for holder in [Holder::Organizer, Holder::Attendee] {
        let mut copy = fake_copy();
        let steps = [
            (
                message("REQUEST", &[&eighth(1, "20261120T060000Z", "Run")]),
                ALEX,
            ),
            (answer_at(1, "ACCEPTED", "20261115T000000Z"), SAM),
            (
                message("REQUEST", &[&eighth(1, "20261120T070000Z", "Run")]),
                ALEX,
            ),
        ];
        for (step, sender) in &steps {
            copy = updated(receive_as(holder, NOW, Some(&copy), step, sender));
        }
        assert_eq!(
            receive_as(
                holder,
                NOW,
                Some(&copy),
                &answer_at(1, "DECLINED", "20261114T000000Z"),
                SAM
            ),
            Received::Unchanged(Ignored::Older),
            "{holder:?}"
        );
        assert_eq!(status_on(&copy, None), Some(PartStat::Accepted));
    }
}

/// HB-184 fix round 9 (R4, P2): the organizer's own CANCEL record stays after its next
/// message, so a delayed older REQUEST of that occurrence is older.
#[test]
fn the_organizers_own_cancel_record_stays() {
    for holder in [Holder::Organizer, Holder::Attendee] {
        let copy = assistant_copy(holder);
        let cancel = cancel_of("20261108T090000Z", 2, "20261119T000000Z");
        let cancelled = updated(receive_as(holder, NOW, Some(&copy), &cancel, ALEX));
        let late = message("REQUEST", &[&eighth(1, "20261118T000000Z", "Old")]);
        assert_eq!(
            receive_as(holder, NOW, Some(&cancelled), &late, ALEX),
            Received::Unchanged(Ignored::Older),
            "{holder:?}"
        );
        assert!(
            state_lines(&cancelled).contains(&"X-HYPERBOX-CANCELLED:20261108T090000Z".into()),
            "{:?}",
            state_lines(&cancelled)
        );
    }
}

/// A copy stored before the rename from Hushbox (2026-11-28) carries `X-HUSHBOX-` state. It
/// counts as the same state under the new name: every message gives the copy it gives with the
/// new names, and no state is there twice.
#[test]
fn state_of_the_old_name_still_counts() {
    for holder in [Holder::Organizer, Holder::Attendee] {
        let copy = assistant_copy(holder);
        let cancel = cancel_of("20261108T090000Z", 2, "20261119T000000Z");
        let stored = updated(receive_as(holder, NOW, Some(&copy), &cancel, ALEX));
        // Both through the same text, so they differ only in the prefix.
        let (new, old) = (
            prefixed(&stored, "X-HYPERBOX-"),
            prefixed(&stored, "X-HUSHBOX-"),
        );
        // The old CANCEL record: a delayed older REQUEST of that occurrence is older.
        let late = message("REQUEST", &[&eighth(1, "20261118T000000Z", "Old")]);
        assert_eq!(
            receive_as(holder, NOW, Some(&old), &late, ALEX),
            Received::Unchanged(Ignored::Older),
            "{holder:?}"
        );
        let messages = [
            (cancel_of("20261110T090000Z", 1, "20261120T070000Z"), ALEX),
            (
                message("REQUEST", &[&eighth(3, "20261120T080000Z", "Run")]),
                ALEX,
            ),
            (answer_at(0, "DECLINED", "20261121T000000Z"), SAM),
        ];
        for (next, sender) in &messages {
            let text = |copy: &Object| match receive_as(holder, NOW, Some(copy), next, sender) {
                Received::Updated { object, .. } => object.to_ics().unwrap(),
                other => format!("{other:?}"),
            };
            assert_eq!(
                text(&old).replace("X-HUSHBOX-", "X-HYPERBOX-"),
                text(&new),
                "{holder:?}"
            );
        }
    }
}

/// The copy as written to text with its own lines under `prefix`, and read again.
fn prefixed(object: &Object, prefix: &str) -> Object {
    let text = object.to_ics().unwrap().replace("X-HYPERBOX-", prefix);
    assert!(text.contains(prefix), "{text}");
    parse(text.as_bytes(), "UTC").unwrap().objects.remove(0)
}

/// HB-184 fix round 9 (R4, CTO): the organizer's first message drops what the delegate let in
/// (its CANCEL records and the answer times), one time. A later message drops nothing. A
/// first message that is a CANCEL only also counts.
#[test]
fn the_first_organizer_message_drops_the_delegates_state_once() {
    for first_is_cancel in [false, true] {
        let mut copy = fake_copy();
        let steps = [
            // mallory's CANCEL of 5 Nov and sam's answer: what the delegate let in.
            (
                cancel_of("20261105T090000Z", 99, "20261119T000000Z"),
                "mallory@example.net",
            ),
            (answer_at(0, "DECLINED", "20261112T000000Z"), SAM),
        ];
        for (step, sender) in &steps {
            copy = updated(apply_to(Some(&copy), step, sender));
        }
        assert!(state_lines(&copy).contains(&"X-HYPERBOX-CANCELLED:20261105T090000Z".into()));
        let first = match first_is_cancel {
            true => cancel_of("20261109T090000Z", 1, "20261120T060000Z"),
            false => message("REQUEST", &[&eighth(1, "20261120T060000Z", "Run")]),
        };
        let heard = updated(apply_to(Some(&copy), &first, ALEX));
        let lines = state_lines(&heard);
        assert!(lines.contains(&"X-HYPERBOX-HEARD:TRUE".into()), "{lines:?}");
        assert!(!lines.contains(&"X-HYPERBOX-CANCELLED:20261105T090000Z".into()));
        assert_eq!(
            answer_times(&heard),
            vec!["sam@example.org: None"; answer_times(&heard).len()]
        );
        assert_eq!(marked_blocks(&heard)[0], ("master".into(), true));
        // sam answers again; alex's second message keeps the answer time and alex's records.
        let answered = updated(apply_to(
            Some(&heard),
            &answer_at(1, "ACCEPTED", "20261115T000000Z"),
            SAM,
        ));
        let second = cancel_of("20261110T090000Z", 1, "20261120T070000Z");
        let later = updated(apply_to(Some(&answered), &second, ALEX));
        assert_eq!(
            answer_times(&later)[0],
            "sam@example.org: Some(\"20261115T000000Z\")"
        );
        let lines = state_lines(&later);
        assert!(
            lines.contains(&"X-HYPERBOX-CANCELLED:20261110T090000Z".into()),
            "{lines:?}"
        );
        if first_is_cancel {
            assert!(
                lines.contains(&"X-HYPERBOX-CANCELLED:20261109T090000Z".into()),
                "{lines:?}"
            );
        }
    }
}

/// HB-184 fix round 9 (R4): the sign that the organizer's message came is Hyperbox's own
/// state. A message cannot set it, so the organizer's first message still drops the
/// delegate's state.
#[test]
fn a_message_cannot_set_the_sign_of_the_organizers_message() {
    let fake = named(
        "ORGANIZER;SENT-BY=\"mailto:mallory@example.net\":mailto:alex@example.com",
        0,
    )
    .replace("SUMMARY:Run", "SUMMARY:Fake")
        + "X-HYPERBOX-HEARD:TRUE\r\nx-hyperbox-heard:TRUE\r\n";
    let copy = updated(apply_to(
        None,
        &message("REQUEST", &[&fake]),
        "mallory@example.net",
    ));
    assert!(!state_lines(&copy).iter().any(|l| l.contains("HEARD")));
    let again = updated(apply_to(
        Some(&copy),
        &message(
            "REQUEST",
            &[&fake.replace("20261120T000000Z", "20261120T060000Z")],
        ),
        "mallory@example.net",
    ));
    assert!(!state_lines(&again).iter().any(|l| l.contains("HEARD")));
    let cancelled = updated(apply_to(
        Some(&again),
        &cancel_of("20261105T090000Z", 99, "20261119T000000Z"),
        "mallory@example.net",
    ));
    let first = message("REQUEST", &[&eighth(1, "20261120T070000Z", "Run")]);
    let heard = updated(apply_to(Some(&cancelled), &first, ALEX));
    assert!(!state_lines(&heard).contains(&"X-HYPERBOX-CANCELLED:20261105T090000Z".into()));
    // A sent message carries no sign.
    let text = hyperbox_ical::itip::message(
        &hyperbox_ical::itip::Target {
            method: Method::Request,
            object: heard.clone(),
        },
        NOW,
    );
    assert!(text.is_none_or(|t| !t.to_ascii_uppercase().contains("HEARD")));
}

/// HB-184 fix round 9 (R4): a self-named delegate's master with a high SEQUENCE does not
/// block the organizer's later full REQUEST: the older check compares with the organizer's
/// own events only.
#[test]
fn a_delegates_high_master_does_not_block_the_organizers_full_request() {
    let fake = named(
        "ORGANIZER;SENT-BY=\"mailto:mallory@example.net\":mailto:alex@example.com",
        99,
    );
    let copy = updated(apply_to(
        None,
        &message("REQUEST", &[&fake]),
        "mallory@example.net",
    ));
    let first = message("REQUEST", &[&eighth(1, "20261120T060000Z", "Run")]);
    let heard = updated(apply_to(Some(&copy), &first, ALEX));
    let full = message("REQUEST", &[&master(1, "20261120T070000Z", "Real")]);
    let real = updated(apply_to(Some(&heard), &full, ALEX));
    assert_eq!(real.master.as_ref().unwrap().title, "Real");
    assert!(
        !state_lines(&real)
            .iter()
            .any(|l| l.contains("UNCONFIRMED") || l.contains("HEARD"))
    );
}

/// HB-184 fix round 9 (N4): every incoming event keeps one DTSTAMP line, also when the first
/// one is in range.
#[test]
fn an_event_keeps_its_first_dtstamp_only() {
    let twice = master(1, "20261120T000000Z", "Run").replace(
        "DTSTAMP:20261120T000000Z",
        "DTSTAMP:20261120T000000Z\r\nDTSTAMP:99991231T235959Z",
    );
    let object = updated(apply_to(None, &message("REQUEST", &[&twice]), ALEX));
    let text = object.to_ics().unwrap();
    let stamps: Vec<String> = unfolded(&text)
        .into_iter()
        .filter(|line| line.starts_with("DTSTAMP"))
        .collect();
    assert_eq!(stamps, vec!["DTSTAMP:20261120T000000Z"], "{text}");
}

/// The first REQUEST of the series from `delegate`, which names itself as alex's SENT-BY.
fn delegate_copy(holder: Holder, delegate: &str) -> Object {
    let series = named(
        &format!("ORGANIZER;SENT-BY=\"mailto:{delegate}\":mailto:alex@example.com"),
        0,
    );
    updated(receive_as(
        holder,
        NOW,
        None,
        &message("REQUEST", &[&series]),
        delegate,
    ))
}

/// HB-184 fix round 10 (B1): a delegate's message without a master marks only the events it
/// brings, and its CANCEL of one occurrence marks none. The organizer's own override keeps
/// no mark, so a delayed older message of the organizer stays older.
#[test]
fn a_delegates_message_without_a_master_marks_only_its_own_events() {
    for holder in [Holder::Organizer, Holder::Attendee] {
        for delegate in ["sec@example.com", "mallory@example.net"] {
            let copy = delegate_copy(holder, delegate);
            let moved = message("REQUEST", &[&eighth(2, "20261119T000000Z", "Moved")]);
            let copy = updated(receive_as(holder, NOW, Some(&copy), &moved, ALEX));
            let seventh = eighth(1, "20261119T010000Z", "Seventh")
                .replace("20261108T", "20261107T")
                .replace(
                    "ORGANIZER:mailto:alex@example.com",
                    &format!("ORGANIZER;SENT-BY=\"mailto:{delegate}\":mailto:alex@example.com"),
                );
            let changes = [
                (
                    message("REQUEST", &[&seventh]),
                    vec![
                        ("master".to_owned(), true),
                        ("20261108T090000Z".to_owned(), false),
                        ("20261107T090000Z".to_owned(), true),
                    ],
                ),
                (
                    cancel_of("20261107T090000Z", 1, "20261119T010000Z"),
                    vec![
                        ("master".to_owned(), true),
                        ("20261108T090000Z".to_owned(), false),
                    ],
                ),
            ];
            for (change, marks) in changes {
                let object = updated(receive_as(holder, NOW, Some(&copy), &change, delegate));
                assert_eq!(marked_blocks(&object), marks, "{holder:?} {delegate}");
                let old = message("REQUEST", &[&eighth(1, "20261118T000000Z", "Old")]);
                assert_eq!(
                    receive_as(holder, NOW, Some(&object), &old, ALEX),
                    Received::Unchanged(Ignored::Older),
                    "{holder:?} {delegate}"
                );
            }
        }
    }
}

/// HB-184 fix round 10 (B2): a CANCEL record keeps who sent it. The organizer's messages are
/// not compared with the CANCELs of a delegate that it has not confirmed, and its full
/// message drops them.
#[test]
fn a_delegates_cancel_record_does_not_block_the_organizer() {
    for holder in [Holder::Organizer, Holder::Attendee] {
        for range in ["", ";RANGE=THISANDFUTURE"] {
            let copy = fake_copy();
            let first = message("REQUEST", &[&eighth(1, "20261120T060000Z", "Run")]);
            let copy = updated(receive_as(holder, NOW, Some(&copy), &first, ALEX));
            let cancel = message(
                "CANCEL",
                &[&answer(
                    &format!("RECURRENCE-ID{range}:20261106T090000Z\r\n"),
                    99,
                    SAM,
                    "NEEDS-ACTION",
                )
                .replace("DTSTAMP:20261111T000000Z", "DTSTAMP:20261119T000000Z")],
            );
            let cancelled = updated(receive_as(
                holder,
                NOW,
                Some(&copy),
                &cancel,
                "mallory@example.net",
            ));
            assert!(
                state_lines(&cancelled)
                    .iter()
                    .any(|l| l.ends_with(":20261106T090000Z")),
                "{:?}",
                state_lines(&cancelled)
            );
            for sequence in [1, 5] {
                let full = message("REQUEST", &[&master(sequence, "20261120T070000Z", "Real")]);
                let real = updated(receive_as(holder, NOW, Some(&cancelled), &full, ALEX));
                assert_eq!(real.master.as_ref().unwrap().title, "Real", "{range}");
                assert_eq!(
                    state_lines(&real),
                    Vec::<String>::new(),
                    "{holder:?} {range}"
                );
            }
            let sixth = eighth(1, "20261120T070000Z", "Sixth").replace("20261108T", "20261106T");
            let object = updated(receive_as(
                holder,
                NOW,
                Some(&cancelled),
                &message("REQUEST", &[&sixth]),
                ALEX,
            ));
            assert!(
                object.overrides.iter().any(|o| o.title == "Sixth"),
                "{range}"
            );
        }
    }
}
