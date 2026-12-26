//! Contract v8: rows without bodies, bodies on open and in the background, the sync window and
//! older mail, against the scripted fake source with tokio's paused clock.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hyperbox_conformance::engine::*;
use hyperbox_conformance::mail::*;
use hyperbox_conformance::store::*;
use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::{MessageBody, ThreadId, Timestamp};
use hyperbox_core::contract::query::{self, Query};
use hyperbox_core::contract::source::{Change, Changes, SyncCursor};
use hyperbox_sync::{AccountState, DEFAULT_UNDO_WINDOW, Engine, Event};

const DAY: i64 = 24 * 60 * 60;

fn days_ago(days: f64) -> Timestamp {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    now - (days * DAY as f64) as i64
}

fn cursor(c: &str) -> Option<SyncCursor> {
    Some(SyncCursor(c.into()))
}

/// Reads that only these tests need, on the shared [`Setup`].
trait Bodies {
    /// The body of message `n` as the store has it.
    async fn body(&self, n: u32) -> MessageBody;
    async fn thread_of(&self, n: u32) -> ThreadId;
    async fn search(&self, words: &str) -> usize;
    fn older_outcomes(&mut self) -> Vec<Result<bool, Error>>;
}

impl Bodies for Setup {
    async fn body(&self, n: u32) -> MessageBody {
        let (thread, _) = self.find(n).await;
        let remote_id = format!("m{n}");
        self.engine
            .read(move |s| s.thread(thread))
            .await
            .unwrap()
            .into_iter()
            .find(|(m, _)| m.remote_id == remote_id)
            .unwrap()
            .1
    }

    async fn thread_of(&self, n: u32) -> ThreadId {
        self.find(n).await.0
    }

    async fn search(&self, words: &str) -> usize {
        self.threads(query::parse(words).unwrap()).await.len()
    }

    fn older_outcomes(&mut self) -> Vec<Result<bool, Error>> {
        self.events()
            .into_iter()
            .filter_map(|e| match e {
                Event::Older { outcome, .. } => Some(outcome),
                _ => None,
            })
            .collect()
    }
}

fn gmail_fake(window: Option<u32>) -> std::sync::Arc<Fake> {
    let fake = Fake::new(gmail_folders());
    fake.script().window = window;
    fake
}

#[tokio::test(start_paused = true)]
async fn rows_come_first_then_the_background_downloads_bodies_newest_first() {
    let fake = gmail_fake(Some(14));
    fake.script().total = Some(3);
    fake.script().body_delay = Some(Duration::from_secs(10));
    let first_date = days_ago(1.0);
    let page = vec![
        fake.summary(2, days_ago(2.0)),
        fake.summary(1, first_date),
        fake.summary(3, days_ago(12.0)),
    ];
    fake.page(page, "c1", false);
    let mut t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;

    // The rows are there; no body yet, and search over bodies finds nothing.
    assert_eq!(t.threads(Query::unified_inbox()).await.len(), 3);
    assert!(t.body(1).await.missing);
    let (_, meta) = t.find(1).await;
    assert_eq!(meta.snippet, "The gate moved to B1.");
    assert_eq!(meta.date, first_date);
    assert_eq!(t.search("moved").await, 0);
    let progress: Vec<_> = t
        .events()
        .into_iter()
        .filter_map(|e| match e {
            Event::SyncProgress {
                messages, total, ..
            } => Some((messages, total)),
            _ => None,
        })
        .collect();
    assert_eq!(progress, [(3, Some(3))]);

    run_for(59).await;

    assert_eq!(fake.script().body_ids, ["m1", "m2", "m3"], "newest first");
    for n in 1..=3 {
        let body = t.body(n).await;
        assert!(!body.missing);
        assert!(body.text.unwrap().contains(&format!("B{n}")));
    }
    assert_eq!(t.search("moved").await, 3, "the index has the bodies now");
    // The background is done: nothing is asked again.
    run_for(300).await;
    assert_eq!(fake.script().body_ids.len(), 3);
}

#[tokio::test(start_paused = true)]
async fn an_open_thread_gets_its_bodies_while_the_sync_waits() {
    let fake = gmail_fake(Some(14));
    fake.script().sync_delay = Some(Duration::from_secs(5));
    let page = vec![
        fake.summary(1, days_ago(1.0)),
        fake.summary(3, days_ago(3.0)),
    ];
    fake.page(page, "c1", true);
    let page = vec![fake.summary(4, days_ago(4.0))];
    fake.page(page, "c2", false);
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(7).await;
    // The first page is saved; the second one is on its way.
    assert_eq!(t.cursor().await, cursor("c1"));

    let start = tokio::time::Instant::now();
    t.engine.fetch_bodies(t.thread_of(3).await).await.unwrap();

    assert_eq!(
        start.elapsed(),
        Duration::ZERO,
        "it does not wait for the sync"
    );
    assert_eq!(fake.script().body_ids, ["m3"]);
    assert!(!t.body(3).await.missing);
    assert!(t.body(1).await.missing);
    assert_eq!(t.cursor().await, cursor("c1"), "the sync still waits");
    // A Thread without missing bodies asks nothing.
    t.engine.fetch_bodies(t.thread_of(3).await).await.unwrap();
    assert_eq!(fake.script().body_ids.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn the_reader_downloads_only_expanded_messages_in_its_thread() {
    let fake = gmail_fake(Some(14));
    fake.script().sync_delay = Some(Duration::from_secs(5));
    let mut first = fake.summary(1, days_ago(1.0));
    let mut second = fake.summary(2, days_ago(2.0));
    for row in [&mut first, &mut second] {
        if let Change::Summary(summary) = row {
            summary.provider_thread = Some("conversation".into());
        }
    }
    fake.page(
        vec![first, second, fake.summary(3, days_ago(3.0))],
        "c1",
        true,
    );
    fake.page(vec![], "c2", false);
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(7).await;

    let (thread, expanded) = t.find(1).await;
    assert_eq!(t.thread_of(2).await, thread);
    let unrelated = t.message_id(3).await;
    t.engine
        .fetch_expanded_bodies(thread, &[expanded.id, unrelated])
        .await
        .unwrap();
    assert_eq!(fake.script().body_ids, ["m1"]);
    assert!(t.body(2).await.missing);
    assert!(t.body(3).await.missing);
}

#[tokio::test(start_paused = true)]
async fn the_selected_folder_gets_its_bodies_first_after_one_second_idle() {
    let fake = gmail_fake(None);
    let mut travel = fake.summary(2, days_ago(2.0));
    if let Change::Summary(summary) = &mut travel {
        summary.folders = vec!["Label_1".into()];
    }
    fake.page(vec![fake.summary(1, days_ago(1.0)), travel], "c", false);
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    t.engine.select_folder(t.account, Some("Label_1".into()));
    tokio::time::sleep(Duration::from_millis(900)).await;
    assert!(fake.script().body_ids.is_empty());
    run_for(2).await;
    assert_eq!(fake.script().body_ids, ["m2", "m1"]);
}

#[tokio::test(start_paused = true)]
async fn only_the_open_folders_bodies_start_during_a_long_first_sync() {
    let fake = gmail_fake(None);
    fake.script().sync_delay = Some(Duration::from_secs(5));
    let mut travel = fake.summary(2, days_ago(2.0));
    if let Change::Summary(summary) = &mut travel {
        summary.folders = vec!["Label_1".into()];
    }
    fake.page(vec![fake.summary(1, days_ago(1.0)), travel], "c1", true);
    fake.page(vec![], "c2", false);
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    t.engine.select_folder(t.account, Some("Label_1".into()));
    run_for(7).await;
    assert_eq!(t.cursor().await, cursor("c1"));
    assert_eq!(fake.script().body_ids, ["m2"]);
    assert!(t.body(1).await.missing);
}

#[tokio::test(start_paused = true)]
async fn switching_folders_cancels_the_previous_prefetch_during_sync() {
    for waiting_for_connection in [false, true] {
        let fake = gmail_fake(None);
        fake.script().sync_delay = Some(Duration::from_secs(5));
        fake.script().body_delay = Some(Duration::from_millis(1500));
        if waiting_for_connection {
            fake.script().prefetch_busy_until =
                Some(tokio::time::Instant::now() + Duration::from_millis(6500));
        }
        let mut travel = fake.summary(2, days_ago(2.0));
        if let Change::Summary(summary) = &mut travel {
            summary.folders = vec!["Label_1".into()];
        }
        fake.page(vec![fake.summary(1, days_ago(1.0)), travel], "c1", true);
        fake.page(vec![], "c2", false);
        let t = setup(gmail_account(), fake.clone()).await;
        t.start();
        t.engine.select_folder(t.account, Some("Label_1".into()));
        run_for(6).await;
        assert_eq!(t.cursor().await, cursor("c1"));
        if waiting_for_connection {
            assert!(!fake.calls("prefetch").is_empty());
            assert!(fake.script().body_started.is_empty());
        }
        t.engine.select_folder(t.account, Some("INBOX".into()));
        run_for(3).await;
        assert_eq!(fake.script().body_ids, ["m1"]);
        assert!(t.body(2).await.missing);
    }
}

#[tokio::test(start_paused = true)]
async fn selecting_an_offline_folder_does_not_start_body_prefetch() {
    let fake = gmail_fake(None);
    fake.page(vec![fake.summary(1, days_ago(1.0))], "c1", true);
    // Offline for the whole check: a retry after the back-off (2.5 to 5 s) fails again.
    for _ in 0..10 {
        fake.script()
            .pages
            .push_back(Err(Error::Offline("no network".into())));
    }
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    assert!(matches!(
        t.engine.account_state(t.account),
        Some(AccountState::Offline(_))
    ));
    t.engine.select_folder(t.account, Some("INBOX".into()));
    run_for(10).await;
    assert!(matches!(
        t.engine.account_state(t.account),
        Some(AccountState::Offline(_))
    ));
    assert!(fake.calls("prefetch").is_empty());
    assert!(fake.script().body_started.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_body_download_offline_fails_and_works_later() {
    let fake = gmail_fake(Some(14));
    fake.script().body_down = Some(Error::Offline("no network".into()));
    let page = vec![fake.summary(1, days_ago(1.0))];
    fake.page(page, "c1", false);
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    let thread = t.thread_of(1).await;

    let err = t.engine.fetch_bodies(thread).await.unwrap_err();

    assert!(matches!(err, Error::Offline(_)), "{err:?}");
    assert!(
        t.body(1).await.missing,
        "the row stays, still without a body"
    );
    // A failed body download does not mark the Account offline.
    assert_eq!(t.engine.account_state(t.account), Some(AccountState::Idle));

    fake.script().body_down = None;
    t.engine.fetch_bodies(thread).await.unwrap();
    assert!(!t.body(1).await.missing);
}

#[tokio::test(start_paused = true)]
async fn a_message_deleted_on_the_server_before_its_body_is_fetched() {
    let fake = gmail_fake(Some(14));
    let page = vec![fake.summary(1, days_ago(1.0))];
    fake.page(page, "c1", false);
    // Deleted on the server after the list: its body is not there any more.
    fake.script().bodies.remove("m1");
    let mut t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    // The background asked once and left it.
    assert_eq!(fake.script().body_ids, ["m1"]);
    let thread = t.thread_of(1).await;
    // The next sync reports the deletion.
    let deleted = vec![Change::Deleted {
        remote_id: "m1".into(),
    }];
    fake.page(deleted, "c2", false);
    t.events();

    t.engine.fetch_bodies(thread).await.unwrap();
    run_for(1).await;

    // The open Thread woke the sync, which removed the Message.
    assert_eq!(fake.script().sync_cursors.last(), Some(&cursor("c1")));
    assert!(t.threads(Query::default()).await.is_empty());
    assert!(
        t.events()
            .contains(&Event::ThreadsChanged { account: t.account })
    );
    run_for(300).await;
    assert_eq!(fake.script().body_ids, ["m1", "m1"], "never asked again");
}

#[tokio::test(start_paused = true)]
async fn a_refused_body_does_not_stop_the_older_bodies() {
    let fake = gmail_fake(Some(14));
    let page = vec![
        fake.summary(1, days_ago(1.0)),
        fake.summary(2, days_ago(2.0)),
        fake.summary(3, days_ago(3.0)),
    ];
    fake.page(page, "c1", false);
    // The newest body is always refused, for example larger than the size cap.
    fake.script()
        .body_errors
        .insert("m1".into(), Error::Rejected("too large".into()));
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(5).await;

    assert_eq!(fake.script().body_ids, ["m1", "m2", "m3"], "one pass");
    assert!(t.body(1).await.missing);
    assert!(!t.body(2).await.missing);
    assert!(!t.body(3).await.missing);
}

/// A body that always gives a server error stopped the download of all older bodies. A server
/// that is down gives the same error for each body: it gets three requests in a row, no more.
#[tokio::test(start_paused = true)]
async fn a_body_with_a_server_error_does_not_stop_the_older_bodies() {
    let broken = || Error::Server {
        message: "internal error".into(),
        retry_after: None,
    };
    for (failing, asked) in [
        (&["m1"][..], &["m1", "m2", "m3", "m4", "m5"][..]),
        (&["m1", "m2", "m3", "m4", "m5"], &["m1", "m2", "m3"]),
    ] {
        let fake = gmail_fake(Some(14));
        let page = (1..=5)
            .map(|n| fake.summary(n, days_ago(f64::from(n))))
            .collect();
        fake.page(page, "c1", false);
        for id in failing {
            fake.script().body_errors.insert((*id).into(), broken());
        }
        let t = setup(gmail_account(), fake.clone()).await;
        t.start();
        run_for(5).await;
        assert_eq!(fake.script().body_ids, asked);
    }
}

#[tokio::test(start_paused = true)]
async fn an_auth_error_stops_the_background_bodies_at_once() {
    let fake = gmail_fake(Some(14));
    let page = vec![
        fake.summary(1, days_ago(1.0)),
        fake.summary(2, days_ago(2.0)),
        fake.summary(3, days_ago(3.0)),
    ];
    fake.page(page, "c1", false);
    fake.script()
        .body_errors
        .insert("m1".into(), Error::Auth("signed out".into()));
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(5).await;

    assert_eq!(fake.script().body_ids, ["m1"], "no request after the error");
    assert!(t.body(2).await.missing);
}

#[tokio::test(start_paused = true)]
async fn a_first_sync_stopped_mid_page_keeps_its_downloaded_bodies() {
    let dir = tempfile::tempdir().unwrap();
    let fake = gmail_fake(None);
    fake.script().sync_delay = Some(Duration::from_secs(5));
    let page = vec![
        fake.summary(1, days_ago(1.0)),
        fake.summary(2, days_ago(2.0)),
    ];
    fake.page(page, "c1", true);
    fake.page(vec![fake.summary(3, days_ago(3.0))], "c2", false);
    let t = setup_on(gmail_account(), fake.clone(), file_store(&dir)).await;
    t.start();
    run_for(7).await;
    t.engine.fetch_bodies(t.thread_of(1).await).await.unwrap();
    // The app stops while the second page is on its way.
    t.engine.shutdown().await;
    let Setup {
        engine,
        account,
        dir: queue_dir,
        ..
    } = t;
    drop(engine);

    // After the restart the server gives the page again, with message 1 once more.
    let fake = gmail_fake(None);
    let page = vec![
        fake.summary(1, days_ago(1.0)),
        fake.summary(3, days_ago(3.0)),
    ];
    fake.script().by_cursor.push((
        SyncCursor("c1".into()),
        Changes {
            changes: page.clone(),
            cursor: SyncCursor("c3".into()),
            more: false,
        },
    ));
    let engine = Engine::open(
        file_store(&dir),
        queue_dir.path().join("queue.sqlite3"),
        DEFAULT_UNDO_WINDOW,
    )
    .await
    .unwrap();
    let t = Setup {
        events: engine.events(),
        engine,
        account,
        fake: fake.clone(),
        dir: queue_dir,
    };
    fake.script().body_delay = Some(Duration::from_secs(1000));
    t.start();
    run_for(1).await;

    assert_eq!(
        fake.script().sync_cursors,
        [cursor("c1")],
        "it went on from its page"
    );
    let body = t.body(1).await;
    assert!(!body.missing, "the body downloaded before the stop stays");
    assert!(body.text.unwrap().contains("B1"));
    assert!(t.body(2).await.missing);
    assert!(t.body(3).await.missing);
    assert_eq!(
        t.threads(Query::default()).await.len(),
        3,
        "nothing was swept"
    );
}

#[tokio::test(start_paused = true)]
async fn a_windowed_full_sync_removes_only_unseen_mail_inside_its_window() {
    let fake = gmail_fake(Some(14));
    fake.script().body_delay = Some(Duration::from_secs(1000));
    let page = vec![
        fake.summary(1, days_ago(1.0)),
        fake.summary(5, days_ago(3.0)),
        fake.summary(7, days_ago(13.5)),
        fake.summary(9, days_ago(100.0)),
    ];
    fake.page(page, "c1", false);
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    assert_eq!(t.threads(Query::default()).await.len(), 4);

    // The cursor is too old: a new full sync lists only message 1 (5 went away).
    fake.script()
        .pages
        .push_back(Err(Error::CursorExpired("too old".into())));
    let page = vec![fake.summary(1, days_ago(1.0))];
    fake.page(page, "c9", false);
    t.engine.wake(t.account);
    run_for(1).await;

    let account = t.account;
    let left = t.engine.read(move |s| s.remote_ids(account)).await.unwrap();
    assert_eq!(fake.script().sync_cursors, [None, cursor("c1"), None]);
    // 5 was inside the window and not seen: gone. 7 is within a day of the window's edge and 9
    // is older mail: both stay.
    assert_eq!(left, ["m1", "m7", "m9"]);
}

#[tokio::test(start_paused = true)]
async fn older_mail_loads_page_by_page_after_the_first_sync() {
    let fake = gmail_fake(Some(14));
    fake.script().body_delay = Some(Duration::from_secs(1000));
    fake.script().sync_delay = Some(Duration::from_secs(5));
    let page = vec![fake.summary(1, days_ago(1.0))];
    fake.page(page, "c1", false);
    let older = vec![fake.summary(20, days_ago(30.0))];
    fake.script().older_pages.push_back(Ok(Changes {
        changes: older,
        cursor: SyncCursor("o1".into()),
        more: true,
    }));
    fake.script()
        .older_pages
        .push_back(Err(Error::Offline("no network".into())));
    let older = vec![fake.summary(21, days_ago(40.0))];
    fake.script().older_pages.push_back(Ok(Changes {
        changes: older,
        cursor: SyncCursor("o2".into()),
        more: false,
    }));
    let mut t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(2).await;

    // Asked during the first sync: it waits for the sync's end.
    t.engine.load_older(t.account);
    run_for(1).await;
    assert!(fake.calls("older").is_empty());
    run_for(3).await;
    let (sync_done, older) = (fake.calls("sync")[0], fake.calls("older"));
    assert_eq!(older.len(), 1);
    assert!(older[0] >= sync_done);
    assert_eq!(t.older_outcomes(), [Ok(true)]);
    assert!(
        t.body(20).await.missing,
        "an older row comes without its body"
    );

    // Offline: the app hears it, and the next round asks again by itself.
    t.engine.load_older(t.account);
    run_for(1).await;
    assert!(matches!(t.older_outcomes()[..], [Err(Error::Offline(_))]));
    run_for(70).await;
    assert_eq!(t.older_outcomes(), [Ok(false)]);
    t.find(21).await;

    // At the end: no more calls.
    t.engine.load_older(t.account);
    run_for(1).await;
    assert_eq!(t.older_outcomes(), [Ok(false)]);
    assert_eq!(
        fake.script().older_cursors,
        [None, cursor("o1"), cursor("o1")]
    );
}

#[tokio::test(start_paused = true)]
async fn the_background_pauses_between_chunks_of_about_512_kb() {
    let fake = gmail_fake(Some(14));
    let mut page = vec![
        fake.summary(1, days_ago(1.0)),
        fake.summary(2, days_ago(2.0)),
        fake.summary(3, days_ago(3.0)),
        fake.summary(4, days_ago(4.0)),
    ];
    // 300 KB each: two do not fit in one chunk, so each goes alone; the small last one joins.
    for change in &mut page[..3] {
        if let Change::Summary(s) = change {
            s.size = 300 * 1024;
        }
    }
    fake.page(page, "c1", false);
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(5).await;

    let at = fake.calls("body");
    assert_eq!(fake.script().body_ids, ["m1", "m2", "m3", "m4"]);
    let gaps: Vec<Duration> = at.windows(2).map(|w| w[1] - w[0]).collect();
    // m1 | m2 | m3 + m4: a pause after each chunk, none inside one.
    assert!(gaps[0] >= Duration::from_millis(200), "{gaps:?}");
    assert!(gaps[1] >= Duration::from_millis(200), "{gaps:?}");
    assert_eq!(gaps[2], Duration::ZERO, "{gaps:?}");
    assert!(!t.body(4).await.missing);
}

#[tokio::test(start_paused = true)]
async fn older_mail_waits_while_a_first_sync_is_unfinished() {
    let fake = gmail_fake(Some(14));
    let page = vec![fake.summary(1, days_ago(1.0))];
    fake.page(page, "c1", true);
    fake.script()
        .pages
        .push_back(Err(Error::Offline("no network".into())));
    let older = vec![fake.summary(20, days_ago(30.0))];
    fake.script().older_pages.push_back(Ok(Changes {
        changes: older,
        cursor: SyncCursor("o1".into()),
        more: false,
    }));
    let mut t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    assert!(matches!(
        t.engine.account_state(t.account),
        Some(AccountState::Offline(_))
    ));

    // The list is at its end, but the first sync is not done: no older mail yet.
    t.engine.load_older(t.account);
    run_for(1).await;
    assert!(fake.calls("older").is_empty());
    assert!(t.older_outcomes().is_empty());

    // The first sync ends at its next try; then the older page comes.
    let last = vec![fake.summary(2, days_ago(2.0))];
    fake.page(last, "c2", false);
    run_for(600).await;
    assert_eq!(fake.calls("older").len(), 1);
    assert_eq!(t.older_outcomes(), [Ok(false)]);
    t.find(20).await;
}

#[tokio::test(start_paused = true)]
async fn queued_prefetch_releases_the_body_for_a_reader_and_retries_other_messages() {
    let fake = gmail_fake(None);
    let busy_until = tokio::time::Instant::now() + Duration::from_secs(12);
    fake.script().prefetch_busy_until = Some(busy_until);
    fake.page(
        vec![
            fake.summary(1, days_ago(1.0)),
            fake.summary(2, days_ago(2.0)),
        ],
        "c",
        false,
    );
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    assert!(
        !fake.calls("prefetch").is_empty(),
        "the background tried first"
    );
    assert!(
        fake.script().body_started.is_empty(),
        "the transfer is still queued"
    );

    let (thread, expanded) = t.find(1).await;
    let start = tokio::time::Instant::now();
    t.engine
        .fetch_expanded_bodies(thread, &[expanded.id])
        .await
        .unwrap();
    assert_eq!(
        start.elapsed(),
        Duration::ZERO,
        "the reader waited for background capacity"
    );
    assert!(!t.body(1).await.missing);
    assert!(t.body(2).await.missing);

    tokio::time::sleep_until(busy_until + Duration::from_secs(3)).await;
    assert_eq!(fake.script().body_started, ["m1", "m2"]);
    assert!(!t.body(2).await.missing);
    t.engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn readers_share_a_prefetch_or_take_over_when_it_is_canceled() {
    for cancel in [false, true] {
        let fake = gmail_fake(None);
        fake.script().sync_delay = Some(Duration::from_secs(5));
        fake.script().body_delay = Some(Duration::from_secs(2));
        let mut travel = fake.summary(2, days_ago(2.0));
        if let Change::Summary(m) = &mut travel {
            m.folders = vec!["Label_1".into()];
        }
        fake.page(vec![travel], "c1", true);
        fake.page(vec![], "c2", false);
        let t = setup(gmail_account(), fake.clone()).await;
        t.start();
        t.engine.select_folder(t.account, Some("Label_1".into()));
        run_for(6).await;
        assert_eq!(fake.script().body_started, ["m2"]);
        let (thread, m) = t.find(2).await;
        let mut readers = Vec::new();
        for _ in 0..2 {
            let engine = t.engine.clone();
            readers.push(tokio::spawn(async move {
                engine.fetch_expanded_bodies(thread, &[m.id]).await
            }));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(readers.iter().all(|r| !r.is_finished()));
        if cancel {
            t.engine.select_folder(t.account, None);
        }
        for reader in readers {
            reader.await.unwrap().unwrap();
        }
        assert!(!t.body(2).await.missing);
        assert_eq!(fake.script().body_ids, ["m2"], "only one successful fetch");
        assert_eq!(fake.script().body_started.len(), if cancel { 2 } else { 1 });
        t.engine.shutdown().await;
    }
}

#[tokio::test(start_paused = true)]
async fn visible_body_batches_overlap_with_one_shared_limit_and_one_collapsed_preload() {
    let fake = gmail_fake(None);
    fake.script().sync_delay = Some(Duration::from_secs(60));
    fake.script().body_delay = Some(Duration::from_secs(5));
    let page = (1..=7)
        .map(|n| {
            let mut row = fake.summary(n, days_ago(f64::from(n)));
            if let Change::Summary(m) = &mut row {
                m.provider_thread = Some("conversation".into());
            }
            row
        })
        .collect();
    fake.page(page, "c1", true);
    fake.page(Vec::new(), "c2", false);
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(61).await;
    let thread = t.thread_of(1).await;
    let mut ids = vec![];
    for n in 1..=7 {
        ids.push(t.message_id(n).await);
    }

    let warm = tokio::spawn({
        let engine = t.engine.clone();
        let id = ids[0];
        async move { engine.preload_visible_body(thread, id).await }
    });
    run_for(1).await;
    assert_eq!(fake.script().body_started, ["m1"]);
    assert!(!t.engine.preload_visible_body(thread, ids[6]).await.unwrap());

    let mut readers = vec![];
    for batch in [&ids[1..4], &ids[4..6]] {
        let batch = batch.to_vec();
        let engine = t.engine.clone();
        readers.push(tokio::spawn(async move {
            engine.fetch_expanded_bodies(thread, &batch).await
        }));
    }
    run_for(1).await;
    assert!(
        fake.script().body_ids.is_empty(),
        "the slow bodies are still in flight"
    );
    assert_eq!(
        fake.script().body_started.len(),
        4,
        "shared capacity, including preload"
    );
    assert!(warm.await.unwrap().unwrap());
    for reader in readers {
        reader.await.unwrap().unwrap();
    }
    let mut completed = fake.script().body_ids.clone();
    completed.sort();
    assert_eq!(completed, ["m1", "m2", "m3", "m4", "m5", "m6"]);
    t.engine
        .fetch_expanded_bodies(thread, &ids[..6])
        .await
        .unwrap();
    assert_eq!(
        fake.script().body_started.len(),
        6,
        "cached rows are never fetched twice"
    );
    t.engine.shutdown().await;
}

/// A body that stalls ends with a retry state within the reader's budget, never an
/// endless skeleton.
#[tokio::test(start_paused = true)]
async fn a_stalled_body_ends_with_retry_within_the_budget() {
    let fake = gmail_fake(Some(14));
    fake.page(vec![fake.summary(1, days_ago(1.0))], "c1", false);
    // The server stops sending: the background download that started first holds the body.
    fake.script().body_delay = Some(Duration::from_secs(3600));
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    let (thread, id) = (t.thread_of(1).await, t.message_id(1).await);

    let start = tokio::time::Instant::now();
    let err = t
        .engine
        .fetch_expanded_bodies(thread, &[id])
        .await
        .unwrap_err();

    assert!(
        matches!(
            err,
            Error::Server {
                retry_after: None,
                ..
            }
        ),
        "{err:?}"
    );
    assert_eq!(start.elapsed(), hyperbox_sync::READER_BUDGET);
    assert!(t.body(1).await.missing);
}

/// New mail that IDLE brings into the open folder downloads its body at once, while the sync
/// that the push starts holds the background connection: a person who opens it then must not
/// wait for the download.
#[tokio::test(start_paused = true)]
async fn new_mail_gets_its_body_while_the_sync_holds_the_background_connection() {
    let fake = gmail_fake(None);
    let push = std::sync::Arc::new(tokio::sync::Notify::new());
    fake.script().folder_push = [("INBOX".to_owned(), push.clone())].into();
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    let page = |changes| {
        Ok(Changes {
            changes,
            more: false,
            cursor: SyncCursor("head".into()),
        })
    };
    fake.script().folder_pages.push_back(page(vec![]));
    t.engine.select_folder(t.account, Some("INBOX".into()));
    t.engine
        .folder_page(t.account, "INBOX".into(), None)
        .await
        .unwrap();
    run_for(2).await;
    assert!(fake.script().body_ids.is_empty());

    let mut arrival = fake.summary(1, days_ago(0.0));
    if let Change::Summary(summary) = &mut arrival {
        summary.arrived = true;
    }
    fake.script().folder_pages.push_back(page(vec![arrival]));
    fake.script().sync_delay = Some(Duration::from_secs(5));
    fake.script().prefetch_busy_until = Some(tokio::time::Instant::now() + Duration::from_secs(6));
    push.notify_one();
    run_for(1).await;
    assert_eq!(fake.script().body_ids, ["m1"]);
    assert!(!t.body(1).await.missing);
}
