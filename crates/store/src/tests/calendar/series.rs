//! Series in the read model: a master's occurrences come from its rules, exceptions and
//! removed occurrences hide them, server instances of a series with a master are left out, and
//! a local change of one occurrence (or of the series) is shown at once and rolled back whole.
use super::*;
use crate::calendar::CalendarEvent;
use crate::calendar_queue::{ActionEnd, LocalChange};
use hyperbox_core::contract::calendar::{
    CalendarObject, Change, EventAction, EventEdit, Recurrence, Role, Rsvp, Scope,
};
use hyperbox_core::contract::store::ObjectCopy;

fn ms(text: &str) -> i64 {
    text.parse::<jiff::Timestamp>().unwrap().as_millisecond()
}

/// November 2026, the engine's window in these tests.
fn november() -> CalendarRange {
    CalendarRange {
        start_ms: ms("2026-11-01T00:00:00Z"),
        end_ms: ms("2026-12-01T00:00:00Z"),
        start_date: "2026-11-01".into(),
        end_date: "2026-12-01".into(),
    }
}

/// Every Monday at 09:00 in Berlin since 2026-01-05, 15 minutes.
fn standup(title: &str) -> CalendarItem {
    let start = ms("2026-01-05T08:00:00Z");
    CalendarItem {
        key: key("weekly"),
        kind: ItemKind::Master {
            recurrence: Recurrence::Rule {
                rrule: vec!["FREQ=WEEKLY;BYDAY=MO".into()],
                rdate: vec![],
                exdate: vec![],
            },
        },
        instance: Some("weekly".into()),
        event: Event {
            title: title.into(),
            when: When::Timed {
                start,
                end: start + 900_000,
                timezone: "Europe/Berlin".into(),
            },
            details: Details {
                etag: "\"m1\"".into(),
                role: Role::Organizer,
                ..Details::default()
            },
        },
    }
}

/// The occurrence of 2026-11-09 moved to 11:00.
fn moved() -> CalendarItem {
    let start = ms("2026-11-09T10:00:00Z");
    CalendarItem {
        key: ItemKey {
            uid: "weekly".into(),
            recurrence_id: Some("20261109T080000Z".into()),
        },
        kind: ItemKind::Exception,
        instance: Some("weekly_20261109T080000Z".into()),
        event: Event {
            title: "Standup (moved)".into(),
            when: When::Timed {
                start,
                end: start + 900_000,
                timezone: "Europe/Berlin".into(),
            },
            details: Details {
                occurrence: Occurrence::Instance,
                series_id: "weekly".into(),
                original_start_ms: Some(ms("2026-11-09T08:00:00Z")),
                etag: "\"e1\"".into(),
                role: Role::Organizer,
                ..Details::default()
            },
        },
    }
}

fn removed_16th() -> ItemKey {
    ItemKey {
        uid: "weekly".into(),
        recurrence_id: Some("20261116T080000Z".into()),
    }
}

fn update(coverage: Coverage, items: Vec<CalendarItem>, removed: Vec<ItemKey>) -> CalendarUpdate {
    let mut update = calendar("primary", "Work", vec![]);
    update.coverage = Some(coverage);
    for item in &items {
        if matches!(item.kind, ItemKind::Master { .. }) {
            update.objects.push(ObjectInfo {
                uid: item.key.uid.clone(),
                revision: Some(item.event.details.etag.clone()),
                handle: item.key.uid.clone(),
                raw: None,
            });
        }
    }
    update.items = items;
    update.removed = removed;
    update.cursor = cursor(&format!("c{}", update.items.len()));
    update
}

/// Applies `update` as the engine's window refresh of `range`.
fn apply(
    store: &mut SqliteStore,
    account: AccountId,
    range: CalendarRange,
    update: CalendarUpdate,
) {
    let mut sync = store.begin_calendar_sync(account, range).unwrap();
    sync.window = true;
    assert!(store.apply_calendar_sync(&sync, &[update]).unwrap());
}

/// The week as the app reads it: (start in UTC, title, uid).
fn shown(store: &SqliteStore, range: &CalendarRange) -> Vec<(String, String, String)> {
    let mut events: Vec<_> = store
        .calendar_events(
            range.start_ms,
            range.end_ms,
            &range.start_date,
            &range.end_date,
        )
        .unwrap()
        .into_iter()
        .map(|(_, e)| {
            let When::Timed { start, .. } = e.when else {
                panic!("timed")
            };
            (
                jiff::Timestamp::from_millisecond(start)
                    .unwrap()
                    .to_string(),
                e.title,
                e.uid,
            )
        })
        .collect();
    events.sort();
    events
}

fn row(start: &str, title: &str, uid: &str) -> (String, String, String) {
    (start.into(), title.into(), uid.into())
}

/// A window fill with the master, its exception and its removed occurrence.
fn filled() -> (SqliteStore, AccountId, i64) {
    let mut store = SqliteStore::in_memory().unwrap();
    let account = store.add_account(&gmail_account(1)).unwrap();
    apply(
        &mut store,
        account,
        november(),
        update(
            Coverage::Window,
            vec![standup("Standup"), moved()],
            vec![removed_16th()],
        ),
    );
    let calendar = store.calendars().unwrap()[0].id;
    (store, account, calendar)
}

fn november_shown() -> Vec<(String, String, String)> {
    vec![
        row("2026-11-02T08:00:00Z", "Standup", "weekly_20261102T080000Z"),
        row(
            "2026-11-09T10:00:00Z",
            "Standup (moved)",
            "weekly_20261109T080000Z",
        ),
        row("2026-11-23T08:00:00Z", "Standup", "weekly_20261123T080000Z"),
        row("2026-11-30T08:00:00Z", "Standup", "weekly_20261130T080000Z"),
    ]
}

#[test]
fn a_master_shows_its_occurrences_and_an_exception_or_removal_replaces_one() {
    let (store, _, _) = filled();
    assert_eq!(shown(&store, &november()), november_shown());
    // An occurrence card has its own id, the same on every read, and opens as the instance.
    let ids = |store: &SqliteStore| {
        let range = november();
        store
            .calendar_events(
                range.start_ms,
                range.end_ms,
                &range.start_date,
                &range.end_date,
            )
            .unwrap()
            .into_iter()
            .map(|(id, e)| (id, e.uid))
            .collect::<Vec<_>>()
    };
    let first = ids(&store);
    assert_eq!(first, ids(&store));
    let (id, _) = first
        .iter()
        .find(|(_, uid)| uid == "weekly_20261123T080000Z")
        .unwrap();
    assert!(*id < 0);
    assert_eq!(
        first.iter().filter(|(i, _)| i == id).count(),
        1,
        "{first:?}"
    );
    let card = store.calendar_event(*id).unwrap();
    assert_eq!(card.uid, "weekly_20261123T080000Z");
    assert_eq!(card.details.series_id, "weekly");
    assert_eq!(card.details.occurrence, Occurrence::Instance);
    assert_eq!(
        card.details.original_start_ms,
        Some(ms("2026-11-23T08:00:00Z"))
    );
    assert_eq!(card.details.etag, "\"m1\"");
    // The master itself is no card.
    let master: i64 = store
        .conn
        .query_row(
            "SELECT id FROM calendar_items WHERE kind = 'master'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(store.calendar_event(master).is_err());
}

#[test]
fn a_removed_occurrence_stays_hidden_when_its_master_changes_in_a_delta() {
    let (mut store, account, _) = filled();
    apply(
        &mut store,
        account,
        november(),
        update(Coverage::Delta, vec![standup("Team standup")], vec![]),
    );
    let mut expected = november_shown();
    for row in &mut expected {
        if row.1 == "Standup" {
            row.1 = "Team standup".into();
        }
    }
    assert_eq!(shown(&store, &november()), expected);
    // The next window snapshot sends the removal again; one that does not brings it back.
    apply(
        &mut store,
        account,
        november(),
        update(Coverage::Window, vec![standup("Standup")], vec![]),
    );
    assert_eq!(
        shown(&store, &november()).len(),
        5,
        "the exception and the removal were swept"
    );
}

#[test]
fn server_instance_rows_for_a_uid_with_a_master_are_ignored() {
    let mut store = SqliteStore::in_memory().unwrap();
    let account = store.add_account(&gmail_account(1)).unwrap();
    // Rows of an older read: keyed by the series, and (from the schema-14 upgrade) by their own
    // id. Both are outside the window that the next sync sweeps.
    let mut december = moved();
    december.kind = ItemKind::ServerInstance;
    december.key.recurrence_id = Some("20261207T080000Z".into());
    december.instance = Some("weekly_20261207T080000Z".into());
    december.event.title = "Old copy".into();
    december.event.when = When::Timed {
        start: ms("2026-12-07T08:00:00Z"),
        end: ms("2026-12-07T08:15:00Z"),
        timezone: "Europe/Berlin".into(),
    };
    let mut fallback = december.clone();
    fallback.key = key("weekly_20261214T080000Z");
    fallback.instance = Some("weekly_20261214T080000Z".into());
    fallback.event.when = When::Timed {
        start: ms("2026-12-14T08:00:00Z"),
        end: ms("2026-12-14T08:15:00Z"),
        timezone: "Europe/Berlin".into(),
    };
    fallback.event.details.original_start_ms = Some(ms("2026-12-14T08:00:00Z"));
    let december_range = CalendarRange {
        start_ms: ms("2026-12-01T00:00:00Z"),
        end_ms: ms("2027-01-01T00:00:00Z"),
        start_date: "2026-12-01".into(),
        end_date: "2027-01-01".into(),
    };
    apply(
        &mut store,
        account,
        december_range.clone(),
        update(Coverage::Window, vec![december, fallback], vec![]),
    );
    assert_eq!(shown(&store, &december_range).len(), 2);
    // The series becomes known in a read of November and of December.
    let mut range = november();
    range.end_ms = december_range.end_ms;
    range.end_date = december_range.end_date.clone();
    apply(
        &mut store,
        account,
        range,
        update(Coverage::Delta, vec![standup("Standup")], vec![]),
    );
    let december_titles: Vec<String> = shown(&store, &december_range)
        .into_iter()
        .map(|(start, title, _)| format!("{start} {title}"))
        .collect();
    assert_eq!(
        december_titles,
        [
            "2026-12-07T08:00:00Z Standup",
            "2026-12-14T08:00:00Z Standup",
            "2026-12-21T08:00:00Z Standup",
            "2026-12-28T08:00:00Z Standup",
        ]
    );
}

#[test]
fn a_window_snapshot_sweeps_a_series_that_started_before_it_and_keeps_an_ended_one() {
    let (mut store, account, _) = filled();
    // A series that ended in October: its span is before the window.
    let mut ended = standup("Ended");
    ended.key = key("ended");
    ended.instance = Some("ended".into());
    ended.kind = ItemKind::Master {
        recurrence: Recurrence::Rule {
            rrule: vec!["FREQ=WEEKLY;UNTIL=20261020T000000Z".into()],
            rdate: vec![],
            exdate: vec![],
        },
    };
    apply(
        &mut store,
        account,
        november(),
        update(Coverage::Delta, vec![ended], vec![]),
    );
    apply(
        &mut store,
        account,
        november(),
        update(Coverage::Window, vec![], vec![]),
    );
    assert_eq!(shown(&store, &november()), []);
    let masters: Vec<String> = store
        .conn
        .prepare("SELECT uid FROM calendar_items WHERE kind = 'master'")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(masters, ["ended"]);
    let occurrences: i64 = store
        .conn
        .query_row("SELECT count(*) FROM calendar_occurrences", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(occurrences, 0);
}

#[test]
fn a_week_read_outside_the_window_keeps_the_windows_occurrences() {
    let (mut store, account, _) = filled();
    let week = CalendarRange {
        start_ms: ms("2027-03-01T00:00:00Z"),
        end_ms: ms("2027-03-08T00:00:00Z"),
        start_date: "2027-03-01".into(),
        end_date: "2027-03-08".into(),
    };
    let sync = store.begin_calendar_sync(account, week.clone()).unwrap();
    let mut read = update(Coverage::Window, vec![standup("Standup")], vec![]);
    read.cursor = None;
    assert!(store.apply_calendar_sync(&sync, &[read]).unwrap());
    assert_eq!(shown(&store, &november()), november_shown());
    assert_eq!(
        shown(&store, &week),
        [row(
            "2027-03-01T08:00:00Z",
            "Standup",
            "weekly_20270301T080000Z"
        )]
    );
}

/// Review 1, MEDIUM 1: a week read is a snapshot of one week, and Google's answer for it need
/// not hold a series without an occurrence there. It never sweeps a master: the series keeps
/// its occurrences in every other week.
#[test]
fn a_week_read_without_the_master_keeps_the_series() {
    let (mut store, account, _) = filled();
    let week = CalendarRange {
        start_ms: ms("2027-03-01T00:00:00Z"),
        end_ms: ms("2027-03-08T00:00:00Z"),
        start_date: "2027-03-01".into(),
        end_date: "2027-03-08".into(),
    };
    let sync = store.begin_calendar_sync(account, week).unwrap();
    let mut read = update(Coverage::Window, vec![], vec![]);
    read.cursor = None;
    assert!(store.apply_calendar_sync(&sync, &[read]).unwrap());
    assert_eq!(shown(&store, &november()), november_shown());
    // A window snapshot without the master still removes the series, with its exception.
    apply(
        &mut store,
        account,
        november(),
        update(Coverage::Window, vec![], vec![]),
    );
    assert_eq!(shown(&store, &november()), []);
}

/// Review 1, MEDIUM 2: a series deleted on the server takes its exceptions with it, also when
/// the delta names the master only.
#[test]
fn a_deleted_series_leaves_no_exception() {
    let (mut store, account, _) = filled();
    apply(
        &mut store,
        account,
        november(),
        update(Coverage::Delta, vec![], vec![key("weekly")]),
    );
    assert_eq!(shown(&store, &november()), []);
    let rows: i64 = store
        .conn
        .query_row("SELECT count(*) FROM calendar_items", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rows, 0);
}

/// Re-review 1, LOW 2: one delta that removes a master and brings an exception of that series
/// keeps the exception: the removal takes only the rows of older reads.
#[test]
fn a_delta_that_removes_a_master_keeps_its_exception_in_the_same_delta() {
    let (mut store, account, _) = filled();
    let mut kept = moved();
    kept.event.details.etag = "\"e2\"".into();
    apply(
        &mut store,
        account,
        november(),
        update(Coverage::Delta, vec![kept], vec![key("weekly")]),
    );
    assert_eq!(
        shown(&store, &november()),
        [row(
            "2026-11-09T10:00:00Z",
            "Standup (moved)",
            "weekly_20261109T080000Z",
        )]
    );
}

/// Review 1, MEDIUM 3: a refused change of an occurrence that had no row gives back no row,
/// so the occurrence follows its master again: a later rename of the series shows on it.
#[test]
fn a_refused_change_of_an_occurrence_leaves_no_copy_of_it() {
    let renamed = || {
        let mut expected = november_shown();
        for row in &mut expected {
            if row.1 == "Standup" {
                row.1 = "Team standup".into();
            }
        }
        expected
    };
    // A "This" edit.
    let (mut store, account, calendar) = filled();
    let mut edited = occurrence(&store, "weekly_20261123T080000Z");
    edited.title = "Planning".into();
    let edit = Change::Edit(EventEdit {
        title: Some("Planning".into()),
        when: None,
        guests: vec![],
        removed_guests: vec![],
        add_meet: false,
    });
    store
        .queue_calendar_action(
            calendar,
            &action("r1", &edited.uid, Scope::This, edit),
            LocalChange::Save(std::slice::from_ref(&edited)),
        )
        .unwrap();
    let id = first_due(&store, account);
    store
        .finish_calendar_action(id, ActionEnd::Rejected)
        .unwrap();
    apply(
        &mut store,
        account,
        november(),
        update(Coverage::Delta, vec![standup("Team standup")], vec![]),
    );
    assert_eq!(shown(&store, &november()), renamed());

    // An answer for the following occurrences.
    let (mut store, account, calendar) = filled();
    store
        .queue_calendar_action(
            calendar,
            &action(
                "r2",
                "weekly_20261123T080000Z",
                Scope::Following,
                Change::Answer(Rsvp::Yes),
            ),
            LocalChange::Series {
                uid: "weekly_20261123T080000Z",
                series: Some("weekly"),
                following: Some(ms("2026-11-23T08:00:00Z")),
                answer: Some(Rsvp::Yes),
            },
        )
        .unwrap();
    let id = first_due(&store, account);
    store
        .finish_calendar_action(id, ActionEnd::Rejected)
        .unwrap();
    apply(
        &mut store,
        account,
        november(),
        update(Coverage::Delta, vec![standup("Team standup")], vec![]),
    );
    assert_eq!(shown(&store, &november()), renamed());
}

/// Review 1, LOW 6: a series too frequent for the whole window (5,000 occurrences at most)
/// keeps those around now, not those at the window's start.
#[test]
fn an_hourly_series_shows_in_the_current_week() {
    let mut store = SqliteStore::in_memory().unwrap();
    let account = store.add_account(&gmail_account(1)).unwrap();
    let mut hourly = standup("Ping");
    hourly.kind = ItemKind::Master {
        recurrence: Recurrence::Rule {
            rrule: vec!["FREQ=HOURLY".into()],
            rdate: vec![],
            exdate: vec![],
        },
    };
    hourly.event.when = When::Timed {
        start: ms("1990-01-01T00:00:00Z"),
        end: ms("1990-01-01T00:15:00Z"),
        timezone: "UTC".into(),
    };
    let now = jiff::Timestamp::now().as_millisecond();
    let day = 86_400_000;
    let midnight = now - now.rem_euclid(day);
    let date = |ms: i64| {
        jiff::Timestamp::from_millisecond(ms)
            .unwrap()
            .strftime("%Y-%m-%d")
            .to_string()
    };
    let range = |from: i64, to: i64| CalendarRange {
        start_ms: from,
        end_ms: to,
        start_date: date(from),
        end_date: date(to),
    };
    let window = range(midnight - 400 * day, midnight + 800 * day);
    apply(
        &mut store,
        account,
        window,
        update(Coverage::Window, vec![hourly], vec![]),
    );
    let week = range(midnight, midnight + 7 * day);
    let count = store
        .calendar_events(week.start_ms, week.end_ms, &week.start_date, &week.end_date)
        .unwrap()
        .len();
    assert_eq!(count, 7 * 24);
}

fn action(request: &str, uid: &str, scope: Scope, change: Change) -> EventAction {
    EventAction {
        request: request.into(),
        calendar: "primary".into(),
        uid: uid.into(),
        etag: "\"m1\"".into(),
        series: Some("weekly".into()),
        scope,
        change,
    }
}

fn occurrence(store: &SqliteStore, uid: &str) -> CalendarEvent {
    let range = november();
    store
        .calendar_events(
            range.start_ms,
            range.end_ms,
            &range.start_date,
            &range.end_date,
        )
        .unwrap()
        .into_iter()
        .map(|(_, e)| e)
        .find(|e| e.uid == uid)
        .unwrap()
}

fn first_due(store: &SqliteStore, account: AccountId) -> i64 {
    match store.next_calendar_action(account, i64::MAX).unwrap() {
        crate::calendar_queue::NextAction::Due(action) => action.id,
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_edit_of_one_occurrence_shows_at_once_and_a_refusal_gives_it_back() {
    let (mut store, account, calendar) = filled();
    let mut edited = occurrence(&store, "weekly_20261123T080000Z");
    edited.title = "Planning".into();
    let edit = Change::Edit(EventEdit {
        title: Some("Planning".into()),
        when: None,
        guests: vec![],
        removed_guests: vec![],
        add_meet: false,
    });
    store
        .queue_calendar_action(
            calendar,
            &action("r1", &edited.uid, Scope::This, edit),
            LocalChange::Save(std::slice::from_ref(&edited)),
        )
        .unwrap();
    let mut expected = november_shown();
    expected[2].1 = "Planning".into();
    assert_eq!(shown(&store, &november()), expected);
    // A sync while the edit waits keeps it.
    apply(
        &mut store,
        account,
        november(),
        update(
            Coverage::Window,
            vec![standup("Standup"), moved()],
            vec![removed_16th()],
        ),
    );
    assert_eq!(shown(&store, &november()), expected);
    let id = first_due(&store, account);
    store
        .finish_calendar_action(id, ActionEnd::Rejected)
        .unwrap();
    assert_eq!(shown(&store, &november()), november_shown());
}

#[test]
fn a_deleted_occurrence_is_hidden_at_once_and_after_the_provider_took_it() {
    let (mut store, account, calendar) = filled();
    store
        .queue_calendar_action(
            calendar,
            &action("r1", "weekly_20261123T080000Z", Scope::This, Change::Delete),
            LocalChange::Series {
                uid: "weekly_20261123T080000Z",
                series: None,
                following: None,
                answer: None,
            },
        )
        .unwrap();
    let mut expected = november_shown();
    expected.remove(2);
    assert_eq!(shown(&store, &november()), expected);
    let id = first_due(&store, account);
    store
        .finish_calendar_action(id, ActionEnd::Applied(None))
        .unwrap();
    assert_eq!(shown(&store, &november()), expected);
    assert!(matches!(
        store.next_calendar_action(account, i64::MAX).unwrap(),
        crate::calendar_queue::NextAction::Idle
    ));
}

#[test]
fn an_answer_for_the_series_and_a_delete_of_the_following_occurrences() {
    let (mut store, account, calendar) = filled();
    store
        .queue_calendar_action(
            calendar,
            &action(
                "r1",
                "weekly_20261102T080000Z",
                Scope::All,
                Change::Answer(Rsvp::No),
            ),
            LocalChange::Series {
                uid: "weekly_20261102T080000Z",
                series: Some("weekly"),
                following: None,
                answer: Some(Rsvp::No),
            },
        )
        .unwrap();
    let range = november();
    let answers: Vec<_> = store
        .calendar_events(
            range.start_ms,
            range.end_ms,
            &range.start_date,
            &range.end_date,
        )
        .unwrap()
        .into_iter()
        .map(|(_, e)| e.details.response)
        .collect();
    assert_eq!(answers, [Some(Rsvp::No); 4], "{answers:?}");
    let id = first_due(&store, account);
    store
        .finish_calendar_action(id, ActionEnd::Rejected)
        .unwrap();
    assert_eq!(shown(&store, &november()), november_shown());
    // The series keeps its rules through the answer and its roll back: a delta that makes its
    // occurrences again still finds them.
    apply(
        &mut store,
        account,
        november(),
        update(Coverage::Delta, vec![], vec![removed_16th()]),
    );
    assert_eq!(shown(&store, &november()), november_shown());

    store
        .queue_calendar_action(
            calendar,
            &action(
                "r2",
                "weekly_20261123T080000Z",
                Scope::Following,
                Change::Delete,
            ),
            LocalChange::Series {
                uid: "weekly_20261123T080000Z",
                series: Some("weekly"),
                following: Some(ms("2026-11-23T08:00:00Z")),
                answer: None,
            },
        )
        .unwrap();
    assert_eq!(shown(&store, &november()), november_shown()[..2]);
    let id = first_due(&store, account);
    store
        .finish_calendar_action(id, ActionEnd::Rejected)
        .unwrap();
    assert_eq!(shown(&store, &november()), november_shown());
}

/// A master's span (its row's times) runs to the end of its last occurrence when its rules
/// end, so a snapshot of a later window does not sweep it; it is open otherwise.
#[test]
fn a_finite_series_spans_to_its_last_occurrence() {
    let span = |when: &When, rule: &str| {
        crate::calendar_series::span(
            "s",
            when,
            &Recurrence::Rule {
                rrule: vec![rule.into()],
                rdate: vec![],
                exdate: vec!["20260112T080000Z".into()],
            },
        )
    };
    let monday = When::Timed {
        start: ms("2026-01-05T08:00:00Z"),
        end: ms("2026-01-05T08:15:00Z"),
        timezone: "Europe/Berlin".into(),
    };
    let end = |when: When| match when {
        When::Timed { end, .. } => jiff::Timestamp::from_millisecond(end).unwrap().to_string(),
        When::AllDay { end, .. } => end,
    };
    // Ten Mondays, one of them excluded: the tenth is 2026-03-09 (09:00 in Berlin).
    assert_eq!(
        end(span(&monday, "FREQ=WEEKLY;COUNT=10")),
        "2026-03-09T08:15:00Z"
    );
    assert_eq!(
        end(span(&monday, "FREQ=WEEKLY;UNTIL=20260302T080000Z")),
        "2026-03-02T08:15:00Z"
    );
    assert_eq!(end(span(&monday, "FREQ=WEEKLY")), "4000-01-01T00:00:00Z");
    // The 29th of February, five times: until 2044.
    let leap = When::AllDay {
        start: "2028-02-29".into(),
        end: "2028-03-01".into(),
    };
    assert_eq!(
        end(span(&leap, "FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=29;COUNT=5")),
        "2044-03-01"
    );
}

/// A series of events that end when they start shows each occurrence, also when the rule
/// leaves only one.
#[test]
fn a_series_of_no_length_shows_its_occurrences() {
    let start = ms("2026-11-23T08:00:00Z");
    for (rule, shows) in [
        (
            "FREQ=WEEKLY;BYDAY=MO",
            &["2026-11-23T08:00:00Z", "2026-11-30T08:00:00Z"][..],
        ),
        ("FREQ=WEEKLY;COUNT=1", &["2026-11-23T08:00:00Z"][..]),
    ] {
        let mut store = SqliteStore::in_memory().unwrap();
        let account = store.add_account(&gmail_account(1)).unwrap();
        let mut master = standup("Pills");
        master.kind = ItemKind::Master {
            recurrence: Recurrence::Rule {
                rrule: vec![rule.into()],
                rdate: vec![],
                exdate: vec![],
            },
        };
        master.event.when = When::Timed {
            start,
            end: start,
            timezone: "Europe/Berlin".into(),
        };
        apply(
            &mut store,
            account,
            november(),
            update(Coverage::Window, vec![master], vec![]),
        );
        let starts: Vec<String> = shown(&store, &november())
            .into_iter()
            .map(|(start, _, _)| start)
            .collect();
        assert_eq!(starts, shows, "{rule}");
    }
}

/// Re-review 1, LOW 4: the week reads an occurrence that starts in it and ends more than a
/// day after it (the scan's bound holds the longest series length): a 10-day all-day event and
/// a 72 h timed one.
#[test]
fn a_long_occurrence_shows_in_the_week_it_starts() {
    let mut store = SqliteStore::in_memory().unwrap();
    let account = store.add_account(&gmail_account(1)).unwrap();
    let master = |uid: &str, title: &str, rule: &str, when: When| CalendarItem {
        key: key(uid),
        kind: ItemKind::Master {
            recurrence: Recurrence::Rule {
                rrule: vec![rule.into()],
                rdate: vec![],
                exdate: vec![],
            },
        },
        instance: Some(uid.into()),
        event: Event {
            title: title.into(),
            when,
            details: Details {
                etag: format!("\"{uid}1\""),
                role: Role::Organizer,
                ..Details::default()
            },
        },
    };
    let trip = master(
        "trip",
        "Trip",
        "FREQ=YEARLY",
        When::AllDay {
            start: "2026-07-01".into(),
            end: "2026-07-11".into(),
        },
    );
    let start = ms("2027-06-06T10:00:00Z");
    let shift = master(
        "shift",
        "Shift",
        "FREQ=WEEKLY",
        When::Timed {
            start,
            end: start + 72 * 3_600_000,
            timezone: "UTC".into(),
        },
    );
    let summer = CalendarRange {
        start_ms: ms("2027-06-01T00:00:00Z"),
        end_ms: ms("2027-08-01T00:00:00Z"),
        start_date: "2027-06-01".into(),
        end_date: "2027-08-01".into(),
    };
    apply(
        &mut store,
        account,
        summer,
        update(Coverage::Window, vec![trip, shift], vec![]),
    );
    // Monday 28 June to Monday 5 July 2027: the trip from 1 July to 10 July, the shift from
    // Sunday 27 June and from Sunday 4 July (to 7 July).
    let mut titles: Vec<String> = store
        .calendar_events(
            ms("2027-06-28T00:00:00Z"),
            ms("2027-07-05T00:00:00Z"),
            "2027-06-28",
            "2027-07-05",
        )
        .unwrap()
        .into_iter()
        .map(|(_, e)| e.title)
        .collect();
    titles.sort();
    assert_eq!(titles, ["Shift", "Shift", "Trip"]);
}

/// The week query stays inside its budget (5 ms) over the engine's window of daily
/// series (about 32,000 occurrences): it reads the week's occurrences, not every later one.
#[test]
fn a_week_query_over_30_000_occurrences_takes_under_5_ms() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = SqliteStore::open(dir.path().join("mail.sqlite")).unwrap();
    let account = store.add_account(&gmail_account(1)).unwrap();
    // 30 daily series from January 2026 to the end of the window.
    let masters: Vec<CalendarItem> = (0..30)
        .map(|i| {
            let mut master = standup(&format!("Series {i}"));
            master.key = key(&format!("s{i}"));
            master.instance = Some(format!("s{i}"));
            master.kind = ItemKind::Master {
                recurrence: Recurrence::Rule {
                    rrule: vec!["FREQ=DAILY".into()],
                    rdate: vec![],
                    exdate: vec![],
                },
            };
            master
        })
        .collect();
    let window = CalendarRange {
        start_ms: ms("2025-11-01T00:00:00Z"),
        end_ms: ms("2028-12-01T00:00:00Z"),
        start_date: "2025-11-01".into(),
        end_date: "2028-12-01".into(),
    };
    apply(
        &mut store,
        account,
        window,
        update(Coverage::Window, masters, vec![]),
    );
    let rows: i64 = store
        .conn
        .query_row("SELECT count(*) FROM calendar_occurrences", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert!(rows > 30_000, "{rows} occurrences");
    let (from, to) = (ms("2026-06-01T00:00:00Z"), ms("2026-06-08T00:00:00Z"));
    let mut timings = Vec::new();
    let mut shown = 0;
    for _ in 0..21 {
        let start = std::time::Instant::now();
        shown = store
            .calendar_events(from, to, "2026-06-01", "2026-06-08")
            .unwrap()
            .len();
        timings.push(start.elapsed());
    }
    timings.sort();
    eprintln!(
        "week query over {rows} occurrences ({shown} shown): median {:?}, p95 {:?}",
        timings[10], timings[19]
    );
    assert_eq!(shown, 210);
    assert!(
        timings[10].as_micros() < 5_000,
        "median {:?} over 5 ms",
        timings[10]
    );
}

#[test]
fn a_recurrence_id_reads_as_its_instant() {
    use crate::calendar_series::{rid_ms, rid_of};
    for (rid, at) in [
        ("20261109T080000Z", "2026-11-09T08:00:00Z"),
        ("20280229T235959Z", "2028-02-29T23:59:59Z"),
        ("19690101T000000Z", "1969-01-01T00:00:00Z"),
        ("20270314", "2027-03-14T00:00:00Z"),
    ] {
        assert_eq!(rid_ms(rid), Some(ms(at)), "{rid}");
        assert_eq!(rid_of(ms(at), rid.len() == 8).as_deref(), Some(rid));
    }
    for bad in [
        "",
        "2026",
        "20261309",
        "20270229",
        "20261109T246000Z",
        "20261109T080000",
        "2026110xT080000Z",
        "20261109T080000Z0",
    ] {
        assert_eq!(rid_ms(bad), None, "{bad}");
    }
}

/// The Standup series on a Fastmail calendar: CalDAV items have no `instance`, so the week
/// shows the moved occurrence under the object's uid.
fn caldav_filled() -> (SqliteStore, AccountId, i64) {
    let mut store = SqliteStore::in_memory().unwrap();
    let account = store
        .add_account(&Account {
            profile: ProfileId::Fastmail,
            ..imap_account(1)
        })
        .unwrap();
    let mut items = vec![standup("Standup"), moved()];
    for item in &mut items {
        item.instance = None;
    }
    apply(
        &mut store,
        account,
        november(),
        update(Coverage::Window, items, vec![removed_16th()]),
    );
    let calendar = store.calendars().unwrap()[0].id;
    (store, account, calendar)
}

fn rename(title: &str) -> Change {
    Change::Edit(EventEdit {
        title: Some(title.into()),
        when: None,
        guests: vec![],
        removed_guests: vec![],
        add_meet: false,
    })
}

fn rows(store: &SqliteStore) -> Vec<(String, String, String, String)> {
    store
        .conn
        .prepare("SELECT uid, recurrence_id, state, event FROM calendar_items ORDER BY id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

/// The master row and each exception row of `weekly`: (RECURRENCE-ID, state, title).
fn series_rows(store: &SqliteStore) -> Vec<(String, String, String)> {
    rows(store)
        .into_iter()
        .filter(|(uid, _, _, _)| uid == "weekly")
        .map(|(_, rid, state, event)| {
            let event: serde_json::Value = serde_json::from_str(&event).unwrap();
            (rid, state, event["title"].as_str().unwrap().to_owned())
        })
        .collect()
}

/// The items of the object `weekly` in `copy`: (RECURRENCE-ID, title).
fn weekly(store: &SqliteStore, calendar: i64, copy: ObjectCopy) -> Vec<(Option<String>, String)> {
    let (_, items) = store
        .calendar_object(calendar, "weekly", copy)
        .unwrap()
        .unwrap();
    (items.into_iter())
        .map(|i| (i.key.recurrence_id, i.event.title))
        .collect()
}

/// A CalDAV exception has its own event id, `<uid>_<RECURRENCE-ID>`, as the occurrence it
/// replaces. A rename and then a delete of the moved occurrence change only that
/// occurrence: the master row stays as it was, each change is queued with the occurrence's
/// key, and `Sent` holds the exception as it was before the first of them.
#[test]
fn a_change_of_one_moved_caldav_occurrence_changes_only_that_occurrence() {
    let (mut store, account, calendar) = caldav_filled();
    assert_eq!(shown(&store, &november()), november_shown());
    let master = series_rows(&store)[0].clone();
    assert_eq!(master, ("".into(), "synced".into(), "Standup".into()));
    let moved = "weekly_20261109T080000Z";
    let mut renamed = occurrence(&store, moved);
    renamed.title = "Moved, renamed".into();
    store
        .queue_calendar_action(
            calendar,
            &action("r1", moved, Scope::This, rename("Moved, renamed")),
            LocalChange::Save(std::slice::from_ref(&renamed)),
        )
        .unwrap();
    let mut expected = november_shown();
    expected[1].1 = "Moved, renamed".into();
    assert_eq!(shown(&store, &november()), expected);
    store
        .queue_calendar_action(
            calendar,
            &action("r2", moved, Scope::This, Change::Delete),
            LocalChange::Series {
                uid: moved,
                series: None,
                following: None,
                answer: None,
            },
        )
        .unwrap();
    expected.remove(1);
    assert_eq!(shown(&store, &november()), expected);
    assert_eq!(series_rows(&store)[0], master);
    let occurrence_key = ItemKey {
        uid: "weekly".into(),
        recurrence_id: Some("20261109T080000Z".into()),
    };
    match store.next_calendar_action(account, i64::MAX).unwrap() {
        crate::calendar_queue::NextAction::Due(queued) => {
            assert_eq!(queued.action.request, "r1");
            assert_eq!(queued.key, occurrence_key);
        }
        other => panic!("{other:?}"),
    }
    let before = vec![
        (None, "Standup".to_owned()),
        (Some("20261109T080000Z".into()), "Standup (moved)".into()),
    ];
    assert_eq!(weekly(&store, calendar, ObjectCopy::Sent), before);
    assert_eq!(weekly(&store, calendar, ObjectCopy::Local), before[..1]);
    // A change of the whole series from an occurrence names that occurrence in the object.
    store
        .queue_calendar_action(
            calendar,
            &action("r3", "weekly_20261102T080000Z", Scope::All, Change::Delete),
            LocalChange::Series {
                uid: "weekly_20261102T080000Z",
                series: Some("weekly"),
                following: None,
                answer: None,
            },
        )
        .unwrap();
    let keys: Vec<_> = store
        .conn
        .prepare("SELECT request, uid, recurrence_id FROM calendar_actions ORDER BY id")
        .unwrap()
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(
        keys[2],
        ("r3".into(), "weekly".into(), "20261102T080000Z".into())
    );
    assert!(shown(&store, &november()).is_empty());
}

/// On CalDAV, "delete following" and "delete all" from the moved occurrence hide every
/// occurrence they delete on this computer: the master's own ones and the moved exception
/// The master row stays for "following" and is deleted for "all".
#[test]
fn caldav_deletes_of_following_and_all_hide_what_they_delete() {
    let moved = "weekly_20261109T080000Z";
    for scope in [Scope::Following, Scope::All] {
        let (mut store, _, calendar) = caldav_filled();
        let following = (scope == Scope::Following).then(|| ms("2026-11-09T08:00:00Z"));
        store
            .queue_calendar_action(
                calendar,
                &action("d1", moved, scope, Change::Delete),
                LocalChange::Series {
                    uid: moved,
                    series: Some("weekly"),
                    following,
                    answer: None,
                },
            )
            .unwrap();
        let expected = match scope {
            Scope::Following => november_shown()[..1].to_vec(),
            _ => Vec::new(),
        };
        assert_eq!(shown(&store, &november()), expected, "{scope:?}");
        let master = series_rows(&store)[0].1.clone();
        let deleted = if scope == Scope::All {
            "deleted"
        } else {
            "synced"
        };
        assert_eq!(master, deleted, "{scope:?}");
    }
}

/// A Google exception has its own id: a change of that one occurrence is queued with its key.
#[test]
fn a_change_of_one_moved_google_occurrence_is_queued_for_that_occurrence() {
    let (mut store, account, calendar) = filled();
    let mut renamed = occurrence(&store, "weekly_20261109T080000Z");
    renamed.title = "Moved, renamed".into();
    store
        .queue_calendar_action(
            calendar,
            &action(
                "r1",
                "weekly_20261109T080000Z",
                Scope::This,
                rename("Moved, renamed"),
            ),
            LocalChange::Save(std::slice::from_ref(&renamed)),
        )
        .unwrap();
    let mut expected = november_shown();
    expected[1].1 = "Moved, renamed".into();
    assert_eq!(shown(&store, &november()), expected);
    match store.next_calendar_action(account, i64::MAX).unwrap() {
        crate::calendar_queue::NextAction::Due(queued) => assert_eq!(
            queued.key,
            ItemKey {
                uid: "weekly".into(),
                recurrence_id: Some("20261109T080000Z".into()),
            }
        ),
        other => panic!("{other:?}"),
    }
}

const THE_9TH: &str = "20261109T080000Z";
const THE_23RD: &str = "20261123T080000Z";

/// The Standup series as a CalDAV object: with its text, whose EXDATEs name `deleted`.
fn caldav_object(mut items: Vec<CalendarItem>, deleted: &[&str]) -> CalendarUpdate {
    for item in &mut items {
        item.instance = None;
        if let ItemKind::Master {
            recurrence: Recurrence::Rule { exdate, .. },
        } = &mut item.kind
        {
            *exdate = deleted.iter().map(|rid| rid.to_string()).collect();
        }
    }
    let mut update = update(Coverage::Delta, items, vec![]);
    update.objects[0].raw = Some("BEGIN:VCALENDAR".into());
    update
}

/// Applies `object` as CalDAV sends it: a change since the cursor, or with no cursor (the first
/// read, and the one after a change of the person's went out) the whole window.
fn sync_object(store: &mut SqliteStore, account: AccountId, mut object: CalendarUpdate) {
    let sync = store.begin_calendar_sync(account, november()).unwrap();
    if sync.cursor("primary").is_none() {
        object.coverage = Some(Coverage::Window);
    }
    apply(store, account, november(), object);
}

fn caldav_series() -> (SqliteStore, AccountId, i64) {
    let mut store = SqliteStore::in_memory().unwrap();
    let account = store
        .add_account(&Account {
            profile: ProfileId::Fastmail,
            ..imap_account(1)
        })
        .unwrap();
    let first = caldav_object(vec![standup("Standup"), moved()], &["20261116T080000Z"]);
    sync_object(&mut store, account, first);
    assert_eq!(shown(&store, &november()), november_shown());
    let calendar = store.calendars().unwrap()[0].id;
    (store, account, calendar)
}

/// The starts of November's occurrences.
fn starts(store: &SqliteStore) -> Vec<String> {
    (shown(store, &november()).into_iter())
        .map(|(start, _, _)| start)
        .collect()
}

fn delete_one(store: &mut SqliteStore, calendar: i64, request: &str, uid: &str) {
    store
        .queue_calendar_action(
            calendar,
            &action(request, uid, Scope::This, Change::Delete),
            LocalChange::Series {
                uid,
                series: None,
                following: None,
                answer: None,
            },
        )
        .unwrap();
}

/// Another app puts a moved occurrence back: the object loses its override, and the
/// occurrence shows at its normal time. One that the object names in EXDATE is deleted.
#[test]
fn an_occurrence_put_back_by_another_app_follows_its_series() {
    for (deleted, expected) in [
        (&["20261116T080000Z"][..], Some("2026-11-09T08:00:00Z")),
        (&["20261116T080000Z", THE_9TH][..], None),
    ] {
        let (mut store, account, _) = caldav_series();
        let mut back = caldav_object(vec![standup("Standup")], deleted);
        back.removed = vec![moved().key];
        sync_object(&mut store, account, back);
        let ninth = (starts(&store).into_iter()).find(|s| s.starts_with("2026-11-09"));
        assert_eq!(ninth.as_deref(), expected);
    }
}

/// The person deletes an occurrence here, and another app brings it back later.
#[test]
fn an_occurrence_deleted_here_and_brought_back_elsewhere_shows() {
    let (mut store, account, calendar) = caldav_series();
    delete_one(&mut store, calendar, "d1", &format!("weekly_{THE_23RD}"));
    let id = first_due(&store, account);
    store
        .finish_calendar_action(id, ActionEnd::Applied(None))
        .unwrap();
    let items = || vec![standup("Standup"), moved()];
    let gone = caldav_object(items(), &["20261116T080000Z", THE_23RD]);
    sync_object(&mut store, account, gone);
    assert!(!starts(&store).contains(&"2026-11-23T08:00:00Z".to_owned()));
    let back = caldav_object(items(), &["20261116T080000Z"]);
    sync_object(&mut store, account, back);
    assert_eq!(shown(&store, &november()), november_shown());
}

/// The same for a provider that names each occurrence (Google): the organizer brings back the
/// one that the person deleted.
#[test]
fn an_occurrence_deleted_here_and_named_again_by_the_provider_shows() {
    let (mut store, account, calendar) = filled();
    delete_one(&mut store, calendar, "d1", "weekly_20261109T080000Z");
    let id = first_due(&store, account);
    store
        .finish_calendar_action(id, ActionEnd::Applied(None))
        .unwrap();
    let ninth = |store: &SqliteStore| starts(store).iter().any(|s| s.starts_with("2026-11-09"));
    assert!(!ninth(&store));
    let mut delta = |removed, items| {
        let changes = update(Coverage::Delta, items, removed);
        apply(&mut store, account, november(), changes);
        ninth(&store)
    };
    assert!(!delta(vec![moved().key], vec![]), "a read confirms it");
    assert!(delta(vec![], vec![moved()]), "the organizer brings it back");
}

/// The person deletes an occurrence and then changes the whole series. A sync that names the
/// deleted occurrence arrives before that change is out: the series keeps its old EXDATEs until
/// then, and the occurrence stays hidden.
#[test]
fn a_deleted_occurrence_stays_hidden_while_a_change_of_its_series_waits() {
    let (mut store, account, calendar) = caldav_series();
    delete_one(&mut store, calendar, "d1", &format!("weekly_{THE_23RD}"));
    let id = first_due(&store, account);
    store
        .finish_calendar_action(id, ActionEnd::Applied(None))
        .unwrap();
    store
        .queue_calendar_action(
            calendar,
            &action("a1", "weekly", Scope::All, Change::Answer(Rsvp::Yes)),
            LocalChange::Series {
                uid: "weekly",
                series: Some("weekly"),
                following: None,
                answer: Some(Rsvp::Yes),
            },
        )
        .unwrap();
    let the_23rd = "2026-11-23T08:00:00Z".to_owned();
    assert!(!starts(&store).contains(&the_23rd));
    let object = || {
        let items = vec![standup("Standup"), moved()];
        caldav_object(items, &["20261116T080000Z", THE_23RD])
    };
    sync_object(&mut store, account, object());
    assert!(!starts(&store).contains(&the_23rd));
    let id = first_due(&store, account);
    store
        .finish_calendar_action(id, ActionEnd::Applied(None))
        .unwrap();
    sync_object(&mut store, account, object());
    assert!(!starts(&store).contains(&the_23rd));
}

/// A delete of one occurrence meets a newer version of the series, and the person keeps
/// theirs: the occurrence stays hidden after the provider took it. Another occurrence that is
/// deleted while that waits keeps its row until its own delete is done.
#[test]
fn an_occurrence_deleted_in_a_conflict_stays_hidden_after_keep_mine() {
    let (mut store, account, calendar) = caldav_series();
    delete_one(&mut store, calendar, "d1", &format!("weekly_{THE_23RD}"));
    let mut remote = standup("Standup, renamed");
    remote.instance = None;
    let remote = CalendarObject {
        uid: "weekly".into(),
        revision: Some("\"m9\"".into()),
        handle: "weekly".into(),
        raw: Some("BEGIN:VCALENDAR".into()),
        master: Some(remote),
        overrides: vec![],
    };
    let id = first_due(&store, account);
    store
        .finish_calendar_action(id, ActionEnd::Conflict(Some(Box::new(remote))))
        .unwrap();
    store
        .keep_calendar_version(calendar, "weekly", "k1")
        .unwrap();
    delete_one(&mut store, calendar, "d2", &format!("weekly_{THE_9TH}"));
    let id = first_due(&store, account);
    store
        .finish_calendar_action(id, ActionEnd::Applied(None))
        .unwrap();
    assert_eq!(
        starts(&store),
        ["2026-11-02T08:00:00Z", "2026-11-30T08:00:00Z"]
    );
    let held = (series_rows(&store).into_iter()).find(|(rid, _, _)| rid == THE_9TH);
    assert_eq!(held.unwrap().1, "deleted");
}

/// The provider's copy in a conflict follows its own text: an override that went is no
/// deleted occurrence there either.
#[test]
fn an_override_that_goes_leaves_no_exdate_in_the_providers_copy() {
    let (mut store, account, calendar) = caldav_series();
    let uid = format!("weekly_{THE_23RD}");
    delete_one(&mut store, calendar, "d1", &uid);
    let (info, items) = store
        .calendar_object(calendar, "weekly", ObjectCopy::Sent)
        .unwrap()
        .unwrap();
    let (master, overrides) =
        (items.into_iter()).partition::<Vec<_>, _>(|i| i.key.recurrence_id.is_none());
    let remote = CalendarObject {
        uid: info.uid,
        revision: Some("\"m9\"".into()),
        handle: info.handle,
        raw: info.raw,
        master: master.into_iter().next(),
        overrides,
    };
    let id = first_due(&store, account);
    store
        .finish_calendar_action(id, ActionEnd::Conflict(Some(Box::new(remote))))
        .unwrap();
    let mut back = caldav_object(vec![standup("Standup")], &["20261116T080000Z"]);
    back.removed = vec![moved().key];
    sync_object(&mut store, account, back);
    let remote = store.calendar_conflicts().unwrap()[0].copies.remote.clone();
    let remote = remote.unwrap();
    assert!(remote.overrides.is_empty());
    let ItemKind::Master {
        recurrence: Recurrence::Rule { exdate, .. },
    } = remote.master.unwrap().kind
    else {
        panic!("a master");
    };
    assert_eq!(exdate, ["20261116T080000Z"]);
}
