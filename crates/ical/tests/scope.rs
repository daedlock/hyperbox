//! Scope edits on whole objects (ADR 0016 D6). The `Following` split cases are the ones of
//! `crates/gmail/tests/calendar_actions.rs`
//! (`removing_following_uses_original_position_and_replays_without_touching_prior_dates`),
//! which `series.rs` served for Google before the conflict choices (contract v16c).

use chrono::DateTime;
use hyperbox_core::contract::Error;
use hyperbox_core::contract::calendar::{CalendarRange, Change, EventEdit, Rsvp, Scope, When};
use hyperbox_ical::scope::{Action, ObjectEdit, Outcome, apply};
use hyperbox_ical::{Object, Occurrence, PartStat, expand, parse};

fn object(events: &str) -> Object {
    let text = format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{events}END:VCALENDAR\r\n");
    let mut parsed = parse(text.as_bytes(), "UTC").unwrap();
    assert_eq!(parsed.skipped, 0);
    parsed.objects.remove(0)
}

fn fixture(name: &str, title: &str) -> Object {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    let parsed = parse(&std::fs::read(path).unwrap(), "UTC").unwrap();
    parsed
        .objects
        .into_iter()
        .find(|o| o.master.as_ref().is_some_and(|m| m.title == title))
        .unwrap()
}

fn action(occurrence: Option<&str>, scope: Scope, change: Change) -> Action {
    Action {
        occurrence: occurrence.map(str::to_owned),
        scope,
        change,
        request: "split-1@example.com".into(),
        account: "sam@example.org".into(),
    }
}

fn edit(title: Option<&str>, when: Option<When>) -> Change {
    Change::Edit(EventEdit {
        title: title.map(str::to_owned),
        when,
        guests: Vec::new(),
        removed_guests: Vec::new(),
        add_meet: false,
    })
}

fn ms(utc: &str) -> i64 {
    DateTime::parse_from_rfc3339(utc)
        .unwrap()
        .timestamp_millis()
}

fn year() -> CalendarRange {
    CalendarRange {
        start_ms: ms("2026-01-01T00:00:00Z"),
        end_ms: ms("2028-01-01T00:00:00Z"),
        start_date: "2026-01-01".into(),
        end_date: "2028-01-01".into(),
    }
}

/// The object as a server stores it: written and read again.
fn stored(object: &Object) -> Object {
    let text = object.to_ics().unwrap();
    parse(text.as_bytes(), "UTC").unwrap().objects.remove(0)
}

fn shown(object: &Object) -> Vec<Occurrence> {
    let object = stored(object);
    let expansion = expand(object.master.as_ref().unwrap(), &object.overrides, &year());
    assert_eq!(expansion.refused, None);
    expansion.occurrences
}

fn put(outcome: Outcome) -> Object {
    match <[ObjectEdit; 1]>::try_from(outcome.edits) {
        Ok([ObjectEdit::Put(object)]) => object,
        other => panic!("one Put: {other:?}"),
    }
}

/// The Google test's date series: 12 days from 1 November, 3 November excluded, and the
/// occurrence of 7 November moved to 2 November.
const DAILY: &str = "BEGIN:VEVENT\r\nUID:daily@example.com\r\nDTSTART;VALUE=DATE:20261101\r\n\
    DTEND;VALUE=DATE:20261102\r\nRRULE:FREQ=DAILY;COUNT=12\r\nEXDATE;VALUE=DATE:20261103\r\n\
    SUMMARY:Stand-up\r\nSEQUENCE:1\r\nEND:VEVENT\r\n\
    BEGIN:VEVENT\r\nUID:daily@example.com\r\nRECURRENCE-ID;VALUE=DATE:20261107\r\n\
    DTSTART;VALUE=DATE:20261102\r\nDTEND;VALUE=DATE:20261103\r\nSUMMARY:Stand-up\r\n\
    SEQUENCE:1\r\nEND:VEVENT\r\n";

#[test]
fn deleting_following_uses_the_original_position_of_a_moved_occurrence() {
    let series = object(DAILY);
    let old = put(apply(
        &series,
        &action(Some("20261107"), Scope::Following, Change::Delete),
    )
    .unwrap());
    let master = old.master.as_ref().unwrap();
    let recurrence = master.recurrence.as_ref().unwrap();
    assert_eq!(recurrence.rrule, ["FREQ=DAILY;UNTIL=20261106"]);
    assert_eq!(recurrence.exdate, ["20261103"]);
    assert_eq!(master.sequence, 2);
    // The override moved to 2 November was the 7 November occurrence: it goes too.
    assert!(old.overrides.is_empty());
    let dates: Vec<_> = shown(&old)
        .iter()
        .map(|o| o.recurrence_id.clone())
        .collect();
    assert_eq!(
        dates,
        ["20261101", "20261102", "20261104", "20261105", "20261106"]
    );
    // The dates before the cut keep their lines: only RRULE and SEQUENCE change, and the
    // edit stamps the master.
    let (before, after) = (series.to_ics().unwrap(), old.to_ics().unwrap());
    let changed: Vec<_> = after
        .split("\r\n")
        .filter(|l| !before.contains(l))
        .collect();
    assert_eq!(
        changed[..2],
        ["RRULE:FREQ=DAILY;UNTIL=20261106", "SEQUENCE:2"]
    );
    assert_eq!(changed.len(), 3);
    assert!(changed[2].starts_with("DTSTAMP:"), "{changed:?}");
}

#[test]
fn deleting_following_in_a_zone_ends_one_second_before_the_original_start() {
    // 8 November 2026 09:30 in New York is 14:30 UTC, after the change to winter time.
    let weekly = object(
        "BEGIN:VEVENT\r\nUID:weekly@example.com\r\n\
         DTSTART;TZID=America/New_York:20261001T093000\r\n\
         DTEND;TZID=America/New_York:20261001T100000\r\nRRULE:FREQ=WEEKLY;BYDAY=SU\r\n\
         END:VEVENT\r\n",
    );
    let old = put(apply(
        &weekly,
        &action(Some("20261108T143000Z"), Scope::Following, Change::Delete),
    )
    .unwrap());
    let master = old.master.as_ref().unwrap();
    assert_eq!(
        master.recurrence.as_ref().unwrap().rrule,
        ["FREQ=WEEKLY;UNTIL=20261108T142959Z;BYDAY=SU"]
    );
    let last = shown(&old).last().unwrap().recurrence_id.clone();
    assert_eq!(last, "20261101T143000Z");
}

#[test]
fn editing_following_splits_the_series_and_keeps_every_occurrence_where_it_was() {
    let series = object(DAILY);
    let before = shown(&series);
    let edits = apply(
        &series,
        &action(
            Some("20261107"),
            Scope::Following,
            edit(Some("Stand-up (new room)"), None),
        ),
    )
    .unwrap()
    .edits;
    let [ObjectEdit::Create(new), ObjectEdit::Put(old)] =
        <[ObjectEdit; 2]>::try_from(edits).unwrap_or_else(|e| panic!("{e:?}"))
    else {
        panic!("a Create, then a Put");
    };
    assert_eq!(
        old.master
            .as_ref()
            .unwrap()
            .recurrence
            .as_ref()
            .unwrap()
            .rrule,
        ["FREQ=DAILY;UNTIL=20261106"]
    );
    assert_eq!(new.uid, "split-1@example.com");
    let start = new.master.as_ref().unwrap();
    assert_eq!(start.uid, new.uid);
    assert_eq!(start.title, "Stand-up (new room)");
    // The new series starts at the cut's original position and counts what is left.
    assert_eq!(
        start.when,
        When::AllDay {
            start: "2026-11-07".into(),
            end: "2026-11-08".into()
        }
    );
    assert_eq!(
        start.recurrence.as_ref().unwrap().rrule,
        ["FREQ=DAILY;COUNT=6"]
    );
    assert!(start.recurrence.as_ref().unwrap().exdate.is_empty());
    // A new series starts at SEQUENCE 0, raised to its moved override's (1): a guest takes a
    // full REQUEST only when its master is not older than any event it has.
    assert_eq!(start.sequence, 1);
    // The moved override goes with it, keeps its RECURRENCE-ID and its date, and takes the
    // new title, which it shared with the master.
    assert_eq!(new.overrides.len(), 1);
    let moved = &new.overrides[0];
    assert_eq!(moved.uid, new.uid);
    assert_eq!(moved.recurrence_id.as_deref(), Some("20261107"));
    assert_eq!(moved.title, "Stand-up (new room)");
    // Together the two series show what the one series showed.
    let mut after = shown(&old);
    after.extend(shown(&new));
    let ids = |o: &[Occurrence]| {
        let mut ids: Vec<_> = o
            .iter()
            .map(|o| (o.recurrence_id.clone(), o.when.clone()))
            .collect();
        ids.sort_by(|a, b| a.0.cmp(&b.0));
        ids
    };
    assert_eq!(ids(&after), ids(&before));
    // A replay of the same request makes the same objects.
    let again = apply(
        &series,
        &action(
            Some("20261107"),
            Scope::Following,
            edit(Some("Stand-up (new room)"), None),
        ),
    )
    .unwrap()
    .edits;
    assert_eq!(again, vec![ObjectEdit::Create(new), ObjectEdit::Put(old)]);
}

#[test]
fn editing_following_at_the_first_occurrence_edits_the_whole_series() {
    let series = object(DAILY);
    let all = apply(
        &series,
        &action(Some("20261101"), Scope::Following, Change::Delete),
    )
    .unwrap()
    .edits;
    assert_eq!(
        all,
        [ObjectEdit::Delete {
            uid: "daily@example.com".into()
        }]
    );
    let renamed = put(apply(
        &series,
        &action(
            Some("20261101"),
            Scope::Following,
            edit(Some("Daily"), None),
        ),
    )
    .unwrap());
    assert_eq!(renamed.master.as_ref().unwrap().title, "Daily");
    assert_eq!(renamed.overrides[0].title, "Daily");
}

#[test]
fn this_writes_an_override_and_leaves_the_master_lines_alone() {
    let series = object(DAILY);
    let moved = When::AllDay {
        start: "2026-11-20".into(),
        end: "2026-11-21".into(),
    };
    let object = put(apply(
        &series,
        &action(
            Some("20261105"),
            Scope::This,
            edit(None, Some(moved.clone())),
        ),
    )
    .unwrap());
    // The master is unchanged; it only gets the DTSTAMP it lacked.
    let (master, was) = (
        object.master.as_ref().unwrap(),
        series.master.as_ref().unwrap(),
    );
    assert_eq!(
        (
            &master.when,
            &master.recurrence,
            master.sequence,
            &master.title
        ),
        (&was.when, &was.recurrence, was.sequence, &was.title)
    );
    let made = object
        .overrides
        .iter()
        .find(|o| o.recurrence_id.as_deref() == Some("20261105"))
        .unwrap();
    assert_eq!(made.when, moved);
    assert_eq!(made.recurrence, None);
    let shown = shown(&object);
    assert!(
        shown
            .iter()
            .any(|o| o.recurrence_id == "20261105" && o.when == moved)
    );
    // Deleting one occurrence adds an EXDATE and drops its override.
    let deleted = put(apply(
        &series,
        &action(Some("20261107"), Scope::This, Change::Remove),
    )
    .unwrap());
    let master = deleted.master.as_ref().unwrap();
    assert_eq!(
        master.recurrence.as_ref().unwrap().exdate,
        ["20261103", "20261107"]
    );
    assert!(deleted.overrides.is_empty());
    assert_eq!(master.sequence, 2);
}

#[test]
fn all_moves_the_series_with_its_exdates_until_and_override_ids() {
    // Google's Team sync: Mondays 09:30 in Berlin, 2 November excluded, 16 November moved to
    // Tuesday 11:00. The person moves 12 October to 10:00.
    let sync = fixture("google.ics", "Team sync");
    let object = put(apply(
        &sync,
        &action(
            Some("20261012T073000Z"),
            Scope::All,
            edit(
                None,
                Some(When::Timed {
                    start: ms("2026-10-12T08:00:00Z"),
                    end: ms("2026-10-12T08:15:00Z"),
                    timezone: "Europe/Berlin".into(),
                }),
            ),
        ),
    )
    .unwrap());
    let master = object.master.as_ref().unwrap();
    let recurrence = master.recurrence.as_ref().unwrap();
    assert_eq!(recurrence.exdate, ["20261102T090000Z"]);
    assert_eq!(
        recurrence.rrule,
        ["FREQ=WEEKLY;UNTIL=20261221T232959Z;BYDAY=MO;WKST=MO"]
    );
    assert_eq!(
        object.overrides[0].recurrence_id.as_deref(),
        Some("20261116T090000Z")
    );
    // The moved override keeps its time; every other Monday is at 10:00 in Berlin.
    let occurrences = shown(&object);
    assert_eq!(occurrences.len(), 11);
    for occurrence in &occurrences {
        let When::Timed { start, end, .. } = occurrence.when else {
            panic!("timed");
        };
        let local = DateTime::from_timestamp_millis(start)
            .unwrap()
            .with_timezone(&chrono::FixedOffset::east_opt(0).unwrap());
        match occurrence.exception {
            Some(_) => assert_eq!(start, ms("2026-11-17T10:00:00Z")),
            None => {
                let hour = (start - ms(&format!("{}T00:00:00Z", local.date_naive()))) / 60_000;
                // 08:00 UTC in summer time, 09:00 UTC in winter time: 10:00 in Berlin.
                assert!(hour == 8 * 60 || hour == 9 * 60, "{occurrence:?}");
                assert_eq!(end - start, 15 * 60_000);
            }
        }
    }
    // A move to Tuesday moves the weekday of the rule.
    let tuesday = put(apply(
        &sync,
        &action(
            Some("20261012T073000Z"),
            Scope::All,
            edit(
                None,
                Some(When::Timed {
                    start: ms("2026-10-13T07:30:00Z"),
                    end: ms("2026-10-13T07:45:00Z"),
                    timezone: "Europe/Berlin".into(),
                }),
            ),
        ),
    )
    .unwrap());
    let rule = &tuesday
        .master
        .as_ref()
        .unwrap()
        .recurrence
        .as_ref()
        .unwrap()
        .rrule[0];
    assert!(rule.contains("BYDAY=TU"), "{rule}");
    assert_eq!(shown(&tuesday).len(), 11);
}

#[test]
fn moves_that_a_rule_cannot_follow_are_refused() {
    // Fastmail's book club: the second Tuesday of each month.
    let club = fixture("fastmail.ics", "Book club");
    let next_day = When::Timed {
        start: ms("2026-09-08T00:00:00Z") + 86_400_000,
        end: ms("2026-09-08T01:00:00Z") + 86_400_000,
        timezone: "Australia/Melbourne".into(),
    };
    let refused = apply(&club, &action(None, Scope::All, edit(None, Some(next_day))));
    assert!(matches!(refused, Err(Error::Rejected(_))), "{refused:?}");
    // A timed series does not become a whole-day one.
    let whole_day = When::AllDay {
        start: "2026-09-08".into(),
        end: "2026-09-09".into(),
    };
    let refused = apply(
        &club,
        &action(None, Scope::All, edit(None, Some(whole_day))),
    );
    assert!(matches!(refused, Err(Error::Rejected(_))), "{refused:?}");
    // An occurrence added by RDATE cannot start a series of the rule.
    let rdate = apply(
        &club,
        &action(
            Some("20261228T230000Z"),
            Scope::Following,
            edit(Some("x"), None),
        ),
    );
    assert!(matches!(rdate, Err(Error::Rejected(_))), "{rdate:?}");
    let ended = put(apply(
        &club,
        &action(Some("20261228T230000Z"), Scope::Following, Change::Delete),
    )
    .unwrap());
    assert!(
        ended
            .master
            .as_ref()
            .unwrap()
            .recurrence
            .as_ref()
            .unwrap()
            .rdate
            .is_empty()
    );
}

#[test]
fn answers_set_the_accounts_partstat_for_one_or_all_occurrences() {
    let sync = fixture("google.ics", "Team sync");
    let status = |object: &Object, index: Option<usize>| {
        let event = match index {
            None => object.master.as_ref().unwrap(),
            Some(i) => &object.overrides[i],
        };
        event
            .attendees
            .iter()
            .find(|a| a.person.email == "sam@example.org")
            .map(|a| a.status)
    };
    let one = put(apply(
        &sync,
        &action(
            Some("20261012T073000Z"),
            Scope::This,
            Change::Answer(Rsvp::Yes),
        ),
    )
    .unwrap());
    assert_eq!(status(&one, None), Some(PartStat::NeedsAction));
    assert_eq!(status(&one, Some(1)), Some(PartStat::Accepted));
    let every = put(apply(
        &sync,
        &action(
            Some("20261012T073000Z"),
            Scope::All,
            Change::Answer(Rsvp::No),
        ),
    )
    .unwrap());
    assert_eq!(status(&every, None), Some(PartStat::Declined));
    // The following ones: the person's own answer on each later occurrence, never a split.
    let following = apply(
        &sync,
        &action(
            Some("20261012T073000Z"),
            Scope::Following,
            Change::Answer(Rsvp::No),
        ),
    )
    .unwrap();
    assert!(matches!(
        following.targets[0].method,
        hyperbox_ical::itip::Method::Reply
    ));
    let following = put(following);
    assert_eq!(following.uid, sync.uid);
    assert_eq!(status(&following, None), Some(PartStat::NeedsAction));
    assert_eq!(
        following.master.as_ref().unwrap().recurrence,
        sync.master.as_ref().unwrap().recurrence
    );
    let declined: Vec<_> = (0..following.overrides.len())
        .filter(|&i| status(&following, Some(i)) == Some(PartStat::Declined))
        .map(|i| following.overrides[i].recurrence_id.clone().unwrap())
        .collect();
    // 2 November is excluded; the moved 16 November names no guests.
    assert_eq!(
        declined,
        [
            "20261012T073000Z",
            "20261019T073000Z",
            "20261026T083000Z",
            "20261109T083000Z",
            "20261123T083000Z",
            "20261130T083000Z",
            "20261207T083000Z",
            "20261214T083000Z",
            "20261221T083000Z"
        ]
    );
    // A series without an end has no last occurrence to answer.
    let mut endless = sync.clone();
    let rules = endless
        .master
        .as_mut()
        .unwrap()
        .recurrence
        .as_mut()
        .unwrap();
    rules.rrule = vec!["FREQ=WEEKLY;WKST=MO;BYDAY=MO".into()];
    let refused = apply(
        &endless,
        &action(
            Some("20261012T073000Z"),
            Scope::Following,
            Change::Answer(Rsvp::No),
        ),
    );
    assert!(matches!(refused, Err(Error::Rejected(_))), "{refused:?}");
    let mut stranger = action(None, Scope::All, Change::Answer(Rsvp::Yes));
    stranger.account = "nobody@example.net".into();
    assert!(matches!(apply(&sync, &stranger), Err(Error::Rejected(_))));
}

#[test]
fn bad_actions_are_refused_with_the_kind_that_says_what_the_app_does() {
    let series = object(DAILY);
    let gone = apply(
        &series,
        &action(Some("20261103"), Scope::This, edit(Some("x"), None)),
    );
    assert!(matches!(gone, Err(Error::NotFound(_))), "{gone:?}");
    let off_pattern = apply(
        &series,
        &action(Some("20261101T120000Z"), Scope::This, Change::Delete),
    );
    assert!(matches!(off_pattern, Err(Error::NotFound(_))));
    let empty = apply(&series, &action(None, Scope::All, edit(Some("  "), None)));
    assert!(matches!(empty, Err(Error::Invalid(_))));
    let mut meet = EventEdit {
        title: None,
        when: None,
        guests: Vec::new(),
        removed_guests: Vec::new(),
        add_meet: true,
    };
    let refused = apply(
        &series,
        &action(None, Scope::All, Change::Edit(meet.clone())),
    );
    assert!(matches!(refused, Err(Error::Rejected(_))));
    meet.add_meet = false;
    meet.guests = vec![" kim@example.com ".into()];
    let guests = put(apply(&series, &action(None, Scope::All, Change::Edit(meet))).unwrap());
    assert_eq!(
        guests.master.as_ref().unwrap().attendees[0].person.email,
        "kim@example.com"
    );
    assert_eq!(guests.overrides[0].attendees.len(), 1);
}

#[test]
fn a_floating_series_gets_a_floating_until() {
    // RFC 5545 3.3.10: with a floating DTSTART, UNTIL is a floating time too. Read in
    // Chicago, 5 December 09:00 is 15:00 UTC.
    let text = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:run@example.com\r\n\
        DTSTART:20261201T090000\r\nDTEND:20261201T100000\r\nRRULE:FREQ=DAILY;COUNT=10\r\n\
        END:VEVENT\r\nEND:VCALENDAR\r\n";
    let run = parse(text.as_bytes(), "America/Chicago")
        .unwrap()
        .objects
        .remove(0);
    let old = put(apply(
        &run,
        &action(Some("20261205T150000Z"), Scope::Following, Change::Delete),
    )
    .unwrap());
    let written = old.to_ics().unwrap();
    assert!(
        written.contains("RRULE:FREQ=DAILY;UNTIL=20261205T085959\r\n"),
        "{written}"
    );
    assert!(written.contains("DTSTART:20261201T090000\r\n"), "{written}");
    let back = parse(written.as_bytes(), "America/Chicago")
        .unwrap()
        .objects
        .remove(0);
    let range = CalendarRange {
        start_ms: ms("2026-11-01T00:00:00Z"),
        end_ms: ms("2027-01-01T00:00:00Z"),
        start_date: String::new(),
        end_date: String::new(),
    };
    let ids: Vec<_> = expand(back.master.as_ref().unwrap(), &[], &range)
        .occurrences
        .into_iter()
        .map(|o| o.recurrence_id)
        .collect();
    assert_eq!(
        ids,
        [
            "20261201T150000Z",
            "20261202T150000Z",
            "20261203T150000Z",
            "20261204T150000Z"
        ]
    );
}

/// A review's series: daily at 09:00 UTC from 1 November, ten times; the override of
/// 3 November moves it and every later occurrence (RANGE=THISANDFUTURE) to 12:00.
const RANGED: &str = "BEGIN:VEVENT\r\nUID:ranged@example.com\r\nDTSTAMP:20200101T000000Z\r\n\
    DTSTART:20261101T090000Z\r\nDTEND:20261101T100000Z\r\nRRULE:FREQ=DAILY;COUNT=10\r\n\
    SUMMARY:Run\r\nORGANIZER:mailto:alex@example.com\r\n\
    ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:sam@example.org\r\nEND:VEVENT\r\n\
    BEGIN:VEVENT\r\nUID:ranged@example.com\r\nDTSTAMP:20200101T000000Z\r\n\
    RECURRENCE-ID;RANGE=THISANDFUTURE:20261103T090000Z\r\n\
    DTSTART:20261103T120000Z\r\nDTEND:20261103T130000Z\r\nSUMMARY:Run\r\n\
    ORGANIZER:mailto:alex@example.com\r\n\
    ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:sam@example.org\r\nEND:VEVENT\r\n";

/// Day of November, UTC hour and title of every occurrence that the objects show together.
fn days(objects: &[&Object]) -> Vec<(u32, i64, String)> {
    let mut days = Vec::new();
    for object in objects {
        let stored = stored(object);
        for occurrence in shown(object) {
            let When::Timed { start, .. } = occurrence.when else {
                panic!("timed");
            };
            let event = match occurrence.exception {
                Some(i) => &stored.overrides[i],
                None => stored.master.as_ref().unwrap(),
            };
            let day = ((start - ms("2026-11-01T00:00:00Z")) / 86_400_000) as u32 + 1;
            days.push((day, (start / 3_600_000) % 24, event.title.clone()));
        }
    }
    days.sort();
    days
}

fn at(days: std::ops::RangeInclusive<u32>, hour: i64, title: &str) -> Vec<(u32, i64, String)> {
    days.map(|day| (day, hour, title.to_owned())).collect()
}

#[test]
fn a_following_edit_after_a_this_and_future_shift_keeps_the_shift() {
    let series = object(RANGED);
    let edits = apply(
        &series,
        &action(
            Some("20261106T090000Z"),
            Scope::Following,
            edit(Some("Long run"), None),
        ),
    )
    .unwrap()
    .edits;
    let [ObjectEdit::Create(new), ObjectEdit::Put(old)] = edits.as_slice() else {
        panic!("{edits:?}");
    };
    // The new series starts where the person saw 6 November: at 12:00.
    let start = new.master.as_ref().unwrap();
    assert_eq!(
        start.when,
        When::Timed {
            start: ms("2026-11-06T12:00:00Z"),
            end: ms("2026-11-06T13:00:00Z"),
            timezone: "UTC".into(),
        }
    );
    let mut expected = at(1..=2, 9, "Run");
    expected.extend(at(3..=5, 12, "Run"));
    expected.extend(at(6..=10, 12, "Long run"));
    assert_eq!(days(&[old, new]), expected);
}

#[test]
fn a_this_edit_of_a_shifted_occurrence_starts_where_it_was_shown() {
    let series = object(RANGED);
    let object = put(apply(
        &series,
        &action(
            Some("20261105T090000Z"),
            Scope::This,
            edit(Some("Tempo"), None),
        ),
    )
    .unwrap());
    let made = object
        .overrides
        .iter()
        .find(|o| o.recurrence_id.as_deref() == Some("20261105T090000Z"))
        .unwrap();
    assert!(!made.this_and_future());
    assert_eq!(
        made.when,
        When::Timed {
            start: ms("2026-11-05T12:00:00Z"),
            end: ms("2026-11-05T13:00:00Z"),
            timezone: "UTC".into(),
        }
    );
    let mut expected = at(1..=2, 9, "Run");
    expected.extend(at(3..=4, 12, "Run"));
    expected.extend(at(5..=5, 12, "Tempo"));
    expected.extend(at(6..=10, 12, "Run"));
    assert_eq!(days(&[&object]), expected);
}

#[test]
fn deleting_a_this_and_future_override_keeps_its_shift_for_the_later_occurrences() {
    let series = object(RANGED);
    let object = put(apply(
        &series,
        &action(Some("20261103T090000Z"), Scope::This, Change::Delete),
    )
    .unwrap());
    let mut expected = at(1..=2, 9, "Run");
    expected.extend(at(4..=10, 12, "Run"));
    assert_eq!(days(&[&object]), expected);
    let recurrence = object.master.as_ref().unwrap().recurrence.as_ref().unwrap();
    assert_eq!(recurrence.exdate, ["20261103T090000Z"]);
}

/// Every VEVENT of a written object has a DTSTAMP.
fn stamped(object: &Object) -> Vec<String> {
    let text = object.to_ics().unwrap().replace("\r\n ", "");
    text.split("BEGIN:VEVENT")
        .skip(1)
        .map(|event| {
            let stamp = event
                .split("\r\n")
                .find(|line| line.starts_with("DTSTAMP:"))
                .unwrap_or_else(|| panic!("no DTSTAMP:\n{text}"));
            stamp.trim_start_matches("DTSTAMP:").to_owned()
        })
        .collect()
}

#[test]
fn every_written_event_has_a_dtstamp_and_an_edit_stamps_it_now() {
    let today = chrono::Utc::now().format("%Y%m%d").to_string();
    let series = object(RANGED);
    let cases = [
        action(
            Some("20261106T090000Z"),
            Scope::Following,
            edit(Some("x"), None),
        ),
        action(Some("20261105T090000Z"), Scope::This, edit(Some("x"), None)),
        action(Some("20261103T090000Z"), Scope::This, Change::Delete),
        action(None, Scope::All, Change::Answer(Rsvp::Yes)),
    ];
    for case in cases {
        for edit in apply(&series, &case).unwrap().edits {
            let (ObjectEdit::Put(object) | ObjectEdit::Create(object)) = edit else {
                continue;
            };
            assert!(!stamped(&object).is_empty());
            // An event of a new object is stamped now, not with the old DTSTAMP.
            if object.uid == "split-1@example.com" {
                for stamp in stamped(&object) {
                    assert!(stamp.starts_with(&today), "{stamp}");
                }
            }
        }
    }
    // The DAILY series has no DTSTAMP: an edit of it adds one.
    let daily = put(apply(
        &object(DAILY),
        &action(Some("20261105"), Scope::This, edit(Some("x"), None)),
    )
    .unwrap());
    assert!(stamped(&daily).iter().all(|s| s.starts_with(&today)));
    // A new event is stamped too.
    let new = hyperbox_ical::Event::new(
        "new@example.com",
        When::Timed {
            start: ms("2026-12-01T10:00:00Z"),
            end: ms("2026-12-01T11:00:00Z"),
            timezone: "UTC".into(),
        },
    );
    assert!(stamped(&Object::new(new))[0].starts_with(&today));
}

#[test]
fn following_at_the_rule_start_keeps_earlier_rdates() {
    // RDATEs on 1 and 5 November, then the rule from 10 November.
    let series = object(
        "BEGIN:VEVENT\r\nUID:r@example.com\r\nDTSTART:20261110T090000Z\r\n\
         DTEND:20261110T100000Z\r\nRRULE:FREQ=DAILY;COUNT=3\r\n\
         RDATE:20261101T090000Z,20261105T090000Z\r\nSUMMARY:Run\r\nEND:VEVENT\r\n",
    );
    let ids = |object: &Object| -> Vec<String> {
        shown(object).into_iter().map(|o| o.recurrence_id).collect()
    };
    let old = put(apply(
        &series,
        &action(Some("20261110T090000Z"), Scope::Following, Change::Delete),
    )
    .unwrap());
    assert_eq!(ids(&old), ["20261101T090000Z", "20261105T090000Z"]);
    let edits = apply(
        &series,
        &action(
            Some("20261110T090000Z"),
            Scope::Following,
            edit(Some("Rule"), None),
        ),
    )
    .unwrap()
    .edits;
    let [ObjectEdit::Create(new), ObjectEdit::Put(old)] = edits.as_slice() else {
        panic!("{edits:?}");
    };
    assert_eq!(ids(old), ["20261101T090000Z", "20261105T090000Z"]);
    assert_eq!(
        ids(new),
        ["20261110T090000Z", "20261111T090000Z", "20261112T090000Z"]
    );
    // At the first occurrence, an RDATE, the whole object goes.
    let all = apply(
        &series,
        &action(Some("20261101T090000Z"), Scope::Following, Change::Delete),
    );
    assert_eq!(
        all.unwrap().edits,
        [ObjectEdit::Delete {
            uid: "r@example.com".into()
        }]
    );
}

fn timed(start: &str, end: &str) -> When {
    When::Timed {
        start: ms(start),
        end: ms(end),
        timezone: "UTC".into(),
    }
}

#[test]
fn a_this_action_on_the_range_override_changes_only_its_occurrence() {
    let series = object(RANGED);
    let range = "20261103T090000Z";
    // A new title.
    let renamed = put(apply(
        &series,
        &action(Some(range), Scope::This, edit(Some("Tempo"), None)),
    )
    .unwrap());
    let mut expected = at(1..=2, 9, "Run");
    expected.extend(at(3..=3, 12, "Tempo"));
    expected.extend(at(4..=10, 12, "Run"));
    assert_eq!(days(&[&renamed]), expected);
    let own = renamed
        .overrides
        .iter()
        .find(|o| o.recurrence_id.as_deref() == Some(range))
        .unwrap();
    assert!(!own.this_and_future());
    // A move from 12:00 to 16:00.
    let moved = put(apply(
        &series,
        &action(
            Some(range),
            Scope::This,
            edit(
                None,
                Some(timed("2026-11-03T16:00:00Z", "2026-11-03T17:00:00Z")),
            ),
        ),
    )
    .unwrap());
    let mut expected = at(1..=2, 9, "Run");
    expected.extend(at(3..=3, 16, "Run"));
    expected.extend(at(4..=10, 12, "Run"));
    assert_eq!(days(&[&moved]), expected);
    // An answer: only 3 November is declined.
    let answered = stored(&put(apply(
        &series,
        &action(Some(range), Scope::This, Change::Answer(Rsvp::No)),
    )
    .unwrap()));
    let declined: Vec<u32> = shown(&answered)
        .iter()
        .filter(|o| {
            let event = match o.exception {
                Some(i) => &answered.overrides[i],
                None => answered.master.as_ref().unwrap(),
            };
            event.attendees[0].status == PartStat::Declined
        })
        .map(|o| o.recurrence_id[6..8].parse().unwrap())
        .collect();
    assert_eq!(declined, [3]);
}

#[test]
fn following_on_the_range_override_starts_the_new_series_at_its_time() {
    let series = object(RANGED);
    let edits = apply(
        &series,
        &action(
            Some("20261103T090000Z"),
            Scope::Following,
            edit(
                None,
                Some(timed("2026-11-03T14:00:00Z", "2026-11-03T15:00:00Z")),
            ),
        ),
    )
    .unwrap()
    .edits;
    let [ObjectEdit::Create(new), ObjectEdit::Put(old)] = edits.as_slice() else {
        panic!("{edits:?}");
    };
    assert!(new.overrides.is_empty(), "{:?}", new.overrides);
    let mut expected = at(1..=2, 9, "Run");
    expected.extend(at(3..=10, 14, "Run"));
    assert_eq!(days(&[old, new]), expected);
}

#[test]
fn an_all_move_from_a_shifted_occurrence_moves_the_range_shift_too() {
    let series = object(RANGED);
    let moved = put(apply(
        &series,
        &action(
            Some("20261105T090000Z"),
            Scope::All,
            edit(
                None,
                Some(timed("2026-11-05T14:00:00Z", "2026-11-05T15:00:00Z")),
            ),
        ),
    )
    .unwrap());
    let mut expected = at(1..=2, 11, "Run");
    expected.extend(at(3..=10, 14, "Run"));
    assert_eq!(days(&[&moved]), expected);
}

/// Every occurrence that a set of objects shows: start, length, title and each guest's answer.
fn view<'a>(objects: impl Iterator<Item = &'a Object>) -> Vec<(i64, i64, String, Vec<PartStat>)> {
    let mut all = Vec::new();
    for object in objects {
        let object = stored(object);
        let master = object.master.as_ref().unwrap();
        for occurrence in expand(master, &object.overrides, &year()).occurrences {
            let event = occurrence
                .exception
                .map_or(master, |i| &object.overrides[i]);
            let When::Timed { start, end, .. } = occurrence.when else {
                panic!("timed");
            };
            let answers = event.attendees.iter().map(|a| a.status).collect();
            all.push((start, end - start, event.title.clone(), answers));
        }
    }
    all.sort_by_key(|a| a.0);
    all
}

#[test]
fn guests_who_apply_every_message_see_what_the_organizer_sees() {
    // Also with the override above the master, as providers write it (RFC 5545 3.8.7.4).
    let above = RANGED
        .replacen("SUMMARY:Run\r\n", "SEQUENCE:1\r\nSUMMARY:Run\r\n", 1)
        .replace(
            "DTEND:20261103T130000Z\r\n",
            "DTEND:20261103T130000Z\r\nSEQUENCE:4\r\n",
        );
    for series in [object(RANGED), object(&above)] {
        guests_see_what_the_organizer_sees(&series);
    }
}

fn guests_see_what_the_organizer_sees(series: &Object) {
    use hyperbox_ical::itip::{self, Holder, Method, Receipt, Received};
    use std::collections::BTreeMap;
    const NOW: i64 = 1_795_132_800_000;
    const GUEST: Receipt = Receipt {
        holder: Holder::Attendee,
        now_ms: NOW,
    };
    const ORGANIZER: Receipt = Receipt {
        holder: Holder::Organizer,
        now_ms: NOW,
    };
    let series = series.clone();
    let move_to = |day: &str, hour: u32| {
        edit(
            None,
            Some(timed(
                &format!("2026-11-{day}T{hour:02}:00:00Z"),
                &format!("2026-11-{day}T{:02}:00:00Z", hour + 1),
            )),
        )
    };
    let cases = [
        action(
            Some("20261105T090000Z"),
            Scope::This,
            edit(Some("Tempo"), None),
        ),
        action(Some("20261103T090000Z"), Scope::This, move_to("03", 16)),
        action(Some("20261103T090000Z"), Scope::This, Change::Delete),
        action(Some("20261105T090000Z"), Scope::This, Change::Delete),
        action(Some("20261105T090000Z"), Scope::All, move_to("05", 14)),
        action(
            Some("20261106T090000Z"),
            Scope::Following,
            edit(Some("Long"), None),
        ),
        action(
            Some("20261103T090000Z"),
            Scope::Following,
            move_to("03", 14),
        ),
        action(Some("20261106T090000Z"), Scope::Following, Change::Delete),
        action(None, Scope::All, Change::Delete),
    ];
    for case in cases {
        let outcome = apply(&series, &case).unwrap();
        let mut organizer: BTreeMap<String, Object> = BTreeMap::new();
        organizer.insert(series.uid.clone(), series.clone());
        for edit in &outcome.edits {
            match edit {
                ObjectEdit::Put(o) | ObjectEdit::Create(o) => {
                    organizer.insert(o.uid.clone(), o.clone());
                }
                ObjectEdit::Delete { uid } => {
                    organizer.remove(uid);
                }
            }
        }
        let mut guest: BTreeMap<String, Object> = BTreeMap::new();
        guest.insert(series.uid.clone(), stored(&series));
        assert!(!outcome.targets.is_empty(), "{case:?}");
        for target in &outcome.targets {
            assert_ne!(target.method, Method::Reply);
            let text = itip::message(target, 1_795_082_400_000).unwrap();
            let message = itip::read(text.as_bytes(), "UTC").unwrap();
            for incoming in &message.objects {
                let copy = guest.get(&incoming.uid);
                match itip::receive(copy, message.method, incoming, "alex@example.com", GUEST) {
                    Received::Updated { object, .. } => guest.insert(incoming.uid.clone(), *object),
                    Received::Removed => guest.remove(&incoming.uid),
                    Received::Unchanged(why) => panic!("{case:?}: {why:?}"),
                };
            }
        }
        assert_eq!(view(guest.values()), view(organizer.values()), "{case:?}");
    }
    // A guest's answer: the organizer who applies the REPLY sees it where the guest does.
    for occurrence in [Some("20261103T090000Z"), Some("20261105T090000Z"), None] {
        let scope = if occurrence.is_some() {
            Scope::This
        } else {
            Scope::All
        };
        let outcome = apply(
            &series,
            &action(occurrence, scope, Change::Answer(Rsvp::No)),
        )
        .unwrap();
        let [ObjectEdit::Put(guest)] = outcome.edits.as_slice() else {
            panic!("{:?}", outcome.edits);
        };
        let [target] = outcome.targets.as_slice() else {
            panic!("{:?}", outcome.targets);
        };
        assert_eq!(target.method, Method::Reply);
        let text = itip::message(target, 1_795_082_400_000).unwrap();
        let message = itip::read(text.as_bytes(), "UTC").unwrap();
        let incoming = &message.objects[0];
        let Received::Updated {
            object: organizer, ..
        } = itip::receive(
            Some(&series),
            message.method,
            incoming,
            "sam@example.org",
            ORGANIZER,
        )
        else {
            panic!("the organizer takes the answer");
        };
        assert_eq!(view([&*organizer].into_iter()), view([guest].into_iter()));
    }
}

#[test]
fn an_all_move_takes_along_a_renamed_override_inside_a_range_shift() {
    let series = object(RANGED);
    let renamed = put(apply(
        &series,
        &action(
            Some("20261105T090000Z"),
            Scope::This,
            edit(Some("Tempo"), None),
        ),
    )
    .unwrap());
    let moved = put(apply(
        &stored(&renamed),
        &action(
            Some("20261106T090000Z"),
            Scope::All,
            edit(
                None,
                Some(timed("2026-11-06T14:00:00Z", "2026-11-06T15:00:00Z")),
            ),
        ),
    )
    .unwrap());
    let mut expected = at(1..=2, 11, "Run");
    expected.extend(at(3..=4, 14, "Run"));
    expected.extend(at(5..=5, 14, "Tempo"));
    expected.extend(at(6..=10, 14, "Run"));
    assert_eq!(days(&[&moved]), expected);
}

#[test]
fn a_this_edit_of_the_range_override_sends_it_and_its_carrier_in_one_request() {
    use hyperbox_ical::itip::Method;
    let series = object(RANGED);
    let outcome = apply(
        &series,
        &action(
            Some("20261103T090000Z"),
            Scope::This,
            edit(Some("Tempo"), None),
        ),
    )
    .unwrap();
    let [target] = outcome.targets.as_slice() else {
        panic!("{:?}", outcome.targets);
    };
    assert_eq!(target.method, Method::Request);
    let ids: Vec<_> = target
        .object
        .overrides
        .iter()
        .map(|o| (o.recurrence_id.clone().unwrap(), o.this_and_future()))
        .collect();
    assert_eq!(
        ids,
        [
            ("20261103T090000Z".to_owned(), false),
            ("20261104T090000Z".to_owned(), true)
        ]
    );
}

/// Daily at 09:00 UTC from 1 November, five times; 3 November moved to 15:00.
const MOVED: &str = "BEGIN:VEVENT\r\nUID:moved@example.com\r\nDTSTAMP:20200101T000000Z\r\n\
    DTSTART:20261101T090000Z\r\nDTEND:20261101T100000Z\r\nRRULE:FREQ=DAILY;COUNT=5\r\n\
    SUMMARY:Run\r\nEND:VEVENT\r\n\
    BEGIN:VEVENT\r\nUID:moved@example.com\r\nDTSTAMP:20200101T000000Z\r\n\
    RECURRENCE-ID:20261103T090000Z\r\nDTSTART:20261103T150000Z\r\nDTEND:20261103T160000Z\r\n\
    SUMMARY:Run\r\nEND:VEVENT\r\n";

#[test]
fn a_move_of_a_moved_occurrence_for_the_series_moves_it_too() {
    let series = object(MOVED);
    let all = put(apply(
        &series,
        &action(
            Some("20261103T090000Z"),
            Scope::All,
            edit(
                None,
                Some(timed("2026-11-03T16:00:00Z", "2026-11-03T17:00:00Z")),
            ),
        ),
    )
    .unwrap());
    let mut expected = at(1..=2, 10, "Run");
    expected.extend(at(3..=3, 16, "Run"));
    expected.extend(at(4..=5, 10, "Run"));
    assert_eq!(days(&[&all]), expected);
    let outcome = apply(
        &series,
        &action(
            Some("20261103T090000Z"),
            Scope::Following,
            edit(
                None,
                Some(timed("2026-11-03T17:00:00Z", "2026-11-03T18:00:00Z")),
            ),
        ),
    )
    .unwrap();
    let written: Vec<&Object> = outcome
        .edits
        .iter()
        .filter_map(|e| match e {
            ObjectEdit::Put(o) | ObjectEdit::Create(o) => Some(o),
            ObjectEdit::Delete { .. } => None,
        })
        .collect();
    let mut expected = at(1..=2, 9, "Run");
    expected.extend(at(3..=3, 17, "Run"));
    expected.extend(at(4..=5, 11, "Run"));
    assert_eq!(days(&written), expected);
}

#[test]
fn an_rdate_without_a_readable_date_makes_no_series() {
    let single = object(
        "BEGIN:VEVENT\r\nUID:one@example.com\r\nDTSTAMP:20200101T000000Z\r\n\
         DTSTART:20261101T090000Z\r\nDTEND:20261101T100000Z\r\nRDATE:not-a-date\r\n\
         SUMMARY:Run\r\nEND:VEVENT\r\n",
    );
    assert_eq!(single.master.as_ref().unwrap().recurrence, None);
    let renamed = put(apply(&single, &action(None, Scope::All, edit(Some("Walk"), None))).unwrap());
    assert!(renamed.to_ics().unwrap().contains("RDATE:not-a-date"));
}

#[test]
fn an_answer_stamps_an_event_without_a_dtstamp() {
    let bare = object(
        "BEGIN:VEVENT\r\nUID:bare@example.com\r\nDTSTART:20261101T090000Z\r\n\
         DTEND:20261101T100000Z\r\nSUMMARY:Run\r\nORGANIZER:mailto:alex@example.com\r\n\
         ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:sam@example.org\r\nEND:VEVENT\r\n",
    );
    let answered = put(apply(&bare, &action(None, Scope::All, Change::Answer(Rsvp::Yes))).unwrap());
    assert_eq!(stamped(&answered).len(), 1);
}

/// An organizer's change that guests must see raises SEQUENCE once: a title, a
/// guest or a time change of an override, of a single event and of a series. Guests' calendars
/// and a server that schedules take an update only when it is newer (RFC 5546 2.1.4). An edit
/// that changes nothing raises nothing, and a time change raises only once.
#[test]
fn an_edit_that_guests_must_see_raises_its_sequence_once() {
    let series = object(DAILY);
    // The moved override of 7 November: its title.
    let renamed = put(apply(
        &series,
        &action(Some("20261107"), Scope::This, edit(Some("Moved"), None)),
    )
    .unwrap());
    let moved = (renamed.overrides.iter())
        .find(|o| o.recurrence_id.as_deref() == Some("20261107"))
        .unwrap();
    assert_eq!((moved.title.as_str(), moved.sequence), ("Moved", 2));
    assert_eq!(
        renamed.master.as_ref().unwrap().sequence,
        1,
        "the master is the same"
    );
    assert!(
        stamped(&renamed)
            .iter()
            .any(|s| s.starts_with(&chrono::Utc::now().format("%Y%m%d").to_string())),
        "the override is stamped now"
    );
    // A new override of one occurrence is above the master it came from.
    let made = put(apply(
        &series,
        &action(Some("20261105"), Scope::This, edit(Some("One"), None)),
    )
    .unwrap());
    let one = (made.overrides.iter())
        .find(|o| o.recurrence_id.as_deref() == Some("20261105"))
        .unwrap();
    assert_eq!(one.sequence, 2);
    // The whole series: the master and the override that shared its title.
    let all = put(apply(
        &series,
        &action(None, Scope::All, edit(Some("Daily"), None)),
    )
    .unwrap());
    assert_eq!(all.master.as_ref().unwrap().sequence, 2);
    assert_eq!(all.overrides[0].sequence, 2);
    // A guest added to a single event; a move of one with its title changed raises once.
    let single = object(
        "BEGIN:VEVENT\r\nUID:one@example.com\r\nDTSTART:20261201T100000Z\r\n\
         DTEND:20261201T110000Z\r\nSUMMARY:Lunch\r\nSEQUENCE:4\r\n\
         ORGANIZER:mailto:sam@example.org\r\nEND:VEVENT\r\n",
    );
    let invited = put(apply(
        &single,
        &action(
            None,
            Scope::All,
            Change::Edit(EventEdit {
                title: None,
                when: None,
                guests: vec!["dalia@example.com".into()],
                removed_guests: Vec::new(),
                add_meet: false,
            }),
        ),
    )
    .unwrap());
    assert_eq!(invited.master.as_ref().unwrap().sequence, 5);
    let both = put(apply(
        &single,
        &action(
            None,
            Scope::All,
            edit(
                Some("Late lunch"),
                Some(When::Timed {
                    start: ms("2026-12-01T12:00:00Z"),
                    end: ms("2026-12-01T13:00:00Z"),
                    timezone: "UTC".into(),
                }),
            ),
        ),
    )
    .unwrap());
    assert_eq!(both.master.as_ref().unwrap().sequence, 5);
    let same = put(apply(
        &single,
        &action(None, Scope::All, edit(Some("Lunch"), None)),
    )
    .unwrap());
    assert_eq!(same.master.as_ref().unwrap().sequence, 4);
}
