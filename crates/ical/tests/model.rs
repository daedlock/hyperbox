//! A model test of `itip::receive` (HB-184 fix round 10, CTO): every sequence of messages
//! from a small alphabet, up to a length, for both holders, with these invariants after each
//! step:
//!
//! - I1: a message from someone who is neither the organizer nor the stored delegate never
//!   changes the copy.
//! - I2: an unconfirmed delegate's messages never make a later message of the organizer
//!   older than the organizer's own messages make it: each organizer message that the copy
//!   refuses as `Older` is also `Older` on a copy that took only the organizer's messages
//!   (and those of a delegate on a confirmed copy, which act for the organizer).
//! - I3: the other way: each organizer message that the organizer-only copy refuses as
//!   `Older` is `Older` on the copy too. Known gap (HB-211): an unconfirmed delegate can
//!   still replace or remove the organizer's own events and CANCEL records; such sequences
//!   are counted, not checked.
//! - I4: no stored answer time is more than a day after the receive time.
//! - I5: nothing panics.
//!
//! The length-4 run is part of the normal test run. The length-5 run takes longer; run it
//! with `cargo test -p hyperbox-ical --release --test model -- --ignored`.

use hyperbox_ical::Object;
use hyperbox_ical::itip::{Holder, Ignored, Method, Receipt, Received, read, receive};
use std::collections::BTreeMap;
use std::sync::Mutex;

/// 20 November 2026, 00:00 UTC.
const NOW: i64 = 1_795_132_800_000;
const ALEX: &str = "alex@example.com";
const SEC: &str = "sec@example.com";
const MALLORY: &str = "mallory@example.net";
const EVE: &str = "eve@example.net";
const SAM: &str = "sam@example.org";

struct Letter {
    name: &'static str,
    sender: &'static str,
    method: Method,
    object: Object,
}

fn letter(name: &'static str, sender: &'static str, method: &str, event: &str) -> Letter {
    let text = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nMETHOD:{method}\r\nBEGIN:VEVENT\r\n\
         UID:run@example.com\r\n{event}END:VEVENT\r\nEND:VCALENDAR\r\n"
    );
    let mut message = read(text.as_bytes(), "UTC").unwrap();
    Letter {
        name,
        sender,
        method: message.method,
        object: message.objects.remove(0),
    }
}

/// An ORGANIZER line for alex with `by` as its SENT-BY.
fn organizer(by: &str) -> String {
    format!("ORGANIZER;SENT-BY=\"mailto:{by}\":mailto:alex@example.com\r\n")
}

/// The master of a daily series at 09:00 UTC from 1 November, ten times.
fn master(sequence: u32, stamp: &str, organizer: &str, title: &str) -> String {
    format!(
        "DTSTAMP:{stamp}\r\nDTSTART:20261101T090000Z\r\nDTEND:20261101T100000Z\r\n\
         RRULE:FREQ=DAILY;COUNT=10\r\nSEQUENCE:{sequence}\r\nSUMMARY:{title}\r\n{organizer}\
         ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:sam@example.org\r\n"
    )
}

/// An override of the occurrence of `day` November, moved to 15:00.
fn one(day: u32, sequence: u32, stamp: &str, organizer: &str, title: &str) -> String {
    format!(
        "DTSTAMP:{stamp}\r\nRECURRENCE-ID:202611{day:02}T090000Z\r\n\
         DTSTART:202611{day:02}T150000Z\r\nDTEND:202611{day:02}T160000Z\r\n\
         SEQUENCE:{sequence}\r\nSUMMARY:{title}\r\n{organizer}\
         ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:sam@example.org\r\n"
    )
}

/// The alphabet: alex (with sec as its SENT-BY), sec, mallory (a self-named delegate), eve
/// (a stranger) and sam's answer from a client with a wrong clock.
fn alphabet() -> Vec<Letter> {
    let by_sec = organizer(SEC);
    let by_mallory = organizer(MALLORY);
    let plain = "ORGANIZER:mailto:alex@example.com\r\n";
    vec![
        letter(
            "A1",
            ALEX,
            "REQUEST",
            &master(1, "20261115T010000Z", &by_sec, "Alex 1"),
        ),
        letter(
            "A2",
            ALEX,
            "REQUEST",
            &master(2, "20261116T010000Z", &by_sec, "Alex 2"),
        ),
        letter(
            "O1",
            ALEX,
            "REQUEST",
            &one(8, 1, "20261115T020000Z", &by_sec, "Alex 8/1"),
        ),
        letter(
            "O2",
            ALEX,
            "REQUEST",
            &one(8, 2, "20261116T020000Z", &by_sec, "Alex 8/2"),
        ),
        // A delayed older message of alex.
        letter(
            "D",
            ALEX,
            "REQUEST",
            &one(8, 0, "20261114T000000Z", &by_sec, "Alex old"),
        ),
        letter(
            "S1",
            SEC,
            "REQUEST",
            &master(0, "20261114T030000Z", &by_sec, "Sec"),
        ),
        letter(
            "S2",
            SEC,
            "REQUEST",
            &one(7, 1, "20261115T030000Z", &by_sec, "Sec 7"),
        ),
        letter(
            "M1",
            MALLORY,
            "REQUEST",
            &master(99, "20261117T000000Z", &by_mallory, "Fake"),
        ),
        letter(
            "M2",
            MALLORY,
            "CANCEL",
            &one(8, 99, "20261117T010000Z", &by_mallory, "Fake"),
        ),
        letter(
            "X",
            EVE,
            "REQUEST",
            &master(100, "20261117T020000Z", plain, "Eve"),
        ),
        letter(
            "R",
            SAM,
            "REPLY",
            &format!(
                "DTSTAMP:99991231T235959Z\r\nDTSTART:20261101T090000Z\r\nSEQUENCE:100\r\n\
                 {plain}ATTENDEE;PARTSTAT=ACCEPTED:mailto:sam@example.org\r\n"
            ),
        ),
    ]
}

fn apply(state: Option<&Object>, letter: &Letter, holder: Holder) -> (Received, Option<Object>) {
    let receipt = Receipt {
        holder,
        now_ms: NOW,
    };
    let received = receive(state, letter.method, &letter.object, letter.sender, receipt);
    let next = match &received {
        Received::Updated { object, .. } => Some((**object).clone()),
        Received::Removed => None,
        Received::Unchanged(_) => state.cloned(),
    };
    (received, next)
}

fn text(state: Option<&Object>) -> String {
    state.and_then(Object::to_ics).unwrap_or_default()
}

fn unconfirmed(state: Option<&Object>) -> bool {
    text(state).contains("X-HYPERBOX-UNCONFIRMED")
}

/// The SENT-BY of the stored organizer (the first ORGANIZER line: the master's, if any).
fn delegate_of(state: Option<&Object>) -> Option<String> {
    let text = text(state).replace("\r\n ", "");
    let line = text.split("\r\n").find(|l| l.starts_with("ORGANIZER"))?;
    let (_, rest) = line.split_once("SENT-BY=\"mailto:")?;
    Some(rest.split('"').next()?.to_owned())
}

/// The pieces of a copy: each event without Hyperbox's lines (with whether it has the
/// Unconfirmed mark), and each CANCEL record (with whether a delegate sent it).
fn pieces(state: Option<&Object>) -> Vec<(String, bool)> {
    let text = text(state).replace("\r\n ", "");
    let mut pieces = Vec::new();
    for block in text.split("BEGIN:VEVENT").skip(1) {
        let block = block.split("END:VEVENT").next().unwrap_or_default();
        let lines: Vec<&str> = block.split("\r\n").collect();
        let records = lines
            .iter()
            .filter(|l| l.starts_with("X-HYPERBOX-CANCELLED") || l.starts_with("X-HYPERBOX-ENDED"));
        pieces.extend(
            records.map(|l| (l.replace(";FROM=DELEGATE", ""), l.contains("FROM=DELEGATE"))),
        );
        let event: Vec<&str> = lines
            .iter()
            .copied()
            .filter(|l| !l.starts_with("X-HYPERBOX-"))
            .collect();
        pieces.push((event.join("\r\n"), block.contains("X-HYPERBOX-UNCONFIRMED")));
    }
    pieces
}

/// Whether a message replaced or removed a piece of the organizer (HB-211): an event or a
/// record without the delegate's sign whose text is no longer in the copy. A mark alone is
/// not a loss.
fn organizer_piece_lost(before: Option<&Object>, after: Option<&Object>) -> bool {
    let after: Vec<String> = pieces(after).into_iter().map(|(text, _)| text).collect();
    pieces(before)
        .into_iter()
        .any(|(text, delegates)| !delegates && !after.contains(&text))
}

/// Every `X-CALENDARSERVER-DTSTAMP` value is at most a day after the receive time.
fn answer_times_by_now(state: Option<&Object>) -> bool {
    let text = text(state).replace("\r\n ", "");
    text.split("X-CALENDARSERVER-DTSTAMP=")
        .skip(1)
        .all(|rest| rest.get(..16).is_some_and(|t| t <= "20261121T000000Z"))
}

#[derive(Default)]
struct Report {
    /// Violations per invariant: the count and the first sequence.
    violations: BTreeMap<&'static str, (usize, String)>,
    /// I3 checks not made after an unconfirmed delegate changed the organizer's pieces.
    gaps: usize,
    steps: usize,
}

impl Report {
    fn violation(&mut self, invariant: &'static str, path: &[&str], detail: &str) {
        let entry = self.violations.entry(invariant).or_default();
        if entry.0 == 0 {
            entry.1 = format!("{} {detail}", path.join(" "));
        }
        entry.0 += 1;
    }

    fn add(&mut self, other: Report) {
        for (invariant, (count, first)) in other.violations {
            let entry = self.violations.entry(invariant).or_default();
            if entry.0 == 0 {
                entry.1 = first;
            }
            entry.0 += count;
        }
        self.gaps += other.gaps;
        self.steps += other.steps;
    }
}

struct Walk<'a> {
    letters: &'a [Letter],
    holder: Holder,
    depth: usize,
    report: Report,
}

impl Walk<'_> {
    /// One step: `letter` on the copy (`real`) and on the organizer-only copy (`model`).
    fn step(
        &mut self,
        path: &mut Vec<&'static str>,
        real: Option<&Object>,
        model: Option<&Object>,
        gap: bool,
        index: usize,
    ) {
        let letter = &self.letters[index];
        path.push(letter.name);
        self.report.steps += 1;
        let (received, next) = apply(real, letter, self.holder);
        // I1: a stranger, or a delegate that the copy does not name, changes nothing.
        let named = delegate_of(real).is_some_and(|d| d == letter.sender);
        let stranger = letter.sender == EVE
            || (real.is_some() && [SEC, MALLORY].contains(&letter.sender) && !named);
        if stranger && !matches!(received, Received::Unchanged(_)) {
            self.report.violation("I1", path, &format!("{received:?}"));
        }
        // An unconfirmed delegate's message: not in the organizer-only copy.
        let delegate = [SEC, MALLORY].contains(&letter.sender);
        let unconfirmed_delegate = delegate && (real.is_none() || unconfirmed(real));
        let model_next = match unconfirmed_delegate {
            true => model.cloned(),
            false => apply(model, letter, self.holder).1,
        };
        let changed = !matches!(received, Received::Unchanged(_));
        let gap =
            gap || (unconfirmed_delegate && changed && organizer_piece_lost(real, next.as_ref()));
        // I4: answer times.
        if !answer_times_by_now(next.as_ref()) {
            self.report.violation("I4", path, &text(next.as_ref()));
        }
        // I2 and I3: each organizer message is older on the copy exactly when it is older on
        // the organizer-only copy.
        for probe in self.letters.iter().filter(|l| l.sender == ALEX) {
            let older = |state: Option<&Object>| {
                apply(state, probe, self.holder).0 == Received::Unchanged(Ignored::Older)
            };
            let (on_copy, on_model) = (older(next.as_ref()), older(model_next.as_ref()));
            if on_copy && !on_model {
                self.report.violation("I2", path, probe.name);
            }
            if on_model && !on_copy {
                match gap {
                    true => self.report.gaps += 1,
                    false => self.report.violation("I3", path, probe.name),
                }
            }
        }
        if path.len() < self.depth {
            for next_index in 0..self.letters.len() {
                self.step(path, next.as_ref(), model_next.as_ref(), gap, next_index);
            }
        }
        path.pop();
    }
}

/// Runs every sequence up to `depth` letters, for both holders, one thread per first letter
/// and holder.
fn run(depth: usize) -> Report {
    let letters = alphabet();
    let total = Mutex::new(Report::default());
    std::thread::scope(|scope| {
        for holder in [Holder::Organizer, Holder::Attendee] {
            for first in 0..letters.len() {
                let (letters, total) = (&letters, &total);
                scope.spawn(move || {
                    let mut walk = Walk {
                        letters,
                        holder,
                        depth,
                        report: Report::default(),
                    };
                    walk.step(&mut Vec::new(), None, None, false, first);
                    total.lock().unwrap().add(walk.report);
                });
            }
        }
    });
    total.into_inner().unwrap()
}

fn check(depth: usize) {
    let report = run(depth);
    eprintln!(
        "model, length {depth}: {} steps, {} I3 checks in known gaps (HB-211)",
        report.steps, report.gaps
    );
    assert!(
        report.violations.is_empty(),
        "violations (count, first sequence): {:#?}",
        report.violations
    );
}

#[test]
fn every_sequence_of_four_messages_keeps_the_invariants() {
    check(4);
}

/// The same for five messages (354,310 steps; about 8 s in a release build): run it on
/// demand, see the module doc.
#[test]
#[ignore]
fn every_sequence_of_five_messages_keeps_the_invariants() {
    check(5);
}
