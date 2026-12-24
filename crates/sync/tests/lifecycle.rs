//! Removing an Account and shutting the engine down.

use std::time::Duration;

use hyperbox_conformance::engine::*;
use hyperbox_conformance::mail::*;
use hyperbox_conformance::store::*;
use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::{Address, Draft};
use hyperbox_core::contract::query::Query;
use hyperbox_core::contract::session::Session;
use hyperbox_sync::{AccountState, DEFAULT_POLL, DEFAULT_UNDO_WINDOW, Engine, Event, OutboxState};

fn draft(subject: &str) -> Draft {
    Draft {
        to: vec![Address {
            name: None,
            email: "lina@example.com".into(),
        }],
        subject: subject.into(),
        text: "Hello.".into(),
        ..Draft::default()
    }
}

fn message_id(raw: &[u8]) -> String {
    String::from_utf8_lossy(raw)
        .lines()
        .find(|l| l.starts_with("Message-ID:"))
        .unwrap()
        .to_string()
}

#[tokio::test(start_paused = true)]
async fn remove_account_stops_its_loop_and_returns_its_unsent_work() {
    // Two Accounts on one engine; the first one goes offline with work queued.
    let first = Fake::new(gmail_folders());
    first.page(vec![inbox(1), inbox(2)], "c1", false);
    let mut t = setup(gmail_account(), first.clone()).await;
    t.start();
    let second = Fake::new(gmail_folders());
    second.page(vec![inbox(7)], "c1", false);
    let other = t.engine.add_account(gmail_account()).await.unwrap();
    t.engine
        .start(other, Session::single(second.clone()), DEFAULT_POLL)
        .unwrap();
    run_for(1).await;
    first.script().down = Some(Error::Offline("down".into()));
    let (thread, _) = t.find(1).await;
    t.engine.archive(thread).await.unwrap();
    let outbox_id = t
        .engine
        .send(t.account, draft("Not yet"), None, None)
        .await
        .unwrap();
    run_for(30).await;
    t.events();

    let removed = t.engine.remove_account(t.account).await.unwrap();
    assert_eq!(removed.actions, 1);
    assert_eq!(removed.drafts.len(), 1);
    assert_eq!(removed.drafts[0].subject, "Not yet");

    let accounts = t.engine.read(|s| s.accounts()).await.unwrap();
    assert_eq!(
        accounts.iter().map(|a| a.id).collect::<Vec<_>>(),
        vec![other]
    );
    assert_eq!(
        t.threads(Query::default()).await.len(),
        1,
        "only the other Account's mail"
    );
    assert!(t.engine.outbox().await.unwrap().is_empty());
    let events = t.events();
    assert!(events.contains(&Event::Outbox {
        id: outbox_id,
        account: t.account,
        state: OutboxState::Undone
    }));
    assert!(events.contains(&Event::ThreadsChanged { account: t.account }));

    // The removed Account's loop is gone; the other one still works.
    let calls = first.script().calls.len();
    first.script().down = None;
    t.engine.wake(t.account);
    run_for(10 * DEFAULT_POLL.as_secs()).await;
    assert_eq!(first.script().calls.len(), calls);
    let removed_account = t.account;
    assert!(
        !t.events().iter().any(|e| matches!(
            e,
            Event::Account { account, .. } if *account == removed_account
        )),
        "no loop runs for the removed Account"
    );
    assert!(first.script().sent.is_empty());
    assert!(second.calls("sync").len() >= 10);
    assert!(matches!(
        t.engine.remove_account(t.account).await,
        Err(Error::NotFound(_))
    ));
}

#[tokio::test(start_paused = true)]
async fn shutdown_stops_every_loop_and_refuses_new_work() {
    let fake = Fake::new(gmail_folders());
    fake.page(vec![inbox(1)], "c1", false);
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    t.engine.shutdown().await;
    let calls = fake.script().calls.len();
    run_for(3600).await;
    assert_eq!(fake.script().calls.len(), calls);
    assert!(matches!(t.engine.outbox().await, Err(Error::Invalid(_))));
    assert!(matches!(
        t.engine.send(t.account, draft("Late"), None, None).await,
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        t.engine
            .start(t.account, Session::single(fake.clone()), DEFAULT_POLL),
        Err(Error::Invalid(_))
    ));
}

#[tokio::test(start_paused = true)]
async fn a_send_in_progress_at_shutdown_needs_review_and_is_sent_once_after_a_retry() {
    let dir = tempfile::tempdir().unwrap();
    let queue = dir.path().join("queue.sqlite3");
    let first = Fake::new(gmail_folders());
    first.script().send_delay = Some(Duration::from_secs(30));
    let account = {
        let engine = Engine::open(file_store(&dir), &queue, DEFAULT_UNDO_WINDOW)
            .await
            .unwrap();
        let account = engine.add_account(gmail_account()).await.unwrap();
        engine
            .start(account, Session::single(first.clone()), DEFAULT_POLL)
            .unwrap();
        engine
            .send(account, draft("Ticket"), None, None)
            .await
            .unwrap();
        run_for(11).await;
        // The server has the bytes; its answer has not come yet.
        assert_eq!(first.script().sent.len(), 1);
        assert_eq!(
            engine.outbox().await.unwrap()[0].state,
            OutboxState::Sending
        );
        engine.shutdown().await;
        account
    };

    let second = Fake::new(gmail_folders());
    let engine = Engine::open(file_store(&dir), &queue, DEFAULT_UNDO_WINDOW)
        .await
        .unwrap();
    // The delivery may have happened: the user checks Sent before a retry.
    let item = engine.outbox().await.unwrap().remove(0);
    assert_eq!(
        item.state,
        OutboxState::Failed(Error::SendUnconfirmed.to_string())
    );
    engine
        .start(account, Session::single(second.clone()), DEFAULT_POLL)
        .unwrap();
    run_for(12).await;
    assert!(second.script().sent.is_empty(), "no automatic send");

    engine.send_now(item.id).await.unwrap();
    run_for(1).await;
    // One send, with the same Message-ID, so readers can see the copy.
    assert_eq!(second.script().sent.len(), 1);
    assert_eq!(
        message_id(&second.script().sent[0].0),
        message_id(&first.script().sent[0].0)
    );
    assert!(engine.outbox().await.unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn shutdown_during_a_sync_saves_no_part_of_the_page() {
    let dir = tempfile::tempdir().unwrap();
    let queue = dir.path().join("queue.sqlite3");
    let fake = Fake::new(gmail_folders());
    fake.script().sync_delay = Some(Duration::from_secs(5));
    fake.page(vec![inbox(1), inbox(2)], "c1", false);
    let account = {
        let engine = Engine::open(file_store(&dir), &queue, DEFAULT_UNDO_WINDOW)
            .await
            .unwrap();
        let account = engine.add_account(gmail_account()).await.unwrap();
        engine
            .start(account, Session::single(fake.clone()), DEFAULT_POLL)
            .unwrap();
        run_for(2).await;
        engine.shutdown().await;
        account
    };
    let engine = Engine::open(file_store(&dir), &queue, DEFAULT_UNDO_WINDOW)
        .await
        .unwrap();
    assert_eq!(engine.read(move |s| s.cursor(account)).await.unwrap(), None);
    let threads = engine
        .read(|s| {
            s.threads(
                &Query::default(),
                hyperbox_core::contract::store::Page {
                    before: None,
                    limit: 10,
                },
            )
        })
        .await
        .unwrap();
    assert!(threads.is_empty());
    // The next start syncs from the beginning (the stopped call was never answered).
    engine
        .start(account, Session::single(fake.clone()), DEFAULT_POLL)
        .unwrap();
    run_for(10).await;
    assert_eq!(fake.script().sync_cursors, vec![None]);
    assert_eq!(
        engine.read(move |s| s.cursor(account)).await.unwrap(),
        Some(hyperbox_core::contract::source::SyncCursor("c1".into()))
    );
}

#[tokio::test(start_paused = true)]
async fn the_engine_keeps_the_last_state_of_each_account() {
    let fake = Fake::new(gmail_folders());
    let t = setup(gmail_account(), fake.clone()).await;
    assert_eq!(t.engine.account_state(t.account), None);
    t.start();
    run_for(1).await;
    assert_eq!(t.engine.account_state(t.account), Some(AccountState::Idle));
    fake.script().down = Some(Error::Offline("down".into()));
    t.engine.wake(t.account);
    run_for(1).await;
    let offline = AccountState::Offline(Error::Offline("down".into()));
    assert_eq!(t.engine.states().get(&t.account), Some(&offline));
    t.engine.remove_account(t.account).await.unwrap();
    assert!(t.engine.states().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_first_sync_cut_by_a_restart_goes_on_as_a_first_sync() {
    let dir = tempfile::tempdir().unwrap();
    let queue = dir.path().join("queue.sqlite3");
    let fake = Fake::new(gmail_folders());
    fake.script().sync_delay = Some(Duration::from_secs(5));
    fake.page(vec![inbox(1)], "c1", true);
    fake.page(vec![inbox(2), inbox(3)], "c2", false);
    let account = {
        let engine = Engine::open(file_store(&dir), &queue, DEFAULT_UNDO_WINDOW)
            .await
            .unwrap();
        let account = engine.add_account(gmail_account()).await.unwrap();
        engine
            .start(account, Session::single(fake.clone()), DEFAULT_POLL)
            .unwrap();
        run_for(7).await;
        engine.shutdown().await;
        account
    };
    let engine = Engine::open(file_store(&dir), &queue, DEFAULT_UNDO_WINDOW)
        .await
        .unwrap();
    let mut events = engine.events();
    engine
        .start(account, Session::single(fake.clone()), DEFAULT_POLL)
        .unwrap();
    run_for(10).await;
    let mut progress = Vec::new();
    while let Ok(e) = events.try_recv() {
        if let Event::SyncProgress { messages, .. } = e {
            progress.push(messages);
        }
    }
    assert_eq!(progress, vec![3], "counted on from the first run");
}

#[tokio::test(start_paused = true)]
async fn a_loop_that_stopped_can_start_again() {
    let fake = Fake::new(gmail_folders());
    fake.script().panic_on_folders = true;
    fake.page(vec![inbox(1)], "c1", false);
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    fake.script().panic_on_folders = false;
    t.engine
        .start(t.account, Session::single(fake.clone()), DEFAULT_POLL)
        .unwrap();
    run_for(1).await;
    assert_eq!(t.threads(Query::default()).await.len(), 1);
    assert!(matches!(
        t.engine
            .start(t.account, Session::single(fake.clone()), DEFAULT_POLL),
        Err(Error::Invalid(_))
    ));
}

#[tokio::test(start_paused = true)]
async fn an_account_that_was_stopped_keeps_its_mail_and_starts_again() {
    let fake = Fake::new(gmail_folders());
    fake.page(vec![inbox(1)], "c1", false);
    let t = setup(gmail_account(), fake.clone()).await;
    assert!(!t.engine.stop(t.account).await, "no loop ran");
    t.start();
    run_for(1).await;
    assert!(t.engine.stop(t.account).await);
    fake.script().down = Some(Error::Auth("the password is another one".into()));
    run_for(600).await;
    assert_eq!(t.engine.account_state(t.account), None, "nothing asks");
    assert_eq!(t.threads(Query::default()).await.len(), 1);
    t.start();
    run_for(1).await;
    assert_eq!(
        t.engine.account_state(t.account),
        Some(AccountState::SignInNeeded)
    );
}

#[tokio::test(start_paused = true)]
async fn a_full_sync_cut_by_a_restart_never_sweeps_from_the_old_cursor() {
    let dir = tempfile::tempdir().unwrap();
    let queue = dir.path().join("queue.sqlite3");
    let fake = Fake::new(gmail_folders());
    fake.page(vec![inbox(1), inbox(2), inbox(3)], "c1", false);
    let account = {
        let engine = Engine::open(file_store(&dir), &queue, DEFAULT_UNDO_WINDOW)
            .await
            .unwrap();
        let account = engine.add_account(gmail_account()).await.unwrap();
        engine
            .start(account, Session::single(fake.clone()), DEFAULT_POLL)
            .unwrap();
        run_for(1).await;
        // The cursor expires; Hyperbox stops before the first full page comes.
        {
            let mut s = fake.script();
            s.pages
                .push_back(Err(Error::CursorExpired("too old".into())));
            s.sync_delay = Some(Duration::from_secs(5));
        }
        engine.wake(account);
        run_for(7).await;
        engine.shutdown().await;
        account
    };
    // After the restart the old cursor works again and shows only a new Message.
    fake.seed(&[inbox(4)]);
    {
        let mut s = fake.script();
        s.sync_delay = None;
        s.by_cursor.push((
            hyperbox_core::contract::source::SyncCursor("c1".into()),
            hyperbox_core::contract::source::Changes {
                changes: vec![inbox(4)],
                cursor: hyperbox_core::contract::source::SyncCursor("c2".into()),
                more: false,
            },
        ));
    }
    fake.full_page("f1");
    let engine = Engine::open(file_store(&dir), &queue, DEFAULT_UNDO_WINDOW)
        .await
        .unwrap();
    engine
        .start(account, Session::single(fake.clone()), DEFAULT_POLL)
        .unwrap();
    run_for(1).await;
    let mut ids = engine.read(move |s| s.remote_ids(account)).await.unwrap();
    ids.sort();
    assert_eq!(ids, ["m1", "m2", "m3", "m4"], "no mail lost");
}

#[tokio::test(start_paused = true)]
async fn update_account_saves_the_look_and_reloads_the_lists() {
    let fake = Fake::new(gmail_folders());
    fake.page(vec![inbox(1)], "c1", false);
    let mut t = setup(gmail_account(), fake).await;
    t.start();
    run_for(1).await;
    t.events();
    let mut changed = t.engine.read(|s| s.accounts()).await.unwrap().remove(0);
    changed.name = "Work".into();
    changed.tone = 6;

    t.engine.update_account(changed.clone()).await.unwrap();

    assert_eq!(
        t.engine.read(|s| s.accounts()).await.unwrap(),
        vec![changed]
    );
    assert!(
        t.events()
            .contains(&Event::ThreadsChanged { account: t.account })
    );
}
