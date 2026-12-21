//! The calendar conformance suite on the Graph source and [`GraphFixture`], and the Graph cases
//! beyond it: the request shape, server instances, an event that does not read (no sweep), an
//! outage on every page, `syncStateNotFound`, a throttled page, a page link off Graph, and an
//! event moved out of the window, a tenant without consent, and the primary calendar alone.
use std::collections::BTreeMap;

use hyperbox_conformance::calendar_suite::{CalendarFixture, Read, Run};
use hyperbox_conformance::graph::{Expiry, series};
use hyperbox_conformance::graph_calendar::{GraphFixture, MAIN};
use std::time::Duration;

use hyperbox_core::contract::calendar::{CalendarSource, Occurrence};
use hyperbox_core::contract::{Blocked, Error};
use hyperbox_sync::{AccountState, calendar_window};
use serde_json::Value;

mod suite {
    hyperbox_conformance::calendar_suite!(
        hyperbox_conformance::graph_calendar::GraphFixture::start
    );
}

const DAY_MS: i64 = 86_400_000;

fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

fn titles(rows: &[(&str, &str)]) -> BTreeMap<String, String> {
    rows.iter()
        .map(|(uid, title)| (uid.to_string(), title.to_string()))
        .collect()
}

fn utc(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms)
        .unwrap()
        .strftime("%Y-%m-%dT%H:%M:%S")
        .to_string()
}

fn is_server(state: &AccountState) -> bool {
    matches!(state, AccountState::Offline(Error::Server { .. }))
}

/// Every delta request goes to the primary calendar's `calendarView/delta` with immutable ids,
/// UTC times, plain-text bodies and pages of 50.
#[tokio::test]
async fn delta_requests_ask_for_immutable_ids_utc_and_pages_of_fifty() {
    let f = GraphFixture::start().await;
    f.put("a", "A", now_ms() + DAY_MS);
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    run.refresh().await;
    let deltas: Vec<_> = f
        .fake
        .take_seen()
        .into_iter()
        .filter(|s| s.path.ends_with("/delta"))
        .collect();
    assert_eq!(deltas.len(), 2);
    for seen in &deltas {
        assert_eq!(seen.path, "/v1.0/me/calendarView/delta");
        for wanted in [
            r#"IdType="ImmutableId""#,
            r#"outlook.timezone="UTC""#,
            r#"outlook.body-content-type="text""#,
            "odata.maxpagesize=50",
        ] {
            assert!(seen.prefer.contains(wanted), "{}", seen.prefer);
        }
    }
    assert!(deltas[0].query.contains("startDateTime="));
    assert!(deltas[1].query.contains("deltatoken="));
    run.stop().await;
}

/// Occurrences of a series whose pattern does not convert (day 31) are kept as the
/// server's instances with their series; a cancelled occurrence leaves, and the others stay.
#[tokio::test]
async fn occurrences_are_server_instances_and_a_cancelled_one_leaves() {
    let f = GraphFixture::start().await;
    let now = now_ms();
    let starts: Vec<(String, String)> = (1..=2)
        .map(|n| {
            (
                utc(now + n * 7 * DAY_MS),
                utc(now + n * 7 * DAY_MS + 3_600_000),
            )
        })
        .collect();
    let starts: Vec<(&str, &str)> = starts
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    for mut event in series("s1", "Weekly", &starts) {
        if event["type"] == "seriesMaster" {
            event["recurrence"]["pattern"] =
                serde_json::json!({ "type": "absoluteMonthly", "dayOfMonth": 31 });
        }
        f.fake.put(MAIN, event);
    }
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    assert_eq!(
        run.titles(),
        titles(&[("s1-o0", "Weekly"), ("s1-o1", "Weekly")])
    );
    for row in run.rows() {
        assert_eq!(row.details.occurrence, Occurrence::Instance);
        assert_eq!(row.details.series_id, "s1");
    }
    f.delete("s1-o1");
    run.refresh().await;
    assert_eq!(run.titles(), titles(&[("s1-o0", "Weekly")]));
    run.stop().await;
}

/// On Graph: a snapshot with an event it cannot read keeps that event's row and
/// sweeps nothing, so a deleted event stays until a snapshot reads every event.
#[tokio::test]
async fn a_snapshot_with_an_event_it_cannot_read_removes_nothing() {
    let f = GraphFixture::start().await;
    let now = now_ms();
    for uid in ["a", "b", "c"] {
        f.put(uid, &uid.to_uppercase(), now + DAY_MS);
    }
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    let start = f.fake.event("b").unwrap()["start"].clone();
    f.fake.edit("b", |b| {
        b.insert("start".into(), Value::Null);
        b.insert("subject".into(), "B2".into());
    });
    f.delete("c");
    f.expire_cursors();
    run.refresh().await;
    assert_eq!(run.titles(), titles(&[("a", "A"), ("b", "B"), ("c", "C")]));

    f.fake.edit("b", |b| {
        b.insert("start".into(), start);
    });
    f.expire_cursors();
    run.refresh().await;
    assert_eq!(run.titles(), titles(&[("a", "A"), ("b", "B2")]));
    run.stop().await;
}

/// On Graph: when every page fails, the first fill ends as `Server`, never as an
/// empty calendar, and publishes no cursor; the next refresh fills it.
#[tokio::test]
async fn an_outage_on_every_page_is_server_and_never_an_empty_fill() {
    let f = GraphFixture::start().await;
    f.put("a", "A", now_ms() + DAY_MS);
    f.fail_after(0, 1000);
    let mut run = Run::start(&f).await;
    let state = run.refresh_state().await;
    assert!(is_server(&state), "{state:?}");
    assert!(run.cursor().is_none());
    assert!(run.titles().is_empty());

    f.fake.state().fail = None;
    run.refresh().await;
    assert_eq!(run.titles(), titles(&[("a", "A")]));
    run.stop().await;
}

/// The other expiry Graph sends: a 400 `syncStateNotFound` gives one snapshot.
#[tokio::test]
async fn sync_state_not_found_gives_one_snapshot() {
    let f = GraphFixture::start().await;
    let now = now_ms();
    f.put("a", "A", now + DAY_MS);
    f.put("b", "B", now + DAY_MS);
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    f.fake.state().expiry = Expiry::SyncStateNotFound;
    f.delete("b");
    f.expire_cursors();
    let reads = f.reads().len();
    run.refresh().await;
    assert_eq!(&f.reads()[reads..], [Read::Delta, Read::Snapshot]);
    assert_eq!(run.titles(), titles(&[("a", "A")]));
    run.stop().await;
}

/// A 429 with `Retry-After` ends the refresh as `Server` with that wait and keeps the cursor;
/// the next refresh brings the change.
#[tokio::test]
async fn a_throttled_page_keeps_the_cursor_and_the_next_refresh_lands() {
    let f = GraphFixture::start().await;
    let now = now_ms();
    f.put("a", "A", now + DAY_MS);
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    let before = run.cursor();
    f.put("b", "B", now + DAY_MS);
    f.fake.fault(429, Some("1"), Some("ApplicationThrottled"));
    let state = run.refresh_to_end().await;
    assert!(
        matches!(
            state,
            AccountState::Offline(Error::Server {
                retry_after: Some(1),
                ..
            })
        ),
        "{state:?}"
    );
    assert_eq!(run.cursor(), before);
    assert_eq!(run.titles(), titles(&[("a", "A")]));
    run.refresh().await;
    assert_eq!(run.titles(), titles(&[("a", "A"), ("b", "B")]));
    run.stop().await;
}

/// A `nextLink` on another host is never followed: the fill ends as `Server` after its first
/// page and publishes no cursor.
#[tokio::test]
async fn a_page_link_off_graph_is_never_followed() {
    let f = GraphFixture::start().await;
    let now = now_ms();
    f.page_size(1);
    f.put("a", "A", now + DAY_MS);
    f.put("b", "B", now + DAY_MS);
    f.fake.state().foreign_links = true;
    let mut run = Run::start(&f).await;
    let state = run.refresh_state().await;
    assert!(is_server(&state), "{state:?}");
    assert_eq!(f.reads(), [Read::Snapshot]);
    assert!(run.cursor().is_none());
    run.stop().await;
}

/// Graph says `@removed` for an event moved out of the window: its row leaves by its key.
#[tokio::test]
async fn an_event_moved_out_of_the_window_leaves() {
    let f = GraphFixture::start().await;
    let now = now_ms();
    let window = calendar_window(now).unwrap();
    f.put("a", "A", now + DAY_MS);
    f.put("b", "B", now + DAY_MS);
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    f.put("b", "B", window.end_ms + 10 * DAY_MS);
    run.refresh().await;
    assert_eq!(run.titles(), titles(&[("a", "A")]));
    run.stop().await;
}

/// A work tenant that did not approve Hyperbox answers 403 `ErrorAccessDenied`: the calendar is
/// `Blocked` (contract v14d), keeps its rows, and a refresh asks Graph nothing until the
/// person retries the service.
#[tokio::test]
async fn a_tenant_without_consent_blocks_the_calendar_and_graph_is_not_asked_again() {
    let f = GraphFixture::start().await;
    f.put("a", "A", now_ms() + DAY_MS);
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    f.fake.state().consent_missing = true;
    let state = run.refresh_to_end().await;
    assert_eq!(
        state,
        AccountState::Blocked {
            reason: Blocked::AdminConsent,
            help: None
        }
    );
    assert_eq!(run.titles(), titles(&[("a", "A")]));
    f.fake.take_seen();
    for _ in 0..3 {
        run.engine().sync_calendar(run.account);
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(f.fake.take_seen().is_empty());
    run.stop().await;
}

/// The primary calendar comes from `/me/calendar`, not from the list's `isDefaultCalendar`
/// flags: with no flag the calendar and its rows stay; with two, its events show once.
#[tokio::test]
async fn the_primary_calendar_does_not_depend_on_the_default_flags() {
    let f = GraphFixture::start().await;
    f.put("a", "A", now_ms() + DAY_MS);
    let mut run = Run::start(&f).await;
    run.refreshed().await;

    f.fake.state().default_flags = Some(Vec::new());
    let listed = CalendarSource::calendars(&f.graph()).await.unwrap();
    assert_eq!(
        listed
            .iter()
            .map(|c| c.remote_id.as_str())
            .collect::<Vec<_>>(),
        [MAIN]
    );
    run.refresh().await;
    assert_eq!(run.titles(), titles(&[("a", "A")]));

    f.fake.state().default_flags = Some(vec![MAIN.into(), "cal-shared".into()]);
    let listed = CalendarSource::calendars(&f.graph()).await.unwrap();
    assert_eq!(
        listed
            .iter()
            .map(|c| c.remote_id.as_str())
            .collect::<Vec<_>>(),
        [MAIN]
    );
    run.refresh().await;
    let rows = run.rows();
    assert_eq!(rows.len(), 1, "{rows:?}");
    run.stop().await;
}

/// `/me/calendar` fails: the refresh is `Server` and the stored calendar keeps its rows.
#[tokio::test]
async fn a_failed_primary_read_is_server_and_keeps_the_rows() {
    let f = GraphFixture::start().await;
    f.put("a", "A", now_ms() + DAY_MS);
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    f.fake.fault(503, None, None);
    let state = run.refresh_to_end().await;
    assert!(is_server(&state), "{state:?}");
    assert_eq!(run.titles(), titles(&[("a", "A")]));
    run.stop().await;
}

/// `changes` for a calendar that is not the primary is refused before any delta read: the
/// primary's events can never be written into another calendar.
#[tokio::test]
async fn changes_of_another_calendar_are_refused_without_a_read() {
    let f = GraphFixture::start().await;
    f.put("a", "A", now_ms() + DAY_MS);
    let window = calendar_window(now_ms()).unwrap();
    let err = CalendarSource::changes(&f.graph(), "cal-shared", &window, None)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Rejected(_)), "{err:?}");
    assert!(f.reads().is_empty());
}

/// The parts of a stored cursor (`graph4`): one for each `startDateTime` boundary it keeps.
fn parts(run: &Run<'_, GraphFixture>) -> usize {
    let cursor = run.cursor().expect("a cursor").0;
    assert!(cursor.starts_with("graph4 "), "{cursor}");
    (cursor.split(' ').count() - 7) / 2
}

/// Exchange refuses a calendar view of more instances than its find limit with a 500
/// `ErrorExceededFindCountLimit`, and every retry of the same window fails the same way. The
/// read splits the window until each part passes, keeps the parts in the cursor, and later
/// refreshes read each part's delta: no new window read.
#[tokio::test]
async fn a_calendar_over_the_find_limit_syncs_in_parts() {
    let f = GraphFixture::start().await;
    let now = now_ms();
    let window = calendar_window(now).unwrap();
    let step = (window.end_ms - window.start_ms) / 8;
    let at = |n: i64| window.start_ms + n * step + DAY_MS;
    for n in 0..8 {
        f.put(&format!("e{n}"), &format!("E{n}"), at(n));
    }
    f.fake.state().find_limit = Some(3);
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    let all: Vec<(String, String)> = (0..8).map(|n| (format!("e{n}"), format!("E{n}"))).collect();
    let rows = |extra: &[(&str, &str)]| {
        let mut rows: BTreeMap<String, String> = all.iter().cloned().collect();
        rows.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        rows
    };
    assert_eq!(run.titles(), rows(&[]));
    assert!(parts(&run) > 1);
    let first = f.reads().len();

    f.put("e7", "E7 moved", at(7) + DAY_MS);
    f.put("new", "New", at(0) + DAY_MS);
    run.refresh().await;
    assert_eq!(run.titles(), rows(&[("e7", "E7 moved"), ("new", "New")]));
    let reads = &f.reads()[first..];
    assert!(reads.iter().all(|r| *r == Read::Delta), "{reads:?}");
    assert_eq!(reads.len(), parts(&run));
    run.stop().await;
}

/// With the window in parts, an event that moves from one part to another is `@removed` in
/// one part's delta and live in the other's. In either order the event stays; a deleted one
/// leaves.
#[tokio::test]
async fn an_event_moved_between_parts_stays() {
    let f = GraphFixture::start().await;
    let window = calendar_window(now_ms()).unwrap();
    let early = window.start_ms + 10 * DAY_MS;
    let late = window.end_ms - 10 * DAY_MS;
    f.put("early", "Early", early);
    f.put("late", "Late", late);
    f.fake.state().find_limit = Some(1);
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    assert_eq!(parts(&run), 2);

    f.put("early", "Early", late + DAY_MS);
    f.put("late", "Late", early + DAY_MS);
    run.refresh().await;
    assert_eq!(
        run.titles(),
        titles(&[("early", "Early"), ("late", "Late")])
    );
    f.delete("early");
    run.refresh().await;
    assert_eq!(run.titles(), titles(&[("late", "Late")]));
    run.stop().await;
}

/// A restart cuts a delta set in parts after its first part gave a moved event live, before
/// the part that removes it. The memory of that set is gone, so the read starts the set again
/// as a snapshot of every part, and the event stays.
#[tokio::test]
async fn a_set_in_parts_cut_by_a_restart_starts_again_and_keeps_a_moved_event() {
    let f = GraphFixture::start().await;
    let window = calendar_window(now_ms()).unwrap();
    let early = window.start_ms + 10 * DAY_MS;
    let late = window.end_ms - 10 * DAY_MS;
    f.put("early", "Early", early);
    f.put("late", "Late", late);
    f.fake.state().find_limit = Some(1);
    let mut run = Run::start(&f).await;
    run.refreshed().await;
    assert_eq!(parts(&run), 2);

    f.put("late", "Late", early + DAY_MS);
    let cut = f.cut_after(1);
    run.engine().sync_calendar(run.account);
    tokio::time::timeout(Duration::from_secs(10), cut.notified())
        .await
        .expect("the second part's read");
    run.stop().await;
    let reads = f.reads().len();
    run.open().await;
    run.refreshed().await;
    assert_eq!(
        f.reads()[reads],
        Read::Snapshot,
        "{:?}",
        &f.reads()[reads..]
    );
    assert_eq!(
        run.titles(),
        titles(&[("early", "Early"), ("late", "Late")])
    );
    run.stop().await;
}

/// A single day over the find limit cannot be split: the read is `Rejected` (a retry gives the
/// same answer) after it halved the window down to the day, never a loop.
#[tokio::test]
async fn a_day_over_the_find_limit_is_rejected() {
    let f = GraphFixture::start().await;
    let now = now_ms();
    f.put("a", "A", now + DAY_MS);
    f.fake.state().find_limit = Some(0);
    let window = calendar_window(now).unwrap();
    let graph = f.graph();
    let mut cursor = None;
    let err = loop {
        match CalendarSource::changes(&graph, MAIN, &window, cursor.as_ref()).await {
            Ok(page) if page.more => cursor = Some(page.cursor),
            Ok(page) => panic!("the set ended: {page:?}"),
            Err(err) => break err,
        }
    };
    assert!(matches!(err, Error::Rejected(_)), "{err:?}");
    let reads = f.reads().len();
    assert!(reads <= 30, "{reads} reads");
}
