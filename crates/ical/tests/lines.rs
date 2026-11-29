//! `recurrence_from_lines`: a Google `recurrence[]` read against the series' start, and
//! hostile lines that never panic.

use hyperbox_core::contract::calendar::When;
use hyperbox_ical::recurrence_from_lines;
use jiff::{civil::date, tz::TimeZone};

fn berlin(y: i16, m: i8, d: i8, h: i8) -> When {
    let start = date(y, m, d)
        .at(h, 0, 0, 0)
        .to_zoned(TimeZone::get("Europe/Berlin").unwrap())
        .unwrap()
        .timestamp()
        .as_millisecond();
    When::Timed {
        start,
        end: start + 3_600_000,
        timezone: "Europe/Berlin".into(),
    }
}

fn lines(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|l| (*l).to_owned()).collect()
}

#[test]
fn zoned_exdates_and_until_become_utc_keys() {
    let rules = recurrence_from_lines(
        &berlin(2026, 10, 19, 9),
        &lines(&[
            "RRULE:FREQ=WEEKLY;BYDAY=MO;UNTIL=20261207T225959Z",
            // 09:00 in Berlin: UTC+1 after the change on 2026-10-25, UTC+2 before it.
            "EXDATE;TZID=Europe/Berlin:20261019T090000,20261102T090000",
            "EXDATE:20261109T080000Z",
            "RDATE;TZID=Europe/Berlin:20261223T090000",
        ]),
    )
    .unwrap();
    assert_eq!(rules.rrule.len(), 1);
    assert!(rules.rrule[0].contains("FREQ=WEEKLY"), "{:?}", rules.rrule);
    assert!(
        rules.rrule[0].contains("UNTIL=20261207T225959Z"),
        "{:?}",
        rules.rrule
    );
    assert_eq!(
        rules.exdate,
        ["20261019T070000Z", "20261102T080000Z", "20261109T080000Z"]
    );
    assert_eq!(rules.rdate, ["20261223T080000Z"]);
}

#[test]
fn an_all_day_series_keeps_date_keys() {
    let when = When::AllDay {
        start: "2026-03-14".into(),
        end: "2026-03-15".into(),
    };
    let rules = recurrence_from_lines(
        &when,
        &lines(&[
            "RRULE:FREQ=YEARLY",
            "EXDATE;VALUE=DATE:20270314",
            "rdate;value=date:20280315",
        ]),
    )
    .unwrap();
    assert_eq!(rules.rrule, ["FREQ=YEARLY"]);
    assert_eq!(rules.exdate, ["20270314"]);
    assert_eq!(rules.rdate, ["20280315"]);
}

#[test]
fn a_line_that_is_no_rule_or_holds_a_break_is_refused() {
    let start = berlin(2026, 10, 19, 9);
    for bad in [
        &["RRULE:FREQ=DAILY", "SUMMARY:x"][..],
        &["RRULE:FREQ=DAILY\r\nEND:VEVENT\r\nBEGIN:VEVENT"],
        &["RRULE:FREQ=DAILY\nATTENDEE:mailto:a@example.com"],
        &["RRULE"],
        &[],
    ] {
        assert_eq!(recurrence_from_lines(&start, &lines(bad)), None, "{bad:?}");
    }
}

/// RFC 5545 deprecates EXRULE, and other clients still write it into Google's `recurrence[]`:
/// it is left out and the series keeps its other rules.
#[test]
fn an_exrule_line_is_left_out_and_the_series_kept() {
    let rules = recurrence_from_lines(
        &berlin(2026, 10, 19, 9),
        &lines(&[
            "RRULE:FREQ=WEEKLY;BYDAY=MO",
            "EXRULE:FREQ=MONTHLY;BYMONTHDAY=2",
            "exrule;x-param=1:FREQ=YEARLY",
            "EXDATE:20261109T080000Z",
        ]),
    )
    .unwrap();
    assert_eq!(rules.rrule, ["FREQ=WEEKLY;BYDAY=MO"]);
    assert_eq!(rules.exdate, ["20261109T080000Z"]);
    // EXRULE alone: the start only.
    let only = recurrence_from_lines(&berlin(2026, 10, 19, 9), &lines(&["EXRULE:FREQ=DAILY"]));
    assert_eq!(only, Some(Default::default()));
}

/// Seeded mutations of real-looking lines, and hand-written hostile lines: no panic, and a
/// result in bounded time.
#[test]
fn hostile_lines_never_panic() {
    const PIECES: &[&str] = &[
        "RRULE:",
        "RDATE",
        "EXDATE",
        ";TZID=",
        ";TZID=\"",
        ";VALUE=DATE",
        ";VALUE=PERIOD",
        ":",
        ";",
        ",",
        "=",
        "FREQ=SECONDLY",
        "FREQ=YEARLY;COUNT=4294967295;BYMONTH=2;BYMONTHDAY=30",
        "FREQ=MONTHLY;BYDAY=-53MO;BYSETPOS=-366",
        "UNTIL=00000000",
        "20261201T100000Z/PT1H",
        "99991231T235960Z",
        "00000101",
        "Mars/Olympus",
        "\u{0}",
        "\u{feff}",
        "é",
        "\\",
    ];
    let seeds = [
        "RRULE:FREQ=WEEKLY;BYDAY=MO,WE;UNTIL=20271231T000000Z",
        "EXDATE;TZID=Europe/Berlin:20261019T090000,20261102T090000",
        "RDATE;VALUE=PERIOD:20261201T100000Z/PT1H",
        "EXDATE;VALUE=DATE:20261224",
    ];
    let mut state: u64 = 0x5eed_0192;
    let mut next = |n: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % n as u64) as usize
    };
    let starts = [
        berlin(2026, 10, 19, 9),
        When::AllDay {
            start: "2026-03-14".into(),
            end: "2026-03-15".into(),
        },
        When::Timed {
            start: i64::MIN / 4,
            end: i64::MAX / 4,
            timezone: "Not/AZone".into(),
        },
    ];
    for _ in 0..3000 {
        let mut set = Vec::new();
        for _ in 0..1 + next(4) {
            let mut line: Vec<char> = seeds[next(seeds.len())].chars().collect();
            for _ in 0..next(5) {
                let at = next(line.len() + 1);
                match next(3) {
                    0 => {
                        let piece = PIECES[next(PIECES.len())];
                        line.splice(at..at, piece.chars());
                    }
                    1 if at < line.len() => {
                        line.remove(at);
                    }
                    _ => line.insert(at, char::from(next(128) as u8)),
                }
            }
            set.push(line.into_iter().collect::<String>());
        }
        let start = &starts[next(starts.len())];
        let begun = std::time::Instant::now();
        let _ = recurrence_from_lines(start, &set);
        assert!(begun.elapsed().as_secs() < 2, "{set:?}");
    }
}
