//! Walks of an organizer and two guests: every action of the organizer goes through
//! `scope::apply`, `itip::message`, `itip::read` and `itip::receive` to each guest, and each
//! answer of a guest back to the organizer. After every step, each guest sees what the
//! organizer sees. The series carry overrides whose SEQUENCE is above the master's, as
//! providers write them (RFC 5545 3.8.7.4: each component has its own).

use chrono::DateTime;
use hyperbox_core::contract::calendar::{CalendarRange, Change, EventEdit, Rsvp, Scope, When};
use hyperbox_ical::itip::{self, Holder, Method, Receipt, Received};
use hyperbox_ical::scope::{Action, ObjectEdit, apply};
use hyperbox_ical::{Object, PartStat, expand, parse};
use std::collections::BTreeMap;

const ALEX: &str = "alex@example.com";
const SAM: &str = "sam@example.org";
const KIM: &str = "kim@example.net";

/// Daily at 09:00 UTC from 1 November, ten times; sam and kim are guests.
fn series(sequence: u32, overrides: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:walk@example.com\r\n\
         DTSTAMP:20200101T000000Z\r\nDTSTART:20261101T090000Z\r\nDTEND:20261101T100000Z\r\n\
         RRULE:FREQ=DAILY;COUNT=10\r\nSEQUENCE:{sequence}\r\nSUMMARY:Run\r\n{GUESTS}\
         END:VEVENT\r\n{overrides}END:VCALENDAR\r\n"
    )
}

const GUESTS: &str = "ORGANIZER:mailto:alex@example.com\r\n\
    ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:sam@example.org\r\n\
    ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:kim@example.net\r\n";

/// An override of `day` at `hour` with this SEQUENCE; `range` adds RANGE=THISANDFUTURE.
fn override_of(day: u32, hour: u32, sequence: u32, range: bool) -> String {
    let range = if range { ";RANGE=THISANDFUTURE" } else { "" };
    format!(
        "BEGIN:VEVENT\r\nUID:walk@example.com\r\nDTSTAMP:20200101T000000Z\r\n\
         RECURRENCE-ID{range}:202611{day:02}T090000Z\r\n\
         DTSTART:202611{day:02}T{hour:02}0000Z\r\nDTEND:202611{day:02}T{:02}0000Z\r\n\
         SEQUENCE:{sequence}\r\nSUMMARY:Run\r\n{GUESTS}END:VEVENT\r\n",
        hour + 1
    )
}

fn ms(utc: &str) -> i64 {
    DateTime::parse_from_rfc3339(utc)
        .unwrap()
        .timestamp_millis()
}

fn id(day: u32) -> String {
    format!("202611{day:02}T090000Z")
}

/// The object as a server stores it: written and read again.
fn stored(object: &Object) -> Object {
    let text = object.to_ics().unwrap();
    parse(text.as_bytes(), "UTC").unwrap().objects.remove(0)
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

fn move_to(day: u32, hour: u32) -> Change {
    Change::Edit(EventEdit {
        title: None,
        when: Some(When::Timed {
            start: ms(&format!("2026-11-{day:02}T{hour:02}:00:00Z")),
            end: ms(&format!("2026-11-{day:02}T{:02}:00:00Z", hour + 1)),
            timezone: "UTC".into(),
        }),
        guests: Vec::new(),
        removed_guests: Vec::new(),
        add_meet: false,
    })
}

/// Day of November, UTC hour and title of every occurrence of a calendar.
fn view(calendar: &BTreeMap<String, Object>) -> Vec<(i64, i64, String)> {
    let range = CalendarRange {
        start_ms: ms("2026-01-01T00:00:00Z"),
        end_ms: ms("2028-01-01T00:00:00Z"),
        start_date: "2026-01-01".into(),
        end_date: "2028-01-01".into(),
    };
    let mut all = Vec::new();
    for object in calendar.values() {
        let object = stored(object);
        let master = object.master.as_ref().unwrap();
        for occurrence in expand(master, &object.overrides, &range).occurrences {
            let When::Timed { start, .. } = occurrence.when else {
                panic!("timed");
            };
            let event = occurrence
                .exception
                .map_or(master, |i| &object.overrides[i]);
            let day = (start - ms("2026-11-01T00:00:00Z")).div_euclid(86_400_000) + 1;
            all.push((day, start / 3_600_000 % 24, event.title.clone()));
        }
    }
    all.sort();
    all
}

struct Walk {
    organizer: BTreeMap<String, Object>,
    guests: Vec<(&'static str, BTreeMap<String, Object>)>,
    stamp: i64,
    step: usize,
}

impl Walk {
    fn new(text: &str) -> Self {
        let object = parse(text.as_bytes(), "UTC").unwrap().objects.remove(0);
        let calendar = BTreeMap::from([(object.uid.clone(), object)]);
        Self {
            organizer: calendar.clone(),
            guests: vec![(SAM, calendar.clone()), (KIM, calendar)],
            stamp: chrono::Utc::now().timestamp_millis(),
            step: 0,
        }
    }

    fn write(calendar: &mut BTreeMap<String, Object>, edits: &[ObjectEdit]) {
        for edit in edits {
            match edit {
                ObjectEdit::Put(o) | ObjectEdit::Create(o) => {
                    calendar.insert(o.uid.clone(), stored(o));
                }
                ObjectEdit::Delete { uid } => {
                    calendar.remove(uid);
                }
            }
        }
    }

    /// Applies one message text to a calendar, received at `now_ms`; every part must change
    /// it. The organizer's calendar gets the REPLYs of the guests, a guest's calendar the
    /// messages of alex.
    fn deliver(
        calendar: &mut BTreeMap<String, Object>,
        text: &str,
        sender: &str,
        now_ms: i64,
        what: &str,
    ) {
        let holder = match sender {
            ALEX => Holder::Attendee,
            _ => Holder::Organizer,
        };
        let message = itip::read(text.as_bytes(), "UTC").unwrap();
        for incoming in &message.objects {
            let copy = calendar.get(&incoming.uid);
            match itip::receive(
                copy,
                message.method,
                incoming,
                sender,
                Receipt { holder, now_ms },
            ) {
                Received::Updated { object, .. } => {
                    calendar.insert(incoming.uid.clone(), stored(&object));
                }
                Received::Removed => {
                    calendar.remove(&incoming.uid);
                }
                Received::Unchanged(why) => panic!("{what}: {sender} refused it: {why:?}\n{text}"),
            }
        }
    }

    fn next_stamp(&mut self) -> i64 {
        self.stamp += 1000;
        self.stamp
    }

    /// The organizer acts; each guest applies every message.
    fn act(&mut self, occurrence: Option<String>, scope: Scope, change: Change) {
        self.step += 1;
        let action = Action {
            occurrence,
            scope,
            change,
            request: format!("split-{}@example.com", self.step),
            account: ALEX.into(),
        };
        let what = format!("step {} {action:?}", self.step);
        let object = self.organizer.get("walk@example.com").unwrap().clone();
        let outcome = apply(&object, &action).unwrap();
        Self::write(&mut self.organizer, &outcome.edits);
        for target in &outcome.targets {
            assert_ne!(target.method, Method::Reply);
            let stamp = self.next_stamp();
            let text = itip::message(target, stamp).unwrap();
            for (_, calendar) in &mut self.guests {
                Self::deliver(calendar, &text, ALEX, stamp, &what);
            }
        }
        self.check(&what);
    }

    /// A guest answers; the organizer applies the REPLY.
    fn answer(&mut self, guest: &str, occurrence: Option<&str>, rsvp: Rsvp) {
        self.step += 1;
        let scope = if occurrence.is_some() {
            Scope::This
        } else {
            Scope::All
        };
        let action = Action {
            occurrence: occurrence.map(str::to_owned),
            scope,
            change: Change::Answer(rsvp),
            request: String::new(),
            account: guest.into(),
        };
        let what = format!("step {} {guest} {action:?}", self.step);
        let stamp = self.next_stamp();
        let calendar = &mut self.guests.iter_mut().find(|(g, _)| *g == guest).unwrap().1;
        let object = calendar.get("walk@example.com").unwrap().clone();
        let outcome = apply(&object, &action).unwrap();
        Self::write(calendar, &outcome.edits);
        let [target] = outcome.targets.as_slice() else {
            panic!("{what}: {:?}", outcome.targets);
        };
        let text = itip::message(target, stamp).unwrap();
        Self::deliver(&mut self.organizer, &text, guest, stamp, &what);
        self.check(&what);
    }

    /// A message from another organizer client, given as text, to every guest.
    fn foreign(&mut self, text: &str) {
        for (_, calendar) in &mut self.guests {
            Self::deliver(calendar, text, ALEX, self.stamp, "foreign message");
        }
    }

    /// Another client of the organizer changed its copy to `organizer` and sent `message` to
    /// every guest.
    fn other_client(&mut self, organizer: &str, message: &str) {
        let object = parse(organizer.as_bytes(), "UTC")
            .unwrap()
            .objects
            .remove(0);
        self.organizer.insert(object.uid.clone(), object);
        self.foreign(message);
        self.check("another client");
    }

    fn check(&self, what: &str) {
        let organizer = view(&self.organizer);
        for (guest, calendar) in &self.guests {
            assert_eq!(
                view(calendar),
                organizer,
                "{what}: {guest} sees another calendar"
            );
        }
    }

    fn guest(&self, guest: &str) -> Vec<(i64, i64, String)> {
        view(&self.guests.iter().find(|(g, _)| *g == guest).unwrap().1)
    }

    /// The organizer's record of a guest's answer for one occurrence.
    fn answer_of(&self, guest: &str, occurrence: &str) -> PartStat {
        let object = self.organizer.get("walk@example.com").unwrap();
        let event = object
            .overrides
            .iter()
            .find(|o| o.recurrence_id.as_deref() == Some(occurrence))
            .or(object.master.as_ref())
            .unwrap();
        let attendee = event.attendees.iter().find(|a| a.person.email == guest);
        attendee.unwrap().status
    }
}

fn at(days: std::ops::RangeInclusive<i64>, hour: i64) -> Vec<(i64, i64, String)> {
    days.map(|day| (day, hour, "Run".to_owned())).collect()
}

#[test]
fn a_following_split_after_overrides_above_the_master_reaches_guests() {
    // Hyperbox's own series: 8 November moved twice, so its override is above the master.
    for change in [Change::Delete, rename("Long")] {
        let mut walk = Walk::new(&series(0, ""));
        walk.act(Some(id(8)), Scope::This, move_to(8, 15));
        walk.act(Some(id(8)), Scope::This, move_to(8, 16));
        walk.act(Some(id(6)), Scope::Following, change);
    }
    // A provider's copy: the master at 4, the override of 8 November at 7.
    for change in [Change::Delete, rename("Long")] {
        let mut walk = Walk::new(&series(4, &override_of(8, 15, 7, false)));
        walk.act(Some(id(6)), Scope::Following, change);
    }
}

#[test]
fn an_all_move_after_this_deletes_reaches_guests() {
    let mut walk = Walk::new(&series(0, ""));
    walk.act(Some(id(9)), Scope::This, move_to(9, 18));
    walk.act(Some(id(2)), Scope::This, Change::Delete);
    walk.act(Some(id(3)), Scope::This, Change::Delete);
    walk.act(Some(id(1)), Scope::All, move_to(1, 8));
    walk.act(Some("20261101T080000Z".into()), Scope::All, move_to(1, 7));
    // A rename of the whole series of a provider's copy with an override above the master.
    let mut walk = Walk::new(&series(4, &override_of(8, 15, 7, false)));
    walk.act(None, Scope::All, rename("Long"));
}

#[test]
fn an_override_sent_after_a_delete_is_as_new_as_the_master() {
    // The carrier of a THISANDFUTURE shift, after a delete raised the master.
    let mut walk = Walk::new(&series(0, &override_of(3, 12, 0, true)));
    walk.act(Some(id(5)), Scope::This, Change::Delete);
    walk.act(Some(id(3)), Scope::This, rename("Tempo"));
    // An override that a REPLY made, after a delete raised the master.
    let mut walk = Walk::new(&series(0, ""));
    walk.answer(SAM, Some(&id(5)), Rsvp::Yes);
    walk.act(Some(id(6)), Scope::This, Change::Delete);
    walk.act(Some(id(5)), Scope::This, rename("Tempo"));
}

#[test]
fn two_guests_answer_one_occurrence_with_a_cancel_between() {
    let mut walk = Walk::new(&series(0, ""));
    walk.answer(SAM, Some(&id(5)), Rsvp::Yes);
    walk.act(Some(id(6)), Scope::This, Change::Delete);
    walk.answer(KIM, Some(&id(5)), Rsvp::No);
    assert_eq!(walk.answer_of(SAM, &id(5)), PartStat::Accepted);
    assert_eq!(walk.answer_of(KIM, &id(5)), PartStat::Declined);
}

#[test]
fn a_this_and_future_shift_stays_when_a_guest_answers_one_occurrence() {
    // The organizer applied sam's answer for 3 November only; kim did not answer.
    for change in [rename("Tempo"), move_to(3, 16), Change::Delete] {
        let mut walk = Walk::new(&series(0, &override_of(3, 12, 0, true)));
        walk.answer(SAM, Some(&id(3)), Rsvp::Yes);
        walk.act(Some(id(3)), Scope::This, change);
    }
    // A later occurrence that the shift moves.
    let mut walk = Walk::new(&series(0, &override_of(3, 12, 0, true)));
    walk.answer(SAM, Some(&id(3)), Rsvp::Yes);
    walk.act(Some(id(4)), Scope::This, rename("Tempo"));
    walk.act(Some(id(5)), Scope::This, Change::Delete);
}

/// A message of another organizer client about the ranged series.
fn foreign(method: &str, event: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Other//EN\r\nMETHOD:{method}\r\n\
         {event}END:VCALENDAR\r\n"
    )
    .replace("DTSTAMP:20200101T000000Z", "DTSTAMP:20261201T000000Z")
}

#[test]
fn a_guests_own_carrier_follows_another_organizer_client() {
    let ranged = series(0, &override_of(3, 12, 0, true));
    // A plain REQUEST or CANCEL of 4 November, where sam's answer put the shift.
    for method in ["REQUEST", "CANCEL"] {
        let mut walk = Walk::new(&ranged);
        walk.answer(SAM, Some(&id(3)), Rsvp::Yes);
        walk.foreign(&foreign(method, &override_of(4, 12, 1, false)));
        let sam = walk.guest(SAM);
        let later: Vec<_> = sam.iter().filter(|d| d.0 >= 5).cloned().collect();
        assert_eq!(later, at(5..=10, 12), "{method}");
    }
    // A new THISANDFUTURE time from 3 November: sam's carrier of the old one is gone.
    let mut walk = Walk::new(&ranged);
    walk.answer(SAM, Some(&id(3)), Rsvp::Yes);
    walk.foreign(&foreign("REQUEST", &override_of(3, 14, 1, true)));
    let mut expected = at(1..=2, 9);
    expected.extend(at(3..=10, 14));
    assert_eq!(walk.guest(SAM), expected);
    assert_eq!(walk.guest(KIM), expected);
}

/// HB-184 fix round 6b (CTO): another organizer client ends the series at 6 November with a
/// CANCEL whose override (5) is above its master (3). The organizer's next full REQUEST from
/// Hyperbox has a master (4) below that override: every guest takes it.
#[test]
fn a_full_request_after_a_range_cancel_above_its_master_reaches_guests() {
    let mut walk = Walk::new(&series(2, &override_of(6, 12, 4, true)));
    let ended = series(3, "").replace("COUNT=10", "COUNT=5");
    walk.other_client(&ended, &foreign("CANCEL", &override_of(6, 12, 5, true)));
    walk.act(None, Scope::All, rename("Long"));
    walk.act(Some(id(3)), Scope::This, Change::Delete);
    walk.answer(SAM, None, Rsvp::Yes);
    walk.answer(KIM, Some(&id(4)), Rsvp::No);
    assert_eq!(walk.answer_of(SAM, &id(1)), PartStat::Accepted);
    assert_eq!(walk.answer_of(KIM, &id(4)), PartStat::Declined);
}

/// Guests whose master a CANCEL did not raise still answer at the organizer's SEQUENCE.
#[test]
fn guests_answer_the_series_and_an_occurrence_after_a_delete() {
    let mut walk = Walk::new(&series(0, ""));
    walk.act(Some(id(6)), Scope::This, Change::Delete);
    walk.answer(SAM, None, Rsvp::Yes);
    walk.answer(KIM, Some(&id(7)), Rsvp::No);
    assert_eq!(walk.answer_of(SAM, &id(1)), PartStat::Accepted);
    assert_eq!(walk.answer_of(KIM, &id(7)), PartStat::Declined);
}
