//! CalDAV writes through the engine (contract v16b) on [`FakeCalDav`] with the Fastmail
//! and iCloud layouts: creates, edits and deletes of single events and of series occurrences,
//! and the interrupted cases of the slice. A write's answer is lost before its status line
//! (`lose_answers`) or after it (`cut_after_status`); the replay sends the same precondition
//! and finds its own copy. Another device's change is a conflict that keeps the person's copy.
//! A split of a series writes its new series first, and is never left half done. The conflict
//! choices (contract v16c): "Keep mine", and "Use Fastmail's" with its Undo.
use std::sync::mpsc;
use std::time::Duration;

use hyperbox_conformance::caldav_calendar::CalDavFixture;
use hyperbox_conformance::calendar_suite::{CalendarFixture, Run};
use hyperbox_core::contract::calendar::{
    CalendarEvent, CalendarObject, Change, EventAction, EventEdit, Guest, GuestStatus, LocalChange,
    Role, Scope,
};
use hyperbox_sync::{CalendarOutcome, Event};
use rusqlite::{Connection, TransactionBehavior};

const E1: &str = "00000000-0000-4000-8000-0000000000e1";
const E2: &str = "00000000-0000-4000-8000-0000000000e2";
const MADE: &str = "6f1c2b9a-5d1e-4c3b-9a7f-2e8d4c1b0a9e";
const DAY_MS: i64 = 86_400_000;
const HOUR_MS: i64 = 3_600_000;
const WEEK_MS: i64 = 7 * DAY_MS;

fn tomorrow() -> i64 {
    (jiff::Timestamp::now().as_millisecond() + DAY_MS) / HOUR_MS * HOUR_MS
}

/// RFC 5545 UTC date-time, the RECURRENCE-ID form.
fn utc(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms)
        .unwrap()
        .strftime("%Y%m%dT%H%M%SZ")
        .to_string()
}

async fn writing(f: CalDavFixture) -> CalDavFixture {
    f.writing()
}

/// The Fastmail layout, or the iCloud one (no `ETag` on a PUT, a GET for each read-back).
async fn layout(icloud: bool) -> CalDavFixture {
    match icloud {
        true => CalDavFixture::icloud().await.writing(),
        false => CalDavFixture::fastmail().await.writing(),
    }
}

/// The next `n` ends of queued changes, and whether a conflict was raised.
async fn outcomes(run: &mut Run<'_, CalDavFixture>, n: usize) -> (Vec<CalendarOutcome>, bool) {
    let events = run.events();
    let mut ends = Vec::new();
    let mut conflict = false;
    tokio::time::timeout(Duration::from_secs(60), async {
        while ends.len() < n {
            match events.recv().await.unwrap() {
                Event::CalendarAction { outcome, .. } => ends.push(outcome),
                Event::CalendarConflict { .. } => conflict = true,
                _ => {}
            }
        }
    })
    .await
    .expect("the queued changes did not end");
    (ends, conflict)
}

fn is_sent(outcome: &CalendarOutcome) -> bool {
    matches!(outcome, CalendarOutcome::Sent { .. })
}

/// The server's text of `name` in the personal calendar.
fn server(f: &CalDavFixture, name: &str) -> Option<String> {
    f.personal(|c| c.object(name)).map(|(ics, _)| ics)
}

fn etag(f: &CalDavFixture, name: &str) -> String {
    f.personal(|c| c.object(name)).unwrap().1
}

/// The PUT and DELETE requests the host got, and the `If-Match` / `If-None-Match` of each.
async fn writes(f: &CalDavFixture) -> Vec<(String, Option<String>, Option<String>)> {
    let requests = f.fake.requests(f.host()).await;
    let matches = f.fake.header(f.host(), "if-match").await;
    let none = f.fake.header(f.host(), "if-none-match").await;
    (requests.into_iter().zip(matches).zip(none))
        .filter(|((r, _), _)| r.starts_with("PUT ") || r.starts_with("DELETE "))
        .map(|((r, m), n)| (r, m, n))
        .collect()
}

fn row(run: &Run<'_, CalDavFixture>, uid: &str) -> Option<CalendarEvent> {
    run.rows().into_iter().find(|e| e.uid == uid)
}

fn calendar(run: &Run<'_, CalDavFixture>, f: &CalDavFixture) -> i64 {
    (run.store().calendars().unwrap().into_iter())
        .find(|c| c.remote_id == f.calendar())
        .unwrap()
        .id
}

/// The stored copies of a conflict on the object `uid`: the person's and the provider's.
fn conflict(
    run: &Run<'_, CalDavFixture>,
    uid: &str,
) -> (Option<CalendarObject>, Option<CalendarObject>) {
    let db = Connection::open(run.store_path()).unwrap();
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

fn conflicts(run: &Run<'_, CalDavFixture>) -> i64 {
    let db = Connection::open(run.store_path()).unwrap();
    db.query_row("SELECT count(*) FROM calendar_conflicts", [], |r| r.get(0))
        .unwrap()
}

/// A weekly series of four from `start` with its second occurrence moved an hour later.
fn put_series(f: &CalDavFixture, start: i64) {
    let second = start + WEEK_MS;
    let ics = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//example.com//fake//EN\r\nBEGIN:VEVENT\r\n\
UID:s1\r\nDTSTAMP:20261118T090000Z\r\nDTSTART:{}\r\nDTEND:{}\r\nRRULE:FREQ=WEEKLY;COUNT=4\r\n\
SUMMARY:Standup\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:s1\r\nDTSTAMP:20261118T090000Z\r\n\
RECURRENCE-ID:{}\r\nDTSTART:{}\r\nDTEND:{}\r\nSUMMARY:Standup (moved)\r\nEND:VEVENT\r\n\
END:VCALENDAR\r\n",
        utc(start),
        utc(start + HOUR_MS),
        utc(second),
        utc(second + HOUR_MS),
        utc(second + 2 * HOUR_MS),
    );
    f.personal(|c| c.put_at("s1.ics", &ics, &utc(start), &utc(start + 5 * WEEK_MS)));
}

fn sent_now(run: &Run<'_, CalDavFixture>) {
    run.engine().send_calendar_actions(run.account);
}

/// The app is cut off after the server stored a create: once before the answer's status line,
/// once after it. The replay sends the same UID with `If-None-Match: *`, the server answers
/// 412, and the read-back is this create's own object: one object, sent once, and the row
/// takes the server's etag at the next refresh.
#[tokio::test]
async fn put_cut_after_request_replays_with_same_uid_and_makes_one_object() {
    for (cut_after_status, icloud) in [(false, false), (true, false), (true, true)] {
        let f = layout(icloud).await;
        let mut run = Run::start(&f).await;
        run.refreshed().await;
        if cut_after_status {
            f.fake
                .cut_after_status(f.host(), &format!("{MADE}.ics"))
                .await;
        } else {
            f.state().lose_answers = 1;
        }
        run.create(MADE, "New", tomorrow());
        sent_now(&run);
        let (ends, raised) = outcomes(&mut run, 1).await;
        assert!(is_sent(&ends[0]), "{cut_after_status}: {ends:?}");
        assert!(!raised);
        let name = format!("{MADE}.ics");
        assert_eq!(f.personal(|c| c.named(MADE)), std::slice::from_ref(&name));
        let sent = writes(&f).await;
        assert_eq!(sent.len(), 2, "{sent:?}");
        assert!(sent.iter().all(|(r, m, n)| r.starts_with("PUT ")
            && r.ends_with(&name)
            && m.is_none()
            && n.as_deref() == Some("*")));
        assert!(server(&f, &name).unwrap().contains("SUMMARY:New"));
        run.refresh().await;
        let row = row(&run, MADE).unwrap();
        assert_eq!(row.title, "New");
        assert_eq!(row.details.etag, etag(&f, &name));
        assert!(!run.queued());
        run.stop().await;
    }
}

/// The app is cut off after the server stored an edit (after the status line, and on a server
/// that rewrites what it stores). The replay's `If-Match` gets 412, and the server's copy holds
/// this edit: it is recognised as ours, not as a conflict.
#[tokio::test]
async fn edit_cut_after_the_server_stored_it_is_ours_not_a_conflict() {
    for rewrites in [false, true] {
        let f = writing(CalDavFixture::fastmail().await).await;
        f.personal(|c| c.quirks.rewrites = rewrites);
        f.put("a", "A", tomorrow());
        let mut run = Run::start(&f).await;
        run.refreshed().await;
        let seen = etag(&f, "a.ics");
        f.fake.cut_after_status(f.host(), "a.ics").await;
        run.edit("a", "Mine");
        sent_now(&run);
        let (ends, raised) = outcomes(&mut run, 1).await;
        assert!(is_sent(&ends[0]), "{rewrites}: {ends:?}");
        assert!(!raised);
        let sent = writes(&f).await;
        assert_eq!(sent.len(), 2, "{sent:?}");
        assert!(
            sent.iter()
                .all(|(_, m, _)| m.as_deref() == Some(seen.as_str()))
        );
        let text = server(&f, "a.ics").unwrap();
        assert!(text.contains("SUMMARY:Mine"));
        assert_eq!(text.contains("X-SERVER-SEEN"), rewrites);
        assert_eq!(conflicts(&run), 0);
        run.refresh().await;
        let row = row(&run, "a").unwrap();
        assert_eq!(row.title, "Mine");
        assert_eq!(row.details.etag, etag(&f, "a.ics"));
        assert!(!run.queued());
        run.stop().await;
    }
}

/// Another device changes the event while an edit waits. The PUT's `If-Match` gets 412 with
/// the other copy: a conflict. The person's copy stays, both copies are kept, and the server
/// keeps the other device's change.
#[tokio::test]
async fn edit_that_meets_another_devices_change_is_a_conflict_and_keeps_the_local_copy() {
    let f = writing(CalDavFixture::icloud().await).await;
    f.put("a", "A", tomorrow());
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.stop().await;
    run.edit("a", "Mine");
    f.put("a", "Theirs", tomorrow());
    run.open().await;
    let (ends, raised) = outcomes(&mut run, 1).await;
    assert!(
        matches!(&ends[0], CalendarOutcome::Conflict { requests, .. } if requests.len() == 1),
        "{ends:?}"
    );
    assert!(raised);
    assert!(server(&f, "a.ics").unwrap().contains("SUMMARY:Theirs"));
    assert_eq!(writes(&f).await.len(), 1);
    assert_eq!(row(&run, "a").unwrap().title, "Mine");
    let (local, remote) = conflict(&run, "a");
    assert_eq!(local.unwrap().master.unwrap().event.title, "Mine");
    let remote = remote.unwrap();
    assert_eq!(remote.master.unwrap().event.title, "Theirs");
    assert_eq!(remote.revision.as_deref(), Some(etag(&f, "a.ics").as_str()));
    run.refresh().await;
    assert_eq!(row(&run, "a").unwrap().title, "Mine");
    assert!(!run.queued());
    run.stop().await;
}

/// A delete of an event that another device deleted meanwhile, and a delete whose answer was
/// lost after the server took it: both are done, the row is gone, and nothing is a conflict.
#[tokio::test]
async fn a_delete_of_an_already_deleted_object_is_done() {
    for (lost, icloud) in [(false, false), (true, false), (false, true)] {
        let f = layout(icloud).await;
        f.put("a", "A", tomorrow());
        let mut run = Run::start(&f).await;
        run.refreshed().await;
        if lost {
            f.fake.cut_after_status(f.host(), "a.ics").await;
        } else {
            f.delete("a");
        }
        run.delete_as("a", Scope::This, E1);
        sent_now(&run);
        let (ends, raised) = outcomes(&mut run, 1).await;
        assert!(is_sent(&ends[0]), "{lost}: {ends:?}");
        assert!(!raised);
        assert_eq!(server(&f, "a.ics"), None);
        let deletes = writes(&f).await;
        assert_eq!(deletes.len(), usize::from(lost), "{deletes:?}");
        run.refresh().await;
        assert!(row(&run, "a").is_none());
        assert!(!run.queued());
        run.stop().await;
    }
}

/// The whole calendar is away for a moment (404), as a mailbox on Cloudflare that runs an older
/// version. That says nothing about the event: the delete waits, and goes when the calendar is back.
#[tokio::test]
async fn a_delete_waits_while_the_calendar_is_away() {
    for icloud in [false, true] {
        let f = layout(icloud).await;
        f.put("a", "A", tomorrow());
        let mut run = Run::start(&f).await;
        run.refreshed().await;
        f.state().faults.push_back((404, None));
        run.delete_as("a", Scope::This, E1);
        sent_now(&run);
        let (ends, raised) = outcomes(&mut run, 1).await;
        assert!(is_sent(&ends[0]) && !raised, "{icloud}: {ends:?}");
        assert_eq!(server(&f, "a.ics"), None, "{icloud}");
        run.stop().await;
    }
}

/// A delete on iCloud, which answers a UID `text-match` with 412, of an event stored under a
/// name that is not its UID (iCloud changes some UIDs to name a file): the delete finds it in
/// the calendar's listing and deletes that object.
#[tokio::test]
async fn a_delete_finds_an_event_whose_name_is_not_its_uid() {
    for icloud in [false, true] {
        let f = layout(icloud).await;
        let start = tomorrow();
        f.put("a", "A", start);
        f.personal(|c| {
            let (ics, _) = c.object("a.ics").unwrap();
            c.delete("a.ics");
            c.put_at("a-renamed.ics", &ics, &utc(start), &utc(start + HOUR_MS));
        });
        let mut run = Run::start(&f).await;
        run.refreshed().await;
        run.delete_as("a", Scope::This, E1);
        sent_now(&run);
        let (ends, raised) = outcomes(&mut run, 1).await;
        assert!(is_sent(&ends[0]), "{icloud}: {ends:?}");
        assert!(!raised);
        assert_eq!(server(&f, "a-renamed.ics"), None, "{icloud}");
        assert_eq!(writes(&f).await.len(), 1, "{icloud}");
        run.stop().await;
    }
}

/// A rename of the moved occurrence of a series, an edit and a delete of an occurrence that
/// follows the rules: each changes that occurrence's RECURRENCE-ID override in the object,
/// and the master and the other occurrences stay.
#[tokio::test]
async fn an_occurrence_action_changes_only_that_occurrence() {
    let f = writing(CalDavFixture::fastmail().await).await;
    let start = tomorrow();
    put_series(&f, start);
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    let moved = format!("s1_{}", utc(start + WEEK_MS));
    let third = format!("s1_{}", utc(start + 2 * WEEK_MS));
    let fourth = format!("s1_{}", utc(start + 3 * WEEK_MS));
    assert_eq!(row(&run, &moved).unwrap().title, "Standup (moved)");
    run.edit_as(&moved, "Moved, renamed", E1);
    run.edit_as(&third, "Planning", E2);
    run.delete_as(&fourth, Scope::This, MADE);
    sent_now(&run);
    let (ends, raised) = outcomes(&mut run, 3).await;
    assert!(ends.iter().all(is_sent), "{ends:?}");
    assert!(!raised);
    let text = server(&f, "s1.ics").unwrap();
    assert_eq!(text.matches("BEGIN:VEVENT").count(), 3, "{text}");
    assert_eq!(text.matches("SUMMARY:Standup\r\n").count(), 1, "{text}");
    assert!(text.contains("SUMMARY:Moved\\, renamed"), "{text}");
    assert!(text.contains("SUMMARY:Planning"));
    assert!(
        text.contains(&format!("EXDATE:{}", utc(start + 3 * WEEK_MS))),
        "{text}"
    );
    run.refresh().await;
    let first = format!("s1_{}", utc(start));
    assert_eq!(row(&run, &first).unwrap().title, "Standup");
    assert_eq!(row(&run, &moved).unwrap().title, "Moved, renamed");
    assert_eq!(row(&run, &third).unwrap().title, "Planning");
    assert!(row(&run, &fourth).is_none());
    assert!(!run.queued());
    run.stop().await;
}

/// Queues "rename this and the following" from the third occurrence of `s1`, as the app would.
fn rename_following(run: &Run<'_, CalDavFixture>, f: &CalDavFixture, start: i64, request: &str) {
    let third = format!("s1_{}", utc(start + 2 * WEEK_MS));
    let mut event = row(run, &third).unwrap();
    event.title = "Planning".into();
    let action = EventAction {
        request: request.into(),
        calendar: f.calendar(),
        uid: third,
        etag: event.details.etag.clone(),
        series: Some("s1".into()),
        scope: Scope::Following,
        change: Change::Edit(EventEdit {
            title: Some("Planning".into()),
            when: None,
            guests: vec![],
            removed_guests: vec![],
            add_meet: false,
        }),
    };
    run.store()
        .queue_calendar_action(calendar(run, f), &action, LocalChange::Save(&[event]))
        .unwrap();
}

/// A split of the series from its third occurrence: the new series is written first. Its
/// answer is lost after the server stored it; the replay finds the new series made (done) and
/// ends the old one. One new series, the old one ends before the third occurrence.
#[tokio::test]
async fn a_following_split_writes_the_new_series_first_and_its_replay_is_done() {
    let f = writing(CalDavFixture::fastmail().await).await;
    let start = tomorrow();
    put_series(&f, start);
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    f.fake
        .cut_after_status(f.host(), &format!("{E1}.ics"))
        .await;
    rename_following(&run, &f, start, E1);
    sent_now(&run);
    let (ends, raised) = outcomes(&mut run, 1).await;
    assert!(is_sent(&ends[0]), "{ends:?}");
    assert!(!raised);
    let sent: Vec<String> = writes(&f).await.into_iter().map(|w| w.0).collect();
    let new = format!("{E1}.ics");
    assert_eq!(sent.len(), 3, "{sent:?}");
    assert!(sent[0].ends_with(&new) && sent[1].ends_with(&new));
    assert!(sent[2].ends_with("s1.ics"));
    assert_eq!(f.personal(|c| c.named(E1)), std::slice::from_ref(&new));
    let made = server(&f, &new).unwrap();
    assert!(made.contains("SUMMARY:Planning"));
    let old = server(&f, "s1.ics").unwrap();
    assert!(old.contains("UNTIL="), "{old}");
    run.stop().await;
}

/// Another device changed the series after the split was queued. The new series is written,
/// then the old one meets a 412: the split is undone (the new series is deleted), never left
/// half done, and the change is a conflict.
#[tokio::test]
async fn a_half_done_following_split_is_undone() {
    let f = writing(CalDavFixture::fastmail().await).await;
    let start = tomorrow();
    put_series(&f, start);
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.stop().await;
    rename_following(&run, &f, start, E1);
    let theirs = server(&f, "s1.ics")
        .unwrap()
        .replace("SUMMARY:Standup\r\n", "SUMMARY:Standup (theirs)\r\n");
    f.personal(|c| c.put_at("s1.ics", &theirs, &utc(start), &utc(start + 5 * WEEK_MS)));
    run.open().await;
    let (ends, raised) = outcomes(&mut run, 1).await;
    assert!(
        matches!(&ends[0], CalendarOutcome::Conflict { .. }),
        "{ends:?}"
    );
    assert!(raised);
    let sent: Vec<String> = writes(&f).await.into_iter().map(|w| w.0).collect();
    assert_eq!(sent.len(), 3, "{sent:?}");
    assert!(sent[0].starts_with("PUT ") && sent[0].ends_with(&format!("{E1}.ics")));
    assert!(sent[1].starts_with("PUT ") && sent[1].ends_with("s1.ics"));
    assert!(sent[2].starts_with("DELETE ") && sent[2].ends_with(&format!("{E1}.ics")));
    assert!(f.personal(|c| c.named(E1)).is_empty());
    assert_eq!(server(&f, "s1.ics").unwrap(), theirs);
    run.stop().await;
}

/// Two quick edits of one event, E1 then E2. The server took E1, and another
/// connection holds the store's write lock while the engine saves it (`lock`), or the save
/// fails for a second (not `lock`). The save is tried again, never the send: each edit goes
/// once, E2 ends on the server and in the store, and nothing is a conflict.
#[tokio::test]
async fn two_quick_edits_with_a_locked_or_failed_save_send_each_once() {
    for lock in [true, false] {
        let f = writing(CalDavFixture::fastmail().await).await;
        f.put("a", "A", tomorrow());
        let mut run = Run::start(&f).await;
        run.refreshed().await;
        run.stop().await;
        run.edit_as("a", "E1", E1);
        run.edit_as("a", "E2", E2);
        let (arrived, taken) = mpsc::channel();
        let (go, answer) = mpsc::channel();
        f.state().write_gate = Some((arrived, answer));
        let store = run.store_path();
        let fault = std::thread::spawn(move || {
            taken.recv().unwrap();
            let mut db = Connection::open(store).unwrap();
            if lock {
                let held = db
                    .transaction_with_behavior(TransactionBehavior::Immediate)
                    .unwrap();
                go.send(()).unwrap();
                std::thread::sleep(Duration::from_millis(500));
                drop(held);
            } else {
                db.execute_batch(
                    "CREATE TRIGGER cut BEFORE DELETE ON calendar_actions
                     BEGIN SELECT RAISE(ABORT, 'cut'); END;",
                )
                .unwrap();
                go.send(()).unwrap();
                std::thread::sleep(Duration::from_secs(1));
                db.execute_batch("DROP TRIGGER cut").unwrap();
            }
        });
        run.open().await;
        let (ends, raised) = outcomes(&mut run, 2).await;
        fault.join().unwrap();
        assert!(ends.iter().all(is_sent), "{lock}: {ends:?}");
        assert!(!raised);
        assert_eq!(writes(&f).await.len(), 2);
        assert!(server(&f, "a.ics").unwrap().contains("SUMMARY:E2"));
        run.refresh().await;
        let row = row(&run, "a").unwrap();
        assert_eq!(row.title, "E2");
        assert_eq!(row.details.etag, etag(&f, "a.ics"));
        assert!(!run.queued());
        run.stop().await;
    }
}

/// A gate for the next PUT or DELETE (`write_gate`): the server stores it, says so on the
/// receiver, and answers when the sender sends.
fn gate(f: &CalDavFixture) -> (mpsc::Receiver<()>, mpsc::Sender<()>) {
    let (arrived, taken) = mpsc::channel();
    let (go, answer) = mpsc::channel();
    f.state().write_gate = Some((arrived, answer));
    (taken, go)
}

async fn stored(taken: mpsc::Receiver<()>) {
    tokio::task::spawn_blocking(move || taken.recv().unwrap())
        .await
        .unwrap();
}

/// The person renames an event that Hyperbox just made, before any refresh: sent at once, and
/// made and renamed while offline: both sent when the app comes online. The rename starts
/// from the server's copy of the create, so it is sent and kept.
#[tokio::test]
async fn an_edit_of_a_new_event_before_a_refresh_is_sent_and_kept() {
    for (icloud, offline) in [(false, false), (true, false), (false, true), (true, true)] {
        let f = layout(icloud).await;
        let mut run = Run::start(&f).await;
        run.refreshed().await;
        if offline {
            run.stop().await;
            run.create(MADE, "New", tomorrow());
            run.edit_as(MADE, "Renamed", E2);
            run.open().await;
        } else {
            run.create(MADE, "New", tomorrow());
            sent_now(&run);
            let (ends, _) = outcomes(&mut run, 1).await;
            assert!(is_sent(&ends[0]), "{icloud}: {ends:?}");
            run.edit_as(MADE, "Renamed", E2);
            sent_now(&run);
        }
        let (ends, raised) = outcomes(&mut run, if offline { 2 } else { 1 }).await;
        assert!(ends.iter().all(is_sent), "{icloud} {offline}: {ends:?}");
        assert!(!raised);
        let name = format!("{MADE}.ics");
        assert!(server(&f, &name).unwrap().contains("SUMMARY:Renamed"));
        assert_eq!(writes(&f).await.len(), 2);
        assert_eq!(row(&run, MADE).unwrap().title, "Renamed");
        run.refresh().await;
        assert_eq!(row(&run, MADE).unwrap().title, "Renamed");
        assert!(!run.queued());
        run.stop().await;
    }
}

/// E1 is stored and its answer is cut; another device adds a line Hyperbox does not show
/// (CATEGORIES) before the replay. The replay holds E1 (ours), and E2 starts from the server's
/// copy: the other device's line stays.
#[tokio::test]
async fn a_replay_that_is_ours_keeps_the_lines_another_device_added() {
    let f = writing(CalDavFixture::fastmail().await).await;
    f.put("a", "A", tomorrow());
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.stop().await;
    run.edit_as("a", "E1", E1);
    run.edit_as("a", "E2", E2);
    f.fake.cut_after_status(f.host(), "a.ics").await;
    let (taken, go) = gate(&f);
    run.open().await;
    stored(taken).await;
    let text = server(&f, "a.ics").unwrap();
    let theirs = text.replace("SUMMARY:E1\r\n", "SUMMARY:E1\r\nCATEGORIES:Work\r\n");
    assert_ne!(theirs, text);
    f.personal(|c| c.put("a.ics", &theirs));
    go.send(()).unwrap();
    let (ends, raised) = outcomes(&mut run, 2).await;
    assert!(ends.iter().all(is_sent), "{ends:?}");
    assert!(!raised);
    let text = server(&f, "a.ics").unwrap();
    assert!(text.contains("SUMMARY:E2"), "{text}");
    assert!(text.contains("CATEGORIES:Work"), "{text}");
    run.stop().await;
}

/// A create is stored and its answer is cut; another device renames the new event before the
/// replay. The replay's `If-None-Match: *` finds a copy that is not ours: a conflict, and the
/// server keeps the other device's change.
#[tokio::test]
async fn a_create_replay_that_finds_another_devices_change_is_a_conflict() {
    let f = writing(CalDavFixture::fastmail().await).await;
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.stop().await;
    run.create(MADE, "New", tomorrow());
    run.edit_as(MADE, "E2", E2);
    let name = format!("{MADE}.ics");
    f.fake.cut_after_status(f.host(), &name).await;
    let (taken, go) = gate(&f);
    run.open().await;
    stored(taken).await;
    let text = server(&f, &name).unwrap();
    let theirs = text.replace("SUMMARY:New\r\n", "SUMMARY:Phone\r\n");
    assert_ne!(theirs, text);
    f.personal(|c| c.put(&name, &theirs));
    go.send(()).unwrap();
    let (ends, raised) = outcomes(&mut run, 1).await;
    assert!(
        matches!(&ends[0], CalendarOutcome::Conflict { requests, .. } if requests.len() == 2),
        "{ends:?}"
    );
    assert!(raised);
    assert_eq!(server(&f, &name).unwrap(), theirs);
    let (_, remote) = conflict(&run, MADE);
    assert_eq!(remote.unwrap().master.unwrap().event.title, "Phone");
    run.stop().await;
}

/// A split from the third occurrence: the new series is stored, then the old series' PUT is
/// stored and its answer is cut; another device changes the old series before the replay. The
/// replay's 412 is not ours, but the old series already ends before the split: the new series
/// stays, so occurrences 3 and 4 are still on the server.
#[tokio::test]
async fn a_split_whose_old_series_was_already_ended_keeps_its_new_series() {
    let f = writing(CalDavFixture::fastmail().await).await;
    let start = tomorrow();
    put_series(&f, start);
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.stop().await;
    rename_following(&run, &f, start, E1);
    f.fake.cut_after_status(f.host(), "s1.ics").await;
    let (taken, go) = gate(&f);
    run.open().await;
    stored(taken).await;
    let (old_taken, old_go) = gate(&f);
    go.send(()).unwrap();
    stored(old_taken).await;
    let old = server(&f, "s1.ics").unwrap();
    assert!(old.contains("UNTIL="), "{old}");
    let theirs = old.replace("SUMMARY:Standup (moved)", "SUMMARY:Moved by phone");
    assert_ne!(theirs, old);
    f.personal(|c| c.put_at("s1.ics", &theirs, &utc(start), &utc(start + 5 * WEEK_MS)));
    old_go.send(()).unwrap();
    let (ends, raised) = outcomes(&mut run, 1).await;
    assert!(
        matches!(&ends[0], CalendarOutcome::Conflict { .. }),
        "{ends:?}"
    );
    assert!(raised);
    let sent: Vec<String> = writes(&f).await.into_iter().map(|w| w.0).collect();
    assert!(sent.iter().all(|r| r.starts_with("PUT ")), "{sent:?}");
    let new = server(&f, &format!("{E1}.ics")).expect("the new series stays");
    assert!(new.contains("SUMMARY:Planning"));
    assert_eq!(server(&f, "s1.ics").unwrap(), theirs);
    run.stop().await;
}

/// A split from the third occurrence: the new series is stored and its answer is cut; another
/// device renames the new series and the old one before the replay. The replay finds the new
/// series changed (not ours) and the old series' PUT meets a 412. The new series is the other
/// device's now: it stays (two series can show the same occurrences; none is lost), and the
/// change is a conflict.
#[tokio::test]
async fn a_split_whose_new_and_old_series_another_device_changed_keeps_the_new_series() {
    let f = writing(CalDavFixture::fastmail().await).await;
    let start = tomorrow();
    put_series(&f, start);
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.stop().await;
    rename_following(&run, &f, start, E1);
    let new = format!("{E1}.ics");
    f.fake.cut_after_status(f.host(), &new).await;
    let (taken, go) = gate(&f);
    run.open().await;
    stored(taken).await;
    let made = server(&f, &new).unwrap();
    let phone = made.replace("SUMMARY:Planning", "SUMMARY:Planning (phone)");
    assert_ne!(phone, made);
    let third = start + 2 * WEEK_MS;
    f.personal(|c| c.put_at(&new, &phone, &utc(third), &utc(start + 5 * WEEK_MS)));
    let theirs = server(&f, "s1.ics")
        .unwrap()
        .replace("SUMMARY:Standup\r\n", "SUMMARY:Standup (phone)\r\n");
    f.personal(|c| c.put_at("s1.ics", &theirs, &utc(start), &utc(start + 5 * WEEK_MS)));
    go.send(()).unwrap();
    let (ends, raised) = outcomes(&mut run, 1).await;
    assert!(
        matches!(&ends[0], CalendarOutcome::Conflict { .. }),
        "{ends:?}"
    );
    assert!(raised);
    let sent: Vec<String> = writes(&f).await.into_iter().map(|w| w.0).collect();
    assert!(sent.iter().all(|r| r.starts_with("PUT ")), "{sent:?}");
    assert_eq!(server(&f, &new).expect("the new series stays"), phone);
    assert_eq!(server(&f, "s1.ics").unwrap(), theirs);
    run.stop().await;
}

/// An event tomorrow named `uid`, organized by `organizer` (a `mailto:` value).
fn put_organized(f: &CalDavFixture, uid: &str, organizer: &str) {
    let start = tomorrow();
    let ics = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//example.com//fake//EN\r\nBEGIN:VEVENT\r\n\
UID:{uid}\r\nDTSTAMP:20261118T090000Z\r\nDTSTART:{}\r\nDTEND:{}\r\nSUMMARY:Review\r\n\
ORGANIZER:{organizer}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        utc(start),
        utc(start + HOUR_MS),
    );
    let name = format!("{uid}.ics");
    f.personal(|c| c.put_at(&name, &ics, &utc(start), &utc(start + HOUR_MS)));
}

/// The account signs in with its user name, and its address is an alias of it: an event that
/// names the alias as ORGANIZER is the account's own (it can edit it); one by another person
/// is not. An empty address never makes an empty ORGANIZER the account's own.
#[tokio::test]
async fn the_accounts_address_makes_an_event_its_own_and_an_empty_one_never_does() {
    let f = writing(CalDavFixture::fastmail().await)
        .await
        .with_address("lina.alias@example.com");
    put_organized(&f, "alias", "mailto:lina.alias@example.com");
    put_organized(&f, "other", "mailto:ana@example.com");
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    assert_eq!(row(&run, "alias").unwrap().details.role, Role::Organizer);
    assert_eq!(row(&run, "other").unwrap().details.role, Role::Viewer);
    run.stop().await;

    let f = writing(CalDavFixture::fastmail().await)
        .await
        .with_address("");
    put_organized(&f, "empty", "mailto:");
    put_organized(&f, "alias", "mailto:lina.alias@example.com");
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    assert_eq!(row(&run, "empty").unwrap().details.role, Role::Viewer);
    assert_eq!(row(&run, "alias").unwrap().details.role, Role::Viewer);
    run.stop().await;
}

const KEEP: &str = "00000000-0000-4000-8000-00000000000c";

/// The event `a` with a conflict: the person renamed it "Mine" offline, another device renamed
/// it "Theirs" and added a line Hyperbox does not show (CATEGORIES); the PUT's `If-Match` gets
/// 412. The engine is stopped after it. Returns the etag of the other device's copy.
async fn raise_conflict(f: &CalDavFixture) -> (Run<'_, CalDavFixture>, String) {
    f.put("a", "A", tomorrow());
    let mut run = Run::start(f).await;
    run.refreshed().await;
    run.stop().await;
    run.edit("a", "Mine");
    f.put("a", "Theirs", tomorrow());
    let text = server(f, "a.ics").unwrap();
    let theirs = text.replace(
        "SUMMARY:Theirs\r\n",
        "SUMMARY:Theirs\r\nCATEGORIES:Work\r\n",
    );
    assert_ne!(theirs, text);
    f.personal(|c| c.put("a.ics", &theirs));
    run.open().await;
    let (ends, raised) = outcomes(&mut run, 1).await;
    assert!(
        matches!(&ends[..], [CalendarOutcome::Conflict { .. }]) && raised,
        "{ends:?}"
    );
    run.stop().await;
    assert_eq!(row(&run, "a").unwrap().title, "Mine");
    (run, etag(f, "a.ics"))
}

/// The last PUT: it goes over the other device's copy (its etag in `If-Match`), and the server
/// keeps the person's copy and the lines only it holds. Then the conflict is gone, the next
/// edit is based on the server's new etag (no conflict), and a refresh changes nothing.
async fn mine_is_written_over(run: &mut Run<'_, CalDavFixture>, f: &CalDavFixture, theirs: &str) {
    let (ends, raised) = outcomes(run, 1).await;
    assert!(
        matches!(&ends[..], [CalendarOutcome::Sent { request, .. }] if request == KEEP),
        "{ends:?}"
    );
    assert!(!raised);
    let sent = writes(f).await;
    assert_eq!(
        sent.len(),
        2,
        "the refused edit, then Keep mine once: {sent:?}"
    );
    assert_eq!(sent[1].1.as_deref(), Some(theirs));
    let text = server(f, "a.ics").unwrap();
    assert!(
        text.contains("SUMMARY:Mine") && text.contains("CATEGORIES:Work"),
        "{text}"
    );
    assert_eq!(conflicts(run), 0);
    assert!(!run.queued());
    let kept = etag(f, "a.ics");
    run.edit("a", "Mine again");
    sent_now(run);
    let (ends, raised) = outcomes(run, 1).await;
    assert!(is_sent(&ends[0]) && !raised, "{ends:?}");
    let sent = writes(f).await;
    assert_eq!(sent[2].1.as_deref(), Some(kept.as_str()), "{sent:?}");
    run.refresh().await;
    assert_eq!(row(run, "a").unwrap().title, "Mine again");
    assert_eq!(conflicts(run), 0);
}

/// "Keep mine" on a CalDAV account (contract v16c), online: one PUT of the person's copy over
/// the other device's copy, in both etag models.
#[tokio::test]
async fn keep_mine_writes_the_persons_copy_over_the_other_devices_copy() {
    for icloud in [false, true] {
        let f = layout(icloud).await;
        let (mut run, theirs) = raise_conflict(&f).await;
        let cal = calendar(&run, &f);
        run.store().keep_calendar_version(cal, "a", KEEP).unwrap();
        run.open().await;
        mine_is_written_over(&mut run, &f, &theirs).await;
        run.stop().await;
    }
}

/// A weekly series `g` of four organized by the account, with Dalia and Omar invited and its
/// second occurrence moved an hour later. Each VEVENT gets `dalia`, Dalia's ATTENDEE line.
fn put_invited(f: &CalDavFixture, start: i64, dalia: &str) {
    let second = start + WEEK_MS;
    let guests = format!(
        "ORGANIZER:mailto:{}\r\n{dalia}\r\nATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:omar@example.com\r\n",
        hyperbox_conformance::caldav_calendar::USER
    );
    let ics = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//example.com//fake//EN\r\nBEGIN:VEVENT\r\n\
UID:g\r\nDTSTAMP:20261118T090000Z\r\nDTSTART:{}\r\nDTEND:{}\r\nRRULE:FREQ=WEEKLY;COUNT=4\r\n\
SUMMARY:Review\r\n{guests}END:VEVENT\r\nBEGIN:VEVENT\r\nUID:g\r\nDTSTAMP:20261118T090000Z\r\n\
RECURRENCE-ID:{}\r\nDTSTART:{}\r\nDTEND:{}\r\nSUMMARY:Review (moved)\r\n{guests}END:VEVENT\r\n\
END:VCALENDAR\r\n",
        utc(start),
        utc(start + HOUR_MS),
        utc(second),
        utc(second + HOUR_MS),
        utc(second + 2 * HOUR_MS),
    );
    f.personal(|c| c.put_at("g.ics", &ics, &utc(start), &utc(start + 5 * WEEK_MS)));
}

/// "Keep mine" never writes over the guests' answers (review 1, H1), in both etag models. The
/// person renames the moved occurrence offline, removes Omar from it and adds Sara; then Dalia
/// accepts, and the server puts her answer in the organizer's copy (a new etag), so the edit is
/// a conflict. After "Keep mine" the server has the person's changes and Dalia's answer in each
/// VEVENT: the person's copy decides who is invited, the provider's copy what each guest said.
#[tokio::test]
async fn keep_mine_keeps_the_answers_that_the_guests_sent_after_the_edit() {
    const ASKED: &str = "ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:dalia@example.com";
    const ACCEPTED: &str = "ATTENDEE;PARTSTAT=ACCEPTED:mailto:dalia@example.com";
    for icloud in [false, true] {
        let f = layout(icloud).await;
        let start = tomorrow();
        put_invited(&f, start, ASKED);
        let mut run = Run::start(&f).await;
        run.refreshed().await;
        run.stop().await;
        let moved = format!("g_{}", utc(start + WEEK_MS));
        let mut event = row(&run, &moved).unwrap();
        event.title = "Mine".into();
        event
            .details
            .guests
            .retain(|g| g.email != "omar@example.com");
        event.details.guests.push(Guest {
            email: "sara@example.com".into(),
            name: "sara@example.com".into(),
            status: GuestStatus::Unanswered,
            is_self: false,
        });
        let action = EventAction {
            request: E1.into(),
            calendar: f.calendar(),
            uid: moved,
            etag: event.details.etag.clone(),
            series: Some("g".into()),
            scope: Scope::This,
            change: Change::Edit(EventEdit {
                title: Some("Mine".into()),
                when: None,
                guests: vec!["dalia@example.com".into(), "sara@example.com".into()],
                removed_guests: vec!["omar@example.com".into()],
                add_meet: false,
            }),
        };
        let cal = calendar(&run, &f);
        run.store()
            .queue_calendar_action(cal, &action, LocalChange::Save(&[event]))
            .unwrap();
        put_invited(&f, start, ACCEPTED);
        run.open().await;
        let (ends, raised) = outcomes(&mut run, 1).await;
        assert!(
            matches!(&ends[..], [CalendarOutcome::Conflict { .. }]) && raised,
            "{icloud}: {ends:?}"
        );
        run.stop().await;
        run.store().keep_calendar_version(cal, "g", KEEP).unwrap();
        run.open().await;
        let (ends, _) = outcomes(&mut run, 1).await;
        assert!(is_sent(&ends[0]), "{icloud}: {ends:?}");
        let text = server(&f, "g.ics").unwrap();
        let events: Vec<&str> = text.split("BEGIN:VEVENT").skip(1).collect();
        let [master, moved] = events[..] else {
            panic!("{text}")
        };
        assert!(moved.contains("RECURRENCE-ID"), "{text}");
        for e in [master, moved] {
            assert!(
                e.contains(ACCEPTED),
                "{icloud}: Dalia's answer was lost: {text}"
            );
            assert!(!e.contains(ASKED), "{icloud}: {text}");
        }
        assert!(master.contains("SUMMARY:Review\r\n"), "{text}");
        assert!(master.contains("mailto:omar@example.com"), "{text}");
        assert!(moved.contains("SUMMARY:Mine"), "{text}");
        assert!(!moved.contains("omar@example.com"), "{icloud}: {text}");
        assert!(
            moved.contains("PARTSTAT=NEEDS-ACTION:mailto:sara@example.com"),
            "{icloud}: {text}"
        );
        assert_eq!(conflicts(&run), 0);
        assert!(!run.queued());
        run.stop().await;
    }
}

/// "Use Fastmail's" on a CalDAV account replaces the rows at once and sends nothing; its Undo
/// works as "Keep mine" and is sent once at the next start (the app was stopped in between).
#[tokio::test]
async fn use_the_providers_copy_then_undo_sends_mine_once() {
    let f = layout(false).await;
    let (mut run, theirs) = raise_conflict(&f).await;
    let cal = calendar(&run, &f);
    let window = hyperbox_sync::calendar_window(jiff::Timestamp::now().as_millisecond()).unwrap();
    let copies = run.store().use_provider_version(cal, "a", &window).unwrap();
    assert_eq!(row(&run, "a").unwrap().title, "Theirs");
    assert_eq!(row(&run, "a").unwrap().details.etag, theirs);
    assert_eq!(conflicts(&run), 0);
    assert!(!run.queued());
    run.store()
        .reopen_calendar_conflict(cal, "a", &copies, KEEP, &window)
        .unwrap();
    assert_eq!(row(&run, "a").unwrap().title, "Mine");
    assert_eq!(conflicts(&run), 1);
    assert!(run.queued());
    run.open().await;
    mine_is_written_over(&mut run, &f, &theirs).await;
    run.stop().await;
}

/// An edit sent, then a second edit before the next read, in both etag models: the second is
/// based on the server's copy after the first (its etag in `If-Match`), not a conflict.
#[tokio::test]
async fn an_edit_after_a_sent_edit_and_before_a_read_is_based_on_the_servers_copy() {
    for icloud in [false, true] {
        let f = layout(icloud).await;
        f.put("a", "A", tomorrow());
        let mut run = Run::start(&f).await;
        run.refreshed().await;
        run.edit_as("a", "One", E1);
        sent_now(&run);
        let (ends, _) = outcomes(&mut run, 1).await;
        assert!(is_sent(&ends[0]), "{icloud}: {ends:?}");
        let after = etag(&f, "a.ics");
        assert_eq!(row(&run, "a").unwrap().details.etag, after);
        run.edit_as("a", "Two", E2);
        sent_now(&run);
        let (ends, raised) = outcomes(&mut run, 1).await;
        assert!(is_sent(&ends[0]) && !raised, "{icloud}: {ends:?}");
        let sent = writes(&f).await;
        assert_eq!(sent[1].1.as_deref(), Some(after.as_str()), "{sent:?}");
        assert!(server(&f, "a.ics").unwrap().contains("SUMMARY:Two"));
        assert_eq!(conflicts(&run), 0);
        run.stop().await;
    }
}
