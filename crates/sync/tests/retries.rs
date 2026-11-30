//! Queued jobs that the server fails: each waits on its own, the account's other changes go on,
//! and after `MAX_ATTEMPTS` server errors a job is failed until the person retries or discards
//! it. Offline tries, a server outage and a refused sign-in do not count.

use hyperbox_conformance::engine::*;
use hyperbox_conformance::mail::*;
use hyperbox_conformance::store::*;
use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::FlagChanges;
use hyperbox_core::contract::session::Session;
use hyperbox_core::contract::source::Action;
use hyperbox_sync::{
    AccountState, DEFAULT_POLL, DEFAULT_UNDO_WINDOW, Engine, Event, FailedJob, MAX_ATTEMPTS,
};

fn bug() -> Error {
    Error::Server {
        message: "[SERVERBUG] internal error".into(),
        retry_after: None,
    }
}

/// Synced with messages 1 and 2 in the Inbox. Applies to message 1 fail with `bug()`.
async fn synced_with_a_bad_message() -> Setup {
    let fake = Fake::new(gmail_folders());
    fake.page(vec![inbox(1), inbox(2)], "c1", false);
    fake.script().apply_errors.insert("m1".into(), bug());
    let t = setup(gmail_account(), fake).await;
    t.start();
    run_for(1).await;
    t
}

fn archive(remote_id: &str) -> Action {
    Action::Move {
        remote_id: remote_id.into(),
        add: Vec::new(),
        remove: vec!["INBOX".into()],
    }
}

fn star(remote_id: &str) -> Action {
    Action::SetFlags {
        remote_id: remote_id.into(),
        changes: FlagChanges {
            starred: Some(true),
            ..FlagChanges::default()
        },
    }
}

async fn archive_message(t: &Setup, n: u32) {
    let (thread, _) = t.find(n).await;
    t.engine.archive(thread).await.unwrap();
}

/// Longer than every wait before the last try (40 minutes at most, `jobs::wait_after`).
const ALL_TRIES: u64 = 2 * 60 * 60;

#[tokio::test(start_paused = true)]
async fn one_message_that_the_server_always_fails_does_not_block_the_account() {
    let mut t = synced_with_a_bad_message().await;
    archive_message(&t, 1).await;
    archive_message(&t, 2).await;
    run_for(1).await;
    assert_eq!(
        t.fake.script().applied,
        vec![archive("m2")],
        "in the same round, with no wait"
    );
    run_for(3 * DEFAULT_POLL.as_secs()).await;
    let mut events = t.events();
    assert!(!action_failed(&events));
    assert!(t.engine.failed_actions(t.account).await.unwrap().is_empty());

    run_for(ALL_TRIES).await;
    events.extend(t.events());
    assert!(
        !events.iter().any(|e| matches!(
            e,
            Event::Account {
                state: AccountState::Offline(_),
                ..
            }
        )),
        "the sync works, so the account is never offline: {events:?}"
    );
    assert_eq!(t.fake.calls("apply").len(), MAX_ATTEMPTS as usize + 1);
    let failed = t.engine.failed_actions(t.account).await.unwrap();
    assert_eq!(
        failed,
        vec![FailedJob {
            id: failed[0].id,
            account: t.account,
            action: Some(archive("m1")),
            error: bug(),
        }]
    );
    assert!(events.contains(&Event::ActionFailed {
        account: t.account,
        error: bug(),
    }));
    assert_eq!(t.engine.account_state(t.account), Some(AccountState::Idle));
    assert!(
        t.find(1).await.1.folders.is_empty(),
        "the archive stays shown"
    );
    run_for(ALL_TRIES).await;
    assert_eq!(
        t.fake.calls("apply").len(),
        MAX_ATTEMPTS as usize + 1,
        "a failed job is not tried by itself"
    );

    t.engine.discard_failed_action(failed[0].id).await.unwrap();
    assert_eq!(t.find(1).await.1.folders, [t.folder_id("INBOX").await]);
    assert!(t.engine.failed_actions(t.account).await.unwrap().is_empty());
    run_for(ALL_TRIES).await;
    assert_eq!(t.fake.calls("apply").len(), MAX_ATTEMPTS as usize + 1);
}

/// The star goes before the archive (`jobs.rs`). While the star fails, the archive of the same
/// message waits; a retry sends both, in order. Both are queued offline: a new action on the
/// message would start the star's count again.
#[tokio::test(start_paused = true)]
async fn the_later_changes_of_a_message_wait_behind_its_failing_change() {
    let t = synced_with_a_bad_message().await;
    t.fake.script().down = Some(Error::Offline("no network".into()));
    let message = t.message_id(1).await;
    t.engine
        .set_flags(
            message,
            FlagChanges {
                starred: Some(true),
                ..FlagChanges::default()
            },
        )
        .await
        .unwrap();
    archive_message(&t, 1).await;
    run_for(1).await;
    let offline_tries = t.fake.calls("apply").len();
    t.fake.script().down = None;
    run_for(ALL_TRIES).await;
    assert_eq!(
        t.fake.calls("apply").len() - offline_tries,
        MAX_ATTEMPTS as usize,
        "only the star was tried"
    );
    assert!(t.fake.script().applied.is_empty());
    let failed = t.engine.failed_actions(t.account).await.unwrap();
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].action, Some(star("m1")));

    t.fake.script().apply_errors.clear();
    t.engine.retry_failed_action(failed[0].id).await.unwrap();
    run_for(1).await;
    assert_eq!(t.fake.script().applied, vec![star("m1"), archive("m1")]);
    assert!(t.engine.failed_actions(t.account).await.unwrap().is_empty());
}

/// The first try after the network is back comes before the round's sync shows that the server
/// works, so it does not count either. The sync of that round works, so the account does not
/// stay offline because of the job.
#[tokio::test(start_paused = true)]
async fn offline_tries_do_not_count() {
    let mut t = synced_with_a_bad_message().await;
    t.fake.script().down = Some(Error::Offline("no network".into()));
    archive_message(&t, 1).await;
    run_for(3 * 60 * 60).await;
    let offline_tries = t.fake.calls("apply").len();
    assert!(offline_tries > MAX_ATTEMPTS as usize, "{offline_tries}");
    assert!(t.engine.failed_actions(t.account).await.unwrap().is_empty());
    assert!(!action_failed(&t.events()));

    t.events();
    t.fake.script().down = None;
    let sync_calls = t.fake.calls("sync").len();
    while t.fake.calls("sync").len() == sync_calls {
        run_for(1).await;
    }
    run_for(1).await;
    assert_eq!(t.engine.account_state(t.account), Some(AccountState::Idle));
    run_for(ALL_TRIES).await;
    assert_eq!(
        t.fake.calls("apply").len() - offline_tries,
        MAX_ATTEMPTS as usize + 1
    );
    assert_eq!(t.engine.failed_actions(t.account).await.unwrap().len(), 1);
}

/// The whole server fails (the sync too) for three hours: that is the server's error, not the
/// job's. The job goes when the server works again. Two outages: every request fails, or the
/// sign-in works and the sync pages fail.
#[tokio::test(start_paused = true)]
async fn a_server_outage_does_not_use_up_the_tries() {
    for pages_only in [false, true] {
        let fake = Fake::new(gmail_folders());
        fake.page(vec![inbox(1)], "c1", false);
        let mut t = setup(gmail_account(), fake).await;
        t.start();
        run_for(1).await;
        {
            let mut s = t.fake.script();
            if pages_only {
                s.pages = (0..10_000).map(|_| Err(bug())).collect();
                s.apply_errors.insert("m1".into(), bug());
            } else {
                s.down = Some(bug());
            }
        }
        archive_message(&t, 1).await;
        run_for(3 * 60 * 60).await;
        assert!(t.fake.calls("apply").len() > MAX_ATTEMPTS as usize);
        assert!(matches!(
            t.engine.account_state(t.account),
            Some(AccountState::Offline(_))
        ));

        {
            let mut s = t.fake.script();
            s.down = None;
            s.pages.clear();
            s.apply_errors.clear();
        }
        run_for(10 * 60).await;
        assert_eq!(t.fake.script().applied, vec![archive("m1")], "{pages_only}");
        assert!(!action_failed(&t.events()), "{pages_only}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_refused_sign_in_stops_the_batch_at_once_and_does_not_count() {
    let t = synced_with_a_bad_message().await;
    t.fake.script().apply_errors.clear();
    t.fake
        .script()
        .apply_answers
        .push_back(Err(Error::Auth("expired".into())));
    archive_message(&t, 1).await;
    archive_message(&t, 2).await;
    run_for(60 * 60).await;
    assert_eq!(t.fake.calls("apply").len(), 1, "nothing after the refusal");
    assert_eq!(
        t.engine.account_state(t.account),
        Some(AccountState::SignInNeeded)
    );

    t.engine.wake(t.account);
    run_for(1).await;
    assert_eq!(t.fake.script().applied, vec![archive("m1"), archive("m2")]);
    assert!(t.engine.failed_actions(t.account).await.unwrap().is_empty());
}

/// Hyperbox stops between two tries: the next start goes on with the count, not from 0.
#[tokio::test(start_paused = true)]
async fn a_restart_while_a_job_waits_keeps_its_count() {
    let fake = Fake::new(gmail_folders());
    fake.page(vec![inbox(1)], "c1", false);
    fake.script().apply_errors.insert("m1".into(), bug());
    let dir = tempfile::tempdir().unwrap();
    let queue = dir.path().join("queue.sqlite3");
    let open = || async {
        Engine::open(file_store(&dir), &queue, DEFAULT_UNDO_WINDOW)
            .await
            .unwrap()
    };
    {
        let engine = open().await;
        let account = engine.add_account(gmail_account()).await.unwrap();
        engine
            .start(account, Session::single(fake.clone()), DEFAULT_POLL)
            .unwrap();
        run_for(1).await;
        let thread = engine
            .read(|s| {
                s.threads(
                    &Default::default(),
                    hyperbox_core::contract::store::Page {
                        before: None,
                        limit: 10,
                    },
                )
            })
            .await
            .unwrap()[0]
            .id;
        engine.archive(thread).await.unwrap();
        // Three tries: after 0 s, about 5 s and about 10 s more.
        while fake.calls("apply").len() < 3 {
            run_for(1).await;
        }
    }
    assert_eq!(fake.calls("apply").len(), 3);
    let engine = open().await;
    let account = engine.read(|s| s.accounts()).await.unwrap().remove(0).id;
    let mut events = engine.events();
    engine
        .start(account, Session::single(fake.clone()), DEFAULT_POLL)
        .unwrap();
    run_for(ALL_TRIES).await;
    assert_eq!(fake.calls("apply").len(), MAX_ATTEMPTS as usize);
    assert_eq!(engine.failed_actions(account).await.unwrap().len(), 1);
    let mut failed = false;
    while let Ok(event) = events.try_recv() {
        failed |= matches!(event, Event::ActionFailed { .. });
    }
    assert!(failed);
}
