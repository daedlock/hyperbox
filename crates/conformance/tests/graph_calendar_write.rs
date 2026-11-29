//! Graph writes (P-20d, contract v16c) on [`FakeGraph`]: through the engine (creates, edits,
//! deletes, answers, the conflict choices and the interrupted cases of the slice), and on the
//! source itself where the engine has no way to ask (a cleared place, a Teams meeting). A
//! write's answer is lost after Graph stored it (`lose_answers`, `lose_next_create`); the
//! replay sends the same transaction id or the same `If-Match` and finds its own copy.
use std::time::Duration;

use hyperbox_conformance::calendar_suite::{CalendarFixture, Run};
use hyperbox_conformance::graph::{FakeGraph, Seen, invitation, series, single};
use hyperbox_conformance::graph_calendar::{GraphFixture, MAIN};
use hyperbox_core::contract::calendar::{
    CalendarEvent, CalendarItem, CalendarObject, CalendarSource, Change, ConferenceKind,
    ConferenceState, Details, EventAction, EventEdit, ItemKey, ItemKind, LocalChange, ObjectInfo,
    Recurrence, RoomState, Rsvp, Scope, When, WriteResult,
};
use hyperbox_sync::{CalendarOutcome, Event};
use rusqlite::Connection;
use serde_json::json;

const E1: &str = "00000000-0000-4000-8000-0000000000e1";
const E2: &str = "00000000-0000-4000-8000-0000000000e2";
const KEEP: &str = "00000000-0000-4000-8000-00000000000c";
const MADE: &str = "6f1c2b9a-5d1e-4c3b-9a7f-2e8d4c1b0a9e";
const DAY_MS: i64 = 86_400_000;
const HOUR_MS: i64 = 3_600_000;
const WEEK_MS: i64 = 7 * DAY_MS;

fn tomorrow() -> i64 {
    (jiff::Timestamp::now().as_millisecond() + DAY_MS) / HOUR_MS * HOUR_MS
}

/// `YYYY-MM-DDTHH:MM:SS` in UTC, as the fake's builders take it.
fn at(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms)
        .unwrap()
        .strftime("%Y-%m-%dT%H:%M:%S")
        .to_string()
}

async fn writing() -> GraphFixture {
    GraphFixture::start().await.writing()
}

/// The next `n` ends of queued changes, and whether a conflict was raised.
async fn outcomes(run: &mut Run<'_, GraphFixture>, n: usize) -> (Vec<CalendarOutcome>, bool) {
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

fn sent_now(run: &Run<'_, GraphFixture>) {
    run.engine().send_calendar_actions(run.account);
}

fn row(run: &Run<'_, GraphFixture>, uid: &str) -> Option<CalendarEvent> {
    run.rows().into_iter().find(|e| e.uid == uid)
}

fn calendar(run: &Run<'_, GraphFixture>) -> i64 {
    (run.store().calendars().unwrap().into_iter())
        .find(|c| c.remote_id == MAIN)
        .unwrap()
        .id
}

fn conflicts(run: &Run<'_, GraphFixture>) -> i64 {
    let db = Connection::open(run.store_path()).unwrap();
    db.query_row("SELECT count(*) FROM calendar_conflicts", [], |r| r.get(0))
        .unwrap()
}

/// The writes the fake got: every request but a GET.
fn writes(fake: &FakeGraph) -> Vec<Seen> {
    fake.state()
        .seen
        .iter()
        .filter(|s| s.method != "GET")
        .cloned()
        .collect()
}

fn etag(fake: &FakeGraph, id: &str) -> String {
    fake.event(id).unwrap()["@odata.etag"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// Whether a client listed the calendar's events by `transactionId`.
fn listed(fake: &FakeGraph) -> bool {
    fake.state().seen.iter().any(|s| {
        s.method == "GET" && s.path.ends_with("/events") && s.query.contains("transactionId")
    })
}

/// The live events of the main calendar whose subject is `subject`.
fn count(fake: &FakeGraph, subject: &str) -> usize {
    fake.count(MAIN, subject)
}

/// The app is cut off after Graph stored a create (its answer is lost). The create carries
/// the client id in its `transactionId`; the replay finds the event by it before it sends
/// again: one event, one POST, and the next read keys it by the client id, so the row is not
/// doubled. (A replay after a restart sends the same `transactionId` again:
/// `graph_create_replay_after_a_restart_takes_the_event_graph_already_made`.)
#[tokio::test]
async fn graph_create_cut_after_request_replays_with_same_transaction_id() {
    let f = writing().await;
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    f.fake.state().lose_answers = 1;
    run.create(MADE, "New", tomorrow());
    sent_now(&run);
    let (ends, raised) = outcomes(&mut run, 1).await;
    assert!(is_sent(&ends[0]), "{ends:?}");
    assert!(!raised);
    let posts: Vec<Seen> = writes(&f.fake);
    assert_eq!(posts.len(), 1, "{posts:?}");
    assert_eq!(posts[0].method, "POST");
    let transaction = posts[0].body["transactionId"].as_str().unwrap().to_owned();
    assert!(
        transaction.starts_with("hb1.") && transaction.ends_with(&format!(".{MADE}")),
        "{transaction}"
    );
    assert!(listed(&f.fake), "the replay looks for the event");
    assert_eq!(count(&f.fake, "New"), 1);
    run.refresh().await;
    // The read names the create's item: its row takes the Graph id, and is not doubled.
    let rows: Vec<CalendarEvent> = run
        .rows()
        .into_iter()
        .filter(|r| r.title == "New")
        .collect();
    assert_eq!(rows.len(), 1, "{rows:?}");
    let id = (f.fake.state().events.iter())
        .find(|(_, e)| e.json["subject"] == "New")
        .map(|(id, _)| id.clone())
        .unwrap();
    assert_eq!(rows[0].uid, id);
    assert_eq!(rows[0].details.etag, etag(&f.fake, &id));
    assert!(!run.queued());
    // An edit of the new event goes to its Graph id at its etag.
    run.edit_as(&id, "Renamed", E1);
    sent_now(&run);
    let (ends, _) = outcomes(&mut run, 1).await;
    assert!(is_sent(&ends[0]), "{ends:?}");
    assert_eq!(f.fake.event(&id).unwrap()["subject"], "Renamed");
    run.stop().await;
}

/// The app is cut off after Graph stored an edit. The replay's `If-Match` gets 412, and the
/// server's copy holds this edit: it is ours, not a conflict.
#[tokio::test]
async fn graph_edit_cut_after_the_server_stored_it_is_ours_not_a_conflict() {
    let f = writing().await;
    f.put("a", "A", tomorrow());
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    let before = etag(&f.fake, "a");
    f.fake.state().lose_answers = 1;
    run.edit("a", "Mine");
    sent_now(&run);
    let (ends, raised) = outcomes(&mut run, 1).await;
    assert!(is_sent(&ends[0]), "{ends:?}");
    assert!(!raised);
    assert_eq!(conflicts(&run), 0);
    let patches: Vec<Seen> = writes(&f.fake);
    assert_eq!(patches.len(), 2, "{patches:?}");
    assert!(
        patches
            .iter()
            .all(|p| p.method == "PATCH" && p.if_match.as_deref() == Some(before.as_str()))
    );
    assert_eq!(f.fake.event("a").unwrap()["subject"], "Mine");
    run.refresh().await;
    assert_eq!(row(&run, "a").unwrap().title, "Mine");
    assert_eq!(row(&run, "a").unwrap().details.etag, etag(&f.fake, "a"));
    run.stop().await;
}

/// An edit queued offline meets another device's change: a 412 with a server copy that is not
/// ours. The person's copy stays, both copies are kept.
async fn raise_conflict(f: &GraphFixture) -> Run<'_, GraphFixture> {
    f.put("a", "A", tomorrow());
    let mut run = Run::start(f).await;
    run.refreshed().await;
    run.stop().await;
    run.edit("a", "Mine");
    f.fake.edit("a", |e| {
        e.insert("subject".into(), "Theirs".into());
    });
    run.open().await;
    let (ends, raised) = outcomes(&mut run, 1).await;
    assert!(
        matches!(&ends[..], [CalendarOutcome::Conflict { .. }]) && raised,
        "{ends:?}"
    );
    run.stop().await;
    assert_eq!(row(&run, "a").unwrap().title, "Mine");
    assert_eq!(conflicts(&run), 1);
    run
}

/// A 412 gives `Conflict` with the server's copy; "Keep mine" writes the person's copy over
/// it (its etag in `If-Match`), once.
#[tokio::test]
async fn graph_conflict_then_keep_mine_writes_over_microsofts_copy() {
    let f = writing().await;
    let mut run = raise_conflict(&f).await;
    let theirs = etag(&f.fake, "a");
    let db = Connection::open(run.store_path()).unwrap();
    let remote: String = db
        .query_row("SELECT remote FROM calendar_conflicts", [], |r| r.get(0))
        .unwrap();
    let remote: CalendarObject = serde_json::from_str(&remote).unwrap();
    assert_eq!(remote.master.unwrap().event.title, "Theirs");
    assert_eq!(remote.revision.as_deref(), Some(theirs.as_str()));
    let cal = calendar(&run);
    run.store().keep_calendar_version(cal, "a", KEEP).unwrap();
    run.open().await;
    let (ends, raised) = outcomes(&mut run, 1).await;
    assert!(
        matches!(&ends[..], [CalendarOutcome::Sent { request, .. }] if request == KEEP),
        "{ends:?}"
    );
    assert!(!raised);
    let sent = writes(&f.fake);
    let last = sent.last().unwrap();
    assert_eq!(last.method, "PATCH");
    assert_eq!(last.if_match.as_deref(), Some(theirs.as_str()));
    assert_eq!(f.fake.event("a").unwrap()["subject"], "Mine");
    assert_eq!(conflicts(&run), 0);
    assert!(!run.queued());
    run.refresh().await;
    assert_eq!(row(&run, "a").unwrap().title, "Mine");
    run.stop().await;
}

/// "Use Microsoft's" replaces the rows at once and sends nothing.
#[tokio::test]
async fn graph_use_microsofts_copy_sends_nothing() {
    let f = writing().await;
    let run = raise_conflict(&f).await;
    let cal = calendar(&run);
    let before = writes(&f.fake).len();
    let window = hyperbox_sync::calendar_window(jiff::Timestamp::now().as_millisecond()).unwrap();
    run.store().use_provider_version(cal, "a", &window).unwrap();
    assert_eq!(row(&run, "a").unwrap().title, "Theirs");
    assert_eq!(conflicts(&run), 0);
    assert!(!run.queued());
    assert_eq!(writes(&f.fake).len(), before);
}

/// A delete by the organizer: a meeting with attendees is cancelled (Graph tells them); an
/// event without attendees is deleted at its etag; one already gone is done.
#[tokio::test]
async fn graph_delete_cancels_a_meeting_and_deletes_an_event() {
    let f = writing().await;
    let start = tomorrow();
    f.put("plain", "Plain", start);
    let mut meeting = single("meet", "Meeting", &at(start), &at(start + HOUR_MS));
    meeting["attendees"] = json!([{
        "emailAddress": { "name": "Sam", "address": "sam@example.com" },
        "type": "required", "status": { "response": "none" }
    }]);
    f.fake.put(MAIN, meeting);
    f.put("gone", "Gone", start);
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.delete_as("plain", Scope::All, E1);
    run.delete_as("meet", Scope::All, E2);
    run.delete_as("gone", Scope::All, MADE);
    f.fake.delete("gone");
    sent_now(&run);
    let (ends, raised) = outcomes(&mut run, 3).await;
    assert!(!raised);
    let sent = writes(&f.fake);
    assert!(
        sent.iter().any(|s| s.method == "DELETE"
            && s.path.ends_with("/events/plain")
            && s.if_match.is_some()),
        "{sent:?}"
    );
    assert!(
        sent.iter()
            .any(|s| s.method == "POST" && s.path.ends_with("/events/meet/cancel")),
        "{sent:?}"
    );
    assert!(f.fake.event("plain").is_none() && f.fake.event("meet").is_none());
    assert!(is_sent(&ends[0]) && is_sent(&ends[1]), "{ends:?}");
    run.refresh().await;
    assert!(row(&run, "plain").is_none() && row(&run, "meet").is_none());
    run.stop().await;
}

/// A guest's answer goes through `accept` with `sendResponse`, and the row takes the new etag.
#[tokio::test]
async fn graph_answer_goes_through_accept_with_send_response() {
    let f = writing().await;
    let start = tomorrow();
    let mut invite = invitation("inv", "Invite", &at(start), &at(start + HOUR_MS));
    invite["attendees"] = json!([{
        "emailAddress": { "name": "Lina", "address": hyperbox_conformance::graph::ORGANIZER },
        "type": "required", "status": { "response": "none" }
    }]);
    f.fake.put(MAIN, invite);
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    let event = row(&run, "inv").unwrap();
    let action = EventAction {
        request: E1.into(),
        calendar: MAIN.into(),
        uid: "inv".into(),
        etag: event.details.etag.clone(),
        series: None,
        scope: Scope::This,
        change: Change::Answer(Rsvp::Yes),
    };
    let local = LocalChange::Series {
        uid: "inv",
        series: None,
        following: None,
        answer: Some(Rsvp::Yes),
    };
    run.store()
        .queue_calendar_action(calendar(&run), &action, local)
        .unwrap();
    sent_now(&run);
    let (ends, raised) = outcomes(&mut run, 1).await;
    assert!(is_sent(&ends[0]) && !raised, "{ends:?}");
    let sent = writes(&f.fake);
    let accept = sent
        .iter()
        .find(|s| s.path.ends_with("/events/inv/accept"))
        .expect("an accept");
    assert_eq!(accept.body["sendResponse"], true);
    assert_eq!(
        f.fake.event("inv").unwrap()["responseStatus"]["response"],
        "accepted"
    );
    assert_eq!(row(&run, "inv").unwrap().details.etag, etag(&f.fake, "inv"));
    run.stop().await;
}

/// A weekly series of four from `start`, made on the fake with Graph's ids.
fn put_series(f: &GraphFixture, start: i64) {
    let starts: Vec<(String, String)> = (0..4)
        .map(|n| {
            let s = start + n * WEEK_MS;
            (at(s), at(s + HOUR_MS))
        })
        .collect();
    let refs: Vec<(&str, &str)> = starts
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let mut events = series("s1", "Standup", &refs);
    let day = jiff::Timestamp::from_millisecond(start)
        .unwrap()
        .to_zoned(jiff::tz::TimeZone::get("Europe/Berlin").unwrap())
        .weekday();
    let name = format!("{day:?}").to_lowercase();
    events[0]["recurrence"]["pattern"]["daysOfWeek"] = json!([name]);
    events[0]["recurrence"]["pattern"]["firstDayOfWeek"] = json!("monday");
    events[0]["recurrence"]["range"] = json!({
        "type": "numbered", "numberOfOccurrences": 4,
        "startDate": jiff::Timestamp::from_millisecond(start).unwrap()
            .to_zoned(jiff::tz::TimeZone::get("Europe/Berlin").unwrap()).date().to_string(),
        "recurrenceTimeZone": "W. Europe Standard Time"
    });
    for event in events {
        f.fake.put(MAIN, event);
    }
}

/// RFC 5545 UTC date-time, the RECURRENCE-ID form.
fn utc(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms)
        .unwrap()
        .strftime("%Y%m%dT%H%M%SZ")
        .to_string()
}

/// A rename and a delete of single occurrences of a converted series: each goes to its own
/// Graph instance (found by its RECURRENCE-ID), the master's other occurrences stay.
#[tokio::test]
async fn graph_occurrence_actions_change_only_that_occurrence() {
    let f = writing().await;
    let start = tomorrow();
    put_series(&f, start);
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    let rows: Vec<String> = run.rows().iter().map(|r| r.uid.clone()).collect();
    let third = format!("s1_{}", utc(start + 2 * WEEK_MS));
    let fourth = format!("s1_{}", utc(start + 3 * WEEK_MS));
    assert!(rows.contains(&third), "{rows:?}");
    run.edit_as(&third, "Planning", E1);
    run.delete_as(&fourth, Scope::This, E2);
    sent_now(&run);
    let (ends, raised) = outcomes(&mut run, 2).await;
    assert!(ends.iter().all(is_sent), "{ends:?}");
    assert!(!raised);
    assert_eq!(f.fake.event("s1-o2").unwrap()["subject"], "Planning");
    assert_eq!(f.fake.event("s1-o2").unwrap()["type"], "exception");
    assert!(f.fake.event("s1-o3").is_none());
    assert_eq!(f.fake.event("s1-o1").unwrap()["subject"], "Standup");
    run.refresh().await;
    // The exception's row takes its Graph id.
    assert_eq!(row(&run, "s1-o2").unwrap().title, "Planning");
    assert!(row(&run, &third).is_none());
    assert!(row(&run, &fourth).is_none());
    assert_eq!(
        row(&run, &format!("s1_{}", utc(start + WEEK_MS)))
            .unwrap()
            .title,
        "Standup"
    );
    assert!(!run.queued());
    run.stop().await;
}

/// Queues "rename this and the following" from the third occurrence of `s1`, as the app would.
fn rename_following(run: &Run<'_, GraphFixture>, start: i64, request: &str) {
    let third = format!("s1_{}", utc(start + 2 * WEEK_MS));
    let mut event = row(run, &third).unwrap();
    event.title = "Planning".into();
    let action = EventAction {
        request: request.into(),
        calendar: MAIN.into(),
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
        .queue_calendar_action(calendar(run), &action, LocalChange::Save(&[event]))
        .unwrap();
}

/// "This and following": the new series is made first (its create's answer is lost, and the
/// replay finds that event), then the old series ends before the third occurrence.
#[tokio::test]
async fn graph_following_split_makes_the_new_series_and_ends_the_old_one() {
    let f = writing().await;
    let start = tomorrow();
    put_series(&f, start);
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    f.fake.state().lose_answers = 1;
    rename_following(&run, start, E1);
    sent_now(&run);
    let (ends, raised) = outcomes(&mut run, 1).await;
    assert!(is_sent(&ends[0]), "{ends:?}");
    assert!(!raised);
    let posts: Vec<Seen> = writes(&f.fake)
        .into_iter()
        .filter(|s| s.method == "POST")
        .collect();
    assert_eq!(posts.len(), 1, "{posts:?}");
    assert!(listed(&f.fake), "the replay looks for the new series");
    assert_eq!(posts[0].body["recurrence"]["range"]["type"], "numbered");
    assert_eq!(
        posts[0].body["recurrence"]["range"]["numberOfOccurrences"],
        2
    );
    let master = f.fake.event("s1").unwrap();
    assert_eq!(master["recurrence"]["range"]["type"], "endDate", "{master}");
    assert_eq!(
        count(&f.fake, "Planning"),
        3,
        "the new master and its two occurrences"
    );
    run.refresh().await;
    let titles: Vec<(String, String)> = run.rows().into_iter().map(|r| (r.title, r.uid)).collect();
    let planning = titles.iter().filter(|(t, _)| t == "Planning").count();
    let standup = titles.iter().filter(|(t, _)| t == "Standup").count();
    assert_eq!((standup, planning), (2, 2), "{titles:?}");
    assert!(!run.queued());
    run.stop().await;
}

fn source(f: &GraphFixture) -> std::sync::Arc<dyn CalendarSource> {
    f.source()
}

/// The stored copy of `uid` as the engine builds it from a read of the window.
async fn stored(source: &dyn CalendarSource, uid: &str) -> CalendarObject {
    let window = hyperbox_sync::calendar_window(jiff::Timestamp::now().as_millisecond()).unwrap();
    let mut objects = Vec::new();
    let mut items = Vec::new();
    let mut cursor = None;
    loop {
        let page = source
            .changes(MAIN, &window, cursor.as_ref())
            .await
            .unwrap();
        objects.extend(page.objects);
        items.extend(page.items);
        if !page.more {
            break;
        }
        cursor = Some(page.cursor);
    }
    let info = objects.into_iter().find(|o| o.uid == uid).unwrap();
    let items = items.into_iter().filter(|i| i.key.uid == uid).collect();
    hyperbox_sync::calendar::build(info, items).unwrap()
}

/// A place the person cleared reaches Graph as `"location": null`, never left out.
#[tokio::test]
async fn graph_put_sends_a_cleared_place_as_null() {
    let f = writing().await;
    let mut event = single("a", "A", &at(tomorrow()), &at(tomorrow() + HOUR_MS));
    event["location"] = json!({ "displayName": "Room 4" });
    f.fake.put(MAIN, event);
    let source = source(&f);
    let previous = stored(source.as_ref(), "a").await;
    assert_eq!(
        previous.master.as_ref().unwrap().event.details.location,
        "Room 4"
    );
    let mut object = previous.clone();
    object
        .master
        .as_mut()
        .unwrap()
        .event
        .details
        .location
        .clear();
    f.fake.take_seen();
    let written = source
        .put(MAIN, &object, Some(&previous), E1)
        .await
        .unwrap();
    assert!(matches!(written, WriteResult::Applied(_)), "{written:?}");
    let patch = writes(&f.fake).pop().unwrap();
    assert_eq!(patch.method, "PATCH");
    assert_eq!(patch.body, json!({ "location": null }));
    assert!(f.fake.event("a").unwrap().get("location").is_none());
}

/// A stale `previous` gives `Conflict` with the server's copy, and Graph's event is unchanged.
#[tokio::test]
async fn graph_put_against_a_newer_etag_is_a_conflict_with_the_server_copy() {
    let f = writing().await;
    f.put("a", "A", tomorrow());
    let source = source(&f);
    let previous = stored(source.as_ref(), "a").await;
    f.fake.edit("a", |e| {
        e.insert("subject".into(), "Theirs".into());
    });
    let mut object = previous.clone();
    object.master.as_mut().unwrap().event.title = "Mine".into();
    let written = source
        .put(MAIN, &object, Some(&previous), E1)
        .await
        .unwrap();
    let WriteResult::Conflict(copy) = written else {
        panic!("{written:?}");
    };
    assert_eq!(copy.master.as_ref().unwrap().event.title, "Theirs");
    assert_eq!(copy.revision.as_deref(), Some(etag(&f.fake, "a").as_str()));
    assert_eq!(copy.uid, "a");
    assert_eq!(f.fake.event("a").unwrap()["subject"], "Theirs");
}

/// A new single event `MADE` as the engine hands it to `put`.
fn new_object(title: &str, start: i64, conference: Option<ConferenceState>) -> CalendarObject {
    hyperbox_sync::calendar::build(
        ObjectInfo {
            uid: MADE.into(),
            revision: None,
            handle: String::new(),
            raw: None,
        },
        vec![CalendarItem {
            key: ItemKey {
                uid: MADE.into(),
                recurrence_id: None,
            },
            kind: ItemKind::Single,
            instance: Some(MADE.into()),
            event: hyperbox_core::contract::calendar::Event {
                title: title.into(),
                when: When::Timed {
                    start,
                    end: start + HOUR_MS,
                    timezone: "Europe/Berlin".into(),
                },
                details: Details {
                    conference,
                    ..Default::default()
                },
            },
        }],
    )
    .unwrap()
}

/// A Teams meeting asked on a create is made by Graph on a calendar that offers it; the write
/// gives its link back as a Teams room. A Meet request is refused.
#[tokio::test]
async fn graph_create_asks_for_a_teams_meeting() {
    let f = writing().await;
    f.fake.state().calendars[0].providers = vec!["teamsForBusiness"];
    let source = source(&f);
    let start = tomorrow();
    let mut object = new_object(
        "Sync",
        start,
        Some(ConferenceState {
            kind: ConferenceKind::Teams,
            state: RoomState::Pending,
        }),
    );
    let written = source.put(MAIN, &object, None, E1).await.unwrap();
    let WriteResult::Applied(written) = written else {
        panic!("{written:?}");
    };
    let room = written.conference.unwrap();
    assert_eq!(room.kind, ConferenceKind::Teams);
    assert!(room.url().is_some_and(|u| u.starts_with("https://")));
    let post = writes(&f.fake).pop().unwrap();
    assert_eq!(post.body["onlineMeetingProvider"], "teamsForBusiness");
    assert_eq!(post.body["start"]["timeZone"], "Europe/Berlin");
    object.master.as_mut().unwrap().event.details.conference = Some(ConferenceState {
        kind: ConferenceKind::Meet,
        state: RoomState::Pending,
    });
    let meet = source.put(MAIN, &object, None, E2).await.unwrap_err();
    assert!(
        matches!(meet, hyperbox_core::contract::Error::Rejected(_)),
        "{meet:?}"
    );
}

/// The Graph calendar is writable, and the source sends changes, answers and Teams meetings.
#[tokio::test]
async fn graph_reports_a_writable_calendar() {
    let f = writing().await;
    let source = source(&f);
    let capabilities = source.capabilities();
    assert!(capabilities.writes);
    assert_eq!(capabilities.conferences, [ConferenceKind::Teams]);
    let calendars = source.calendars().await.unwrap();
    assert!(calendars[0].writable);
    assert!(calendars[0].color.is_some());
}

/// One occurrence of an invited series: the answer goes to that Graph instance (found by its
/// RECURRENCE-ID), with `sendResponse`; the other occurrences keep their answer.
#[tokio::test]
async fn graph_answer_to_one_occurrence_goes_to_its_instance() {
    let f = writing().await;
    let start = tomorrow();
    invite_series(&f, start);
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    let second = format!("s1_{}", utc(start + WEEK_MS));
    let event = row(&run, &second).expect("the occurrence is stored");
    let action = EventAction {
        request: E1.into(),
        calendar: MAIN.into(),
        uid: second.clone(),
        etag: event.details.etag.clone(),
        series: Some(event.details.series_id.clone()),
        scope: Scope::This,
        change: Change::Answer(Rsvp::Maybe),
    };
    let local = LocalChange::Series {
        uid: &second,
        series: None,
        following: None,
        answer: Some(Rsvp::Maybe),
    };
    run.store()
        .queue_calendar_action(calendar(&run), &action, local)
        .unwrap();
    sent_now(&run);
    let (ends, raised) = outcomes(&mut run, 1).await;
    assert!(is_sent(&ends[0]) && !raised, "{ends:?}");
    let sent = writes(&f.fake);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(
        sent[0].path.ends_with("/events/s1-o1/tentativelyAccept"),
        "{sent:?}"
    );
    assert_eq!(sent[0].body["sendResponse"], true);
    let response = |id: &str| f.fake.event(id).unwrap()["responseStatus"]["response"].clone();
    assert_eq!(response("s1-o1"), "tentativelyAccepted");
    assert_eq!(response("s1-o2"), "notResponded");
    run.stop().await;
}

/// [`put_series`] as an invitation from Sam: the account is a guest that has not answered.
fn invite_series(f: &GraphFixture, start: i64) {
    put_series(f, start);
    let ids: Vec<String> = f.fake.state().events.keys().cloned().collect();
    for id in &ids {
        f.fake.edit(id, |e| {
            e.insert("isOrganizer".into(), false.into());
            e.insert(
                "organizer".into(),
                json!({ "emailAddress": { "name": "Sam", "address": "sam@example.com" } }),
            );
            e.insert(
                "attendees".into(),
                json!([{
                    "emailAddress": { "name": "Lina", "address": hyperbox_conformance::graph::ORGANIZER },
                    "type": "required", "status": { "response": "none" }
                }]),
            );
            e.insert("responseStatus".into(), json!({ "response": "notResponded" }));
        });
    }
}

/// An edit of a new event before any read: it goes to the Graph id the create gave, though
/// the event's own item still carries the client id.
#[tokio::test]
async fn graph_edit_of_a_new_event_before_a_read_goes_to_its_graph_id() {
    let f = writing().await;
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.create(MADE, "New", tomorrow());
    sent_now(&run);
    let (ends, _) = outcomes(&mut run, 1).await;
    assert!(is_sent(&ends[0]), "{ends:?}");
    run.edit_as(MADE, "Renamed", E1);
    sent_now(&run);
    let (ends, raised) = outcomes(&mut run, 1).await;
    assert!(is_sent(&ends[0]) && !raised, "{ends:?}");
    assert_eq!(count(&f.fake, "Renamed"), 1);
    assert_eq!(count(&f.fake, "New"), 0);
    run.refresh().await;
    let titles: Vec<String> = run.rows().into_iter().map(|r| r.title).collect();
    assert_eq!(titles, ["Renamed"]);
    run.stop().await;
}

/// A guest removes one plain occurrence of an invited series: its row is `<series>_<rid>`,
/// which Graph never sent, so the remove finds the instance at that RECURRENCE-ID and deletes
/// it at its own etag. The other occurrences stay.
#[tokio::test]
async fn graph_guest_remove_of_one_occurrence_deletes_that_instance() {
    let f = writing().await;
    let start = tomorrow();
    invite_series(&f, start);
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    let second = format!("s1_{}", utc(start + WEEK_MS));
    let event = row(&run, &second).expect("the occurrence is stored");
    let own = etag(&f.fake, "s1-o1");
    let action = EventAction {
        request: E1.into(),
        calendar: MAIN.into(),
        uid: second.clone(),
        etag: event.details.etag.clone(),
        series: Some(event.details.series_id.clone()),
        scope: Scope::This,
        change: Change::Remove,
    };
    let local = LocalChange::Series {
        uid: &second,
        series: None,
        following: None,
        answer: None,
    };
    run.store()
        .queue_calendar_action(calendar(&run), &action, local)
        .unwrap();
    sent_now(&run);
    let (ends, raised) = outcomes(&mut run, 1).await;
    assert!(is_sent(&ends[0]) && !raised, "{ends:?}");
    let sent = writes(&f.fake);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].method, "DELETE");
    assert!(sent[0].path.ends_with("/events/s1-o1"), "{sent:?}");
    assert_eq!(sent[0].if_match.as_deref(), Some(own.as_str()));
    assert!(f.fake.event("s1-o1").is_none());
    assert!(f.fake.event("s1-o2").is_some());
    run.stop().await;
}

/// A create replayed by the same process after a lost answer looks for the event with its
/// `transactionId` first and takes it as made: one POST, the event's etag and Graph id.
#[tokio::test]
async fn graph_create_replay_finds_the_event_before_it_posts_again() {
    let f = writing().await;
    let source = source(&f);
    let object = new_object("New", tomorrow(), None);
    f.fake.state().lose_answers = 1;
    let lost = source.put(MAIN, &object, None, E1).await.unwrap_err();
    assert!(
        matches!(lost, hyperbox_core::contract::Error::Server { .. }),
        "{lost:?}"
    );
    let written = source.put(MAIN, &object, None, E1).await.unwrap();
    let WriteResult::Applied(written) = written else {
        panic!("{written:?}");
    };
    let posts: Vec<Seen> = writes(&f.fake);
    assert_eq!(posts.len(), 1, "{posts:?}");
    assert!(listed(&f.fake));
    assert_eq!(count(&f.fake, "New"), 1);
    let id = (f.fake.state().events.iter())
        .find(|(_, e)| e.json["subject"] == "New")
        .map(|(id, _)| id.clone())
        .unwrap();
    assert_eq!(written.handle, id);
    assert_eq!(written.revision, Some(etag(&f.fake, &id)));
}

/// After a restart the create goes again with the same `transactionId`. Graph refuses it as a
/// duplicate (`ErrorDuplicateTransactionId`): the event is made, so the write takes it, never
/// "failed".
#[tokio::test]
async fn graph_create_replay_after_a_restart_takes_the_event_graph_already_made() {
    let f = writing().await;
    let object = new_object("New", tomorrow(), None);
    f.fake.state().lose_answers = 1;
    source(&f).put(MAIN, &object, None, E1).await.unwrap_err();
    f.fake.state().reused_transaction = Some(400);
    let written = source(&f).put(MAIN, &object, None, E1).await.unwrap();
    let WriteResult::Applied(written) = written else {
        panic!("{written:?}");
    };
    let posts: Vec<Seen> = writes(&f.fake);
    assert_eq!(posts.len(), 2, "{posts:?}");
    assert_eq!(
        posts[0].body["transactionId"],
        posts[1].body["transactionId"]
    );
    assert_eq!(count(&f.fake, "New"), 1);
    let id = (f.fake.state().events.iter())
        .find(|(_, e)| e.json["subject"] == "New")
        .map(|(id, _)| id.clone())
        .unwrap();
    assert_eq!(written.handle, id);
    assert_eq!(written.revision, Some(etag(&f.fake, &id)));
}

/// The series changed on another device after the person saw it: an edit of one plain
/// occurrence is a conflict, and the instance is not changed.
#[tokio::test]
async fn graph_occurrence_edit_after_the_series_changed_elsewhere_is_a_conflict() {
    let f = writing().await;
    let start = tomorrow();
    put_series(&f, start);
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    let third = format!("s1_{}", utc(start + 2 * WEEK_MS));
    f.fake.edit("s1", |e| {
        e.insert("subject".into(), "Daily sync".into());
    });
    run.edit_as(&third, "Planning", E1);
    sent_now(&run);
    let (ends, raised) = outcomes(&mut run, 1).await;
    assert!(
        matches!(&ends[..], [CalendarOutcome::Conflict { .. }]) && raised,
        "{ends:?}"
    );
    assert!(writes(&f.fake).is_empty(), "{:?}", writes(&f.fake));
    assert_eq!(f.fake.event("s1-o2").unwrap()["subject"], "Standup");
    run.stop().await;
}

/// The body of a Teams meeting holds its join information: a notes change is refused (the
/// meeting stays on), and any other change goes without the body. Also when the read has no
/// join link yet (`isOnlineMeeting` only).
#[tokio::test]
async fn graph_teams_meeting_notes_are_never_overwritten() {
    let f = writing().await;
    f.fake.state().calendars[0].providers = vec!["teamsForBusiness"];
    let start = tomorrow();
    let mut teams = single("t", "Sync", &at(start), &at(start + HOUR_MS));
    teams["body"] = json!({ "contentType": "text", "content": "Agenda" });
    teams["isOnlineMeeting"] = true.into();
    teams["onlineMeetingProvider"] = "teamsForBusiness".into();
    teams["onlineMeeting"] = json!({ "joinUrl": "https://teams.example.com/l/meetup-join/1" });
    f.fake.put(MAIN, teams);
    let mut early = single("u", "Early", &at(start), &at(start + HOUR_MS));
    early["body"] = json!({ "contentType": "text", "content": "Agenda" });
    early["isOnlineMeeting"] = true.into();
    early["onlineMeetingProvider"] = "teamsForBusiness".into();
    f.fake.put(MAIN, early);
    let source = source(&f);

    let previous = stored(source.as_ref(), "t").await;
    let mut object = previous.clone();
    object.master.as_mut().unwrap().event.title = "Weekly sync".into();
    let written = source
        .put(MAIN, &object, Some(&previous), E1)
        .await
        .unwrap();
    assert!(matches!(written, WriteResult::Applied(_)), "{written:?}");
    let patch = writes(&f.fake).pop().unwrap();
    assert_eq!(patch.body, json!({ "subject": "Weekly sync" }));

    for id in ["t", "u"] {
        let previous = stored(source.as_ref(), id).await;
        let mut object = previous.clone();
        object.master.as_mut().unwrap().event.details.notes = "New agenda".into();
        f.fake.take_seen();
        let refused = source
            .put(MAIN, &object, Some(&previous), E2)
            .await
            .unwrap_err();
        assert_eq!(
            refused,
            hyperbox_core::contract::Error::Rejected(
                "The notes of this Teams meeting changed in Outlook. Use Microsoft's version, or make your change in Outlook."
                    .into()
            ),
            "{id}"
        );
        assert!(writes(&f.fake).is_empty(), "{id}");
        assert_eq!(f.fake.event(id).unwrap()["isOnlineMeeting"], true, "{id}");
    }
    assert!(f.fake.event("t").unwrap()["onlineMeeting"].is_object());
}

/// A guest list change keeps each attendee's type from Graph's copy (optional, a room); a new
/// guest is required.
#[tokio::test]
async fn graph_guest_change_keeps_each_attendee_type() {
    let f = writing().await;
    let start = tomorrow();
    let mut meeting = single("m", "Review", &at(start), &at(start + HOUR_MS));
    meeting["attendees"] = json!([
        { "emailAddress": { "name": "Sam", "address": "sam@example.com" },
          "type": "optional", "status": { "response": "none" } },
        { "emailAddress": { "name": "Room 4", "address": "room4@example.com" },
          "type": "resource", "status": { "response": "accepted" } }
    ]);
    f.fake.put(MAIN, meeting);
    let source = source(&f);
    let previous = stored(source.as_ref(), "m").await;
    let mut object = previous.clone();
    let mut kim = (object.master.as_ref().unwrap().event.details.guests.last())
        .unwrap()
        .clone();
    kim.email = "kim@example.com".into();
    kim.name = "Kim".into();
    object
        .master
        .as_mut()
        .unwrap()
        .event
        .details
        .guests
        .push(kim);
    f.fake.take_seen();
    let written = source
        .put(MAIN, &object, Some(&previous), E1)
        .await
        .unwrap();
    assert!(matches!(written, WriteResult::Applied(_)), "{written:?}");
    let patch = writes(&f.fake).pop().unwrap();
    let types: Vec<(String, String)> = patch.body["attendees"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| {
            (
                a["emailAddress"]["address"].as_str().unwrap().to_owned(),
                a["type"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        types,
        [
            ("kim@example.com".into(), "required".into()),
            ("room4@example.com".into(), "resource".into()),
            ("sam@example.com".into(), "optional".into()),
        ]
    );
}

const TEAMS_ONLY: &str = "Change this Teams meeting in Outlook.";

/// Makes `id` on the fake a Teams meeting with the notes `notes`.
fn make_teams(f: &GraphFixture, id: &str, notes: &str) {
    f.fake.edit(id, |e| {
        e.insert(
            "body".into(),
            json!({ "contentType": "text", "content": notes }),
        );
        e.insert("isOnlineMeeting".into(), true.into());
        e.insert("onlineMeetingProvider".into(), "teamsForBusiness".into());
        e.insert(
            "onlineMeeting".into(),
            json!({ "joinUrl": "https://teams.example.com/l/meetup-join/s1" }),
        );
    });
}

/// `put_series` as a Teams meeting: the master and each occurrence.
fn put_teams_series(f: &GraphFixture, start: i64) {
    f.fake.state().calendars[0].providers = vec!["teamsForBusiness"];
    put_series(f, start);
    for id in ["s1", "s1-o0", "s1-o1", "s1-o2", "s1-o3"] {
        make_teams(f, id, "Agenda");
    }
}

/// "This and following" on a Teams series (re-review RR1): a new series would lose the Teams
/// meeting, so the change is refused before any write and the old series does not end.
#[tokio::test]
async fn graph_following_split_of_a_teams_series_is_refused_before_any_write() {
    let f = writing().await;
    let start = tomorrow();
    put_teams_series(&f, start);
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    let master = f.fake.event("s1").unwrap();
    f.fake.take_seen();
    rename_following(&run, start, E1);
    sent_now(&run);
    let (ends, raised) = outcomes(&mut run, 1).await;
    assert!(
        matches!(&ends[..], [CalendarOutcome::Failed { message, .. }] if message == TEAMS_ONLY),
        "{ends:?}"
    );
    assert!(!raised);
    assert!(writes(&f.fake).is_empty(), "{:?}", writes(&f.fake));
    let now = f.fake.event("s1").unwrap();
    assert_eq!(now["recurrence"], master["recurrence"]);
    assert_eq!(now["@odata.etag"], master["@odata.etag"]);
    assert_eq!(count(&f.fake, "Planning"), 0);
    assert!(!run.queued());
    run.stop().await;
}

/// "Keep mine" over a Teams meeting that was deleted on another device makes the event again:
/// Graph would make it without the meeting, so it is refused and nothing is sent.
#[tokio::test]
async fn graph_keep_mine_over_a_deleted_teams_meeting_is_refused() {
    let f = writing().await;
    f.fake.state().calendars[0].providers = vec!["teamsForBusiness"];
    let start = tomorrow();
    f.fake
        .put(MAIN, single("t", "Sync", &at(start), &at(start + HOUR_MS)));
    make_teams(&f, "t", "Agenda");
    let source = source(&f);
    let mut mine = stored(source.as_ref(), "t").await;
    assert!(
        matches!(
            &mine.master.as_ref().unwrap().event.details.conference,
            Some(ConferenceState {
                kind: ConferenceKind::Teams,
                state: RoomState::Ready(_)
            })
        ),
        "{mine:?}"
    );
    mine.master.as_mut().unwrap().event.title = "Weekly sync".into();
    f.fake.delete("t");
    f.fake.take_seen();
    let refused = source.put(MAIN, &mine, None, KEEP).await.unwrap_err();
    assert_eq!(
        refused,
        hyperbox_core::contract::Error::Rejected(TEAMS_ONLY.into())
    );
    assert!(writes(&f.fake).is_empty(), "{:?}", writes(&f.fake));
}

/// "Keep mine" over a deleted online meeting of another service (re-review 2, M7: Skype for
/// Business): Graph cannot make that meeting again either, so it is refused and nothing is sent.
#[tokio::test]
async fn graph_keep_mine_over_a_deleted_online_meeting_of_any_kind_is_refused() {
    let f = writing().await;
    let start = tomorrow();
    f.fake
        .put(MAIN, single("t", "Sync", &at(start), &at(start + HOUR_MS)));
    make_teams(&f, "t", "Agenda");
    f.fake.edit("t", |e| {
        e.insert("onlineMeetingProvider".into(), "skypeForBusiness".into());
    });
    let source = source(&f);
    let mut mine = stored(source.as_ref(), "t").await;
    assert!(
        matches!(
            &mine.master.as_ref().unwrap().event.details.conference,
            Some(ConferenceState {
                kind: ConferenceKind::Other,
                state: RoomState::Ready(_)
            })
        ),
        "{mine:?}"
    );
    mine.master.as_mut().unwrap().event.title = "Weekly sync".into();
    f.fake.delete("t");
    f.fake.take_seen();
    let refused = source.put(MAIN, &mine, None, KEEP).await.unwrap_err();
    assert_eq!(
        refused,
        hyperbox_core::contract::Error::Rejected("Change this online meeting in Outlook.".into())
    );
    assert!(writes(&f.fake).is_empty(), "{:?}", writes(&f.fake));
}

/// A rule change of a Teams series writes each exception again (re-review RR2). One exception
/// has its own notes, which cannot be written on a Teams meeting: the change is refused before
/// the master is sent, and the series is unchanged.
#[tokio::test]
async fn graph_rule_change_of_a_teams_series_checks_every_exception_first() {
    let f = writing().await;
    let start = tomorrow();
    put_teams_series(&f, start);
    make_teams(&f, "s1-o1", "Other agenda");
    f.fake.edit("s1-o1", |e| {
        e.insert("type".into(), "exception".into());
    });
    let source = source(&f);
    let previous = stored(source.as_ref(), "s1").await;
    assert_eq!(previous.overrides.len(), 1, "{previous:?}");
    let mut object = previous.clone();
    let ItemKind::Master {
        recurrence: Recurrence::Rule { rrule, .. },
    } = &mut object.master.as_mut().unwrap().kind
    else {
        panic!("{object:?}");
    };
    assert!(rrule.iter().any(|r| r.contains("COUNT=4")), "{rrule:?}");
    for rule in rrule.iter_mut() {
        *rule = rule.replace("COUNT=4", "COUNT=5");
    }
    let master = f.fake.event("s1").unwrap();
    f.fake.take_seen();
    let refused = source
        .put(MAIN, &object, Some(&previous), E1)
        .await
        .unwrap_err();
    assert_eq!(
        refused,
        hyperbox_core::contract::Error::Rejected(TEAMS_ONLY.into())
    );
    assert!(writes(&f.fake).is_empty(), "{:?}", writes(&f.fake));
    assert_eq!(
        f.fake.event("s1").unwrap()["recurrence"],
        master["recurrence"]
    );
    assert_eq!(
        f.fake.event("s1-o1").unwrap()["body"]["content"],
        "Other agenda"
    );
}

/// The listing GETs that looked for a `transactionId`.
fn listings(fake: &FakeGraph) -> usize {
    (fake.state().seen.iter())
        .filter(|s| s.method == "GET" && s.path.ends_with("/events"))
        .filter(|s| s.query.contains("transactionId"))
        .count()
}

/// Puts `n` events made after the ones on the fake now.
fn put_newer(f: &GraphFixture, n: usize) {
    let start = tomorrow();
    for i in 0..n {
        f.fake.put(
            MAIN,
            single(&format!("n{i}"), "Other", &at(start), &at(start + HOUR_MS)),
        );
    }
}

/// The lookup of a replayed create reads the newest events first and stops at its page
/// limit. Here the create's answer was lost and 15 newer events came after it: the replay
/// does not find it, sends the POST again once (Graph dedupes it), and no retry loop starts.
#[tokio::test]
async fn graph_create_replay_lookup_stops_at_its_page_limit_and_posts() {
    let f = writing().await;
    let source = source(&f);
    let object = new_object("New", tomorrow(), None);
    f.fake.state().lose_answers = 1;
    let lost = source.put(MAIN, &object, None, E1).await.unwrap_err();
    assert!(
        matches!(lost, hyperbox_core::contract::Error::Server { .. }),
        "{lost:?}"
    );
    put_newer(&f, 15);
    f.fake.state().list_page = Some(1);
    let written = source.put(MAIN, &object, None, E1).await.unwrap();
    assert!(matches!(written, WriteResult::Applied(_)), "{written:?}");
    assert_eq!(listings(&f.fake), 10);
    assert!(
        (f.fake.state().seen.iter())
            .filter(|s| s.query.contains("transactionId"))
            .all(|s| s.query.contains("createdDateTime+desc"))
    );
    let posts = writes(&f.fake)
        .into_iter()
        .filter(|s| s.method == "POST")
        .count();
    assert_eq!(posts, 2);
    assert_eq!(count(&f.fake, "New"), 1);
}

/// Graph refuses a known `transactionId` after a restart, and the event is not among the
/// newest events the lookup reads: the refusal is final (`Rejected`), not a retry.
#[tokio::test]
async fn graph_duplicate_refusal_not_found_at_the_page_limit_is_rejected() {
    let f = writing().await;
    let object = new_object("New", tomorrow(), None);
    f.fake.state().lose_answers = 1;
    source(&f).put(MAIN, &object, None, E1).await.unwrap_err();
    put_newer(&f, 15);
    {
        let mut state = f.fake.state();
        state.list_page = Some(1);
        state.reused_transaction = Some(400);
        state.seen.clear();
    }
    let refused = source(&f).put(MAIN, &object, None, E1).await.unwrap_err();
    assert_eq!(
        refused,
        hyperbox_core::contract::Error::Rejected(
            "Outlook already has this event. Refresh the calendar to show it.".into()
        )
    );
    assert_eq!(listings(&f.fake), 10);
    let posts = writes(&f.fake)
        .into_iter()
        .filter(|s| s.method == "POST")
        .count();
    assert_eq!(posts, 1);
    assert_eq!(count(&f.fake, "New"), 1);
}
