//! Exports written as Google, Apple (iCloud), Fastmail, Nextcloud and Outlook write them, with
//! example.com addresses: their times, zones, series and the round trip of what Hyperbox does
//! not read.

use chrono::{DateTime, NaiveDate};
use hyperbox_core::contract::calendar::{CalendarRange, When};
use hyperbox_ical::{Event, Object, Occurrence, PartStat, Status, expand, parse};

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(path).expect("fixture")
}

fn ms(utc: &str) -> i64 {
    DateTime::parse_from_rfc3339(utc)
        .unwrap()
        .timestamp_millis()
}

fn timed(start: &str, end: &str, zone: &str) -> When {
    When::Timed {
        start: ms(start),
        end: ms(end),
        timezone: zone.into(),
    }
}

fn all_day(start: &str, end: &str) -> When {
    When::AllDay {
        start: start.into(),
        end: end.into(),
    }
}

/// From midnight UTC of `start` to midnight UTC of `end`.
fn range(start: &str, end: &str) -> CalendarRange {
    let midnight = |date: &str| {
        NaiveDate::parse_from_str(date, "%Y-%m-%d")
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp_millis()
    };
    CalendarRange {
        start_ms: midnight(start),
        end_ms: midnight(end),
        start_date: start.into(),
        end_date: end.into(),
    }
}

/// The occurrences of a series whose rules all expand.
fn expanded(master: &Event, overrides: &[Event], range: &CalendarRange) -> Vec<Occurrence> {
    let expansion = expand(master, overrides, range);
    assert_eq!(expansion.refused, None);
    expansion.occurrences
}

fn starts(occurrences: &[Occurrence]) -> Vec<When> {
    occurrences.iter().map(|o| o.when.clone()).collect()
}

fn object<'a>(objects: &'a [Object], title: &str) -> &'a Object {
    objects
        .iter()
        .find(|o| o.master.as_ref().is_some_and(|m| m.title == title))
        .unwrap_or_else(|| panic!("no object {title}"))
}

#[test]
fn google_series_keeps_its_wall_clock_across_dst_with_exdate_and_a_moved_occurrence() {
    let parsed = parse(&fixture("google.ics"), "UTC").unwrap();
    assert_eq!(parsed.skipped, 0);
    assert_eq!(parsed.objects.len(), 3);

    let sync = object(&parsed.objects, "Team sync");
    let master = sync.master.as_ref().unwrap();
    assert_eq!(
        master.when,
        timed(
            "2026-10-05T07:30:00Z",
            "2026-10-05T07:45:00Z",
            "Europe/Berlin"
        )
    );
    let recurrence = master.recurrence.as_ref().unwrap();
    assert_eq!(
        recurrence.rrule,
        ["FREQ=WEEKLY;UNTIL=20261221T225959Z;BYDAY=MO;WKST=MO"]
    );
    assert_eq!(recurrence.exdate, ["20261102T083000Z"]);
    assert_eq!(master.sequence, 2);
    assert_eq!(master.organizer.as_ref().unwrap().email, "alex@example.com");
    let answers: Vec<_> = master
        .attendees
        .iter()
        .map(|a| (a.person.email.as_str(), a.status))
        .collect();
    assert_eq!(
        answers,
        [
            ("alex@example.com", PartStat::Accepted),
            ("sam@example.org", PartStat::NeedsAction)
        ]
    );
    assert_eq!(
        master.conference(),
        Some("https://meet.google.com/abc-defg-hij")
    );
    assert!(
        master
            .notes
            .starts_with("Weekly sync.\n\nJoin with Google Meet")
    );
    assert!(
        master.notes.ends_with("answer/9282720"),
        "folded line unfolded"
    );

    assert_eq!(sync.overrides.len(), 1);
    assert_eq!(
        sync.overrides[0].recurrence_id.as_deref(),
        Some("20261116T083000Z")
    );

    let occurrences = expanded(master, &sync.overrides, &range("2026-10-19", "2026-11-30"));
    let zone = "Europe/Berlin";
    assert_eq!(
        starts(&occurrences),
        [
            // 09:30 summer time, then 09:30 winter time after 25 October.
            timed("2026-10-19T07:30:00Z", "2026-10-19T07:45:00Z", zone),
            timed("2026-10-26T08:30:00Z", "2026-10-26T08:45:00Z", zone),
            // 2 November is an EXDATE; 16 November moved to Tuesday 11:00.
            timed("2026-11-09T08:30:00Z", "2026-11-09T08:45:00Z", zone),
            timed("2026-11-17T10:00:00Z", "2026-11-17T10:30:00Z", zone),
            timed("2026-11-23T08:30:00Z", "2026-11-23T08:45:00Z", zone),
        ]
    );
    assert_eq!(occurrences[3].exception, Some(0));
    assert_eq!(occurrences[3].recurrence_id, "20261116T083000Z");

    let holidays = object(&parsed.objects, "Holidays").master.as_ref().unwrap();
    assert_eq!(holidays.when, all_day("2026-12-24", "2026-12-27"));
    let dentist = object(&parsed.objects, "Dentist").master.as_ref().unwrap();
    assert_eq!(
        dentist.when,
        timed("2026-11-19T15:00:00Z", "2026-11-19T16:00:00Z", "UTC")
    );
    assert_eq!(dentist.status, Status::Tentative);
}

#[test]
fn apple_lf_only_export_with_floating_time_and_a_yearly_date_series() {
    let text = fixture("apple.ics");
    assert!(
        !text.contains(&b'\r'),
        "the Apple fixture has LF line ends only"
    );
    let parsed = parse(&text, "America/Chicago").unwrap();
    assert_eq!(parsed.skipped, 0);

    let dinner = object(&parsed.objects, "Dinner with Sam")
        .master
        .as_ref()
        .unwrap();
    assert_eq!(
        dinner.when,
        timed(
            "2026-11-20T22:30:00Z",
            "2026-11-21T00:00:00Z",
            "America/New_York"
        )
    );
    assert_eq!(
        dinner.location,
        "Example Bistro\n10 Main Street, Springfield"
    );

    // No TZID and no X-WR-TIMEZONE: the calendar's own zone.
    let run = object(&parsed.objects, "Morning run")
        .master
        .as_ref()
        .unwrap();
    assert_eq!(
        run.when,
        timed(
            "2026-11-21T14:00:00Z",
            "2026-11-21T15:00:00Z",
            "America/Chicago"
        )
    );

    let birthday = object(&parsed.objects, "Robin's birthday");
    let master = birthday.master.as_ref().unwrap();
    let occurrences = expanded(master, &[], &range("2026-11-01", "2027-12-31"));
    assert_eq!(starts(&occurrences), [all_day("2027-03-14", "2027-03-15")]);
    assert_eq!(occurrences[0].recurrence_id, "20270314");
}

#[test]
fn fastmail_monthly_series_with_count_rdate_duration_in_a_southern_zone() {
    let parsed = parse(&fixture("fastmail.ics"), "UTC").unwrap();
    let club = object(&parsed.objects, "Book club");
    let master = club.master.as_ref().unwrap();
    assert_eq!(
        master.when,
        timed(
            "2026-09-08T00:00:00Z",
            "2026-09-08T01:00:00Z",
            "Australia/Melbourne"
        )
    );
    assert_eq!(master.attendees[1].status, PartStat::Tentative);

    let occurrences = expanded(master, &club.overrides, &range("2026-09-01", "2027-03-01"));
    let zone = "Australia/Melbourne";
    assert_eq!(
        starts(&occurrences),
        [
            // 10:00 standard time, then 10:00 daylight time from 4 October.
            timed("2026-09-08T00:00:00Z", "2026-09-08T01:00:00Z", zone),
            timed("2026-10-12T23:00:00Z", "2026-10-13T00:00:00Z", zone),
            timed("2026-11-09T23:00:00Z", "2026-11-10T00:00:00Z", zone),
            timed("2026-12-07T23:00:00Z", "2026-12-08T00:00:00Z", zone),
            // The RDATE.
            timed("2026-12-28T23:00:00Z", "2026-12-29T00:00:00Z", zone),
            timed("2027-01-11T23:00:00Z", "2027-01-12T00:00:00Z", zone),
            timed("2027-02-08T23:00:00Z", "2027-02-09T00:00:00Z", zone),
        ]
    );
}

#[test]
fn nextcloud_custom_tzids_map_to_iana_zones() {
    let parsed = parse(&fixture("nextcloud.ics"), "UTC").unwrap();
    let evening = object(&parsed.objects, "Parents' evening")
        .master
        .as_ref()
        .unwrap();
    assert_eq!(
        evening.when,
        timed(
            "2026-11-26T17:30:00Z",
            "2026-11-26T19:00:00Z",
            "Europe/Paris"
        )
    );

    // A TZID that names no zone: its VTIMEZONE's rules are the Central European ones.
    let swimming = object(&parsed.objects, "Swimming lessons");
    let master = swimming.master.as_ref().unwrap();
    let zone = "Europe/Budapest";
    assert_eq!(
        master.when,
        timed("2026-11-23T16:00:00Z", "2026-11-23T16:45:00Z", zone)
    );
    let occurrences = expanded(master, &[], &range("2026-11-01", "2026-12-01"));
    assert_eq!(occurrences.len(), 3);
    assert_eq!(
        occurrences[2].when,
        timed("2026-11-25T16:00:00Z", "2026-11-25T16:45:00Z", zone)
    );
}

#[test]
fn outlook_windows_zones_display_names_and_a_moved_occurrence() {
    let parsed = parse(&fixture("outlook.ics"), "UTC").unwrap();
    assert_eq!(parsed.skipped, 0);

    let review = object(&parsed.objects, "Design review");
    let master = review.master.as_ref().unwrap();
    let zone = "Europe/Berlin";
    assert_eq!(
        master.when,
        timed("2026-11-18T13:00:00Z", "2026-11-18T14:00:00Z", zone)
    );
    let occurrences = expanded(
        master,
        &review.overrides,
        &range("2026-11-16", "2027-01-01"),
    );
    assert_eq!(
        starts(&occurrences),
        [
            timed("2026-11-18T13:00:00Z", "2026-11-18T14:00:00Z", zone),
            timed("2026-11-25T13:00:00Z", "2026-11-25T14:00:00Z", zone),
            timed("2026-12-09T15:00:00Z", "2026-12-09T16:00:00Z", zone),
            // UNTIL is inclusive.
            timed("2026-12-16T13:00:00Z", "2026-12-16T14:00:00Z", zone),
        ]
    );

    let call = object(&parsed.objects, "Call with the Seattle team");
    assert_eq!(
        call.master.as_ref().unwrap().when,
        timed(
            "2026-11-19T17:00:00Z",
            "2026-11-19T17:30:00Z",
            "America/Los_Angeles"
        )
    );
    let planning = object(&parsed.objects, "Planning");
    assert_eq!(
        planning.master.as_ref().unwrap().when,
        timed(
            "2026-11-20T09:30:00Z",
            "2026-11-20T10:30:00Z",
            "Europe/Budapest"
        )
    );
    let offsite = object(&parsed.objects, "Offsite");
    assert_eq!(
        offsite.master.as_ref().unwrap().when,
        all_day("2026-11-25", "2026-11-26")
    );
}

#[test]
fn every_fixture_survives_a_round_trip_with_what_hyperbox_does_not_read() {
    let kept = [
        (
            "google.ics",
            &[
                "X-WR-CALNAME:alex@example.com",
                "X-NUM-GUESTS=0",
                "X-GOOGLE-CONFERENCE",
                "TRIGGER:-PT10M",
                "TZID:Europe/Berlin",
            ][..],
        ),
        (
            "apple.ics",
            &[
                ":geo:40.712800,-74.006000",
                "X-APPLE-RADIUS=70.5",
                "X-WR-ALARMUID",
                "ATTACH;VALUE=URI:Chord",
                "X-APPLE-UNIVERSAL-ID",
            ][..],
        ),
        (
            "fastmail.ics",
            &[
                "X-JMAP-ID:a1b2c3",
                "X-JMAP-ID=am8",
                "SCHEDULE-STATUS=1.2",
                "EMAIL=jo@example.net",
                "X-APPLE-DEFAULT-ALARM:FALSE",
            ][..],
        ),
        (
            "nextcloud.ics",
            &[
                "X-WR-CALNAME:Family",
                "X-MOZ-GENERATION:2",
                "X-MOZ-LASTACK",
                "X-DAVX5-ORIGINAL-TZID:Europe/Vienna",
                "TZID:Mitteleuropäische Zeit",
                "TZID=/mozilla.org/20070129_1/Europe/Paris",
            ][..],
        ),
        (
            "outlook.ics",
            &[
                "X-MICROSOFT-CDO-BUSYSTATUS:OOF",
                "X-MS-OLK-FORCEINSPECTOROPEN:TRUE",
                "X-ALT-DESC;FMTTYPE=text/html",
                "TZID:W. Europe Standard Time",
                "TZID=\"W. Europe Standard Time\"",
                "TZID:Pacific Standard Time",
            ][..],
        ),
    ];
    for (name, strings) in kept {
        let floating = "America/Chicago";
        let first = parse(&fixture(name), floating).unwrap();
        let mut text = String::new();
        for object in &first.objects {
            let ics = object.to_ics().expect("builds");
            assert!(
                !ics.contains("METHOD:"),
                "{name}: a stored object has no METHOD"
            );
            assert!(
                ics.split("\r\n").all(|line| line.len() <= 75),
                "{name}: lines are folded"
            );
            text.push_str(&ics);
        }
        let unfolded = text.replace("\r\n ", "");
        for wanted in strings {
            assert!(
                unfolded.contains(wanted),
                "{name}: {wanted} is lost:\n{text}"
            );
        }
        let again = parse(text.as_bytes(), floating).unwrap();
        assert_eq!(again.objects, first.objects, "{name}");
    }
}
