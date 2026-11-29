//! The reviewer's experiments from the round 4 re-review, as regression tests.
//!
//! exp1, exp4 and exp5 are as the reviewer wrote them. exp2 and exp3 queue the star while the
//! move is on its way (`apply_delay`): since round 5 the engine syncs at once after a move
//! without COPYUID, so a star made after the move finished finds the moved copy (or nothing)
//! and is never held. The hold is only for actions queued during the move.

use std::sync::Arc;
use std::time::Duration;

use hyperbox_conformance::engine::*;
use hyperbox_conformance::mail::*;
use hyperbox_conformance::store::*;
use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::{AccountId, FlagChanges, Flags};
use hyperbox_core::contract::session::Session;
use hyperbox_core::contract::source::{Change, Changes, RemoteMessage, SyncCursor};
use hyperbox_sync::{DEFAULT_POLL, DEFAULT_UNDO_WINDOW, Engine, Event};

fn star() -> FlagChanges {
    FlagChanges {
        starred: Some(true),
        ..FlagChanges::default()
    }
}
fn seen() -> FlagChanges {
    FlagChanges {
        seen: Some(true),
        ..FlagChanges::default()
    }
}
fn failed(events: &[Event]) -> bool {
    events
        .iter()
        .any(|e| matches!(e, Event::ActionFailed { .. }))
}

/// 1. A hold made in the middle of a run can reuse a rowid <= `before` and is settled in
/// the same run, before the sync could see the rename.
#[tokio::test(start_paused = true)]
async fn exp1_hold_made_mid_run_is_settled_in_the_same_run() {
    let fake = Fake::new(imap_folders());
    fake.script().ids = Ids::Unknown;
    fake.page(vec![inbox(1)], "c1", false);
    let mut t = setup(imap_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    let (thread, m) = t.find(1).await;
    fake.script().apply_answers.extend([
        Err(Error::Offline("x".into())),
        Err(Error::Offline("x".into())),
    ]);
    t.engine.archive(thread).await.unwrap();
    run_for(1).await;
    assert_eq!(fake.calls("apply").len(), 1);
    fake.script().sync_delay = Some(Duration::from_secs(5));
    fake.page(vec![], "c2", true);
    fake.page(vec![], "c3", false);
    t.engine.wake(t.account);
    run_for(1).await;
    assert_eq!(
        fake.calls("apply").len(),
        2,
        "move still queued at run start"
    );
    t.engine.set_flags(m.id, star()).await.unwrap();
    run_for(6).await;
    assert_eq!(
        fake.calls("apply").len(),
        4,
        "star + move went between pages"
    );
    // The move is done (u1). A new action on the old id is held.
    t.engine.set_flags(m.id, seen()).await.unwrap();
    run_for(10).await;
    eprintln!("apply calls after the run: {}", fake.calls("apply").len());
    eprintln!("applied: {:?}", fake.script().applied);
    t.events();
    fake.script().sync_delay = None;
    fake.rename_page("c4");
    t.engine.wake(t.account);
    run_for(5).await;
    let u1 = fake.remote("u1").unwrap();
    let ev = t.events();
    eprintln!("u1 on server: {u1:?}; ActionFailed: {}", failed(&ev));
    assert!(
        u1.flags.seen,
        "EXP1: the held 'seen' was lost (sent to m1 after a premature settle)"
    );
}

fn no_id_raw() -> Vec<u8> {
    b"From: lina@example.com\r\nTo: omar@example.org\r\nSubject: No id\r\n\
      Date: Mon, 09 Nov 2026 09:00:00 +0000\r\n\r\nHello.\r\n"
        .to_vec()
}

/// 2. A hold on a Message without a Message-ID, then a full sync (cursor expired) that
/// lists only the moved copy u1. The sweep keeps m1 (it has a marker), so settle finds
/// m1 in the store and sends the star to m1.
#[tokio::test(start_paused = true)]
async fn exp2_no_message_id_hold_then_full_sync() {
    let fake = Fake::new(imap_folders());
    fake.script().ids = Ids::Unknown;
    fake.page(
        vec![Change::New(RemoteMessage {
            remote_id: "m1".into(),
            provider_thread: None,
            folders: vec!["INBOX".into()],
            flags: Flags::default(),
            received: None,
            raw: no_id_raw(),
        })],
        "c1",
        false,
    );
    let mut t = setup(imap_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    fake.script().apply_delay = Some(Duration::from_secs(5));
    let (thread, m) = t.find(1).await;
    t.engine.archive(thread).await.unwrap();
    run_for(1).await;
    t.events();
    t.engine.set_flags(m.id, star()).await.unwrap();
    run_for(20).await;
    fake.script()
        .pages
        .push_back(Err(Error::CursorExpired("old".into())));
    fake.full_page("f1");
    t.engine.wake(t.account);
    run_for(5).await;
    let ev = t.events();
    let mut ids = t.engine.read(|s| s.remote_ids(AccountId(1))).await.unwrap();
    ids.sort();
    eprintln!(
        "store ids: {ids:?}; ActionFailed: {}; apply calls: {}; u1: {:?}",
        failed(&ev),
        fake.calls("apply").len(),
        fake.remote("u1")
    );
    assert!(failed(&ev), "EXP2: the lost star was not reported");
    assert_eq!(ids, ["u1"], "EXP2: ghost m1 stays in the store");
}

/// 3. Same Message-ID in Inbox and Sent; a hold, then a full sync: release binds the held
/// star to the first copy listed (Sent copy m2), not the moved copy u1.
#[tokio::test(start_paused = true)]
async fn exp3_duplicate_message_id_release_hits_wrong_copy() {
    let fake = Fake::new(imap_folders());
    fake.script().ids = Ids::Unknown;
    fake.page(
        vec![
            inbox(1),
            Change::New(RemoteMessage {
                remote_id: "m2".into(),
                provider_thread: None,
                folders: vec!["Sent".into()],
                flags: Flags::default(),
                received: None,
                raw: raw(1),
            }),
        ],
        "c1",
        false,
    );
    let t = setup(imap_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    fake.script().apply_delay = Some(Duration::from_secs(5));
    let (thread, m) = t.find(1).await;
    t.engine.archive(thread).await.unwrap();
    run_for(1).await;
    t.engine.set_flags(m.id, star()).await.unwrap();
    run_for(20).await;
    eprintln!("applied: {:?}", fake.script().applied);
    fake.script()
        .pages
        .push_back(Err(Error::CursorExpired("old".into())));
    fake.full_page("f1");
    t.engine.wake(t.account);
    run_for(5).await;
    let (m2, u1) = (fake.remote("m2").unwrap(), fake.remote("u1").unwrap());
    eprintln!(
        "m2 starred {}, u1 starred {}",
        m2.flags.starred, u1.flags.starred
    );
    assert!(!m2.flags.starred, "EXP3: the star went to the Sent copy");
    assert!(
        u1.flags.starred,
        "EXP3: the moved copy did not get the star"
    );
}

/// 4. Two cut-offs in a row in one full sync; the old cursor would show only new mail.
#[tokio::test(start_paused = true)]
async fn exp4_two_cutoffs_in_a_row() {
    let fake = Fake::new(gmail_folders());
    fake.page(vec![inbox(1), inbox(2), inbox(3)], "c1", false);
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    fake.seed(&[
        inbox(4),
        Change::Deleted {
            remote_id: "m2".into(),
        },
    ]);
    {
        let mut s = fake.script();
        s.pages.push_back(Err(Error::CursorExpired("old".into())));
    }
    fake.page(vec![inbox(1)], "f1", true);
    fake.script()
        .pages
        .push_back(Err(Error::Offline("cut 1".into())));
    t.engine.wake(t.account);
    run_for(1).await;
    // From now on the old cursor works again and shows only the new mail (a trap).
    fake.script().by_cursor.push((
        SyncCursor("c1".into()),
        Changes {
            changes: vec![inbox(4)],
            cursor: SyncCursor("c2".into()),
            more: false,
        },
    ));
    fake.page(vec![inbox(3)], "f2", true);
    fake.script()
        .pages
        .push_back(Err(Error::Offline("cut 2".into())));
    t.engine.wake(t.account);
    run_for(1).await;
    fake.page(vec![inbox(4)], "f3", false);
    t.engine.wake(t.account);
    run_for(1).await;
    let mut ids = t.engine.read(|s| s.remote_ids(AccountId(1))).await.unwrap();
    ids.sort();
    eprintln!("cursors: {:?}", fake.script().sync_cursors);
    assert_eq!(ids, ["m1", "m3", "m4"]);
    assert_eq!(t.cursor().await, Some(SyncCursor("f3".into())));
}

/// 5. A crash between the last full page and the sweep (store error in the sweep), then a
/// restart: the sweep runs on the resumed full sync from its last cursor.
#[tokio::test(start_paused = true)]
async fn exp5_restart_between_last_page_and_sweep() {
    let dir = tempfile::tempdir().unwrap();
    let queue = dir.path().join("queue.sqlite3");
    let mail = dir.path().join("mail.sqlite3");
    let fake = Fake::new(gmail_folders());
    fake.page(vec![inbox(1), inbox(2), inbox(3)], "c1", false);
    let store = FailingStore::on(mail.clone());
    let fail = Arc::clone(&store.remote_ids_fail_once);
    let engine = Engine::open(Box::new(store), &queue, DEFAULT_UNDO_WINDOW)
        .await
        .unwrap();
    let account = engine.add_account(gmail_account()).await.unwrap();
    engine
        .start(account, Session::single(fake.clone()), DEFAULT_POLL)
        .unwrap();
    run_for(1).await;
    fake.seed(&[Change::Deleted {
        remote_id: "m2".into(),
    }]);
    fake.script()
        .pages
        .push_back(Err(Error::CursorExpired("old".into())));
    fake.full_page("f1");
    *fail.lock().unwrap() = true;
    engine.wake(account);
    run_for(1).await;
    let mut ids = engine.read(move |s| s.remote_ids(account)).await.unwrap();
    ids.sort();
    assert_eq!(ids, ["m1", "m2", "m3"], "sweep did not run (crash)");
    engine.shutdown().await;
    drop(engine);

    fake.seed(&[inbox(4)]);
    fake.script().by_cursor.push((
        SyncCursor("f1".into()),
        Changes {
            changes: vec![inbox(4)],
            cursor: SyncCursor("f2".into()),
            more: false,
        },
    ));
    let engine = Engine::open(
        Box::new(FailingStore::on(mail)),
        &queue,
        DEFAULT_UNDO_WINDOW,
    )
    .await
    .unwrap();
    engine
        .start(account, Session::single(fake.clone()), DEFAULT_POLL)
        .unwrap();
    run_for(1).await;
    let mut ids = engine.read(move |s| s.remote_ids(account)).await.unwrap();
    ids.sort();
    eprintln!("cursors: {:?}", fake.script().sync_cursors);
    assert_eq!(ids, ["m1", "m3", "m4"]);
}
