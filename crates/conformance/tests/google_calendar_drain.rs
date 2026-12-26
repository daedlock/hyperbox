//! The drain on whole-object writes (contract v16b) through the Google adapter and
//! [`FakeGoogle`]: the interrupted cases of the slice (an upgrade with queued changes, a create
//! cut after its request, a 412, an expired cursor while an edit waits) and the deletes of a
//! series as the person makes them.
use std::sync::mpsc;
use std::time::Duration;

use hyperbox_conformance::calendar_suite::Run;
use hyperbox_conformance::google_calendar::{FakeGoogle, HOME, basic};
use hyperbox_core::contract::calendar::{CalendarObject, Scope};
use hyperbox_sync::{CalendarOutcome, Event};
use serde_json::json;

const E1: &str = "00000000-0000-4000-8000-0000000000e1";
const E2: &str = "00000000-0000-4000-8000-0000000000e2";
const E3: &str = "00000000-0000-4000-8000-0000000000e3";
const DAY_MS: i64 = 86_400_000;
const HOUR_MS: i64 = 3_600_000;

fn tomorrow() -> i64 {
    (jiff::Timestamp::now().as_millisecond() + DAY_MS) / HOUR_MS * HOUR_MS
}

/// Four weekly occurrences from tomorrow.
fn starts() -> Vec<i64> {
    (0..4).map(|i| tomorrow() + i * 7 * DAY_MS).collect()
}

fn sent(request: &str) -> CalendarOutcome {
    CalendarOutcome::Sent {
        request: request.into(),
        meet_failed: false,
    }
}

/// The next `n` ends of queued changes, from the events since the engine started.
async fn outcomes(run: &mut Run<'_, FakeGoogle>, n: usize) -> Vec<CalendarOutcome> {
    let events = run.events();
    let mut ends = Vec::new();
    tokio::time::timeout(Duration::from_secs(60), async {
        while ends.len() < n {
            if let Event::CalendarAction { outcome, .. } = events.recv().await.unwrap() {
                ends.push(outcome);
            }
        }
    })
    .await
    .expect("the queued changes did not end");
    ends
}

/// The title of each stored row, by uid.
fn title(run: &Run<'_, FakeGoogle>, uid: &str) -> Option<String> {
    (run.rows().into_iter())
        .find(|e| e.uid == uid)
        .map(|e| e.title)
}

fn summary(f: &FakeGoogle, id: &str) -> serde_json::Value {
    f.state().events[&(HOME.to_owned(), id.to_owned())].json["summary"].clone()
}

/// The stored copies of a conflict on the object `uid`: the person's and the provider's.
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
    let object = |text: Option<String>| text.map(|t| serde_json::from_str(&t).unwrap());
    (object(local), object(remote))
}

/// An edit of a single event and one of an occurrence, queued offline by the build before
/// contract v16b (schema 19: the queue names the event by its provider id and the version the
/// person saw). The upgrade gives them item keys; each is sent once, and a second drain sends
/// nothing.
#[tokio::test]
async fn edit_queued_offline_before_v16_is_sent_once_after_the_upgrade() {
    let f = FakeGoogle::start().await;
    f.state().takes_edits = true;
    let starts = starts();
    f.put_in(HOME, "a", "A", tomorrow() + 2 * HOUR_MS);
    f.put_series(HOME, "weekly", "Standup", "FREQ=WEEKLY;COUNT=4", &starts);
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.stop().await;
    let third = format!("weekly_{}", basic(starts[2]));
    run.edit_as("a", "A (mine)", E1);
    run.edit_as(&third, "Planning", E2);
    // The queue as schema 19 kept it.
    let seen: Vec<(String, String)> = ["a", third.as_str()]
        .iter()
        .map(|uid| {
            let row = run.rows().into_iter().find(|e| e.uid == *uid).unwrap();
            (row.uid, row.details.etag)
        })
        .collect();
    {
        let db = rusqlite::Connection::open(run.store_path()).unwrap();
        for ((uid, etag), request) in seen.iter().zip([E1, E2]) {
            db.execute(
                "UPDATE calendar_actions SET uid = ?, etag = ? WHERE request = ?",
                [uid, etag, request],
            )
            .unwrap();
        }
        // Undo what migrations 20 and later add, so the file is the one schema 19 wrote.
        db.execute_batch(
            "ALTER TABLE calendar_actions DROP COLUMN recurrence_id;
             ALTER TABLE messages DROP COLUMN bcc_list;
             ALTER TABLE messages DROP COLUMN list_post;
             ALTER TABLE messages DROP COLUMN smime;
             ALTER TABLE threads DROP COLUMN smime;
             DROP TABLE calendar_reminders_fired;
             DROP TABLE calendar_seen;
             DROP TABLE calendar_seen_horizons;
             PRAGMA user_version = 19;",
        )
        .unwrap();
    }

    run.open().await;
    let mut ends = outcomes(&mut run, 2).await;
    ends.sort_by_key(|o| format!("{o:?}"));
    assert_eq!(ends, [sent(E1), sent(E2)]);
    run.engine().send_calendar_actions(run.account);
    run.refresh().await;
    assert_eq!(f.state().edits, [E1, E2]);
    assert_eq!(summary(&f, "a"), "A (mine)");
    assert_eq!(summary(&f, &third), "Planning");
    assert_eq!(title(&run, "a").as_deref(), Some("A (mine)"));
    assert_eq!(title(&run, &third).as_deref(), Some("Planning"));
    assert!(!run.queued());
    run.stop().await;
}

/// The app is killed after Google took a create and before its answer came. The restart sends
/// the same request again: Google answers 409 with this request's own event, and there is one
/// event.
#[tokio::test]
async fn create_cut_after_request_replays_with_same_request_and_makes_one_event() {
    let f = FakeGoogle::start().await;
    f.state().takes_edits = true;
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.stop().await;
    let (arrived, taken) = mpsc::channel();
    let (go, answer) = mpsc::channel();
    f.state().edit_gate = Some((arrived, answer));
    let uid = "0123456789abcdef0123456789abcdef";
    run.create(uid, "Lunch", tomorrow());
    run.open().await;
    tokio::task::spawn_blocking(move || taken.recv().unwrap())
        .await
        .unwrap();
    run.stop().await;
    go.send(()).unwrap();
    assert!(run.queued(), "the create waits for its answer");
    assert_eq!(f.state().events.len(), 1);

    run.open().await;
    assert_eq!(outcomes(&mut run, 1).await, [sent(&request(&f, 0))]);
    let etag = {
        let state = f.state();
        let posts: Vec<_> = state.writes.iter().filter(|w| w.method == "POST").collect();
        assert_eq!(posts.len(), 2);
        let made = |w: &&hyperbox_conformance::google_calendar::FakeWrite| {
            w.body["extendedProperties"]["private"]["hyperboxCreateId"].clone()
        };
        assert_eq!(made(&posts[0]), made(&posts[1]));
        assert_eq!(state.events.len(), 1, "one event");
        state.events[&(HOME.to_owned(), uid.to_owned())].json["etag"].clone()
    };
    let row = run.rows().into_iter().find(|e| e.uid == uid).unwrap();
    assert_eq!(row.details.etag, etag.as_str().unwrap());
    assert!(!run.queued());
    run.stop().await;
}

/// The request id of the `n`-th write the fake took.
fn request(f: &FakeGoogle, n: usize) -> String {
    f.state().writes[n].body["extendedProperties"]["private"]["hyperboxCreateId"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// Another device renames the event between the adapter's read and its PATCH: Google answers
/// 412. The edit becomes a conflict: nothing is written, the person's copy stays shown with
/// the state `conflict`, both copies are stored, the app hears of it, and a later read does
/// not overwrite the person's copy.
#[tokio::test]
async fn edit_that_meets_412_becomes_a_conflict_row_and_keeps_local_copy() {
    let f = FakeGoogle::start().await;
    f.state().takes_edits = true;
    f.put_in(HOME, "a", "A", tomorrow());
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.stop().await;
    run.edit_as("a", "Mine", E1);
    f.state().race = Some(("a".into(), json!({ "summary": "Theirs" })));

    run.open().await;
    // The app hears of the conflict, then of the change's end.
    let (raised, end) = tokio::time::timeout(Duration::from_secs(60), async {
        let mut raised = None;
        loop {
            match run.events().recv().await.unwrap() {
                Event::CalendarConflict { uid, .. } => raised = Some(uid),
                Event::CalendarAction { outcome, .. } => return (raised, outcome),
                _ => {}
            }
        }
    })
    .await
    .expect("the edit did not end");
    assert!(
        matches!(&end, CalendarOutcome::Conflict { requests, .. } if requests == &[E1]),
        "{end:?}"
    );
    let raised = raised.expect("the app hears of the conflict");
    assert_eq!(raised, "a");
    {
        let state = f.state();
        assert!(state.edits.is_empty(), "the 412 took nothing");
        assert_eq!(state.writes.len(), 1, "one PATCH, refused");
    }
    assert_eq!(summary(&f, "a"), "Theirs");
    assert_eq!(title(&run, "a").as_deref(), Some("Mine"));
    let (local, remote) = conflict(&run, "a");
    assert_eq!(local.unwrap().master.unwrap().event.title, "Mine");
    assert_eq!(remote.unwrap().master.unwrap().event.title, "Theirs");
    assert!(!run.queued());
    run.refresh().await;
    assert_eq!(title(&run, "a").as_deref(), Some("Mine"));
    run.stop().await;
}

/// An edit waits while the calendar's cursor expires: the next read is a snapshot without the
/// edit, and the row keeps it. Then the edit goes once.
#[tokio::test]
async fn pending_edit_survives_snapshot_after_old_cursor() {
    let f = FakeGoogle::start().await;
    f.state().takes_edits = true;
    f.put_in(HOME, "a", "A", tomorrow());
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.stop().await;
    run.edit_as("a", "Mine", E1);
    run.hold();
    hyperbox_conformance::calendar_suite::CalendarFixture::expire_cursors(&f);
    let before = f.state().reads.len();

    run.open().await;
    run.refreshed().await;
    assert!(
        f.state().reads.len() > before + 1,
        "the old cursor, then a snapshot"
    );
    assert_eq!(title(&run, "a").as_deref(), Some("Mine"));
    assert!(f.state().edits.is_empty());
    {
        let mut store = run.store();
        let now = jiff::Timestamp::now().as_millisecond();
        let hyperbox_core::contract::calendar::NextAction::Due(queued) =
            store.next_calendar_action(run.account, i64::MAX).unwrap()
        else {
            panic!("the edit waits")
        };
        store.retry_calendar_action(queued.id, now).unwrap();
    }
    run.engine().send_calendar_actions(run.account);
    assert_eq!(outcomes(&mut run, 1).await, [sent(E1)]);
    assert_eq!(f.state().edits, [E1]);
    assert_eq!(summary(&f, "a"), "Mine");
    run.refresh().await;
    assert_eq!(title(&run, "a").as_deref(), Some("Mine"));
    run.stop().await;
}

/// The deletes of a series as the person makes them: one occurrence, then the following ones,
/// then the whole series.
#[tokio::test]
async fn deletes_of_this_following_and_all_go_to_google_as_before() {
    let f = FakeGoogle::start().await;
    f.state().takes_edits = true;
    let starts = starts();
    f.put_series(HOME, "weekly", "Standup", "FREQ=WEEKLY;COUNT=4", &starts);
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    let occurrence = |i: usize| format!("weekly_{}", basic(starts[i]));

    run.delete_as(&occurrence(1), Scope::This, E1);
    run.engine().send_calendar_actions(run.account);
    assert_eq!(outcomes(&mut run, 1).await, [sent(E1)]);
    run.refresh().await;
    {
        let state = f.state();
        let last = state.writes.last().unwrap();
        assert_eq!(
            (last.method.as_str(), last.id.as_str()),
            ("DELETE", &*occurrence(1))
        );
    }
    assert_eq!(title(&run, &occurrence(1)), None);
    assert!(title(&run, &occurrence(2)).is_some());

    run.delete_as(&occurrence(2), Scope::Following, E2);
    run.engine().send_calendar_actions(run.account);
    assert_eq!(outcomes(&mut run, 1).await, [sent(E2)]);
    {
        let state = f.state();
        let last = state.writes.last().unwrap();
        assert_eq!(
            (last.method.as_str(), last.id.as_str()),
            ("PATCH", "weekly")
        );
        let rule = last.body["recurrence"].to_string();
        assert!(rule.contains("UNTIL="), "{rule}");
    }
    assert_eq!(title(&run, &occurrence(3)), None);
    assert!(title(&run, &occurrence(0)).is_some());

    run.delete_as(&occurrence(0), Scope::All, E3);
    run.engine().send_calendar_actions(run.account);
    assert_eq!(outcomes(&mut run, 1).await, [sent(E3)]);
    {
        let state = f.state();
        let last = state.writes.last().unwrap();
        assert_eq!(
            (last.method.as_str(), last.id.as_str()),
            ("DELETE", "weekly")
        );
        assert_eq!(last.send_updates.as_deref(), Some("all"));
    }
    run.refresh().await;
    assert!(run.rows().is_empty());
    assert!(!run.queued());
    run.stop().await;
}
