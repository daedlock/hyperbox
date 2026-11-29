//! The calendar action queue on the Google adapter and [`FakeGoogle`] when the save after a
//! send fails (HB-236): the provider has the change, so only the save is tried again.
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::Duration;

use hyperbox_conformance::calendar_suite::Run;
use hyperbox_conformance::google_calendar::{FakeGoogle, HOME};
use hyperbox_sync::{CalendarOutcome, Event};
use rusqlite::{Connection, TransactionBehavior};
use tokio::sync::broadcast;

const E1: &str = "00000000-0000-4000-8000-0000000000e1";
const E2: &str = "00000000-0000-4000-8000-0000000000e2";
const DAY_MS: i64 = 86_400_000;

/// Two quick edits of one event, E1 then E2. Google takes E1, and another connection holds the
/// store's write lock while the engine saves that result. The save waits for the lock: E2 goes
/// next, each edit goes once, and there is no conflict.
#[tokio::test]
async fn two_quick_edits_with_a_locked_save_send_e2_once() {
    let f = FakeGoogle::start().await;
    let mut run = two_edits_queued(&f).await;
    let holder = when_e1_answers(&f, run.store_path(), |mut db, go| {
        let lock = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        go.send(()).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        drop(lock);
    });
    let mut events = open(&mut run).await;
    let outcomes = two_outcomes(&mut events).await;
    holder.join().unwrap();
    each_edit_once_and_e2_kept(&f, &run, &outcomes);
    run.stop().await;
}

/// The save of E1's result fails (a fault that lasts longer than the busy timeout). The engine
/// saves it again later and never sends E1 again.
#[tokio::test]
async fn a_failed_save_after_a_confirmed_send_saves_again_without_a_new_send() {
    let f = FakeGoogle::start().await;
    let mut run = two_edits_queued(&f).await;
    let fault = when_e1_answers(&f, run.store_path(), |db, go| {
        db.execute_batch(
            "CREATE TRIGGER cut BEFORE DELETE ON calendar_actions
             BEGIN SELECT RAISE(ABORT, 'cut'); END;",
        )
        .unwrap();
        go.send(()).unwrap();
        std::thread::sleep(Duration::from_secs(1));
        db.execute_batch("DROP TRIGGER cut").unwrap();
    });
    let mut events = open(&mut run).await;
    let outcomes = two_outcomes(&mut events).await;
    fault.join().unwrap();
    each_edit_once_and_e2_kept(&f, &run, &outcomes);
    run.stop().await;
}

/// The event "a" synced, then E1 and E2 queued while the app is closed.
async fn two_edits_queued(f: &FakeGoogle) -> Run<'_, FakeGoogle> {
    f.state().takes_edits = true;
    let now = jiff::Timestamp::now().as_millisecond();
    f.put_in(HOME, "a", "A", now + DAY_MS);
    let mut run = Run::start(f).await;
    run.refreshed().await;
    run.stop().await;
    run.edit_as("a", "E1", E1);
    run.edit_as("a", "E2", E2);
    run
}

/// Runs `act` on its own connection to the store file when the fake has taken the first edit.
/// The fake answers once `act` sends on its sender.
fn when_e1_answers(
    f: &FakeGoogle,
    store: PathBuf,
    act: impl FnOnce(Connection, mpsc::Sender<()>) + Send + 'static,
) -> JoinHandle<()> {
    let (arrived, taken) = mpsc::channel();
    let (go, answer) = mpsc::channel();
    f.state().edit_gate = Some((arrived, answer));
    std::thread::spawn(move || {
        taken.recv().unwrap();
        act(Connection::open(store).unwrap(), go);
    })
}

async fn open(run: &mut Run<'_, FakeGoogle>) -> broadcast::Receiver<Event> {
    run.open().await;
    run.engine().events()
}

/// The first two ends of queued changes, or the first one that is not `Sent`.
async fn two_outcomes(events: &mut broadcast::Receiver<Event>) -> Vec<CalendarOutcome> {
    let mut outcomes = Vec::new();
    tokio::time::timeout(Duration::from_secs(60), async {
        while outcomes.len() < 2 {
            if let Event::CalendarAction { outcome, .. } = events.recv().await.unwrap() {
                let sent = matches!(outcome, CalendarOutcome::Sent { .. });
                outcomes.push(outcome);
                if !sent {
                    return;
                }
            }
        }
    })
    .await
    .expect("the queued changes did not end");
    outcomes
}

fn each_edit_once_and_e2_kept(
    f: &FakeGoogle,
    run: &Run<'_, FakeGoogle>,
    outcomes: &[CalendarOutcome],
) {
    let sent = |request: &str| CalendarOutcome::Sent {
        request: request.into(),
        meet_failed: false,
    };
    assert_eq!(outcomes, [sent(E1), sent(E2)]);
    let (server_title, server_etag) = {
        let state = f.state();
        assert_eq!(state.edits, [E1, E2]);
        // A write reads the event before it sends, and once after for its new revision: two
        // reads are one send.
        assert_eq!(state.event_reads, ["a"; 4]);
        let event = &state.events[&(HOME.to_owned(), "a".to_owned())].json;
        (event["summary"].clone(), event["etag"].clone())
    };
    assert_eq!(server_title, "E2");
    let row = run.rows().into_iter().find(|e| e.uid == "a").unwrap();
    assert_eq!(row.title, "E2");
    assert_eq!(row.details.etag, server_etag.as_str().unwrap());
    assert!(!run.queued());
}
