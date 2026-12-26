use super::*;
use crate::calendar::{CalendarRange, CalendarUpdate, Details, RemoteEvent, When};
use hyperbox_core::contract::calendar::{
    CalendarCursor, CalendarInfo, CalendarItem, Coverage, Event, ItemKey, ItemKind, ObjectInfo,
    Occurrence,
};

fn week() -> CalendarRange {
    CalendarRange {
        start_ms: 100,
        end_ms: 200,
        start_date: "2026-11-09".into(),
        end_date: "2026-11-16".into(),
    }
}

fn timed(uid: &str, start: i64, end: i64) -> RemoteEvent {
    RemoteEvent {
        uid: uid.into(),
        recurrence_id: None,
        title: uid.into(),
        when: When::Timed {
            start,
            end,
            timezone: "UTC".into(),
        },
        details: Details::default(),
    }
}

fn full_day(uid: &str, start: &str, end: &str) -> RemoteEvent {
    RemoteEvent {
        uid: uid.into(),
        recurrence_id: None,
        title: uid.into(),
        when: When::AllDay {
            start: start.into(),
            end: end.into(),
        },
        details: Details::default(),
    }
}

/// The item a Google event becomes (contract v15): an occurrence of a known series is keyed by
/// the series and its RECURRENCE-ID, anything else by its own id.
pub(super) fn item(event: RemoteEvent) -> CalendarItem {
    let series = event.details.series_id.clone();
    let (key, kind) = match event.recurrence_id {
        Some(rid) if event.details.occurrence == Occurrence::Instance && !series.is_empty() => (
            ItemKey {
                uid: series,
                recurrence_id: Some(rid),
            },
            ItemKind::ServerInstance,
        ),
        _ => (
            key(&event.uid),
            if event.details.occurrence == Occurrence::Single {
                ItemKind::Single
            } else {
                ItemKind::ServerInstance
            },
        ),
    };
    CalendarItem {
        key,
        kind,
        instance: Some(event.uid),
        event: Event {
            title: event.title,
            when: event.when,
            details: event.details,
        },
    }
}

pub(super) fn key(uid: &str) -> ItemKey {
    ItemKey {
        uid: uid.into(),
        recurrence_id: None,
    }
}

pub(super) fn cursor(text: &str) -> Option<CalendarCursor> {
    Some(CalendarCursor(text.into()))
}

/// A complete `Window` snapshot of `events` that publishes no cursor.
pub(super) fn calendar(id: &str, name: &str, events: Vec<RemoteEvent>) -> CalendarUpdate {
    let mut update = CalendarUpdate::new(
        CalendarInfo {
            remote_id: id.into(),
            name: name.into(),
            primary: true,
            writable: true,
            ..Default::default()
        },
        1,
    );
    update.coverage = Some(Coverage::Window);
    update.items = events.into_iter().map(item).collect();
    for item in &update.items {
        if !update.objects.iter().any(|o| o.uid == item.key.uid) {
            let etag = &item.event.details.etag;
            update.objects.push(ObjectInfo {
                uid: item.key.uid.clone(),
                revision: (item.kind == ItemKind::Single && !etag.is_empty()).then(|| etag.clone()),
                handle: item.key.uid.clone(),
                raw: None,
            });
        }
    }
    update
}

pub(super) fn info(id: &str, name: &str, primary: bool) -> CalendarInfo {
    CalendarInfo {
        remote_id: id.into(),
        name: name.into(),
        primary,
        writable: true,
        ..Default::default()
    }
}

/// The published cursor of `remote` as text.
fn published<'a>(sync: &'a crate::calendar::CalendarSync, remote: &str) -> Option<&'a str> {
    sync.cursor(remote).map(|c| c.0.as_str())
}

fn saved_events(store: &SqliteStore, calendar: i64) -> Vec<(i64, String)> {
    store
        .calendar_events(0, 1000, "2026-11-01", "2026-12-01")
        .unwrap()
        .into_iter()
        .filter(|(_, e)| e.calendar == calendar)
        .map(|(id, e)| (id, e.uid))
        .collect()
}

#[test]
fn snapshot_reconciles_only_the_selected_account_and_week() {
    let mut store = SqliteStore::in_memory().unwrap();
    let work = store.add_account(&imap_account(1)).unwrap();
    let home = store.add_account(&gmail_account(2)).unwrap();
    let first = calendar(
        "primary",
        "Home",
        vec![
            timed("changed", 120, 124),
            timed("cancelled", 99, 120),
            full_day("holiday", "2026-11-14", "2026-11-17"),
        ],
    );
    let previous = CalendarRange {
        start_ms: 0,
        end_ms: 100,
        start_date: "2026-11-02".into(),
        end_date: "2026-11-09".into(),
    };
    let refresh = store.begin_calendar_sync(home, previous).unwrap();
    store
        .apply_calendar_sync(
            &refresh,
            &[calendar(
                "primary",
                "Home",
                vec![
                    timed("moved", 20, 55),
                    timed("previous", 60, 100),
                    full_day("previous holiday", "2026-11-08", "2026-11-09"),
                ],
            )],
        )
        .unwrap();
    let refresh = store.begin_calendar_sync(home, week()).unwrap();
    store
        .apply_calendar_sync(
            &refresh,
            &[
                first.clone(),
                calendar(
                    "old",
                    "Unsubscribed later",
                    vec![timed("private", 130, 145)],
                ),
            ],
        )
        .unwrap();
    let refresh = store.begin_calendar_sync(work, week()).unwrap();
    store.apply_calendar_sync(&refresh, &[first]).unwrap();

    let calendars = store.calendars().unwrap();
    let home_id = calendars
        .iter()
        .find(|c| c.account == home && c.name == "Home")
        .unwrap()
        .id;
    let work_id = calendars.iter().find(|c| c.account == work).unwrap().id;
    let before = saved_events(&store, home_id);
    let work_before = saved_events(&store, work_id);
    let current = calendar(
        "primary",
        "A new name",
        vec![timed("changed", 130, 160), timed("moved", 142, 195)],
    );
    let stale = store.begin_calendar_sync(home, week()).unwrap();
    let latest = store.begin_calendar_sync(home, week()).unwrap();
    assert!(store.apply_calendar_sync(&latest, &[current]).unwrap());
    assert!(!store.apply_calendar_sync(&stale, &[]).unwrap());
    let after = saved_events(&store, home_id);
    let keep: Vec<_> = before
        .into_iter()
        .filter(|(_, uid)| {
            matches!(
                uid.as_str(),
                "changed" | "moved" | "previous" | "previous holiday"
            )
        })
        .collect();
    assert_eq!(after, keep);
    let moved = store
        .calendar_events(100, 200, "2026-11-09", "2026-11-16")
        .unwrap();
    assert!(
        moved
            .iter()
            .any(|(_, e)| e.calendar == home_id && e.uid == "moved")
    );
    assert_eq!(saved_events(&store, work_id), work_before);
    let calendars = store.calendars().unwrap();
    assert_eq!(calendars.len(), 2);
    assert!(
        calendars
            .iter()
            .any(|c| c.id == home_id && c.name == "A new name")
    );
}

#[test]
fn interrupted_snapshot_keeps_the_last_committed_week_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.db");
    let mut store = SqliteStore::open(&path).unwrap();
    let account = store.add_account(&gmail_account(1)).unwrap();
    let refresh = store.begin_calendar_sync(account, week()).unwrap();
    store
        .apply_calendar_sync(
            &refresh,
            &[calendar(
                "primary",
                "Original",
                vec![timed("saved", 110, 130)],
            )],
        )
        .unwrap();
    let retry = store.begin_calendar_sync(account, week()).unwrap();
    let partial = calendar(
        "primary",
        "Renamed",
        vec![timed("new", 130, 140), timed("bad", 150, 149)],
    );
    assert!(store.apply_calendar_sync(&retry, &[partial]).is_err());
    drop(store);
    let mut store = SqliteStore::open(&path).unwrap();
    let old = &store.calendars().unwrap()[0];
    assert_eq!(old.name, "Original");
    assert_eq!(saved_events(&store, old.id)[0].1, "saved");
    assert_eq!(saved_events(&store, old.id).len(), 1);
    assert!(store.apply_calendar_sync(&retry, &[]).unwrap());
    assert!(store.calendars().unwrap().is_empty());
}

/// One cursor per calendar (contract v15): any range of the account finds it, a `Delta` moves it
/// on, a read of a week outside the window keeps it, and a stale writer changes nothing.
#[test]
fn calendar_cursors_advance_survive_restart_and_guard_concurrent_writers() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("calendar.db");
    let mut store = SqliteStore::open(&path).unwrap();
    let account = store.add_account(&gmail_account(1)).unwrap();

    let make = |coverage, token: &str, events| {
        let mut update = calendar("primary", "Personal", events);
        update.coverage = Some(coverage);
        update.cursor = cursor(token);
        update
    };
    let first = store.begin_calendar_sync(account, week()).unwrap();
    assert_eq!(published(&first, "primary"), None);
    let baseline = make(
        Coverage::Window,
        "seed",
        vec![timed("gone", 110, 120), timed("untouched", 150, 180)],
    );
    assert!(store.apply_calendar_sync(&first, &[baseline]).unwrap());
    drop(store);
    let mut store = SqliteStore::open(&path).unwrap();
    let timezone_change = CalendarRange {
        start_ms: 115,
        end_ms: 215,
        ..week()
    };
    let shifted = store.begin_calendar_sync(account, timezone_change).unwrap();
    assert_eq!(published(&shifted, "primary"), Some("seed"));

    // A week outside the window: its snapshot saves its events and keeps the window's cursor.
    let later_week = CalendarRange {
        start_ms: 200,
        end_ms: 300,
        start_date: "2026-11-16".into(),
        end_date: "2026-11-23".into(),
    };
    let other = store.begin_calendar_sync(account, later_week).unwrap();
    assert!(
        store
            .apply_calendar_sync(
                &other,
                &[calendar(
                    "primary",
                    "Personal",
                    vec![timed("later", 260, 280)]
                )]
            )
            .unwrap()
    );

    let one = store.begin_calendar_sync(account, week()).unwrap();
    let concurrent = store.begin_calendar_sync(account, week()).unwrap();
    assert_eq!(published(&one, "primary"), Some("seed"));
    let mut delta = make(Coverage::Delta, "advanced", vec![timed("added", 140, 150)]);
    delta.removed = vec![key("gone"), key("unknown")];
    assert!(store.apply_calendar_sync(&one, &[delta]).unwrap());
    // Same base cursor even though its request generation is higher.
    assert!(
        !store
            .apply_calendar_sync(
                &concurrent,
                &[make(
                    Coverage::Delta,
                    "stale",
                    vec![timed("gone", 110, 120)]
                )]
            )
            .unwrap()
    );
    let id = store.calendars().unwrap()[0].id;
    let names = |store: &SqliteStore| -> Vec<String> {
        saved_events(store, id)
            .into_iter()
            .map(|(_, name)| name)
            .collect()
    };
    assert_eq!(names(&store), ["untouched", "later", "added"]);

    let recovery = store.begin_calendar_sync(account, week()).unwrap();
    assert_eq!(published(&recovery, "primary"), Some("advanced"));
    let invalid = make(
        Coverage::Window,
        "uncommitted",
        vec![timed("invalid", 160, 159)],
    );
    assert!(store.apply_calendar_sync(&recovery, &[invalid]).is_err());
    // A delta that ends without a cursor is never applied.
    let recovery = store.begin_calendar_sync(account, week()).unwrap();
    let mut cut = make(Coverage::Delta, "unused", vec![]);
    cut.cursor = None;
    assert!(store.apply_calendar_sync(&recovery, &[cut]).is_err());
    drop(store);
    let mut store = SqliteStore::open(&path).unwrap();
    let recovery = store.begin_calendar_sync(account, week()).unwrap();
    assert_eq!(published(&recovery, "primary"), Some("advanced"));
    // A window snapshot removes what it did not see inside its window only.
    assert!(
        store
            .apply_calendar_sync(
                &recovery,
                &[make(Coverage::Window, "replacement", Vec::new())]
            )
            .unwrap()
    );
    assert_eq!(names(&store), ["later"]);
    let next = store.begin_calendar_sync(account, week()).unwrap();
    assert_eq!(published(&next, "primary"), Some("replacement"));
}

#[test]
fn suspended_draft_survives_restart_and_belongs_to_its_calendar() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.db");
    let mut store = SqliteStore::open(&path).unwrap();
    let account = store.add_account(&gmail_account(1)).unwrap();
    let calendar = store
        .save_calendar(account, &info("primary", "Work", true), 1)
        .unwrap();
    let other = store
        .save_calendar(account, &info("team", "Team", false), 2)
        .unwrap();
    let fields = r#"{"title":"Budget","time":"9:","requestId":"same-on-retry"}"#;
    store.save_workspace_draft(calendar, fields).unwrap();
    drop(store);
    let mut store = SqliteStore::open(&path).unwrap();
    // A rejected write or a stale dismissal from another calendar must keep the saved draft.
    assert!(store.save_workspace_draft(-1, "invalid target").is_err());
    store.save_workspace_draft(other, "").unwrap();
    assert_eq!(store.workspace_draft().unwrap().as_deref(), Some(fields));
    store.save_workspace_draft(calendar, "").unwrap();
    assert!(store.workspace_draft().unwrap().is_none());
    store.save_workspace_draft(calendar, fields).unwrap();
    store.remove_account(account).unwrap();
    assert!(store.workspace_draft().unwrap().is_none());
}

mod read_model;
mod series;
mod upgrade;
mod upgrade_15;
mod upgrade_17;
mod upgrade_20;
mod upgrade_21;

mod queue {
    use super::*;
    use crate::calendar::CalendarEvent;
    use crate::calendar_queue::{ActionEnd, LocalChange, NextAction as Next};
    use hyperbox_core::contract::calendar::{
        CalendarObject, Change, EventAction, EventEdit, ItemKey, NewEvent, Scope, Written,
    };
    use hyperbox_core::contract::store::ObjectCopy;

    /// The provider's answer to a write of the single event `uid`: its new version `etag`.
    fn written(uid: &str, etag: &str) -> Written {
        Written {
            revision: Some(etag.into()),
            handle: uid.into(),
            conference: None,
            items: vec![(
                ItemKey {
                    uid: uid.into(),
                    recurrence_id: None,
                },
                etag.into(),
            )],
            raw: None,
        }
    }

    fn action(request: &str, uid: &str, etag: &str, change: Change) -> EventAction {
        EventAction {
            request: request.into(),
            calendar: "primary".into(),
            uid: uid.into(),
            etag: etag.into(),
            series: None,
            scope: Scope::This,
            change,
        }
    }

    fn edit(title: &str) -> Change {
        Change::Edit(EventEdit {
            title: Some(title.into()),
            when: None,
            guests: Vec::new(),
            removed_guests: Vec::new(),
            add_meet: false,
        })
    }

    /// One synced event "review" (etag v1) in a fresh store.
    fn synced(store: &mut SqliteStore) -> (AccountId, i64) {
        let account = store.add_account(&gmail_account(1)).unwrap();
        let mut review = timed("review", 125, 145);
        review.details.etag = "v1".into();
        let sync = store.begin_calendar_sync(account, week()).unwrap();
        let mut update = calendar("primary", "Work", vec![review]);
        update.cursor = cursor("token");
        assert!(store.apply_calendar_sync(&sync, &[update]).unwrap());
        (account, store.calendars().unwrap()[0].id)
    }

    fn row(store: &SqliteStore, calendar: i64, uid: &str) -> Option<CalendarEvent> {
        store
            .calendar_events(0, 1000, "2026-11-01", "2026-12-01")
            .unwrap()
            .into_iter()
            .map(|(_, e)| e)
            .find(|e| e.calendar == calendar && e.uid == uid)
    }

    fn renamed(store: &SqliteStore, calendar: i64, title: &str) -> CalendarEvent {
        let mut event = row(store, calendar, "review").unwrap();
        event.title = title.into();
        event
    }

    fn first(store: &SqliteStore) -> AccountId {
        store.accounts().unwrap()[0].id
    }

    fn due(store: &SqliteStore) -> crate::calendar_queue::QueuedAction {
        match store.next_calendar_action(first(store), 0).unwrap() {
            Next::Due(action) => *action,
            other => panic!("expected a due action, got {other:?}"),
        }
    }

    /// An iTIP message from mail drops the calendar's cursor (the next
    /// read is full) only when its write deleted the object; a written object comes with the
    /// next changes.
    #[test]
    fn only_an_itip_delete_drops_the_cursor() {
        use hyperbox_core::contract::calendar::ItipMethod;
        let mut store = SqliteStore::in_memory().unwrap();
        let (account, cal) = synced(&mut store);
        let itip = |request: &str, method| {
            let change = Change::Itip {
                method,
                ics: String::new(),
                sender: "dalia@example.com".into(),
            };
            action(request, "review", "v1", change)
        };
        let cursor_of = |store: &mut SqliteStore| {
            let sync = store.begin_calendar_sync(account, week()).unwrap();
            published(&sync, "primary").map(str::to_owned)
        };
        store
            .queue_calendar_action(
                cal,
                &itip("reply", ItipMethod::Reply),
                LocalChange::Save(&[]),
            )
            .unwrap();
        let sent = due(&store);
        store
            .finish_calendar_action(sent.id, ActionEnd::Applied(Some(written("review", "v2"))))
            .unwrap();
        assert_eq!(
            cursor_of(&mut store).as_deref(),
            Some("token"),
            "a put keeps it"
        );

        store
            .queue_calendar_action(
                cal,
                &itip("cancel", ItipMethod::Cancel),
                LocalChange::Save(&[]),
            )
            .unwrap();
        let sent = due(&store);
        let deleted = Written {
            revision: None,
            items: Vec::new(),
            ..written("review", "")
        };
        store
            .finish_calendar_action(sent.id, ActionEnd::Applied(Some(deleted)))
            .unwrap();
        assert_eq!(cursor_of(&mut store), None, "a delete drops it");
    }

    /// An agent's event writes take the calendar editor's path: each local change and its
    /// queued action are one write. Cut off before the send (a crash, or offline), both stay
    /// after a restart, in order, and the synced event is not lost.
    #[test]
    fn queued_event_writes_survive_a_crash_before_they_are_sent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mail.db");
        let mut store = SqliteStore::open(&path).unwrap();
        let (_, cal) = synced(&mut store);
        let mut focus = renamed(&store, cal, "Focus");
        focus.uid = "focus".into();
        focus.details.etag = String::new();
        let create = Change::Create(NewEvent {
            id: "focus".into(),
            title: "Focus".into(),
            when: When::Timed {
                start: 125,
                end: 145,
                timezone: "UTC".into(),
            },
            guests: Vec::new(),
            add_meet: false,
            repeat: None,
        });
        store
            .queue_calendar_action(
                cal,
                &action("create", "focus", "", create),
                LocalChange::Save(&[focus]),
            )
            .unwrap();
        let review = renamed(&store, cal, "Review, moved");
        store
            .queue_calendar_action(
                cal,
                &action("rename", "review", "v1", edit("Review, moved")),
                LocalChange::Save(&[review]),
            )
            .unwrap();
        drop(store);

        let store = SqliteStore::open(&path).unwrap();
        assert_eq!(row(&store, cal, "focus").unwrap().title, "Focus");
        assert_eq!(row(&store, cal, "review").unwrap().title, "Review, moved");
        let next = due(&store);
        assert_eq!(
            next.action.request, "create",
            "the first write is sent first"
        );
        assert_eq!(next.attempts, 0);
    }

    #[test]
    fn a_queued_edit_shows_at_once_and_a_sync_keeps_it_until_it_is_sent() {
        let mut store = SqliteStore::in_memory().unwrap();
        let (account, cal) = synced(&mut store);
        let stale = store.begin_calendar_sync(account, week()).unwrap();
        let local = renamed(&store, cal, "Local title");
        store
            .queue_calendar_action(
                cal,
                &action("e1", "review", "v1", edit("Local title")),
                LocalChange::Save(&[local]),
            )
            .unwrap();
        assert_eq!(row(&store, cal, "review").unwrap().title, "Local title");
        // A sync that started before the change cannot write its older copy.
        let mut server = timed("review", 125, 145);
        server.details.etag = "v1".into();
        let mut old = calendar("primary", "Work", vec![server.clone()]);
        old.cursor = cursor("t2");
        assert!(!store.apply_calendar_sync(&stale, &[old.clone()]).unwrap());
        // An expired token gives a full snapshot: it must not erase or overwrite the change.
        let fresh = store.begin_calendar_sync(account, week()).unwrap();
        assert!(store.apply_calendar_sync(&fresh, &[old.clone()]).unwrap());
        let fresh = store.begin_calendar_sync(account, week()).unwrap();
        let mut empty = calendar("primary", "Work", Vec::new());
        empty.cursor = cursor("t3");
        assert!(store.apply_calendar_sync(&fresh, &[empty]).unwrap());
        assert_eq!(row(&store, cal, "review").unwrap().title, "Local title");
        // Sent: the change stays, with the provider's version, and a sync updates it again.
        let sent = due(&store);
        assert_eq!(sent.revision.as_deref(), Some("v1"));
        let stale = store.begin_calendar_sync(account, week()).unwrap();
        store
            .finish_calendar_action(sent.id, ActionEnd::Applied(Some(written("review", "v2"))))
            .unwrap();
        assert!(!store.apply_calendar_sync(&stale, &[old]).unwrap());
        let saved = row(&store, cal, "review").unwrap();
        assert_eq!(
            (saved.title.as_str(), saved.details.etag.as_str()),
            ("Local title", "v2")
        );
        assert!(matches!(
            store.next_calendar_action(first(&store), 0).unwrap(),
            Next::Idle
        ));
        let fresh = store.begin_calendar_sync(account, week()).unwrap();
        server.details.etag = "v3".into();
        server.title = "Changed elsewhere".into();
        let mut newer = calendar("primary", "Work", vec![server]);
        newer.coverage = Some(Coverage::Delta);
        newer.cursor = cursor("t4");
        assert!(store.apply_calendar_sync(&fresh, &[newer]).unwrap());
        assert_eq!(
            row(&store, cal, "review").unwrap().title,
            "Changed elsewhere"
        );
    }

    #[test]
    fn a_change_that_this_version_cannot_read_does_not_stop_the_others() {
        let mut store = SqliteStore::in_memory().unwrap();
        let (_, cal) = synced(&mut store);
        for (request, title) in [("e1", "First"), ("e2", "Second")] {
            let local = renamed(&store, cal, title);
            store
                .queue_calendar_action(
                    cal,
                    &action(request, "review", "v1", edit(title)),
                    LocalChange::Save(&[local]),
                )
                .unwrap();
        }
        let itip = Change::Itip {
            method: hyperbox_core::contract::calendar::ItipMethod::Request,
            ics: String::new(),
            sender: "dalia@example.com".into(),
        };
        store
            .queue_calendar_action(
                cal,
                &action("i1", "lunch", "", itip),
                LocalChange::Save(&[]),
            )
            .unwrap();
        // A newer version of Hyperbox made the first change.
        store
            .conn
            .execute(
                "UPDATE calendar_actions SET action = json_set(action, '$.change', json('{\"Later\":{}}'))
                 WHERE request = 'e1'",
                [],
            )
            .unwrap();
        let lunch = due(&store);
        assert_eq!(lunch.action.request, "i1");
        store
            .finish_calendar_action(lunch.id, ActionEnd::Applied(None))
            .unwrap();
        // The later change on the same event waits behind it, and nothing is lost.
        assert!(matches!(
            store.next_calendar_action(first(&store), 0).unwrap(),
            Next::Idle
        ));
        assert_eq!(
            store.queued_calendar_requests(first(&store)).unwrap(),
            ["e1", "e2"]
        );
    }

    #[test]
    fn two_edits_go_in_order_and_the_second_is_based_on_the_first_result() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mail.db");
        let mut store = SqliteStore::open(&path).unwrap();
        let (account, cal) = synced(&mut store);
        for (request, title) in [("e1", "First"), ("e2", "Second")] {
            let local = renamed(&store, cal, title);
            store
                .queue_calendar_action(
                    cal,
                    &action(request, "review", "v1", edit(title)),
                    LocalChange::Save(&[local]),
                )
                .unwrap();
        }
        // A double click queues nothing new.
        let again = renamed(&store, cal, "Again");
        store
            .queue_calendar_action(
                cal,
                &action("e2", "review", "v1", edit("Again")),
                LocalChange::Save(&[again]),
            )
            .unwrap();
        assert_eq!(row(&store, cal, "review").unwrap().title, "Second");
        let first = due(&store);
        assert_eq!(first.action.request, "e1");
        store.start_calendar_action(first.id).unwrap();
        // Quit mid-send: the restart replays the same request with the same base version.
        drop(store);
        let mut store = SqliteStore::open(&path).unwrap();
        let replay = due(&store);
        assert_eq!((replay.id, replay.attempts), (first.id, 1));
        assert_eq!(replay.revision.as_deref(), Some("v1"));
        // Each account has its own queue, and a backed-off action waits.
        assert!(matches!(
            store
                .next_calendar_action(AccountId(account.0 + 1), 0)
                .unwrap(),
            Next::Idle
        ));
        store.retry_calendar_action(first.id, 5_000).unwrap();
        assert!(matches!(
            store.next_calendar_action(account, 1_000).unwrap(),
            Next::Wait(5_000)
        ));
        let applied = written("review", "v2");
        store
            .finish_calendar_action(due_at(&store, 5_000).id, ActionEnd::Applied(Some(applied)))
            .unwrap();
        let second = due(&store);
        assert_eq!(
            (second.action.request.as_str(), second.revision.as_deref()),
            ("e2", Some("v2"))
        );
        // Its copy of the provider's event is the first edit with the new version.
        let (info, items) = store
            .calendar_object(cal, "review", ObjectCopy::Sent)
            .unwrap()
            .unwrap();
        assert_eq!(info.revision.as_deref(), Some("v2"));
        assert_eq!(
            (
                items[0].event.title.as_str(),
                items[0].event.details.etag.as_str()
            ),
            ("First", "v2")
        );
    }

    /// CalDAV rows have no `instance`: the week and the queue name them by their uid.
    /// An edit and a delete keep the real row as it was, so the provider's copy has the event,
    /// a sync keeps the changes, and a refusal gives the event back.
    #[test]
    fn caldav_rows_without_an_instance_keep_their_before_copy() {
        let mut store = SqliteStore::in_memory().unwrap();
        let account = store.add_account(&gmail_account(1)).unwrap();
        let caldav = |etag: &str| {
            let mut events = Vec::new();
            for (uid, start) in [("dav", 125), ("dav2", 150)] {
                let mut event = timed(uid, start, start + 20);
                event.details.occurrence = Occurrence::Single;
                event.details.etag = etag.into();
                events.push(event);
            }
            let mut update = calendar("primary", "Work", events);
            for item in &mut update.items {
                item.instance = None;
            }
            update.cursor = cursor("token");
            update
        };
        let sync = store.begin_calendar_sync(account, week()).unwrap();
        assert!(store.apply_calendar_sync(&sync, &[caldav("d1")]).unwrap());
        let cal = store.calendars().unwrap()[0].id;
        let mut local = row(&store, cal, "dav").unwrap();
        local.title = "Mine".into();
        store
            .queue_calendar_action(
                cal,
                &action("e1", "dav", "d1", edit("Mine")),
                LocalChange::Save(&[local]),
            )
            .unwrap();
        store
            .queue_calendar_action(
                cal,
                &action("d1", "dav2", "d1", Change::Delete),
                LocalChange::Series {
                    uid: "dav2",
                    series: None,
                    following: None,
                    answer: None,
                },
            )
            .unwrap();
        let states: Vec<(String, Option<String>, String)> = store
            .conn
            .prepare("SELECT uid, instance, state FROM calendar_items ORDER BY uid")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(
            states,
            [
                ("dav".into(), None, "modified".into()),
                ("dav2".into(), None, "deleted".into())
            ]
        );
        for uid in ["dav", "dav2"] {
            let (info, items) = store
                .calendar_object(cal, uid, ObjectCopy::Sent)
                .unwrap()
                .unwrap();
            assert_eq!(info.revision.as_deref(), Some("d1"));
            assert_eq!(
                items
                    .iter()
                    .map(|i| (i.event.title.as_str(), i.event.details.etag.as_str()))
                    .collect::<Vec<_>>(),
                [(uid, "d1")]
            );
        }
        // A snapshot without the changes keeps them.
        let sync = store.begin_calendar_sync(account, week()).unwrap();
        assert!(store.apply_calendar_sync(&sync, &[caldav("d1")]).unwrap());
        assert_eq!(row(&store, cal, "dav").unwrap().title, "Mine");
        assert!(row(&store, cal, "dav2").is_none());
        // A refusal gives back each event as the provider has it.
        for request in ["e1", "d1"] {
            let refused = due(&store);
            assert_eq!(refused.action.request, request);
            store
                .finish_calendar_action(refused.id, ActionEnd::Rejected)
                .unwrap();
        }
        for uid in ["dav", "dav2"] {
            assert_eq!(row(&store, cal, uid).unwrap().title, uid);
        }
    }

    /// Another connection holds the write lock for a moment while a sent action ends. The end
    /// reads before it writes, and it still waits for the lock.
    #[test]
    fn an_action_end_waits_for_a_short_write_lock() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mail.db");
        let mut store = SqliteStore::open(&path).unwrap();
        let (account, cal) = synced(&mut store);
        for (request, title) in [("e1", "First"), ("e2", "Second"), ("e3", "Third")] {
            let local = renamed(&store, cal, title);
            store
                .queue_calendar_action(
                    cal,
                    &action(request, "review", "v1", edit(title)),
                    LocalChange::Save(&[local]),
                )
                .unwrap();
        }
        let lock = hold_write_lock(&path);
        store
            .finish_calendar_action(
                due(&store).id,
                ActionEnd::Applied(Some(written("review", "v2"))),
            )
            .unwrap();
        lock.join().unwrap();
        let second = due(&store);
        assert_eq!(second.revision.as_deref(), Some("v2"));
        let lock = hold_write_lock(&path);
        let dropped = store
            .finish_calendar_action(second.id, ActionEnd::Rejected)
            .unwrap();
        lock.join().unwrap();
        assert_eq!(dropped, ["e2", "e3"]);
        assert_eq!(row(&store, cal, "review").unwrap().title, "First");
        assert!(matches!(
            store.next_calendar_action(account, 0).unwrap(),
            Next::Idle
        ));
    }

    /// Holds the write lock of the database at `path` on its own connection for 300 ms. Returns
    /// when the lock is taken.
    fn hold_write_lock(path: &std::path::Path) -> std::thread::JoinHandle<()> {
        let path = path.to_owned();
        let (taken, wait) = std::sync::mpsc::channel();
        let holder = std::thread::spawn(move || {
            let mut db = rusqlite::Connection::open(path).unwrap();
            let lock = db
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                .unwrap();
            taken.send(()).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(300));
            drop(lock);
        });
        wait.recv().unwrap();
        holder
    }

    fn due_at(store: &SqliteStore, now: i64) -> crate::calendar_queue::QueuedAction {
        match store.next_calendar_action(first(store), now).unwrap() {
            Next::Due(action) => *action,
            other => panic!("expected a due action, got {other:?}"),
        }
    }

    #[test]
    fn a_rejected_action_rolls_back_with_the_actions_built_on_it_and_others_go_on() {
        let mut store = SqliteStore::in_memory().unwrap();
        let (_, cal) = synced(&mut store);
        let other = CalendarEvent {
            calendar: cal,
            uid: "abc".into(),
            title: "Lunch".into(),
            when: When::Timed {
                start: 150,
                end: 160,
                timezone: "UTC".into(),
            },
            details: Details::default(),
        };
        let create = Change::Create(NewEvent {
            id: "abc".into(),
            title: "Lunch".into(),
            when: When::Timed {
                start: 150,
                end: 160,
                timezone: "UTC".into(),
            },
            guests: Vec::new(),
            add_meet: false,
            repeat: None,
        });
        let first = renamed(&store, cal, "First");
        store
            .queue_calendar_action(
                cal,
                &action("e1", "review", "v1", edit("First")),
                LocalChange::Save(&[first]),
            )
            .unwrap();
        store
            .queue_calendar_action(
                cal,
                &action("c1", "abc", "", create),
                LocalChange::Save(&[other]),
            )
            .unwrap();
        store
            .queue_calendar_action(
                cal,
                &action("d1", "review", "v1", Change::Delete),
                LocalChange::Series {
                    uid: "review",
                    series: None,
                    following: None,
                    answer: None,
                },
            )
            .unwrap();
        assert!(row(&store, cal, "review").is_none());
        let rejected = due(&store);
        assert_eq!(rejected.action.request, "e1");
        let dropped = store
            .finish_calendar_action(rejected.id, ActionEnd::Rejected)
            .unwrap();
        assert_eq!(dropped, ["e1", "d1"]);
        let restored = row(&store, cal, "review").unwrap();
        assert_eq!(
            (restored.title.as_str(), restored.details.etag.as_str()),
            ("review", "v1")
        );
        // The create of another event is still queued; rejecting it removes its row.
        let create = due(&store);
        assert_eq!(create.action.request, "c1");
        assert!(row(&store, cal, "abc").is_some());
        store
            .finish_calendar_action(create.id, ActionEnd::Rejected)
            .unwrap();
        assert!(row(&store, cal, "abc").is_none());
        assert!(matches!(
            store
                .next_calendar_action(store.accounts().unwrap()[0].id, 0)
                .unwrap(),
            Next::Idle
        ));
    }

    /// A newer provider copy: the action and the later one on the object are dropped unsent,
    /// the person's copy stays in the state `conflict`, and both copies are stored.
    #[test]
    fn a_conflict_keeps_the_local_copy_and_stores_both() {
        let mut store = SqliteStore::in_memory().unwrap();
        let (account, cal) = synced(&mut store);
        for (request, title) in [("e1", "First"), ("e2", "Second")] {
            let local = renamed(&store, cal, title);
            store
                .queue_calendar_action(
                    cal,
                    &action(request, "review", "v1", edit(title)),
                    LocalChange::Save(&[local]),
                )
                .unwrap();
        }
        let mut server = store
            .calendar_object(cal, "review", ObjectCopy::Sent)
            .unwrap()
            .unwrap();
        server.0.revision = Some("v9".into());
        server.1[0].event.title = "Moved elsewhere".into();
        let server = CalendarObject {
            uid: "review".into(),
            revision: server.0.revision,
            handle: server.0.handle,
            raw: None,
            master: server.1.pop(),
            overrides: Vec::new(),
        };
        let id = due(&store).id;
        let dropped = store
            .finish_calendar_action(id, ActionEnd::Conflict(Some(Box::new(server.clone()))))
            .unwrap();
        assert_eq!(dropped, ["e1", "e2"]);
        let saved = row(&store, cal, "review").unwrap();
        assert_eq!(
            (saved.title.as_str(), saved.details.etag.as_str()),
            ("Second", "v1")
        );
        let (state, local, remote): (String, String, String) = store
            .conn
            .query_row(
                "SELECT i.state, c.local, c.remote FROM calendar_items i
                 JOIN calendar_conflicts c ON c.calendar = i.calendar AND c.uid = i.uid
                 WHERE i.calendar = ? AND i.uid = 'review'",
                [cal],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(state, "conflict");
        let local: CalendarObject = serde_json::from_str(&local).unwrap();
        assert_eq!(local.master.unwrap().event.title, "Second");
        assert_eq!(
            serde_json::from_str::<CalendarObject>(&remote).unwrap(),
            server
        );
        assert!(matches!(
            store.next_calendar_action(account, 0).unwrap(),
            Next::Idle
        ));
        // Other occurrences can have changed with it: the ranges are read in full again.
        let fresh = store.begin_calendar_sync(account, week()).unwrap();
        assert!(fresh.cursor("primary").is_none());
        // A sync does not overwrite the person's copy while the conflict waits.
        let mut theirs = timed("review", 125, 145);
        theirs.title = "Moved elsewhere".into();
        theirs.details.etag = "v9".into();
        let mut newer = calendar("primary", "Work", vec![theirs]);
        newer.cursor = cursor("t9");
        assert!(store.apply_calendar_sync(&fresh, &[newer]).unwrap());
        assert_eq!(row(&store, cal, "review").unwrap().title, "Second");
    }

    #[test]
    fn following_delete_uses_the_original_slot_and_ignores_other_series() {
        let mut store = SqliteStore::in_memory().unwrap();
        let owner = store.add_account(&gmail_account(1)).unwrap();
        let cal = store
            .save_calendar(owner, &info("primary", "Primary", true), 1)
            .unwrap();
        let occurrence = |uid: &str, series: &str, scheduled, actual| CalendarEvent {
            uid: uid.into(),
            calendar: cal,
            title: uid.into(),
            when: When::Timed {
                start: actual,
                end: actual + 5,
                timezone: "UTC".into(),
            },
            details: Details {
                series_id: series.into(),
                original_start_ms: Some(scheduled),
                ..Default::default()
            },
        };
        store
            .save_calendar_events(&[
                occurrence("earlier", "work", 100, 400),
                occurrence("selected", "work", 200, 120),
                occurrence("later", "work", 300, 110),
                occurrence("other", "family", 300, 110),
            ])
            .unwrap();
        let stale = store.begin_calendar_sync(owner, week()).unwrap();
        let mut delete = action("d1", "selected", "v1", Change::Delete);
        delete.series = Some("work".into());
        delete.scope = Scope::Following;
        store
            .queue_calendar_action(
                cal,
                &delete,
                LocalChange::Series {
                    uid: "selected",
                    series: Some("work"),
                    following: Some(200),
                    answer: None,
                },
            )
            .unwrap();
        assert!(!store.apply_calendar_sync(&stale, &[]).unwrap());
        let retained: Vec<_> = saved_events(&store, cal)
            .into_iter()
            .map(|(_, name)| name)
            .collect();
        assert_eq!(retained, ["earlier", "other"]);
    }
}

fn tokened(id: &str, token: &str) -> CalendarUpdate {
    let mut update = calendar(id, id, vec![]);
    update.cursor = cursor(token);
    update
}

#[test]
fn a_failed_calendar_keeps_its_events_and_drops_only_an_expired_cursor() {
    let mut store = SqliteStore::in_memory().unwrap();
    let account = store.add_account(&gmail_account(1)).unwrap();
    let first = store.begin_calendar_sync(account, week()).unwrap();
    let mut work = tokened("work", "work-cursor");
    work.items.push(item(timed("kept", 110, 130)));
    work.objects.push(ObjectInfo {
        uid: "kept".into(),
        revision: None,
        handle: "kept".into(),
        raw: None,
    });
    assert!(
        store
            .apply_calendar_sync(&first, &[tokened("home", "home-cursor"), work])
            .unwrap()
    );
    let refresh = store.begin_calendar_sync(account, week()).unwrap();
    let failed = [crate::calendar::FailedCalendar {
        remote_id: "work".into(),
        cursor_expired: true,
    }];
    let mut home = tokened("home", "home-next");
    home.coverage = Some(Coverage::Delta);
    assert!(
        store
            .apply_calendar_refresh(&refresh, &[home], &failed)
            .unwrap()
    );
    let calendars = store.calendars().unwrap();
    assert_eq!(calendars.len(), 2);
    let work = calendars.iter().find(|c| c.remote_id == "work").unwrap();
    assert_eq!(saved_events(&store, work.id)[0].1, "kept");
    let next = store.begin_calendar_sync(account, week()).unwrap();
    assert_eq!(next.cursor("home").map(|c| c.0.as_str()), Some("home-next"));
    assert_eq!(next.cursor("work").map(|c| c.0.as_str()), None);
}

#[test]
fn one_unreadable_event_row_does_not_hide_the_others() {
    let mut store = SqliteStore::in_memory().unwrap();
    let account = store.add_account(&gmail_account(1)).unwrap();
    let sync = store.begin_calendar_sync(account, week()).unwrap();
    let update = calendar(
        "home",
        "Home",
        vec![timed("good", 110, 130), timed("damaged", 120, 140)],
    );
    assert!(store.apply_calendar_sync(&sync, &[update]).unwrap());
    store
        .conn
        .execute(
            "UPDATE calendar_items SET event = 'not json' WHERE instance = 'damaged'",
            [],
        )
        .unwrap();
    let id = store.calendars().unwrap()[0].id;
    assert_eq!(saved_events(&store, id).len(), 1);
    assert_eq!(saved_events(&store, id)[0].1, "good");
}

#[test]
fn manual_refresh_supersedes_staged_pages_before_it_finishes() {
    use hyperbox_core::contract::calendar::CalendarCheckpoint;
    let mut db = SqliteStore::in_memory().unwrap();
    let account = db.add_account(&gmail_account(1)).unwrap();
    let seed = db.begin_calendar_sync(account, week()).unwrap();
    db.apply_calendar_sync(
        &seed,
        &[calendar("home", "Home", vec![timed("cached", 110, 120)])],
    )
    .unwrap();
    let calendar_id = db.calendars().unwrap()[0].id;
    let mut sync = db.begin_calendar_sync(account, week()).unwrap();
    sync.window = true;
    let mut cp = CalendarCheckpoint {
        restarted: false,
        published_cursor_expired: false,
        sync,
        updates: vec![calendar("home", "Home", vec![timed("partial", 120, 130)])],
        failed: vec![],
        index: 0,
        continuation: cursor("next"),
        seen: Default::default(),
        revision: 0,
    };
    assert!(db.save_calendar_checkpoint(&cp).unwrap());
    assert!(!db.save_calendar_checkpoint(&cp).unwrap());
    let manual = db.begin_calendar_sync(account, week()).unwrap();
    cp.revision += 1;
    assert!(!db.save_calendar_checkpoint(&cp).unwrap());
    assert!(db.calendar_checkpoint(account).unwrap().is_none());
    assert!(!db.apply_calendar_sync(&cp.sync, &cp.updates).unwrap());
    assert_eq!(saved_events(&db, calendar_id)[0].1, "cached");
    assert!(
        db.apply_calendar_sync(
            &manual,
            &[calendar("home", "Home", vec![timed("manual", 130, 140)])]
        )
        .unwrap()
    );
    assert_eq!(saved_events(&db, calendar_id)[0].1, "manual");
}

/// CalDAV items carry no provider `instance` (contract v15): the week shows them by their uid,
/// and an empty calendar is kept with its name after its first round.
#[test]
fn a_caldav_event_without_an_instance_shows_in_its_week() {
    let mut store = SqliteStore::in_memory().unwrap();
    let account = store.add_account(&imap_account(1)).unwrap();
    let sync = store.begin_calendar_sync(account, week()).unwrap();
    let mut personal = calendar("/cal/personal/", "Personal", vec![timed("dav", 110, 130)]);
    personal.items[0].instance = None;
    personal.objects[0].handle = "/cal/personal/dav.ics".into();
    let empty = calendar("/cal/empty/", "Empty", vec![]);
    assert!(
        store
            .apply_calendar_sync(&sync, &[personal, empty])
            .unwrap()
    );
    let calendars = store.calendars().unwrap();
    let names: Vec<&str> = calendars.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["Personal", "Empty"]);
    let events = saved_events(&store, calendars[0].id);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].1, "dav");
    assert_eq!(store.calendar_event(events[0].0).unwrap().uid, "dav");
}

/// iCloud keeps an event that ends when it starts (a reminder-like entry). Its row needs a
/// nonempty interval in the overlap index, or the whole refresh of the account fails.
#[test]
fn an_event_of_no_length_is_saved_with_the_others_and_shows_where_it_starts() {
    let mut store = SqliteStore::in_memory().unwrap();
    let account = store.add_account(&imap_account(1)).unwrap();
    let sync = store.begin_calendar_sync(account, week()).unwrap();
    let mut update = calendar(
        "/cal/home/",
        "Home",
        vec![
            timed("instant", 150, 150),
            timed("at the start", 100, 100),
            timed("meeting", 110, 130),
        ],
    );
    for item in &mut update.items {
        item.instance = None;
    }
    assert!(store.apply_calendar_sync(&sync, &[update]).unwrap());

    let home = store.calendars().unwrap()[0].id;
    let events = saved_events(&store, home);
    let mut names: Vec<&str> = events.iter().map(|(_, uid)| uid.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["at the start", "instant", "meeting"]);
    // The event itself keeps the times the server gave.
    let (id, _) = events.iter().find(|(_, uid)| uid == "instant").unwrap();
    assert!(matches!(
        store.calendar_event(*id).unwrap().when,
        When::Timed {
            start: 150,
            end: 150,
            ..
        }
    ));
}

/// The engine reads the calendars of one account (contract v16d): the local id with the
/// provider's info, and no calendar of another account.
#[test]
fn account_calendars_are_the_accounts_own_with_their_info() {
    let mut store = SqliteStore::in_memory().unwrap();
    let work = store.add_account(&imap_account(1)).unwrap();
    let home = store.add_account(&imap_account(2)).unwrap();
    let sync = store.begin_calendar_sync(work, week()).unwrap();
    let mut shared = calendar("/cal/shared/", "Shared", vec![]);
    shared.info.primary = false;
    shared.info.writable = false;
    shared.info.color = Some("#ff0000".into());
    let personal = calendar("/cal/personal/", "Personal", vec![]);
    assert!(
        store
            .apply_calendar_sync(&sync, &[shared, personal])
            .unwrap()
    );
    let sync = store.begin_calendar_sync(home, week()).unwrap();
    let other = calendar("/cal/home/", "Home", vec![]);
    assert!(store.apply_calendar_sync(&sync, &[other]).unwrap());

    let ids: Vec<(i64, String)> = (store.calendars().unwrap().into_iter())
        .filter(|c| c.account == work)
        .map(|c| (c.id, c.remote_id))
        .collect();
    let mine = Store::account_calendars(&store, work).unwrap();
    let got: Vec<(i64, String)> = (mine.iter())
        .map(|(id, info)| (*id, info.remote_id.clone()))
        .collect();
    assert_eq!(got, ids);
    assert_eq!(got.len(), 2);
    let info = |remote: &str| &mine.iter().find(|(_, i)| i.remote_id == remote).unwrap().1;
    let shared = info("/cal/shared/");
    assert_eq!(shared.name, "Shared");
    assert!(!shared.primary && !shared.writable);
    assert_eq!(shared.color.as_deref(), Some("#ff0000"));
    let personal = info("/cal/personal/");
    assert!(personal.primary && personal.writable);
    let theirs = Store::account_calendars(&store, home).unwrap();
    assert_eq!(theirs.len(), 1);
    assert_eq!(theirs[0].1.remote_id, "/cal/home/");
}

#[test]
fn a_fired_reminder_stays_fired_and_old_marks_go() {
    let mut store = SqliteStore::in_memory().unwrap();
    let marks = ["7:100:before".to_owned(), "7:100:start".to_owned()];
    assert!(store.fired_reminders(&marks).unwrap().is_empty());
    store.mark_reminders_fired(&marks[..1], 1_000).unwrap();
    store.mark_reminders_fired(&marks[..1], 2_000).unwrap();
    assert_eq!(
        store.fired_reminders(&marks).unwrap(),
        [marks[0].clone()].into()
    );
    // 30 days later the mark is forgotten: its event ended long ago.
    store
        .mark_reminders_fired(&marks[1..], 1_000 + 31 * 86_400_000)
        .unwrap();
    assert_eq!(
        store.fired_reminders(&marks).unwrap(),
        [marks[1].clone()].into()
    );
}

#[test]
fn the_seen_calendar_is_replaced_whole() {
    let mut store = SqliteStore::in_memory().unwrap();
    assert_eq!(store.seen_calendar().unwrap(), (vec![], vec![]));
    store
        .save_seen_calendar(&[(7, "a".into()), (-3, "b".into())], &[(1, 100)])
        .unwrap();
    store
        .save_seen_calendar(&[(7, "c".into())], &[(1, 200), (2, 200)])
        .unwrap();
    assert_eq!(
        store.seen_calendar().unwrap(),
        (vec![(7, "c".into())], vec![(1, 200), (2, 200)])
    );
}
