//! The conflict choices (contract v16c) through the Google adapter and
//! [`FakeGoogle`], with their interrupted cases: "Keep mine" cut after Google stored it, "Use
//! Google's" undone and the app killed, a conflict across a snapshot and a delete on Google,
//! and an answer to an invitation through `respond` in both etag models.
use std::sync::mpsc;
use std::time::Duration;

use hyperbox_conformance::calendar_suite::{CalendarFixture, Run};
use hyperbox_conformance::google_calendar::{FakeGoogle, HOME, basic, rfc3339};
use hyperbox_core::contract::calendar::{
    CalendarRange, Change, EventAction, LocalChange, Rsvp, Scope,
};
use hyperbox_core::contract::store::Store;
use hyperbox_sync::{CalendarOutcome, Event};
use serde_json::json;

const E1: &str = "00000000-0000-4000-8000-0000000000e1";
/// A Google id (base32hex, 5 or more characters): "Keep mine" over a delete inserts it again.
const ID: &str = "abc01";
const KEEP: &str = "00000000-0000-4000-8000-00000000000c";
const DAY_MS: i64 = 86_400_000;
const HOUR_MS: i64 = 3_600_000;

fn tomorrow() -> i64 {
    (jiff::Timestamp::now().as_millisecond() + DAY_MS) / HOUR_MS * HOUR_MS
}

fn window() -> CalendarRange {
    hyperbox_sync::calendar_window(jiff::Timestamp::now().as_millisecond()).unwrap()
}

/// The next `n` ends of queued changes.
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

fn sent(request: &str) -> CalendarOutcome {
    CalendarOutcome::Sent {
        request: request.into(),
        meet_failed: false,
    }
}

fn title(run: &Run<'_, FakeGoogle>, uid: &str) -> Option<String> {
    (run.rows().into_iter())
        .find(|e| e.uid == uid)
        .map(|e| e.title)
}

fn summary(f: &FakeGoogle, id: &str) -> serde_json::Value {
    f.state().events[&(HOME.to_owned(), id.to_owned())].json["summary"].clone()
}

/// The state of each row of the object `uid`.
fn states(run: &Run<'_, FakeGoogle>, uid: &str) -> Vec<String> {
    let db = rusqlite::Connection::open(run.store_path()).unwrap();
    let mut statement = db
        .prepare("SELECT state FROM calendar_items WHERE uid = ? ORDER BY recurrence_id")
        .unwrap();
    statement
        .query_map([uid], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

/// The event `ID` with a conflict: the person renamed it "Mine" offline, another device renamed
/// it "Theirs" (Google answers the PATCH with 412). The engine is stopped after it.
async fn conflict(f: &FakeGoogle) -> Run<'_, FakeGoogle> {
    f.state().takes_edits = true;
    f.put_in(HOME, ID, "A", tomorrow());
    let mut run = Run::start(f).await;
    run.refreshed().await;
    run.stop().await;
    run.edit_as(ID, "Mine", E1);
    f.state().race = Some((ID.into(), json!({ "summary": "Theirs" })));
    run.open().await;
    let end = outcomes(&mut run, 1).await;
    assert!(
        matches!(&end[..], [CalendarOutcome::Conflict { .. }]),
        "{end:?}"
    );
    run.stop().await;
    assert_eq!(title(&run, ID).as_deref(), Some("Mine"));
    run
}

fn calendar(run: &Run<'_, FakeGoogle>) -> i64 {
    run.store().calendars().unwrap()[0].id
}

/// "Keep mine" is cut after Google stored it and before its answer came. The restart sends the
/// same request: Google's copy shows this request's own edit, so the replay is done, nothing is
/// written twice, and the conflict is gone.
#[tokio::test]
async fn keep_mine_cut_after_the_server_stored_it_is_recognised_on_replay() {
    let f = FakeGoogle::start().await;
    let mut run = conflict(&f).await;
    let cal = calendar(&run);
    run.store().keep_calendar_version(cal, ID, KEEP).unwrap();
    let (arrived, taken) = mpsc::channel();
    let (go, answer) = mpsc::channel();
    f.state().edit_gate = Some((arrived, answer));
    run.open().await;
    tokio::task::spawn_blocking(move || taken.recv().unwrap())
        .await
        .unwrap();
    run.stop().await;
    go.send(()).unwrap();
    assert!(run.queued(), "Keep mine waits for its answer");
    assert_eq!(summary(&f, ID), "Mine", "Google stored it");

    run.open().await;
    assert_eq!(outcomes(&mut run, 1).await, [sent(KEEP)]);
    {
        let state = f.state();
        let patches: Vec<_> = (state.writes.iter())
            .filter(|w| w.method == "PATCH")
            .collect();
        // The refused edit, then Keep mine once: the replay found its own edit and sent nothing.
        assert_eq!(patches.len(), 2, "{:?}", state.writes);
        assert_eq!(state.edits, [KEEP]);
        assert_eq!(patches[1].body["summary"], "Mine");
    }
    assert!(run.store().calendar_conflict(cal, ID).unwrap().is_none());
    assert_eq!(states(&run, ID), ["synced"]);
    assert_eq!(title(&run, ID).as_deref(), Some("Mine"));
    assert!(!run.queued());
    run.refresh().await;
    assert_eq!(title(&run, ID).as_deref(), Some("Mine"));
    run.stop().await;
}

/// "Use Google's", then Undo within its 6 seconds, then the app is killed before anything is
/// sent. The person's copy shows again and goes to Google once at the next start, written over
/// Google's copy (its revision), not over the one the conflict began with.
#[tokio::test]
async fn use_theirs_then_undo_then_app_kill_sends_mine_once() {
    let f = FakeGoogle::start().await;
    let mut run = conflict(&f).await;
    let cal = calendar(&run);
    let copies = run
        .store()
        .use_provider_version(cal, ID, &window())
        .unwrap();
    assert_eq!(title(&run, ID).as_deref(), Some("Theirs"));
    assert_eq!(states(&run, ID), ["synced"]);
    assert!(run.store().calendar_conflict(cal, ID).unwrap().is_none());
    // Undo: the person's copy is a conflict again and "Keep mine" is queued, in one write.
    run.store()
        .reopen_calendar_conflict(cal, ID, &copies, KEEP, &window())
        .unwrap();
    assert_eq!(title(&run, ID).as_deref(), Some("Mine"));
    assert_eq!(states(&run, ID), ["conflict"]);
    assert!(run.queued());
    // The app is killed here: the next start sends it.
    run.open().await;
    assert_eq!(outcomes(&mut run, 1).await, [sent(KEEP)]);
    assert_eq!(summary(&f, ID), "Mine");
    assert_eq!(f.state().edits, [KEEP]);
    assert_eq!(states(&run, ID), ["synced"]);
    run.refresh().await;
    assert_eq!(title(&run, ID).as_deref(), Some("Mine"));
    assert!(!run.queued());
    run.stop().await;
}

/// A conflict row survives a snapshot (an expired cursor), and the provider's copy follows
/// Google: a later change there replaces it, and a delete there makes it "deleted there". Then
/// "Keep mine" adds the person's copy again.
#[tokio::test]
async fn a_conflict_row_survives_a_snapshot_and_follows_a_delete_on_google() {
    let f = FakeGoogle::start().await;
    let mut run = conflict(&f).await;
    let cal = calendar(&run);
    f.state()
        .events
        .get_mut(&(HOME.to_owned(), ID.to_owned()))
        .unwrap()
        .json["summary"] = json!("Theirs again");
    f.expire_cursors();
    run.open().await;
    run.refreshed().await;
    assert_eq!(title(&run, ID).as_deref(), Some("Mine"));
    assert_eq!(states(&run, ID), ["conflict"]);
    let copies = run.store().calendar_conflict(cal, ID).unwrap().unwrap();
    assert_eq!(copies.local.unwrap().master.unwrap().event.title, "Mine");
    let remote = copies.remote.unwrap().master.unwrap();
    assert_eq!(remote.event.title, "Theirs again");

    f.delete_in(HOME, ID);
    run.refresh().await;
    assert_eq!(title(&run, ID).as_deref(), Some("Mine"));
    let copies = run.store().calendar_conflict(cal, ID).unwrap().unwrap();
    assert!(copies.remote.is_none(), "deleted on Google");
    run.stop().await;

    run.store().keep_calendar_version(cal, ID, KEEP).unwrap();
    run.open().await;
    assert_eq!(outcomes(&mut run, 1).await, [sent(KEEP)]);
    {
        let state = f.state();
        let event = &state.events[&(HOME.to_owned(), ID.to_owned())];
        assert!(!event.cancelled, "added again");
        assert_eq!(event.json["summary"], "Mine");
    }
    assert!(run.store().calendar_conflict(cal, ID).unwrap().is_none());
    assert_eq!(states(&run, ID), ["synced"]);
    run.stop().await;
}

/// An invitation to a weekly series from another organizer, with the account as a guest.
fn invitation(f: &FakeGoogle, starts: &[i64]) {
    let length = HOUR_MS;
    f.put_json(
        HOME,
        (starts[0], starts[starts.len() - 1] + length),
        json!({
            "id": "inv", "status": "confirmed", "summary": "Review",
            "start": { "dateTime": rfc3339(starts[0]), "timeZone": "UTC" },
            "end": { "dateTime": rfc3339(starts[0] + length), "timeZone": "UTC" },
            "recurrence": [format!("RRULE:FREQ=WEEKLY;COUNT={}", starts.len())],
            "organizer": { "email": "boss@example.com" },
            "attendees": [
                { "email": "boss@example.com", "organizer": true, "responseStatus": "accepted" },
                { "email": "me@example.com", "self": true, "responseStatus": "needsAction" },
                { "email": "z@example.com", "responseStatus": "declined" },
            ],
        }),
    );
    f.state()
        .series
        .insert((HOME.into(), "inv".into()), (starts.to_vec(), length));
}

/// Queues the account's answer on the stored occurrence `uid` as the app does.
fn answer(
    f: &FakeGoogle,
    run: &Run<'_, FakeGoogle>,
    uid: &str,
    scope: Scope,
    answer: Rsvp,
    request: &str,
) {
    let cal = calendar(run);
    let row = (run.rows().into_iter())
        .find(|e| e.uid == uid)
        .expect("the occurrence is stored");
    let series = Some(row.details.series_id.clone()).filter(|s| !s.is_empty());
    let action = EventAction {
        request: request.into(),
        calendar: f.calendar(),
        uid: uid.into(),
        etag: row.details.etag.clone(),
        series: series.clone(),
        scope,
        change: Change::Answer(answer),
    };
    let local = LocalChange::Series {
        uid,
        series: series.as_deref().filter(|_| scope != Scope::This),
        following: (scope == Scope::Following).then(|| row.details.original_start_ms.unwrap()),
        answer: Some(answer),
    };
    run.store()
        .queue_calendar_action(cal, &action, local)
        .unwrap();
}

/// RSVP as before, in both etag models (an occurrence shown with its master's etag, or with an
/// etag of its own): `respond` sets only the account's own entry on Google's current copy of
/// the occurrence; the organizer's and the other guests' entries stay. "Following" answers each
/// later occurrence (no split); only the first tells the organizer.
#[tokio::test]
async fn an_answer_goes_through_respond_in_both_etag_models() {
    for own_etags in [false, true] {
        let f = FakeGoogle::start().await;
        f.state().takes_edits = true;
        f.state().instance_etags = own_etags;
        let starts: Vec<i64> = (0..4).map(|i| tomorrow() + i * 7 * DAY_MS).collect();
        invitation(&f, &starts);
        let mut run = Run::start(&f).await;
        run.refreshed().await;
        run.stop().await;
        let second = format!("inv_{}", basic(starts[1]));
        answer(&f, &run, &second, Scope::This, Rsvp::Yes, E1);
        run.open().await;
        assert_eq!(
            outcomes(&mut run, 1).await,
            [sent(E1)],
            "own etags {own_etags}"
        );
        {
            let state = f.state();
            let write = state.writes.last().unwrap();
            assert_eq!(
                (write.method.as_str(), write.id.as_str()),
                ("PATCH", second.as_str())
            );
            assert_eq!(write.send_updates.as_deref(), Some("all"));
            assert_eq!(
                write.body,
                json!({ "attendeesOmitted": true,
                    "attendees": [{ "email": "me@example.com", "responseStatus": "accepted" }] })
            );
            let exception = &state.events[&(HOME.to_owned(), second.clone())].json;
            let status = |email: &str| {
                (exception["attendees"].as_array().unwrap().iter())
                    .find(|a| a["email"] == email)
                    .map(|a| a["responseStatus"].clone())
            };
            assert_eq!(status("me@example.com"), Some(json!("accepted")));
            assert_eq!(
                status("z@example.com"),
                Some(json!("declined")),
                "others stay"
            );
        }
        let row = (run.rows().into_iter()).find(|e| e.uid == second).unwrap();
        assert_eq!(row.details.response, Some(Rsvp::Yes));
        run.stop().await;

        let third = format!("inv_{}", basic(starts[2]));
        let before = f.state().writes.len();
        answer(&f, &run, &third, Scope::Following, Rsvp::No, KEEP);
        run.open().await;
        assert_eq!(outcomes(&mut run, 1).await, [sent(KEEP)]);
        {
            let state = f.state();
            let writes: Vec<_> = state.writes[before..].iter().collect();
            let ids: Vec<_> = writes.iter().map(|w| w.id.clone()).collect();
            assert_eq!(
                ids,
                [third.clone(), format!("inv_{}", basic(starts[3]))],
                "no split"
            );
            assert_eq!(writes[0].send_updates.as_deref(), Some("all"));
            assert_eq!(writes[1].send_updates.as_deref(), Some("none"));
            assert!(state.writes.iter().all(|w| w.method == "PATCH"));
        }
        run.stop().await;
    }
}

/// An organizer split a weekly series ("this and following"): Google names the new series
/// `<first>_R<date>`, and each of its occurrences keeps the first series' id. The answer on a
/// moved occurrence of the new series goes to that id, not to `<series>_<RECURRENCE-ID>`, which
/// Google does not know.
#[tokio::test]
async fn an_answer_on_an_occurrence_of_a_split_series_goes_to_its_own_id() {
    let f = FakeGoogle::start().await;
    f.state().takes_edits = true;
    let starts: Vec<i64> = (0..3).map(|i| tomorrow() + i * 7 * DAY_MS).collect();
    let series = format!("inv_R{}", basic(starts[0]).trim_end_matches('Z'));
    let occurrence = format!("inv_{}", basic(starts[1]));
    let guests = json!([
        { "email": "boss@example.com", "organizer": true, "responseStatus": "accepted" },
        { "email": "me@example.com", "self": true, "responseStatus": "needsAction" },
        { "email": "z@example.com", "responseStatus": "declined" },
    ]);
    f.put_json(
        HOME,
        (starts[0], starts[2] + HOUR_MS),
        json!({
            "id": series, "status": "confirmed", "summary": "Roadmap",
            "start": { "dateTime": rfc3339(starts[0]), "timeZone": "UTC" },
            "end": { "dateTime": rfc3339(starts[0] + HOUR_MS), "timeZone": "UTC" },
            "recurrence": ["RRULE:FREQ=WEEKLY;COUNT=3"],
            "organizer": { "email": "boss@example.com" },
            "attendees": guests,
        }),
    );
    // Moved by half an hour, so Google keeps it as an exception.
    let moved = starts[1] + HOUR_MS / 2;
    f.put_json(
        HOME,
        (moved, moved + HOUR_MS),
        json!({
            "id": occurrence, "status": "confirmed", "summary": "Roadmap",
            "recurringEventId": series,
            "originalStartTime": { "dateTime": rfc3339(starts[1]), "timeZone": "UTC" },
            "start": { "dateTime": rfc3339(moved), "timeZone": "UTC" },
            "end": { "dateTime": rfc3339(moved + HOUR_MS), "timeZone": "UTC" },
            "organizer": { "email": "boss@example.com" },
            "attendees": guests,
        }),
    );
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.stop().await;
    answer(&f, &run, &occurrence, Scope::This, Rsvp::Yes, E1);
    run.open().await;
    assert_eq!(outcomes(&mut run, 1).await, [sent(E1)]);
    {
        let state = f.state();
        let write = state.writes.last().expect("the answer is written");
        assert_eq!(
            (write.method.as_str(), write.id.as_str()),
            ("PATCH", occurrence.as_str())
        );
        let stored = &state.events[&(HOME.to_owned(), occurrence.clone())].json;
        let me = (stored["attendees"].as_array().unwrap().iter())
            .find(|a| a["email"] == "me@example.com")
            .unwrap();
        assert_eq!(me["responseStatus"], "accepted");
    }
    let row = (run.rows().into_iter())
        .find(|e| e.uid == occurrence)
        .unwrap();
    assert_eq!(row.details.response, Some(Rsvp::Yes));
    run.stop().await;
}

/// Google refuses "Keep mine" (here: another person organizes the event now). The conflict stays
/// open with both copies, the person's copy stays shown, and nothing rolls back (owner answer 4).
#[tokio::test]
async fn a_refused_keep_mine_leaves_the_conflict_open() {
    let f = FakeGoogle::start().await;
    let mut run = conflict(&f).await;
    let cal = calendar(&run);
    run.store().keep_calendar_version(cal, ID, KEEP).unwrap();
    f.state()
        .events
        .get_mut(&(HOME.to_owned(), ID.to_owned()))
        .unwrap()
        .json["organizer"] = json!({ "email": "boss@example.com" });
    run.open().await;
    let end = outcomes(&mut run, 1).await;
    assert!(
        matches!(&end[..], [CalendarOutcome::Failed { requests, .. }] if requests == &[KEEP]),
        "{end:?}"
    );
    assert_eq!(summary(&f, ID), "Theirs");
    assert_eq!(title(&run, ID).as_deref(), Some("Mine"));
    assert_eq!(states(&run, ID), ["conflict"]);
    let copies = run.store().calendar_conflict(cal, ID).unwrap().unwrap();
    assert_eq!(copies.local.unwrap().master.unwrap().event.title, "Mine");
    assert!(!run.queued());
    run.stop().await;
}

/// "Use Google's", then the app quits inside the 6 seconds of its Undo. The undo was in memory
/// only, so Google's copy stays: no conflict, nothing queued, and nothing is written at the
/// next start.
#[tokio::test]
async fn use_theirs_then_quit_inside_the_undo_window_keeps_googles_copy() {
    let f = FakeGoogle::start().await;
    let mut run = conflict(&f).await;
    let cal = calendar(&run);
    run.store()
        .use_provider_version(cal, ID, &window())
        .unwrap();
    let writes = f.state().writes.len();
    run.open().await;
    run.refreshed().await;
    assert_eq!(title(&run, ID).as_deref(), Some("Theirs"));
    assert_eq!(states(&run, ID), ["synced"]);
    assert!(run.store().calendar_conflict(cal, ID).unwrap().is_none());
    assert!(!run.queued());
    assert_eq!(f.state().writes.len(), writes, "nothing is sent");
    run.stop().await;
}

/// Waits until the fake read one event `n` times (the adapter reads it before each write).
async fn event_reads(f: &FakeGoogle, n: usize) {
    tokio::time::timeout(Duration::from_secs(60), async {
        while f.state().event_reads.len() < n {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the write was not tried");
}

/// "Keep mine" while Google is down (every write answers 503): it stays queued, the person's
/// copy stays shown as the conflict, and a restart with Google back sends it once.
#[tokio::test]
async fn keep_mine_while_google_is_down_waits_and_keeps_the_conflict() {
    let f = FakeGoogle::start().await;
    let mut run = conflict(&f).await;
    let cal = calendar(&run);
    run.store().keep_calendar_version(cal, ID, KEEP).unwrap();
    f.state().takes_edits = false;
    let before = f.state().event_reads.len();
    run.open().await;
    event_reads(&f, before + 1).await;
    run.stop().await;
    assert_eq!(summary(&f, ID), "Theirs");
    assert!(run.queued(), "Keep mine waits");
    assert_eq!(title(&run, ID).as_deref(), Some("Mine"));
    assert_eq!(states(&run, ID), ["conflict"]);
    assert!(run.store().calendar_conflict(cal, ID).unwrap().is_some());

    f.state().takes_edits = true;
    run.open().await;
    assert_eq!(outcomes(&mut run, 1).await, [sent(KEEP)]);
    assert_eq!(summary(&f, ID), "Mine");
    assert_eq!(f.state().edits, [KEEP]);
    assert!(run.store().calendar_conflict(cal, ID).unwrap().is_none());
    assert_eq!(states(&run, ID), ["synced"]);
    run.stop().await;
}

/// The person deleted the event here while another device renamed it: the conflict keeps
/// Google's copy and no local copy. "Keep mine" deletes it on Google, and the rows go.
#[tokio::test]
async fn keep_mine_on_an_event_deleted_here_deletes_it_on_google() {
    let f = FakeGoogle::start().await;
    f.state().takes_edits = true;
    f.put_in(HOME, ID, "A", tomorrow());
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.stop().await;
    run.delete_as(ID, Scope::All, E1);
    f.state().race = Some((ID.into(), json!({ "summary": "Theirs" })));
    run.open().await;
    let end = outcomes(&mut run, 1).await;
    assert!(
        matches!(&end[..], [CalendarOutcome::Conflict { .. }]),
        "{end:?}"
    );
    run.stop().await;
    let cal = calendar(&run);
    let copies = run.store().calendar_conflict(cal, ID).unwrap().unwrap();
    assert!(copies.local.is_none(), "deleted here");
    assert_eq!(copies.remote.unwrap().master.unwrap().event.title, "Theirs");
    assert_eq!(title(&run, ID), None, "the week keeps the person's delete");

    run.store().keep_calendar_version(cal, ID, KEEP).unwrap();
    run.open().await;
    assert_eq!(outcomes(&mut run, 1).await, [sent(KEEP)]);
    assert!(f.state().events[&(HOME.to_owned(), ID.to_owned())].cancelled);
    assert!(run.store().calendar_conflict(cal, ID).unwrap().is_none());
    assert!(states(&run, ID).is_empty(), "{:?}", states(&run, ID));
    run.refresh().await;
    assert_eq!(title(&run, ID), None);
    run.stop().await;
}
