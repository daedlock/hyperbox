//! The engine's calendar saving rules beyond the suite (docs/adr/0016 D5), on the Google
//! adapter and its fake (a page set that loops, a calendar that keeps failing, the window in
//! whole months) and on a scripted source (a later page wins).
use hyperbox_conformance::calendar_suite::{CalendarFixture, Read, Run};
use hyperbox_conformance::google_calendar::{FakeGoogle, HOME, TEAM};
use hyperbox_core::contract::calendar::*;
use hyperbox_core::contract::{BoxFuture, Error, Result};
use hyperbox_sync::AccountState;
use std::time::Duration;

const DAY_MS: i64 = 86_400_000;

fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

/// A calendar whose page set repeats its next page is `Server`: it keeps its rows and its
/// cursor, the other calendars of the account still save, the account shows the fault (not
/// synced), and the next refresh reads it again from its cursor.
#[tokio::test]
async fn a_repeated_page_keeps_the_calendar_and_the_others_go_on() {
    let google = FakeGoogle::start().await;
    let now = now_ms();
    google.put_in(HOME, "home-1", "Home 1", now + DAY_MS);
    google.put_in(TEAM, "team-1", "Team 1", now + DAY_MS);
    let mut run = Run::start(&google).await;
    run.refreshed().await;
    let before = run.cursors();

    google.put_in(HOME, "home-2", "Home 2", now + DAY_MS);
    google.put_in(TEAM, "team-2", "Team 2", now + DAY_MS);
    google.state().loop_pages = Some(HOME.into());
    let reads = google.reads().len();
    let state = run.refresh_to_end().await;
    assert!(
        matches!(state, AccountState::Offline(Error::Server { .. })),
        "{state:?}"
    );
    // The second page gives the first page's next page again.
    assert_eq!(&google.reads()[reads..], [Read::Delta, Read::Next]);
    let titles = run.titles();
    assert!(titles.contains_key("home-1") && !titles.contains_key("home-2"));
    assert!(titles.contains_key("team-2"));
    let after = run.cursors();
    assert_eq!(after[HOME], before[HOME]);
    assert_ne!(after[TEAM], before[TEAM]);

    google.state().loop_pages = None;
    let reads = google.reads().len();
    run.refresh().await;
    assert_eq!(&google.reads()[reads..], [Read::Delta]);
    assert!(run.titles().contains_key("home-2"));
    assert_ne!(run.cursors()[HOME], before[HOME]);
    run.stop().await;
}

/// The window is whole months: Google reads a delta on a new day and a window snapshot only in
/// a new month.
#[tokio::test]
async fn a_new_day_reads_a_delta_and_a_new_month_a_window_snapshot() {
    let google = FakeGoogle::start().await;
    let now = now_ms();
    google.put_in(HOME, "soon", "Soon", now + DAY_MS);
    let mut run = Run::start(&google).await;
    run.refreshed().await;
    let next_month = {
        use jiff::{ToSpan, tz::TimeZone};
        let first = jiff::Timestamp::from_millisecond(now)
            .unwrap()
            .to_zoned(TimeZone::UTC)
            .date()
            .first_of_month()
            .checked_add(1.month())
            .unwrap();
        TimeZone::UTC
            .to_timestamp(first.at(0, 0, 0, 0))
            .unwrap()
            .as_millisecond()
    };
    // Halfway to the next month: still this month.
    let half = Duration::from_millis(((next_month - now) / 2) as u64);
    run.engine().advance_clock(half);
    let reads = google.reads().len();
    run.refresh().await;
    assert_eq!(&google.reads()[reads..], [Read::Delta]);

    run.engine()
        .advance_clock(half + Duration::from_millis(DAY_MS as u64));
    let reads = google.reads().len();
    run.refresh().await;
    assert_eq!(&google.reads()[reads..], [Read::Snapshot]);
    assert!(run.titles().contains_key("soon"));
    run.stop().await;
}

/// A calendar that keeps failing (a 503 on every read) fails only itself: it keeps its rows
/// and cursor, the calendars staged before it and after it still save, and the account shows
/// the fault (not synced).
#[tokio::test]
async fn a_calendar_that_keeps_failing_does_not_hold_back_the_others() {
    let google = FakeGoogle::start().await;
    let now = now_ms();
    google.put_in(HOME, "home-1", "Home 1", now + DAY_MS);
    google.put_in(TEAM, "team-1", "Team 1", now + DAY_MS);
    let mut run = Run::start(&google).await;
    run.refreshed().await;
    let before = run.cursors();

    google.put_in(HOME, "home-2", "Home 2", now + DAY_MS);
    google.put_in(TEAM, "team-2", "Team 2", now + DAY_MS);
    google.state().failing = Some(TEAM.into());
    for _ in 0..2 {
        let state = run.refresh_to_end().await;
        assert!(
            matches!(state, AccountState::Offline(Error::Server { .. })),
            "{state:?}"
        );
        let titles = run.titles();
        assert!(titles.contains_key("home-2"));
        assert!(titles.contains_key("team-1") && !titles.contains_key("team-2"));
        assert_eq!(run.cursors()[TEAM], before[TEAM]);
    }
    assert_ne!(run.cursors()[HOME], before[HOME]);

    google.state().failing = None;
    run.refresh().await;
    assert!(run.titles().contains_key("team-2"));
    run.stop().await;
}

/// One delta page set: page 1 cancels an event, page 2 has it live again. The later page wins.
#[tokio::test]
async fn in_one_page_set_a_later_page_wins() {
    let source = Scripted::default();
    let mut run = Run::start(&source).await;
    run.refreshed().await;
    assert_eq!(run.titles()["e"], "E");
    run.refresh().await;
    assert_eq!(run.titles().get("e").map(String::as_str), Some("E again"));
    run.stop().await;
}

/// A source with one calendar and one event "e": a snapshot, then a delta of two pages that
/// cancels "e" on page 1 and brings it back on page 2.
#[derive(Default)]
struct Scripted;

impl CalendarFixture for Scripted {
    fn account(&self) -> hyperbox_core::contract::model::Account {
        hyperbox_conformance::engine::gmail_account()
    }
    fn source(&self) -> std::sync::Arc<dyn CalendarSource> {
        std::sync::Arc::new(Scripted)
    }
    fn calendar(&self) -> String {
        "home".into()
    }
    fn windowed(&self) -> bool {
        true
    }
    fn put(&self, _: &str, _: &str, _: i64) {}
    fn delete(&self, _: &str) {}
    fn page_size(&self, _: usize) {}
    fn fail_after(&self, _: usize, _: usize) {}
    fn cut_after(&self, _: usize) -> std::sync::Arc<tokio::sync::Notify> {
        unreachable!()
    }
    fn expire_cursors(&self) {}
    fn reads(&self) -> Vec<Read> {
        vec![]
    }
}

impl CalendarSource for Scripted {
    fn capabilities(&self) -> CalendarCapabilities {
        CalendarCapabilities {
            scheduling: Scheduling::None,
            conferences: vec![],
            poll: Duration::from_secs(120),
            writes: true,
        }
    }

    fn calendars(&self) -> BoxFuture<'_, Result<Vec<CalendarInfo>>> {
        Box::pin(async {
            Ok(vec![CalendarInfo {
                remote_id: "home".into(),
                name: "Home".into(),
                primary: true,
                writable: true,
                ..Default::default()
            }])
        })
    }

    fn changes<'a>(
        &'a self,
        _: &'a str,
        _: &'a CalendarRange,
        cursor: Option<&'a CalendarCursor>,
    ) -> BoxFuture<'a, Result<CalendarPage>> {
        let key = ItemKey {
            uid: "e".into(),
            recurrence_id: None,
        };
        let live = |title: &str| CalendarItem {
            key: key.clone(),
            kind: ItemKind::Single,
            instance: Some("e".into()),
            event: Event {
                title: title.into(),
                when: When::Timed {
                    start: now_ms() + DAY_MS,
                    end: now_ms() + DAY_MS + 3_600_000,
                    timezone: "UTC".into(),
                },
                details: Default::default(),
            },
        };
        let object = ObjectInfo {
            uid: "e".into(),
            revision: None,
            handle: "e".into(),
            raw: None,
        };
        let page = |items: Vec<CalendarItem>, removed, cursor: &str, more, coverage| CalendarPage {
            objects: if items.is_empty() {
                vec![]
            } else {
                vec![object.clone()]
            },
            items,
            removed,
            cursor: CalendarCursor(cursor.into()),
            more,
            coverage,
            skipped: 0,
        };
        let answer = match cursor.map(|c| c.0.as_str()) {
            None => page(vec![live("E")], vec![], "base", false, Coverage::Window),
            Some("base") => page(vec![], vec![key.clone()], "page-2", true, Coverage::Delta),
            Some("page-2") => page(vec![live("E again")], vec![], "end", false, Coverage::Delta),
            Some(_) => page(vec![], vec![], "end", false, Coverage::Delta),
        };
        Box::pin(async move { Ok(answer) })
    }
}
