//! SEQUENCE is an RFC 5545 INTEGER that is not negative: 0 to 2147483647. A message with a
//! value outside it is unreadable and refused; a raise past its end is refused. Never a
//! panic, never a wrap to 0.

use hyperbox_core::contract::Error;
use hyperbox_core::contract::calendar::{Change, EventEdit, Scope, When};
use hyperbox_ical::itip::{self, Holder, Ignored, Method, Receipt, Received, read, receive};
use hyperbox_ical::scope::{Action, ObjectEdit, apply};
use hyperbox_ical::{Object, parse};

const ALEX: &str = "alex@example.com";

/// A message to the copy of a guest, received on 20 November 2026.
const RECEIPT: Receipt = Receipt {
    holder: Holder::Attendee,
    now_ms: 1_795_132_800_000,
};

/// Daily at 09:00 UTC from 1 November, ten times, with this SEQUENCE line (or none).
fn series(sequence: &str) -> String {
    format!(
        "BEGIN:VEVENT\r\nUID:seq@example.com\r\nDTSTAMP:20261110T000000Z\r\n\
         DTSTART:20261101T090000Z\r\nDTEND:20261101T100000Z\r\nRRULE:FREQ=DAILY;COUNT=10\r\n\
         {sequence}SUMMARY:Run\r\nORGANIZER:mailto:alex@example.com\r\n\
         ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:kim@example.com\r\nEND:VEVENT\r\n"
    )
}

fn calendar(method: Option<&str>, body: &str) -> String {
    let method = method
        .map(|m| format!("METHOD:{m}\r\n"))
        .unwrap_or_default();
    format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{method}{body}END:VCALENDAR\r\n")
}

fn stored(sequence: &str) -> Object {
    let text = calendar(None, &series(&format!("SEQUENCE:{sequence}\r\n")));
    parse(text.as_bytes(), "UTC").unwrap().objects.remove(0)
}

fn message(method: &str, body: &str) -> (Method, Object) {
    let mut message = read(calendar(Some(method), body).as_bytes(), "UTC").unwrap();
    (message.method, message.objects.remove(0))
}

fn action(occurrence: Option<&str>, scope: Scope, change: Change) -> Action {
    Action {
        occurrence: occurrence.map(str::to_owned),
        scope,
        change,
        request: "split@example.com".into(),
        account: ALEX.into(),
    }
}

/// 5 November two hours later.
fn moved() -> Change {
    let start = 1_793_955_600_000 + 2 * 3_600_000; // 2026-11-05T11:00:00Z
    Change::Edit(EventEdit {
        title: None,
        when: Some(When::Timed {
            start,
            end: start + 3_600_000,
            timezone: "UTC".into(),
        }),
        guests: Vec::new(),
        removed_guests: Vec::new(),
        add_meet: false,
    })
}

fn actions() -> Vec<Action> {
    let fifth = Some("20261105T090000Z");
    vec![
        action(fifth, Scope::This, Change::Delete),
        action(fifth, Scope::This, moved()),
        action(fifth, Scope::Following, Change::Delete),
        action(fifth, Scope::All, moved()),
        action(None, Scope::All, Change::Delete),
    ]
}

#[test]
fn a_message_with_a_sequence_outside_the_range_is_refused() {
    let copy = stored("3");
    for value in [
        "4294967295",
        "2147483648",
        "99999999999999999999",
        "-1",
        "",
        "0x10",
    ] {
        let (method, incoming) = message("REQUEST", &series(&format!("SEQUENCE:{value}\r\n")));
        for copy in [None, Some(&copy)] {
            assert_eq!(
                receive(copy, method, &incoming, ALEX, RECEIPT),
                Received::Unchanged(Ignored::Sequence),
                "{value}"
            );
        }
    }
}

#[test]
fn the_last_sequence_is_taken_but_never_raised() {
    let (method, incoming) = message("REQUEST", &series("SEQUENCE:2147483647\r\n"));
    let Received::Updated { object: copy, .. } = receive(None, method, &incoming, ALEX, RECEIPT)
    else {
        panic!("the last SEQUENCE is a valid one");
    };
    // A CANCEL of this and the later occurrences needs a raise past it.
    let cancel = "BEGIN:VEVENT\r\nUID:seq@example.com\r\nDTSTAMP:20261111T000000Z\r\n\
        RECURRENCE-ID;RANGE=THISANDFUTURE:20261105T090000Z\r\nDTSTART:20261105T090000Z\r\n\
        SEQUENCE:2147483647\r\nORGANIZER:mailto:alex@example.com\r\nEND:VEVENT\r\n";
    let (method, incoming) = message("CANCEL", cancel);
    assert_eq!(
        receive(Some(&copy), method, &incoming, ALEX, RECEIPT),
        Received::Unchanged(Ignored::Sequence)
    );
    // The organizer's actions that raise it are refused: the app does not retry.
    for sequence in ["2147483647", "4294967295", "1793793600000"] {
        let object = stored(sequence);
        for action in actions() {
            match apply(&object, &action) {
                Err(Error::Rejected(_)) => {}
                other => panic!("{sequence} {action:?}: {other:?}"),
            }
        }
    }
}

#[test]
fn an_unreadable_sequence_is_written_once() {
    for value in ["-1", "", "0x10"] {
        let object = stored(value);
        for action in actions() {
            let outcome = apply(&object, &action).unwrap();
            let mut texts: Vec<String> = outcome
                .targets
                .iter()
                .map(|t| itip::message(t, 1_795_082_400_000).unwrap())
                .collect();
            for edit in &outcome.edits {
                if let ObjectEdit::Put(o) | ObjectEdit::Create(o) = edit {
                    texts.push(o.to_ics().unwrap());
                }
            }
            for text in texts {
                for event in text.split("BEGIN:VEVENT").skip(1) {
                    let lines = event.matches("\r\nSEQUENCE:").count();
                    assert!(lines <= 1, "{value} {action:?}:\n{text}");
                }
            }
        }
    }
}
