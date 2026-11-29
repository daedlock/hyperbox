//! Contract v16 on the Google adapter and [`FakeGoogle`]: `put` diffs the object against the
//! stored copy and patches the master or one occurrence, `delete` goes by revision.
//! The stored copy is what a refresh reads (`changes`, built as the engine builds it); the
//! occurrence cases are the Google parity cases, now through `put`.
use hyperbox_conformance::calendar_suite::CalendarFixture;
use hyperbox_conformance::google_calendar::{FakeGoogle, HOME, basic, rfc3339};
use hyperbox_core::contract::Error;
use hyperbox_core::contract::calendar::{
    CalendarItem, CalendarObject, CalendarSource, ItemKey, ItemKind, Occurrence, When, WriteResult,
};
use hyperbox_sync::calendar::build;
use hyperbox_sync::calendar_window;
use serde_json::{Value, json};
use std::sync::Arc;

const R1: &str = "00000000-0000-4000-8000-0000000000e1";
const R2: &str = "00000000-0000-4000-8000-0000000000e2";
const DAY_MS: i64 = 86_400_000;
const HOUR_MS: i64 = 3_600_000;

async fn fake() -> (FakeGoogle, Arc<dyn CalendarSource>) {
    let f = FakeGoogle::start().await;
    f.state().takes_edits = true;
    let source = f.source();
    (f, source)
}

/// Tomorrow at a whole hour.
fn tomorrow() -> i64 {
    let now = jiff::Timestamp::now().as_millisecond();
    (now + DAY_MS) / HOUR_MS * HOUR_MS
}

/// Four weekly occurrences from tomorrow.
fn starts() -> Vec<i64> {
    (0..4).map(|i| tomorrow() + i * 7 * DAY_MS).collect()
}

/// The object `uid` as a refresh reads it.
async fn stored(source: &dyn CalendarSource, uid: &str) -> CalendarObject {
    let window = calendar_window(jiff::Timestamp::now().as_millisecond()).unwrap();
    let page = source.changes(HOME, &window, None).await.unwrap();
    let info = page.objects.into_iter().find(|o| o.uid == uid).unwrap();
    let items = page
        .items
        .into_iter()
        .filter(|i| i.key.uid == uid)
        .collect();
    build(info, items).unwrap()
}

fn event(f: &FakeGoogle, id: &str) -> Value {
    f.state().events[&(HOME.to_owned(), id.to_owned())]
        .json
        .clone()
}

fn methods(f: &FakeGoogle) -> Vec<String> {
    let state = f.state();
    state.writes.iter().map(|w| w.method.clone()).collect()
}

/// The occurrence at `start` of `master` with `title`, as the object builder makes a new
/// override: the master's values at that time, with the master's etag and no instance id.
fn occurrence(master: &CalendarItem, start: i64, title: &str) -> CalendarItem {
    let mut item = master.clone();
    item.key = ItemKey {
        uid: master.key.uid.clone(),
        recurrence_id: Some(basic(start)),
    };
    item.kind = ItemKind::Exception;
    item.instance = None;
    item.event.title = title.into();
    item.event.when = When::Timed {
        start,
        end: start + HOUR_MS,
        timezone: "UTC".into(),
    };
    item.event.details.occurrence = Occurrence::Instance;
    item.event.details.series_id = master.key.uid.clone();
    item.event.details.original_start_ms = Some(start);
    item
}

fn applied(result: WriteResult) -> hyperbox_core::contract::calendar::Written {
    match result {
        WriteResult::Applied(written) => written,
        WriteResult::Conflict(copy) => panic!("conflict: {copy:?}"),
    }
}

#[tokio::test]
async fn put_sends_a_cleared_field_as_null() {
    let (f, source) = fake().await;
    let at = tomorrow();
    f.put_json(
        HOME,
        (at, at + HOUR_MS),
        json!({
            "id": "lunch", "status": "confirmed", "summary": "Lunch",
            "location": "Room 1", "description": "Agenda",
            "start": { "dateTime": rfc3339(at) }, "end": { "dateTime": rfc3339(at + HOUR_MS) },
            "organizer": { "email": "me@example.com", "self": true },
        }),
    );
    let previous = stored(source.as_ref(), "lunch").await;
    let mut object = previous.clone();
    object
        .master
        .as_mut()
        .unwrap()
        .event
        .details
        .location
        .clear();
    let written = applied(
        source
            .put(HOME, &object, Some(&previous), R1)
            .await
            .unwrap(),
    );
    let state = f.state();
    let patch = &state.writes.last().unwrap();
    assert_eq!(patch.method, "PATCH");
    assert_eq!(patch.body["location"], Value::Null, "{}", patch.body);
    assert!(patch.body.as_object().unwrap().contains_key("location"));
    for unchanged in ["summary", "description", "start", "end", "attendees"] {
        assert!(patch.body.get(unchanged).is_none(), "{unchanged}");
    }
    assert_eq!(
        patch.body["extendedProperties"]["private"]["hyperboxEditId"],
        R1
    );
    let saved = &state.events[&(HOME.to_owned(), "lunch".to_owned())].json;
    assert!(saved.get("location").is_none(), "{saved}");
    assert_eq!(saved["description"], "Agenda");
    assert_eq!(written.revision.as_deref(), saved["etag"].as_str());
    assert_eq!(written.handle, "lunch");
}

#[tokio::test]
async fn create_replays_with_the_same_request_id_and_makes_one_event() {
    let (f, source) = fake().await;
    let at = tomorrow();
    // A new single event as the engine makes it: no revision, no handle.
    f.put_in(HOME, "template", "Planning", at);
    let mut object = stored(source.as_ref(), "template").await;
    f.state().events.clear();
    let uid = "0123456789abcdef0123456789abcdef";
    object.uid = uid.into();
    object.handle.clear();
    object.revision = None;
    let master = object.master.as_mut().unwrap();
    master.key.uid = uid.into();
    master.instance = None;
    master.event.details.etag.clear();
    let first = applied(source.put(HOME, &object, None, R1).await.unwrap());
    // The answer was lost: the engine sends the same write again.
    let replay = applied(source.put(HOME, &object, None, R1).await.unwrap());
    assert_eq!(replay.revision, first.revision);
    assert_eq!(first.handle, uid);
    {
        let state = f.state();
        let made: Vec<_> = state.events.keys().collect();
        assert_eq!(made, [&(HOME.to_owned(), uid.to_owned())], "one event");
        let event = &state.events[&(HOME.to_owned(), uid.to_owned())].json;
        assert_eq!(event["summary"], "Planning");
        assert_eq!(
            event["extendedProperties"]["private"]["hyperboxCreateId"],
            R1
        );
        assert_eq!(first.revision.as_deref(), event["etag"].as_str());
    }
    assert_eq!(methods(&f), ["POST", "POST"]);
    // Another write with the same id is not this create.
    let other = source.put(HOME, &object, None, R2).await;
    assert!(matches!(other, Err(Error::Rejected(_))), "{other:?}");
    assert_eq!(f.state().events.len(), 1);
}

/// A create sent before the rename from Hushbox (2026-11-28) carries `hushboxCreateId`; its
/// retry after the upgrade still finds it, and makes no second event.
#[tokio::test]
async fn a_create_sent_before_the_rename_is_found_by_its_retry() {
    let (f, source) = fake().await;
    f.put_in(HOME, "template", "Planning", tomorrow());
    let mut object = stored(source.as_ref(), "template").await;
    f.state().events.clear();
    let uid = "0123456789abcdef0123456789abcdee";
    object.uid = uid.into();
    object.handle.clear();
    object.revision = None;
    let master = object.master.as_mut().unwrap();
    master.key.uid = uid.into();
    master.instance = None;
    master.event.details.etag.clear();
    let first = applied(source.put(HOME, &object, None, R1).await.unwrap());
    {
        let mut state = f.state();
        let event = &mut state
            .events
            .get_mut(&(HOME.to_owned(), uid.to_owned()))
            .unwrap()
            .json;
        let private = event["extendedProperties"]["private"]
            .as_object_mut()
            .unwrap();
        let id = private.remove("hyperboxCreateId").unwrap();
        private.insert("hushboxCreateId".into(), id);
    }
    let replay = applied(source.put(HOME, &object, None, R1).await.unwrap());
    assert_eq!(replay.handle, first.handle);
    assert_eq!(f.state().events.len(), 1);
    let other = source.put(HOME, &object, None, R2).await;
    assert!(matches!(other, Err(Error::Rejected(_))), "{other:?}");
}

#[tokio::test]
async fn put_against_a_newer_revision_returns_conflict_with_the_server_copy() {
    let (f, source) = fake().await;
    let at = tomorrow();
    f.put_in(HOME, "lunch", "Lunch", at);
    let previous = stored(source.as_ref(), "lunch").await;
    // Another device renames it: a new etag.
    f.put_in(HOME, "lunch", "Theirs", at);
    let mut object = previous.clone();
    object.master.as_mut().unwrap().event.title = "Mine".into();
    let result = source
        .put(HOME, &object, Some(&previous), R1)
        .await
        .unwrap();
    let WriteResult::Conflict(copy) = result else {
        panic!("{result:?}");
    };
    let theirs = event(&f, "lunch");
    assert_eq!(copy.master.as_ref().unwrap().event.title, "Theirs");
    assert_eq!(copy.revision.as_deref(), theirs["etag"].as_str());
    assert_ne!(copy.revision, previous.revision);
    assert_eq!(theirs["summary"], "Theirs");
    assert!(methods(&f).is_empty(), "no write");
}

#[tokio::test]
async fn delete_goes_by_revision() {
    let (f, source) = fake().await;
    f.put_in(HOME, "lunch", "Lunch", tomorrow());
    let old = stored(source.as_ref(), "lunch").await.revision.unwrap();
    f.put_in(HOME, "lunch", "Theirs", tomorrow());
    let stale = source.delete(HOME, "lunch", &old).await.unwrap();
    let WriteResult::Conflict(copy) = stale else {
        panic!("{stale:?}");
    };
    assert_eq!(copy.master.unwrap().event.title, "Theirs");
    assert!(methods(&f).is_empty());
    let now = copy.revision.unwrap();
    applied(source.delete(HOME, "lunch", &now).await.unwrap());
    assert!(f.state().events[&(HOME.to_owned(), "lunch".to_owned())].cancelled);
    assert_eq!(f.state().writes[0].send_updates.as_deref(), Some("all"));
    let again = source.delete(HOME, "lunch", &now).await;
    assert!(matches!(again, Err(Error::NotFound(_))), "{again:?}");
}

/// A weekly series and its stored copy, with the guests a@ and z@ when `guests`.
async fn series(own_etags: bool, guests: bool) -> (FakeGoogle, Arc<dyn CalendarSource>, Vec<i64>) {
    let (f, source) = fake().await;
    f.state().instance_etags = own_etags;
    let starts = starts();
    f.put_series(HOME, "weekly", "Standup", "FREQ=WEEKLY;COUNT=4", &starts);
    if guests {
        f.state()
            .events
            .get_mut(&(HOME.to_owned(), "weekly".to_owned()))
            .unwrap()
            .json["attendees"] = json!([
            { "email": "me@example.com", "self": true, "organizer": true, "responseStatus": "accepted" },
            { "email": "a@example.com", "responseStatus": "accepted" },
            { "email": "z@example.com", "responseStatus": "needsAction" },
        ]);
    }
    (f, source, starts)
}

/// The stored series with occurrence 3 renamed "Planning".
async fn rename_third(
    source: &dyn CalendarSource,
    starts: &[i64],
) -> (CalendarObject, CalendarObject) {
    let previous = stored(source, "weekly").await;
    let mut object = previous.clone();
    let master = previous.master.as_ref().unwrap();
    object
        .overrides
        .push(occurrence(master, starts[2], "Planning"));
    (previous, object)
}

/// Saves occurrence 3 as another device changed it; the master keeps its etag.
fn other_device(f: &FakeGoogle, starts: &[i64], change: impl FnOnce(&mut Value)) {
    let third = format!("weekly_{}", basic(starts[2]));
    let at = starts[2];
    let mut json = json!({
        "id": third, "status": "confirmed", "summary": "Standup",
        "recurringEventId": "weekly",
        "originalStartTime": { "dateTime": rfc3339(at), "timeZone": "UTC" },
        "start": { "dateTime": rfc3339(at), "timeZone": "UTC" },
        "end": { "dateTime": rfc3339(at + HOUR_MS), "timeZone": "UTC" },
        "organizer": { "email": "me@example.com", "self": true },
    });
    let guests = event(f, "weekly")["attendees"].clone();
    if !guests.is_null() {
        json["attendees"] = guests;
    }
    change(&mut json);
    let master = event(f, "weekly")["etag"].clone();
    f.put_json(HOME, (at, at + HOUR_MS), json);
    assert_eq!(event(f, "weekly")["etag"], master);
}

#[tokio::test]
async fn an_occurrence_put_is_sent_whether_the_instance_has_its_own_etag_or_not() {
    for own in [false, true] {
        let (f, source, starts) = series(own, false).await;
        let (previous, object) = rename_third(source.as_ref(), &starts).await;
        let written = applied(
            source
                .put(HOME, &object, Some(&previous), R1)
                .await
                .unwrap(),
        );
        let third = format!("weekly_{}", basic(starts[2]));
        let saved = event(&f, &third);
        assert_eq!(saved["summary"], "Planning", "own etags: {own}");
        assert_eq!(f.state().edits, [R1]);
        let patch = f.state().writes[0].clone();
        assert_eq!(
            (patch.method.as_str(), patch.id.as_str()),
            ("PATCH", third.as_str())
        );
        assert_eq!(patch.body.as_object().unwrap().len(), 2, "{}", patch.body);
        let key = ItemKey {
            uid: "weekly".into(),
            recurrence_id: Some(basic(starts[2])),
        };
        assert!(
            written
                .items
                .contains(&(key, saved["etag"].as_str().unwrap().to_owned()))
        );
        assert_eq!(
            written.revision.as_deref(),
            event(&f, "weekly")["etag"].as_str()
        );
        // A replay after a lost answer finds its own edit and sends nothing.
        applied(
            source
                .put(HOME, &object, Some(&previous), R1)
                .await
                .unwrap(),
        );
        assert_eq!(f.state().edits, [R1], "own etags: {own}");
    }
}

#[tokio::test]
async fn an_occurrence_changed_on_another_device_is_a_conflict() {
    for own in [false, true] {
        let (f, source, starts) = series(own, false).await;
        let (previous, object) = rename_third(source.as_ref(), &starts).await;
        let moved = starts[2] + 3 * HOUR_MS;
        other_device(&f, &starts, |json| {
            json["summary"] = "Theirs: 1:1 with Sam".into();
            json["start"]["dateTime"] = rfc3339(moved).into();
            json["end"]["dateTime"] = rfc3339(moved + HOUR_MS).into();
        });
        let result = source
            .put(HOME, &object, Some(&previous), R1)
            .await
            .unwrap();
        let WriteResult::Conflict(copy) = result else {
            panic!("own etags {own}: {result:?}");
        };
        let theirs = &copy.overrides[0];
        assert_eq!(theirs.event.title, "Theirs: 1:1 with Sam");
        assert!(f.state().edits.is_empty(), "no PATCH");
        let third = format!("weekly_{}", basic(starts[2]));
        assert_eq!(event(&f, &third)["summary"], "Theirs: 1:1 with Sam");
    }
}

#[tokio::test]
async fn an_occurrence_whose_guests_changed_on_another_device_is_a_conflict() {
    for own in [false, true] {
        let (f, source, starts) = series(own, true).await;
        let (previous, object) = rename_third(source.as_ref(), &starts).await;
        other_device(&f, &starts, |json| {
            json["attendees"] = json!([
                { "email": "me@example.com", "self": true, "organizer": true },
                { "email": "a@example.com", "responseStatus": "accepted" },
            ]);
        });
        let result = source
            .put(HOME, &object, Some(&previous), R1)
            .await
            .unwrap();
        assert!(
            matches!(result, WriteResult::Conflict(_)),
            "own etags {own}: {result:?}"
        );
        assert!(f.state().edits.is_empty(), "z@ is not invited again");
    }
}

#[tokio::test]
async fn an_occurrence_that_a_guest_answered_is_sent() {
    for own in [false, true] {
        let (f, source, starts) = series(own, true).await;
        let (previous, object) = rename_third(source.as_ref(), &starts).await;
        other_device(&f, &starts, |json| {
            json["attendees"][2]["responseStatus"] = "declined".into();
        });
        applied(
            source
                .put(HOME, &object, Some(&previous), R1)
                .await
                .unwrap(),
        );
        let third = format!("weekly_{}", basic(starts[2]));
        let saved = event(&f, &third);
        assert_eq!(saved["summary"], "Planning", "own etags {own}");
        assert_eq!(saved["attendees"][2]["responseStatus"], "declined");
        assert_eq!(f.state().writes[0].send_updates.as_deref(), Some("all"));
    }
}

#[tokio::test]
async fn an_occurrence_cancelled_on_another_device_is_not_found() {
    let (f, source, starts) = series(false, false).await;
    let (previous, object) = rename_third(source.as_ref(), &starts).await;
    f.cancel_occurrence(HOME, "weekly", starts[2]);
    let result = source.put(HOME, &object, Some(&previous), R1).await;
    assert!(matches!(result, Err(Error::NotFound(_))), "{result:?}");
    assert!(methods(&f).is_empty());
}

/// A deleted occurrence is an EXDATE on the master: the instance is deleted, the master is
/// not written. A replay finds it gone and is done.
#[tokio::test]
async fn an_exdate_deletes_that_occurrence_only() {
    let (f, source, starts) = series(false, false).await;
    let previous = stored(source.as_ref(), "weekly").await;
    let mut object = previous.clone();
    let ItemKind::Master { recurrence } = &mut object.master.as_mut().unwrap().kind else {
        panic!("a master");
    };
    let hyperbox_core::contract::calendar::Recurrence::Rule { exdate, .. } = recurrence;
    exdate.push(basic(starts[1]));
    applied(
        source
            .put(HOME, &object, Some(&previous), R1)
            .await
            .unwrap(),
    );
    let second = format!("weekly_{}", basic(starts[1]));
    assert_eq!(methods(&f), ["DELETE"]);
    assert_eq!(f.state().writes[0].id, second);
    assert!(f.state().events[&(HOME.to_owned(), second)].cancelled);
    assert_eq!(event(&f, "weekly")["summary"], "Standup");
    applied(
        source
            .put(HOME, &object, Some(&previous), R1)
            .await
            .unwrap(),
    );
    assert_eq!(methods(&f), ["DELETE"], "no second send");
}
