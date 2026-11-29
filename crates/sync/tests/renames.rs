//! Actions after an IMAP move, which gives the Message a new `remote_id` on the server.
//! The fake server keeps per-Message flags and Folders and renames on a move.

use std::time::Duration;

use hyperbox_conformance::engine::*;
use hyperbox_conformance::mail::*;
use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::FlagChanges;

fn star() -> FlagChanges {
    FlagChanges {
        starred: Some(true),
        ..FlagChanges::default()
    }
}

/// An IMAP Account synced with message 1 in the Inbox.
async fn imap(ids: Ids) -> Setup {
    let fake = Fake::new(imap_folders());
    fake.script().ids = ids;
    fake.page(vec![inbox(1)], "c1", false);
    let t = setup(imap_account(), fake).await;
    t.start();
    run_for(1).await;
    t
}

#[tokio::test(start_paused = true)]
async fn a_new_id_from_the_server_renames_the_message_for_later_actions() {
    let t = imap(Ids::Copyuid).await;
    let (thread, m) = t.find(1).await;
    t.engine.archive(thread).await.unwrap();
    run_for(1).await;
    // The server said the new id: the same local Message now has it.
    let renamed = t.engine.read(move |s| s.message(m.id)).await.unwrap().1;
    assert_eq!(renamed.remote_id, "u1");

    t.engine.set_flags(m.id, star()).await.unwrap();
    run_for(1).await;
    let on_server = t.fake.remote("u1").unwrap();
    assert!(
        on_server.flags.starred,
        "the star reached the moved Message"
    );
    assert_eq!(on_server.folders, ["Archive"]);
}

#[tokio::test(start_paused = true)]
async fn a_star_queued_after_an_offline_archive_goes_before_it() {
    let t = imap(Ids::Unknown).await;
    t.fake.script().down = Some(Error::Offline("down".into()));
    let (thread, m) = t.find(1).await;
    t.engine.archive(thread).await.unwrap();
    t.engine.set_flags(m.id, star()).await.unwrap();
    run_for(30).await;
    t.fake.script().down = None;
    run_for(300).await;

    let on_server = t.fake.remote("u1").unwrap();
    assert!(on_server.flags.starred);
    assert_eq!(on_server.folders, ["Archive"]);
}

#[tokio::test(start_paused = true)]
async fn an_action_during_a_move_follows_the_new_id() {
    let t = imap(Ids::Copyuid).await;
    t.fake.script().apply_delay = Some(Duration::from_secs(5));
    let (thread, m) = t.find(1).await;
    t.engine.archive(thread).await.unwrap();
    run_for(1).await;
    // The move is on its way: the star cannot go before it any more.
    t.engine.set_flags(m.id, star()).await.unwrap();
    run_for(20).await;
    assert!(t.fake.remote("u1").unwrap().flags.starred);
}

#[tokio::test(start_paused = true)]
async fn a_rejected_click_during_a_move_rolls_back_at_the_new_uid() {
    let t = imap(Ids::Copyuid).await;
    {
        let mut script = t.fake.script();
        script.apply_delay = Some(Duration::from_secs(5));
        script.sync_delay = Some(Duration::from_secs(60));
        script
            .apply_answers
            .extend([Ok(()), Err(Error::Rejected("denied".into()))]);
    }
    let (thread, msg) = t.find(1).await;
    t.engine.archive(thread).await.unwrap();
    run_for(1).await;
    t.engine.set_flags(msg.id, star()).await.unwrap();
    run_for(6).await;
    let renamed = t.engine.read(move |s| s.message(msg.id)).await.unwrap().1;
    assert_eq!(renamed.remote_id, "u1");
    assert!(
        renamed.flags.starred,
        "the later star still awaits its answer"
    );
    run_for(5).await;
    let restored = t.engine.read(move |s| s.message(msg.id)).await.unwrap().1;
    assert!(
        !restored.flags.starred,
        "restore from the pre-move base at the new UID"
    );
    assert_eq!(restored.folders, [t.folder_id("Archive").await]);
}

#[tokio::test(start_paused = true)]
async fn a_copyuid_already_seen_in_the_destination_keeps_pending_clicks_and_server_changes() {
    use hyperbox_core::contract::model::Flags;
    use hyperbox_core::contract::source::{Change, Changes, SyncCursor};
    let t = imap(Ids::Copyuid).await;
    {
        let mut script = t.fake.script();
        script.apply_delay = Some(Duration::from_secs(5));
        script
            .apply_answers
            .extend([Ok(()), Err(Error::Rejected("denied".into()))]);
    }
    // Populate the destination copy before entering the account's serialized action flush.
    let Change::New(mut copy) = new(
        1,
        &["Archive"],
        Flags {
            seen: true,
            ..Default::default()
        },
        None,
    ) else {
        unreachable!()
    };
    copy.remote_id = "u1".into();
    // The server's copy is seen like the page shows it: the sync after the rollback reports
    // the rename with the server's flags.
    t.fake.script().server.get_mut("m1").unwrap().flags.seen = true;
    t.fake.script().folder_pages.push_back(Ok(Changes {
        changes: vec![Change::New(copy)],
        cursor: SyncCursor("end".into()),
        more: false,
    }));
    t.engine.select_folder(t.account, Some("Archive".into()));
    t.engine
        .folder_page(t.account, "Archive".into(), None)
        .await
        .unwrap();
    assert!(
        t.find_remote("u1").await.1.flags.seen,
        "the destination copy is cached before the move answer"
    );
    let (thread, msg) = t.find(1).await;
    t.engine.archive(thread).await.unwrap();
    run_for(1).await;
    t.engine.set_flags(msg.id, star()).await.unwrap();

    run_for(6).await;
    assert_eq!(t.fake.calls("apply").len(), 2, "the next click has started");
    assert_eq!(
        t.fake.script().applied.len(),
        1,
        "only the move has answered"
    );
    let flags = t.find_remote("u1").await.1.flags;
    assert!(
        flags.seen && flags.starred,
        "overlay the pending star on the newly fetched destination before its answer"
    );
    run_for(5).await;
    let flags = t.find_remote("u1").await.1.flags;
    assert!(
        flags.seen && !flags.starred,
        "rollback preserves destination server flags"
    );
}

#[tokio::test(start_paused = true)]
async fn a_move_the_server_did_already_holds_the_later_actions() {
    let t = imap(Ids::Copyuid).await;
    {
        let mut s = t.fake.script();
        s.apply_delay = Some(Duration::from_secs(5));
        // The server does the move, but its answer is lost: the engine tries the move again.
        s.lose_next_answer = true;
    }
    let (thread, m) = t.find(1).await;
    t.engine.archive(thread).await.unwrap();
    run_for(1).await;
    t.engine.set_flags(m.id, star()).await.unwrap();
    run_for(6).await;
    assert_eq!(t.fake.script().applied.len(), 1, "the server did the move");
    // The next sync reports the move: m1 gone, u1 new.
    t.fake.rename_page("c2");
    run_for(120).await;
    // The second try found no m1: the star waited for u1 instead of going to m1 and being lost.
    assert!(t.fake.remote("u1").unwrap().flags.starred);
}

#[tokio::test(start_paused = true)]
async fn a_move_without_copyuid_then_a_star_reaches_the_moved_copy() {
    let mut t = imap(Ids::Unknown).await;
    t.fake.script().apply_delay = Some(Duration::from_secs(5));
    let (thread, m) = t.find(1).await;
    t.engine.archive(thread).await.unwrap();
    run_for(1).await;
    // The move is on its way; the star comes after it and waits.
    t.engine.set_flags(m.id, star()).await.unwrap();
    let syncs = t.fake.calls("sync").len();
    run_for(20).await;
    // The engine synced at once after the move (no 60 s poll), found u1, and sent the star.
    assert!(t.fake.calls("sync").len() > syncs);
    let on_server = t.fake.remote("u1").unwrap();
    assert!(on_server.flags.starred);
    assert_eq!(on_server.folders, ["Archive"]);
    let (_, local) = t.find_remote("u1").await;
    assert!(
        local.flags.starred,
        "the local star is on the new row at once"
    );
    assert_eq!(local.folders, vec![t.folder_id("Archive").await]);
    assert!(!action_failed(&t.events()));
}

#[tokio::test(start_paused = true)]
async fn without_a_new_copy_in_the_next_sync_held_actions_are_dropped_and_reported() {
    // The source cannot tell the id after the move, and the next sync shows no new copy.
    let mut t = imap(Ids::Silent).await;
    t.fake.script().apply_delay = Some(Duration::from_secs(5));
    let (thread, m) = t.find(1).await;
    t.engine.archive(thread).await.unwrap();
    run_for(1).await;
    t.engine.set_flags(m.id, star()).await.unwrap();
    t.events();
    run_for(20).await;
    assert!(action_failed(&t.events()));
    assert!(
        !t.fake.remote("m1").unwrap().flags.starred,
        "not sent to a guessed id"
    );
    assert_eq!(t.fake.calls("apply").len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_moved_copy_that_never_comes_back_ends_the_hold_with_a_report() {
    let mut t = imap(Ids::Unknown).await;
    t.fake.script().apply_delay = Some(Duration::from_secs(5));
    let (thread, m) = t.find(1).await;
    t.engine.archive(thread).await.unwrap();
    run_for(1).await;
    t.engine.set_flags(m.id, star()).await.unwrap();
    t.events();
    // The next sync sees the old copy go, but the new one never comes (deleted elsewhere).
    t.fake.page(
        vec![hyperbox_core::contract::source::Change::Deleted {
            remote_id: "m1".into(),
        }],
        "c2",
        false,
    );
    run_for(20).await;
    assert!(action_failed(&t.events()));
    assert_eq!(t.fake.calls("apply").len(), 1, "the star was never sent");
}

#[tokio::test(start_paused = true)]
async fn a_message_without_a_message_id_reports_its_lost_actions() {
    let fake = Fake::new(imap_folders());
    fake.script().ids = Ids::Unknown;
    let raw = b"From: lina@example.com\r\nTo: omar@example.org\r\nSubject: No id\r\n\
                Date: Mon, 09 Nov 2026 09:00:00 +0000\r\n\r\nHello.\r\n"
        .to_vec();
    fake.page(
        vec![hyperbox_core::contract::source::Change::New(
            hyperbox_core::contract::source::RemoteMessage {
                remote_id: "m1".into(),
                provider_thread: None,
                folders: vec!["INBOX".into()],
                flags: Default::default(),
                received: None,
                raw,
            },
        )],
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
    // A later action is held, not sent to a gone UID and lost without a word.
    t.engine.set_flags(m.id, star()).await.unwrap();
    t.events();
    run_for(20).await;
    assert!(action_failed(&t.events()));
    assert_eq!(fake.calls("apply").len(), 1);
    assert!(!fake.remote("u1").unwrap().flags.starred);
}

#[tokio::test(start_paused = true)]
async fn a_hold_decided_by_a_full_sync_is_decided_before_the_sweep() {
    let mut t = imap(Ids::Unknown).await;
    {
        let mut s = t.fake.script();
        s.apply_delay = Some(Duration::from_secs(5));
        s.sync_delay = Some(Duration::from_secs(5));
    }
    let (thread, m) = t.find(1).await;
    t.engine.archive(thread).await.unwrap();
    run_for(1).await;
    t.engine.set_flags(m.id, star()).await.unwrap();
    run_for(6).await;
    // The move is done (u1). The sync after it finds the cursor too old: a full sync.
    t.fake
        .script()
        .pages
        .push_back(Err(Error::CursorExpired("too old".into())));
    t.fake.full_page("f1");
    t.events();
    run_for(hyperbox_sync::DEFAULT_POLL.as_secs()).await;

    let mut ids = t.engine.read(|s| s.remote_ids(t_account())).await.unwrap();
    ids.sort();
    // The hold was decided first (the star went on with u1), so the old m1 had no job any more
    // and the sweep removed it.
    assert_eq!(ids, ["u1"]);
    assert!(t.fake.remote("u1").unwrap().flags.starred);
    assert!(!action_failed(&t.events()));
}

fn t_account() -> hyperbox_core::contract::model::AccountId {
    hyperbox_core::contract::model::AccountId(1)
}

/// Message 1 in the Inbox, plus another copy with its Message-ID already in `folder`.
async fn with_a_copy_in(folder: &str) -> Setup {
    let fake = Fake::new(imap_folders());
    fake.script().ids = Ids::Unknown;
    let copy = hyperbox_core::contract::source::Change::New(
        hyperbox_core::contract::source::RemoteMessage {
            remote_id: "old-copy".into(),
            provider_thread: None,
            folders: vec![folder.into()],
            flags: Default::default(),
            received: None,
            raw: raw(1),
        },
    );
    fake.page(vec![inbox(1), copy], "c1", false);
    let t = setup(imap_account(), fake).await;
    t.start();
    run_for(1).await;
    t.fake.script().apply_delay = Some(Duration::from_secs(5));
    t
}

#[tokio::test(start_paused = true)]
async fn a_copy_known_before_the_move_is_not_the_moved_message() {
    let mut t = with_a_copy_in("Archive").await;
    t.fake.script().sync_delay = Some(Duration::from_secs(5));
    let (thread, m) = t.find(1).await;
    t.engine.archive(thread).await.unwrap();
    run_for(1).await;
    t.engine.set_flags(m.id, star()).await.unwrap();
    run_for(6).await;
    // The sync after the move is a full one: it lists the old copy in Archive again.
    t.fake
        .script()
        .pages
        .push_back(Err(Error::CursorExpired("too old".into())));
    t.fake.full_page("f1");
    t.events();
    run_for(hyperbox_sync::DEFAULT_POLL.as_secs()).await;
    assert!(t.fake.remote("u1").unwrap().flags.starred);
    assert!(!t.fake.remote("old-copy").unwrap().flags.starred);
    assert!(!action_failed(&t.events()));
}

#[tokio::test(start_paused = true)]
async fn a_new_copy_in_another_folder_is_not_the_moved_message() {
    let mut t = imap(Ids::Unknown).await;
    t.fake.script().apply_delay = Some(Duration::from_secs(5));
    let (thread, m) = t.find(1).await;
    t.engine.archive(thread).await.unwrap();
    run_for(1).await;
    t.engine.set_flags(m.id, star()).await.unwrap();
    // A copy with the same Message-ID comes into Sent at the same time.
    {
        let mut s = t.fake.script();
        s.server.insert(
            "s1".into(),
            Remote {
                raw: raw(1),
                flags: Default::default(),
                folders: vec!["Sent".into()],
                thread: None,
            },
        );
        s.renames.push(("never-stored".into(), "s1".into()));
    }
    t.events();
    run_for(30).await;
    assert!(
        t.fake.remote("u1").unwrap().flags.starred,
        "the copy in Archive"
    );
    assert!(!t.fake.remote("s1").unwrap().flags.starred);
    assert!(!action_failed(&t.events()));
}

#[tokio::test(start_paused = true)]
async fn two_new_copies_with_the_message_id_drop_the_held_actions() {
    let mut t = imap(Ids::Unknown).await;
    t.fake.script().apply_delay = Some(Duration::from_secs(5));
    let (thread, m) = t.find(1).await;
    t.engine.archive(thread).await.unwrap();
    run_for(1).await;
    t.engine.set_flags(m.id, star()).await.unwrap();
    // Another copy with the same Message-ID comes into Archive at the same time.
    {
        let mut s = t.fake.script();
        s.server.insert(
            "x1".into(),
            Remote {
                raw: raw(1),
                flags: Default::default(),
                folders: vec!["Archive".into()],
                thread: None,
            },
        );
        // The next sync reports it as new (its "old" id was never stored).
        s.renames.push(("never-stored".into(), "x1".into()));
    }
    t.events();
    run_for(30).await;
    assert!(
        action_failed(&t.events()),
        "not sure which copy: dropped and reported"
    );
    assert!(!t.fake.remote("u1").unwrap().flags.starred);
    assert!(!t.fake.remote("x1").unwrap().flags.starred);
}
