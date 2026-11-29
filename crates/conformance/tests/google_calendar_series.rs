//! A store of the expanded Google reads (contract v15 before P-15: every occurrence a
//! `ServerInstance` row) meets the first read of masters: leftover rows never show next to the
//! master's occurrences, and an edit queued offline on one occurrence is sent once and kept.
use std::time::Duration;

use hyperbox_conformance::calendar_suite::Run;
use hyperbox_conformance::google_calendar::{FakeGoogle, HOME, basic};
use hyperbox_core::contract::calendar::{
    CalendarCursor, CalendarInfo, CalendarItem, CalendarObject, CalendarUpdate, Coverage, Details,
    Event as Values, ItemKey, ItemKind, ObjectInfo, Occurrence, Role, When,
};
use hyperbox_sync::{CalendarOutcome, Event, calendar_window};

const E1: &str = "00000000-0000-4000-8000-0000000000e1";
const DAY_MS: i64 = 86_400_000;
const HOUR_MS: i64 = 3_600_000;

/// Four weekly occurrences from tomorrow at a whole hour.
fn starts() -> Vec<i64> {
    let now = jiff::Timestamp::now().as_millisecond();
    let first = (now + DAY_MS) / HOUR_MS * HOUR_MS;
    (0..4).map(|i| first + i * 7 * DAY_MS).collect()
}

/// The `ServerInstance` row an expanded read (P-14c) saved for the occurrence at `start`,
/// keyed by the series or, from the schema-14 upgrade, by its own id.
fn server_instance(start: i64, etag: &str, by_series: bool) -> CalendarItem {
    let instance = format!("weekly_{}", basic(start));
    CalendarItem {
        key: if by_series {
            ItemKey {
                uid: "weekly".into(),
                recurrence_id: Some(basic(start)),
            }
        } else {
            ItemKey {
                uid: instance.clone(),
                recurrence_id: None,
            }
        },
        kind: ItemKind::ServerInstance,
        instance: Some(instance),
        event: Values {
            title: "Standup".into(),
            when: When::Timed {
                start,
                end: start + HOUR_MS,
                timezone: "UTC".into(),
            },
            details: Details {
                occurrence: Occurrence::Instance,
                series_id: "weekly".into(),
                original_start_ms: Some(start),
                etag: etag.into(),
                role: Role::Organizer,
                ..Details::default()
            },
        },
    }
}

/// Saves `items` as the last expanded read of the window, with that read's cursor (no
/// `masters` mark), as a P-14c build left the store.
fn expanded_read(run: &Run<'_, FakeGoogle>, items: Vec<CalendarItem>) {
    let mut store = run.store();
    let window = calendar_window(jiff::Timestamp::now().as_millisecond()).unwrap();
    let sync = store
        .begin_calendar_sync(run.account, window.clone())
        .unwrap();
    let mut update = CalendarUpdate::new(
        CalendarInfo {
            remote_id: HOME.into(),
            name: "Home".into(),
            primary: true,
            writable: true,
            ..Default::default()
        },
        1,
    );
    update.coverage = Some(Coverage::Window);
    update.objects = vec![ObjectInfo {
        uid: "weekly".into(),
        revision: None,
        handle: "weekly".into(),
        raw: None,
    }];
    update.items = items;
    update.cursor = Some(CalendarCursor(
        serde_json::json!({ "window": window, "token": "s0-home-1" }).to_string(),
    ));
    assert!(
        store
            .apply_calendar_refresh(&sync, std::slice::from_ref(&update), &[])
            .unwrap()
    );
}

/// The week as the app reads it: (start, title, uid), in start order.
fn shown(run: &Run<'_, FakeGoogle>) -> Vec<(i64, String, String)> {
    let mut rows: Vec<_> = run
        .rows()
        .into_iter()
        .map(|e| {
            let When::Timed { start, .. } = e.when else {
                panic!("timed")
            };
            (start, e.title, e.uid)
        })
        .collect();
    rows.sort();
    rows
}

fn master_etag(f: &FakeGoogle) -> String {
    f.state().events[&(HOME.to_owned(), "weekly".to_owned())].json["etag"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// D5: when a uid has a master, the engine expands it and ignores its `ServerInstance` rows,
/// also leftovers that no snapshot sweeps (outside the window, or keyed by their own id).
#[tokio::test]
async fn engine_ignores_server_instance_rows_for_a_uid_with_a_master() {
    let f = FakeGoogle::start().await;
    let starts = starts();
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.stop().await;
    f.put_series(HOME, "weekly", "Standup", "FREQ=WEEKLY;COUNT=4", &starts);
    let etag = master_etag(&f);
    let long_ago = starts[0] - 420 * DAY_MS;
    expanded_read(
        &run,
        vec![
            server_instance(starts[0], &etag, true),
            server_instance(starts[1], &etag, true),
            // Leftovers: before the window, and keyed by its own id.
            server_instance(long_ago, &etag, true),
            server_instance(long_ago + 7 * DAY_MS, &etag, false),
            server_instance(starts[2], &etag, false),
        ],
    );
    assert_eq!(shown(&run).len(), 5);
    run.open().await;
    run.refreshed().await;
    let expected: Vec<_> = starts
        .iter()
        .map(|s| (*s, "Standup".to_owned(), format!("weekly_{}", basic(*s))))
        .collect();
    assert_eq!(shown(&run), expected);
    run.stop().await;
}

/// The outcome of the next queued action the engine ends.
async fn next_outcome(run: &Run<'_, FakeGoogle>) -> CalendarOutcome {
    let mut events = run.engine().events();
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            if let Event::CalendarAction { outcome, .. } = events.recv().await.unwrap() {
                return outcome;
            }
        }
    })
    .await
    .expect("the queued action did not end")
}

/// The interrupted case (ADR 0016 D6, P-15): an edit queued offline on an occurrence while the
/// store holds `ServerInstance` rows; the app upgrades and the series comes back as one master
/// and an exception. The drain resolves the action's instance id to one key and sends it once;
/// the edit shows once, at once; a second drain sends nothing.
#[tokio::test]
async fn action_queued_before_p15_on_a_series_instance_is_sent_once() {
    queued_before_p15(true).await;
}

/// The same, with the rows keyed by their own id (the schema-14 upgrade): the row with the
/// queued edit hides the master's occurrence of the same instance.
#[tokio::test]
async fn action_queued_before_p15_on_an_instance_keyed_by_its_own_id_is_sent_once() {
    queued_before_p15(false).await;
}

async fn queued_before_p15(by_series: bool) {
    let f = FakeGoogle::start().await;
    f.state().takes_edits = true;
    let starts = starts();
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.stop().await;
    f.put_series(HOME, "weekly", "Standup", "FREQ=WEEKLY;COUNT=4", &starts);
    let etag = master_etag(&f);
    expanded_read(
        &run,
        starts
            .iter()
            .map(|s| server_instance(*s, &etag, by_series))
            .collect(),
    );
    // The second occurrence moved on the server meanwhile: it comes back as an exception.
    let moved = format!("weekly_{}", basic(starts[1]));
    f.put_json(
        HOME,
        (starts[1] + HOUR_MS, starts[1] + 2 * HOUR_MS),
        serde_json::json!({
            "id": moved, "status": "confirmed", "summary": "Standup (moved)",
            "recurringEventId": "weekly",
            "originalStartTime": { "dateTime": hyperbox_conformance::google_calendar::rfc3339(starts[1]) },
            "start": { "dateTime": hyperbox_conformance::google_calendar::rfc3339(starts[1] + HOUR_MS) },
            "end": { "dateTime": hyperbox_conformance::google_calendar::rfc3339(starts[1] + 2 * HOUR_MS) },
            "organizer": { "email": "me@example.com", "self": true },
        }),
    );
    let third = format!("weekly_{}", basic(starts[2]));
    run.edit_as(&third, "Planning", E1);

    run.open().await;
    assert_eq!(
        next_outcome(&run).await,
        CalendarOutcome::Sent {
            request: E1.into(),
            meet_failed: false
        }
    );
    // Before any read after the send: each occurrence once, the edit kept.
    let expected = vec![
        (
            starts[0],
            "Standup".to_owned(),
            format!("weekly_{}", basic(starts[0])),
        ),
        (
            starts[1] + HOUR_MS,
            "Standup (moved)".to_owned(),
            moved.clone(),
        ),
        (starts[2], "Planning".to_owned(), third.clone()),
        (
            starts[3],
            "Standup".to_owned(),
            format!("weekly_{}", basic(starts[3])),
        ),
    ];
    assert_eq!(shown(&run), expected);
    assert!(!run.queued());
    // A second drain and a read of the change send nothing and keep the same week.
    run.engine().send_calendar_actions(run.account);
    run.refresh().await;
    assert_eq!(shown(&run), expected);
    {
        let state = f.state();
        assert_eq!(state.edits, [E1]);
        // One send: the occurrence before the PATCH. An edit queued on the series' key writes
        // the series and reads the master after it (its revision); one queued on the row's own
        // key writes that instance alone.
        let mut reads = vec![third.clone()];
        if by_series {
            reads.push("weekly".to_owned());
        }
        assert_eq!(state.event_reads, reads);
        let exception = &state.events[&(HOME.to_owned(), third.clone())].json;
        assert_eq!(exception["summary"], "Planning");
    }
    run.stop().await;
}

/// An edit of an occurrence without an exception sends the master's etag that the week shows.
/// Google may give the instance an etag of its own: the edit is sent with it while the series
/// is unchanged. Both models, through the real adapter.
#[tokio::test]
async fn an_occurrence_edit_is_sent_whether_the_instance_has_its_own_etag_or_not() {
    for own in [false, true] {
        let f = FakeGoogle::start().await;
        {
            let mut state = f.state();
            state.takes_edits = true;
            state.instance_etags = own;
        }
        let starts = starts();
        f.put_series(HOME, "weekly", "Standup", "FREQ=WEEKLY;COUNT=4", &starts);
        let mut run = Run::start(&f).await;
        run.refreshed().await;
        run.stop().await;
        let third = format!("weekly_{}", basic(starts[2]));
        run.edit_as(&third, "Planning", E1);
        run.open().await;
        assert_eq!(
            next_outcome(&run).await,
            CalendarOutcome::Sent {
                request: E1.into(),
                meet_failed: false
            },
            "instance etags of their own: {own}"
        );
        {
            let state = f.state();
            assert_eq!(state.edits, [E1]);
            let exception = &state.events[&(HOME.to_owned(), third.clone())].json;
            assert_eq!(exception["summary"], "Planning");
        }
        run.stop().await;
    }
}

/// Google gives a deleted occurrence in a `showDeleted=true` snapshot (not only in a delta):
/// the first fill of a series keeps it hidden.
#[tokio::test]
async fn a_cancelled_occurrence_in_a_snapshot_stays_hidden() {
    let f = FakeGoogle::start().await;
    let starts = starts();
    f.put_series(HOME, "weekly", "Standup", "FREQ=WEEKLY;COUNT=4", &starts);
    f.cancel_occurrence(HOME, "weekly", starts[1]);
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    let expected: Vec<_> = [starts[0], starts[2], starts[3]]
        .iter()
        .map(|s| (*s, "Standup".to_owned(), format!("weekly_{}", basic(*s))))
        .collect();
    assert_eq!(shown(&run), expected);
    run.stop().await;
}

/// While an edit waits on a row keyed by its own id (the schema-14 upgrade), the first master
/// read shows the edit in place of the master's occurrence: each occurrence once.
#[tokio::test]
async fn a_waiting_edit_on_an_instance_keyed_by_its_own_id_shows_once() {
    let f = FakeGoogle::start().await;
    let starts = starts();
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.stop().await;
    f.put_series(HOME, "weekly", "Standup", "FREQ=WEEKLY;COUNT=4", &starts);
    let etag = master_etag(&f);
    expanded_read(
        &run,
        starts
            .iter()
            .map(|s| server_instance(*s, &etag, false))
            .collect(),
    );
    let third = format!("weekly_{}", basic(starts[2]));
    run.edit_as(&third, "Planning", E1);
    // The fake takes no edits: the edit waits while the master is read.
    run.open().await;
    run.refreshed().await;
    let expected: Vec<_> = starts
        .iter()
        .map(|s| {
            let uid = format!("weekly_{}", basic(*s));
            let title = if uid == third { "Planning" } else { "Standup" };
            (*s, title.to_owned(), uid)
        })
        .collect();
    assert_eq!(shown(&run), expected);
    assert!(run.queued());
    run.stop().await;
}

/// Google may keep the master's etag when another device changes one occurrence. A title edit
/// queued offline on that occurrence (shown with the master's etag) is a conflict: no PATCH,
/// and the other device's title and time stay. Both etag models, through the real adapter.
#[tokio::test]
async fn an_edit_of_an_occurrence_changed_on_another_device_is_a_conflict() {
    use hyperbox_conformance::google_calendar::rfc3339;
    for own in [false, true] {
        let f = FakeGoogle::start().await;
        {
            let mut state = f.state();
            state.takes_edits = true;
            state.instance_etags = own;
        }
        let starts = starts();
        f.put_series(HOME, "weekly", "Standup", "FREQ=WEEKLY;COUNT=4", &starts);
        let mut run = Run::start(&f).await;
        run.refreshed().await;
        run.stop().await;
        let etag = master_etag(&f);
        let third = format!("weekly_{}", basic(starts[2]));
        run.edit_as(&third, "Planning", E1);
        // The other device renames the occurrence and moves it by 3 h; the master keeps its etag.
        let moved = starts[2] + 3 * HOUR_MS;
        f.put_json(
            HOME,
            (moved, moved + HOUR_MS),
            serde_json::json!({
                "id": third, "status": "confirmed", "summary": "Theirs: 1:1 with Sam",
                "recurringEventId": "weekly",
                "originalStartTime": { "dateTime": rfc3339(starts[2]), "timeZone": "UTC" },
                "start": { "dateTime": rfc3339(moved), "timeZone": "UTC" },
                "end": { "dateTime": rfc3339(moved + HOUR_MS), "timeZone": "UTC" },
                "organizer": { "email": "me@example.com", "self": true },
            }),
        );
        assert_eq!(master_etag(&f), etag);
        run.open().await;
        assert!(
            matches!(next_outcome(&run).await, CalendarOutcome::Conflict { .. }),
            "instance etags of their own: {own}"
        );
        {
            let state = f.state();
            assert!(state.edits.is_empty(), "no PATCH");
            let exception = &state.events[&(HOME.to_owned(), third.clone())].json;
            assert_eq!(exception["summary"], "Theirs: 1:1 with Sam");
            assert_eq!(exception["start"]["dateTime"], rfc3339(moved));
        }
        // The person's copy stays shown; the provider's copy waits next to it (P-16c).
        assert!(
            shown(&run).contains(&(starts[2], "Planning".to_owned(), third.clone())),
            "the person's copy shows"
        );
        let (local, remote) = conflict(&run, "weekly");
        let titles = |o: CalendarObject| -> Vec<String> {
            let items = o.master.into_iter().chain(o.overrides);
            items.map(|i| i.event.title).collect()
        };
        assert!(titles(local.unwrap()).contains(&"Planning".to_owned()));
        assert!(titles(remote.unwrap()).contains(&"Theirs: 1:1 with Sam".to_owned()));
        run.stop().await;
    }
}

/// A weekly series with the guests a@ and z@, and an offline title edit of occurrence 3 that
/// sends the visible guest list (a@, z@). Then another device saves occurrence 3 with `guests`
/// and the master keeps its etag. Gives the outcome of the edit, the edits the fake took and
/// the server's copy of occurrence 3.
async fn edit_after_guests_change(
    own: bool,
    guests: serde_json::Value,
) -> (CalendarOutcome, Vec<String>, serde_json::Value) {
    use hyperbox_conformance::google_calendar::rfc3339;
    let f = FakeGoogle::start().await;
    {
        let mut state = f.state();
        state.takes_edits = true;
        state.instance_etags = own;
    }
    let starts = starts();
    f.put_series(HOME, "weekly", "Standup", "FREQ=WEEKLY;COUNT=4", &starts);
    f.state()
        .events
        .get_mut(&(HOME.to_owned(), "weekly".to_owned()))
        .unwrap()
        .json["attendees"] = serde_json::json!([
        { "email": "me@example.com", "self": true, "organizer": true, "responseStatus": "accepted" },
        { "email": "a@example.com", "responseStatus": "accepted" },
        { "email": "z@example.com", "responseStatus": "needsAction" },
    ]);
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.stop().await;
    let etag = master_etag(&f);
    let third = format!("weekly_{}", basic(starts[2]));
    run.edit_with_guests(&third, "Planning", E1, &["a@example.com", "z@example.com"]);
    let at = starts[2];
    f.put_json(
        HOME,
        (at, at + HOUR_MS),
        serde_json::json!({
            "id": third, "status": "confirmed", "summary": "Standup",
            "recurringEventId": "weekly",
            "originalStartTime": { "dateTime": rfc3339(at), "timeZone": "UTC" },
            "start": { "dateTime": rfc3339(at), "timeZone": "UTC" },
            "end": { "dateTime": rfc3339(at + HOUR_MS), "timeZone": "UTC" },
            "organizer": { "email": "me@example.com", "self": true },
            "attendees": guests,
        }),
    );
    assert_eq!(master_etag(&f), etag);
    run.open().await;
    let outcome = next_outcome(&run).await;
    let (edits, exception) = {
        let state = f.state();
        (
            state.edits.clone(),
            state.events[&(HOME.to_owned(), third)].json.clone(),
        )
    };
    run.stop().await;
    (outcome, edits, exception)
}

/// Another device removes z@ from occurrence 3 only; the master keeps its etag. The offline
/// rename of occurrence 3 sends the old guest list, which would add z@ back and invite z@
/// again: it is a conflict, with no PATCH. Both etag models.
#[tokio::test]
async fn an_edit_of_an_occurrence_whose_guests_changed_on_another_device_is_a_conflict() {
    for own in [false, true] {
        let (outcome, edits, exception) = edit_after_guests_change(
            own,
            serde_json::json!([
                { "email": "me@example.com", "self": true, "organizer": true, "responseStatus": "accepted" },
                { "email": "a@example.com", "responseStatus": "accepted" },
            ]),
        )
        .await;
        assert!(
            matches!(outcome, CalendarOutcome::Conflict { .. }),
            "instance etags of their own: {own}: {outcome:?}"
        );
        assert!(edits.is_empty(), "no PATCH");
        assert_eq!(exception["summary"], "Standup");
        let addresses: Vec<_> = exception["attendees"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["email"].as_str().unwrap())
            .collect();
        assert_eq!(
            addresses,
            ["me@example.com", "a@example.com"],
            "z@ is not invited again"
        );
    }
}

/// z@ answers occurrence 3 only (Google saves it as an exception; the master keeps its etag).
/// The guests are the same, so the offline rename is still sent, and z@'s answer stays.
#[tokio::test]
async fn an_edit_of_an_occurrence_that_a_guest_answered_is_sent() {
    for own in [false, true] {
        let (outcome, edits, exception) = edit_after_guests_change(
            own,
            serde_json::json!([
                { "email": "me@example.com", "self": true, "organizer": true, "responseStatus": "accepted" },
                { "email": "a@example.com", "responseStatus": "accepted" },
                { "email": "z@example.com", "responseStatus": "declined" },
            ]),
        )
        .await;
        assert_eq!(
            outcome,
            CalendarOutcome::Sent {
                request: E1.into(),
                meet_failed: false
            },
            "instance etags of their own: {own}"
        );
        assert_eq!(edits, [E1]);
        assert_eq!(exception["summary"], "Planning");
        assert_eq!(exception["attendees"][2]["email"], "z@example.com");
        assert_eq!(exception["attendees"][2]["responseStatus"], "declined");
    }
}

/// An edit waits on a moved occurrence (an exception) while the server deletes the series. The
/// delta keeps the row of the waiting edit; the send then reads the cancelled exception: the
/// event is gone, so the edit is a conflict with nothing on the provider's side. The person's
/// copy stays until they pick one (P-16c), also after the next read.
#[tokio::test]
async fn an_edit_of_an_exception_of_a_deleted_series_keeps_the_persons_copy_as_a_conflict() {
    use hyperbox_conformance::google_calendar::rfc3339;
    use hyperbox_core::contract::calendar::NextAction;
    let f = FakeGoogle::start().await;
    f.state().takes_edits = true;
    let starts = starts();
    f.put_series(HOME, "weekly", "Standup", "FREQ=WEEKLY;COUNT=4", &starts);
    let moved = format!("weekly_{}", basic(starts[1]));
    let at = starts[1] + HOUR_MS;
    f.put_json(
        HOME,
        (at, at + HOUR_MS),
        serde_json::json!({
            "id": moved, "status": "confirmed", "summary": "Standup (moved)",
            "recurringEventId": "weekly",
            "originalStartTime": { "dateTime": rfc3339(starts[1]), "timeZone": "UTC" },
            "start": { "dateTime": rfc3339(at), "timeZone": "UTC" },
            "end": { "dateTime": rfc3339(at + HOUR_MS), "timeZone": "UTC" },
            "organizer": { "email": "me@example.com", "self": true },
        }),
    );
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.stop().await;
    run.edit_as(&moved, "Planning", E1);
    run.hold();
    f.delete_in(HOME, "weekly");
    f.delete_in(HOME, &moved);
    run.open().await;
    run.refreshed().await;
    assert_eq!(
        shown(&run),
        [(at, "Planning".to_owned(), moved.clone())],
        "the waiting edit keeps its row"
    );
    {
        let mut store = run.store();
        let now = jiff::Timestamp::now().as_millisecond();
        let NextAction::Due(queued) = store.next_calendar_action(run.account, i64::MAX).unwrap()
        else {
            panic!("the edit waits")
        };
        store.retry_calendar_action(queued.id, now).unwrap();
    }
    run.engine().send_calendar_actions(run.account);
    assert!(matches!(
        next_outcome(&run).await,
        CalendarOutcome::Conflict { .. }
    ));
    assert!(f.state().edits.is_empty());
    let kept = [(at, "Planning".to_owned(), moved.clone())];
    assert_eq!(shown(&run), kept);
    let (local, remote) = conflict(&run, "weekly");
    assert!(
        local.is_some() && remote.is_none(),
        "gone on the provider's side"
    );
    run.refresh().await;
    assert_eq!(shown(&run), kept);
    run.stop().await;
}

/// The stored copies of a conflict on the object `uid`: the person's and the provider's (`None`
/// when gone on that side).
fn conflict(
    run: &Run<'_, FakeGoogle>,
    uid: &str,
) -> (Option<CalendarObject>, Option<CalendarObject>) {
    let db = rusqlite::Connection::open(run.store_path()).unwrap();
    let (local, remote): (Option<String>, Option<String>) = db
        .query_row(
            "SELECT local, remote FROM calendar_conflicts WHERE uid = ?",
            [uid],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("a stored conflict");
    let json = |text: Option<String>| text.map(|t| serde_json::from_str(&t).unwrap());
    (json(local), json(remote))
}
