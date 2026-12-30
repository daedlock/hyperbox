//! The per-Account sync loop against the scripted fake source, with tokio's paused clock.

use std::time::Duration;

use hyperbox_conformance::engine::*;
use hyperbox_conformance::mail::*;
use hyperbox_conformance::store::*;
use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::{Account, AccountId, Flags, MailSemantics};
use hyperbox_core::contract::query::Query;
use hyperbox_core::contract::session::Session;
use hyperbox_core::contract::source::{Change, RemoteMessage, SyncCursor};
use hyperbox_sync::{AccountState, Event};

fn states(events: &[Event]) -> Vec<AccountState> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::Account { state, .. } => Some(state.clone()),
            _ => None,
        })
        .collect()
}

fn cursor(c: &str) -> Option<SyncCursor> {
    Some(SyncCursor(c.into()))
}

#[tokio::test(start_paused = true)]
async fn first_sync_pages_until_done() {
    let fake = Fake::new(gmail_folders());
    fake.page(vec![inbox(1), inbox(2)], "c1", true);
    fake.page(
        vec![inbox(3), new(4, &["Label_1"], Flags::default(), None)],
        "c2",
        true,
    );
    fake.page(vec![inbox(5)], "c3", false);
    let mut t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;

    assert_eq!(
        fake.script().sync_cursors,
        vec![None, cursor("c1"), cursor("c2")]
    );
    assert_eq!(t.threads(Query::default()).await.len(), 5);
    assert_eq!(t.threads(Query::unified_inbox()).await.len(), 4);
    assert_eq!(t.cursor().await, cursor("c3"));
    let (_, travel) = t.find(4).await;
    assert_eq!(travel.folders, vec![t.folder_id("Label_1").await]);

    let events = t.events();
    let progress: Vec<u64> = events
        .iter()
        .filter_map(|e| match e {
            Event::SyncProgress { messages, .. } => Some(*messages),
            _ => None,
        })
        .collect();
    assert_eq!(progress, vec![2, 4, 5]);
    assert_eq!(
        states(&events),
        vec![AccountState::Syncing, AccountState::Idle]
    );
    assert!(events.contains(&Event::ThreadsChanged { account: t.account }));
}

#[tokio::test(start_paused = true)]
async fn incremental_sync_applies_each_change() {
    let fake = Fake::new(gmail_folders());
    fake.page(vec![inbox(1), inbox(2), inbox(3)], "c1", false);
    let mut t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    let starred = Flags {
        seen: true,
        starred: true,
        ..Flags::default()
    };
    fake.page(
        vec![
            Change::Flags {
                remote_id: "m1".into(),
                flags: starred,
            },
            Change::Folders {
                remote_id: "m2".into(),
                folders: vec!["Label_1".into()],
            },
            Change::Deleted {
                remote_id: "m3".into(),
            },
            // Changes for Messages the store does not have are no error.
            Change::Deleted {
                remote_id: "gone".into(),
            },
            Change::Flags {
                remote_id: "gone".into(),
                flags: starred,
            },
            inbox(4),
        ],
        "c2",
        false,
    );
    t.events();

    run_for(hyperbox_sync::DEFAULT_POLL.as_secs() - 1).await;
    assert_eq!(
        fake.calls("sync").len(),
        1,
        "the next mail poll is not due yet"
    );
    run_for(2).await;

    assert_eq!(fake.script().sync_cursors[1], cursor("c1"));
    assert_eq!(t.find(1).await.1.flags, starred);
    assert_eq!(
        t.find(2).await.1.folders,
        vec![t.folder_id("Label_1").await]
    );
    let inbox_rows = t.threads(Query::unified_inbox()).await;
    let subjects: Vec<&str> = inbox_rows.iter().map(|r| r.subject.as_str()).collect();
    assert_eq!(subjects.len(), 2);
    assert!(subjects.contains(&"Gate change 1") && subjects.contains(&"Gate change 4"));
    assert_eq!(t.cursor().await, cursor("c2"));
    let states = states(&t.events());
    assert_eq!(states, vec![AccountState::Syncing, AccountState::Idle]);
}

#[tokio::test(start_paused = true)]
async fn hidden_gmail_mailboxes_keep_cached_mail_after_a_full_rescan() {
    let fake = Fake::new(imap_folders());
    fake.page(vec![inbox(1)], "first", false);
    let google = google_imap_account();
    let store = hyperbox_store::SqliteStore::in_memory().unwrap();
    let t = setup_on(google, fake.clone(), Box::new(store)).await;
    t.start();
    run_for(1).await;
    let (thread, _) = t.find(1).await;
    fake.script()
        .pages
        .push_back(Err(Error::CursorExpired("UIDVALIDITY changed".into())));
    fake.page(vec![], "rescan", false);
    t.engine.wake(t.account);
    run_for(1).await;
    let (after, message) = t.find(1).await;
    assert_eq!(thread, after);
    assert!(message.folders.is_empty());
    assert_eq!(t.cursor().await, cursor("rescan"));
}

#[tokio::test(start_paused = true)]
async fn an_expired_cursor_starts_a_full_sync_that_removes_what_the_server_lost() {
    let fake = Fake::new(gmail_folders());
    fake.page(vec![inbox(1), inbox(9)], "c1", false);
    let mut t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    // While the cursor was too old, message 9 went away on the server.
    fake.seed(&[Change::Deleted {
        remote_id: "m9".into(),
    }]);
    fake.script()
        .pages
        .push_back(Err(Error::CursorExpired("history too old".into())));
    fake.page(vec![inbox(1), inbox(2)], "f1", true);
    fake.page(vec![inbox(3)], "f2", false);
    t.events();

    t.engine.wake(t.account);
    run_for(1).await;

    assert_eq!(
        fake.script().sync_cursors,
        vec![None, cursor("c1"), None, cursor("f1")]
    );
    let mut ids = t.engine.read(|s| s.remote_ids(AccountId(1))).await.unwrap();
    ids.sort();
    assert_eq!(ids, ["m1", "m2", "m3"]);
    assert_eq!(t.cursor().await, cursor("f2"));
    let progress: Vec<u64> = t
        .events()
        .iter()
        .filter_map(|e| match e {
            Event::SyncProgress { messages, .. } => Some(*messages),
            _ => None,
        })
        .collect();
    assert_eq!(progress, vec![2, 3]);
}

#[tokio::test(start_paused = true)]
async fn a_new_uidvalidity_leaves_each_message_once() {
    let fake = Fake::new(imap_folders());
    fake.page(vec![inbox(1), inbox(2)], "c1", false);
    let t = setup(imap_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    // Every id changes; the server says the cursor is no good and sends all again.
    fake.renumber();
    fake.script()
        .pages
        .push_back(Err(Error::CursorExpired("UIDVALIDITY changed".into())));
    fake.full_page("v2");
    t.engine.wake(t.account);
    run_for(1).await;

    let mut ids = t.engine.read(|s| s.remote_ids(AccountId(1))).await.unwrap();
    ids.sort();
    assert_eq!(ids, ["m1-v2", "m2-v2"]);
    assert_eq!(t.threads(Query::default()).await.len(), 2);
}

#[tokio::test(start_paused = true)]
async fn the_cursor_restarts_at_most_once_per_sync() {
    let fake = Fake::new(gmail_folders());
    fake.page(vec![inbox(1)], "c1", false);
    let mut t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    let expired = || Err(Error::CursorExpired("too old".into()));
    {
        let mut s = fake.script();
        s.pages.push_back(expired());
        s.pages
            .push_back(Ok(hyperbox_core::contract::source::Changes {
                changes: vec![inbox(2)],
                cursor: SyncCursor("f1".into()),
                more: true,
                unopened: Vec::new(),
            }));
        s.pages.push_back(expired());
    }
    t.events();
    t.engine.wake(t.account);
    run_for(1).await;
    assert_eq!(fake.calls("sync").len(), 4, "no second restart");
    assert!(
        states(&t.events()).contains(&AccountState::Failed(Error::CursorExpired(
            "too old".into()
        )))
    );
}

#[tokio::test(start_paused = true)]
async fn offline_backs_off_and_recovers() {
    let fake = Fake::new(gmail_folders());
    fake.script().down = Some(Error::Offline("no route to host".into()));
    fake.page(vec![inbox(1)], "c1", false);
    let mut t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(170).await;

    // Each try starts with `connect` (contract v14b).
    let tries = fake.calls("connect");
    let gaps: Vec<f64> = tries
        .windows(2)
        .map(|w| (w[1] - w[0]).as_secs_f64())
        .collect();
    assert!(gaps.len() >= 4, "{gaps:?}");
    for (gap, full) in gaps.iter().zip([5.0, 10.0, 20.0, 40.0]) {
        assert!(*gap >= full / 2.0 && *gap <= full, "{gaps:?}");
    }
    assert_eq!(
        states(&t.events()),
        vec![
            AccountState::Syncing,
            AccountState::Offline(Error::Offline("no route to host".into()))
        ]
    );

    fake.script().down = None;
    run_for(300).await;
    assert_eq!(t.threads(Query::default()).await.len(), 1);
    // The first try that works ends the Offline state; then the loop polls as usual.
    let after = states(&t.events());
    assert_eq!(after[0], AccountState::Idle, "{after:?}");
    assert!(!after.iter().any(|s| matches!(s, AccountState::Offline(_))));
}

/// Work done while the server is away tries at once, but it does not make the wait for the next try
/// longer: else ten actions in a row keep the Account offline for minutes after the server is back.
#[tokio::test(start_paused = true)]
async fn work_while_offline_does_not_make_the_wait_longer() {
    let fake = Fake::new(gmail_folders());
    fake.page((1..=6).map(inbox).collect(), "c1", false);
    let mut t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    t.events();

    fake.script().down = Some(Error::Offline("no route to host".into()));
    for n in 1..=6 {
        let (thread, _) = t.find(n).await;
        t.engine.archive(thread).await.unwrap();
        t.engine.wake(t.account);
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(
        fake.calls("connect").len() >= 7,
        "a try at once for each action"
    );
    assert!(matches!(
        states(&t.events()).as_slice(),
        [.., AccountState::Offline(_)]
    ));

    fake.script().down = None;
    run_for(6).await;
    assert_eq!(states(&t.events()), vec![AccountState::Idle]);
    assert_eq!(fake.script().applied.len(), 6);
}

/// A server that can only diff (contract v14b `DeltaKind::FullDiff`) is synced at the poll of
/// the profile's `semantics`, not at the app's poll.
#[tokio::test(start_paused = true)]
async fn full_diff_syncs_at_the_profile_poll() {
    let fake = Fake::new(gmail_folders());
    fake.script().full_diff = true;
    fake.page(vec![inbox(1)], "c1", false);
    let account = Account {
        semantics: MailSemantics {
            poll: Duration::from_secs(120),
            ..MailSemantics::folders()
        },
        ..imap_account()
    };
    let t = setup(account, fake.clone()).await;
    t.start();
    run_for(100).await;
    assert_eq!(fake.calls("connect").len(), 1, "not at the app's 60 s poll");
    run_for(30).await;
    let connects = fake.calls("connect");
    assert_eq!(connects.len(), 2);
    let gap = connects[1] - connects[0];
    assert!(
        gap >= Duration::from_secs(120) && gap < Duration::from_secs(121),
        "{gap:?}"
    );
    assert_eq!(t.threads(Query::default()).await.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_failed_connect_keeps_the_last_capabilities() {
    let fake = Fake::new(gmail_folders());
    fake.script().full_diff = true;
    fake.page(vec![inbox(1)], "c1", false);
    let account = Account {
        semantics: MailSemantics {
            poll: Duration::from_secs(120),
            ..MailSemantics::folders()
        },
        ..imap_account()
    };
    let mut t = setup(account, fake.clone()).await;
    t.start();
    run_for(1).await;
    // The next connect is refused: the round fails, and the retry waits for the profile's
    // poll from the last answer, not the app's 60 s.
    fake.script().down = Some(Error::Rejected("refused".into()));
    run_for(120).await;
    assert_eq!(fake.calls("connect").len(), 2);
    assert!(matches!(
        states(&t.events()).last(),
        Some(AccountState::Failed(Error::Rejected(_)))
    ));
    fake.script().down = None;
    run_for(119).await;
    assert_eq!(fake.calls("connect").len(), 2, "not at 60 s");
    run_for(2).await;
    let connects = fake.calls("connect");
    assert_eq!(connects.len(), 3);
    assert_eq!(connects[2] - connects[1], Duration::from_secs(120));
}

#[tokio::test(start_paused = true)]
async fn a_server_retry_after_is_obeyed() {
    let retry_after = 120;
    let fake = Fake::new(gmail_folders());
    fake.script().pages.push_back(Err(Error::Server {
        message: "rate limit".into(),
        retry_after: Some(retry_after),
    }));
    fake.page(vec![inbox(1)], "c1", false);
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(retry_after - 1).await;
    assert_eq!(fake.calls("sync").len(), 1);
    run_for(2).await;
    let calls = fake.calls("sync");
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1] - calls[0], Duration::from_secs(retry_after));
    assert_eq!(t.threads(Query::default()).await.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn an_auth_error_waits_for_sign_in() {
    let fake = Fake::new(gmail_folders());
    fake.script().down = Some(Error::Auth("token revoked".into()));
    fake.page(vec![inbox(1)], "c1", false);
    let mut t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(3600).await;

    assert_eq!(
        fake.script().calls.len(),
        1,
        "no retries while sign-in is needed"
    );
    assert_eq!(
        fake.calls("connect").len(),
        1,
        "the refused call is connect"
    );
    assert_eq!(
        states(&t.events()),
        vec![AccountState::Syncing, AccountState::SignInNeeded]
    );

    fake.script().down = None;
    t.engine.wake(t.account);
    run_for(1).await;
    assert_eq!(t.threads(Query::default()).await.len(), 1);
    assert_eq!(
        states(&t.events()),
        vec![AccountState::Syncing, AccountState::Idle]
    );
}

#[tokio::test(start_paused = true)]
async fn wake_syncs_now() {
    let fake = Fake::new(gmail_folders());
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    fake.page(vec![inbox(1)], "c1", false);
    t.engine.wake(t.account);
    run_for(1).await;
    assert_eq!(fake.calls("sync").len(), 2);
    assert_eq!(t.threads(Query::default()).await.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn mail_that_cannot_be_parsed_is_skipped_and_the_batch_goes_on() {
    let fake = Fake::new(gmail_folders());
    let mut bad = vec![Change::New(RemoteMessage {
        remote_id: "empty".into(),
        provider_thread: None,
        folders: vec!["INBOX".into()],
        flags: Flags::default(),
        received: None,
        raw: Vec::new(),
    })];
    // Fuzz-style: random bytes, and good mail cut and mixed with them, never panic or stop
    // the batch.
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    for i in 0..300 {
        let mut bytes = raw(1000 + i);
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        bytes.truncate((seed % bytes.len() as u64) as usize);
        bytes.extend((0..seed % 64).map(|k| (seed >> (k % 56)) as u8));
        bad.push(Change::New(RemoteMessage {
            remote_id: format!("fuzz{i}"),
            provider_thread: None,
            folders: vec!["INBOX".into(), "unknown-folder".into()],
            flags: Flags::default(),
            received: Some(i64::from(i)),
            raw: bytes,
        }));
    }
    bad.push(inbox(1));
    fake.page(bad, "c1", false);
    let mut t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;

    assert_eq!(t.find(1).await.1.subject, "Gate change 1");
    assert_eq!(t.cursor().await, cursor("c1"));
    assert_eq!(
        states(&t.events()),
        vec![AccountState::Syncing, AccountState::Idle]
    );
    // The unknown Folder made the engine ask for the Folders again.
    assert_eq!(fake.calls("folders").len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_cut_full_sync_starts_again_from_the_beginning_and_keeps_the_mail() {
    let fake = Fake::new(gmail_folders());
    fake.page(vec![inbox(1), inbox(2), inbox(3)], "c1", false);
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    fake.seed(&[inbox(4)]);
    {
        let mut s = fake.script();
        s.pages
            .push_back(Err(Error::CursorExpired("too old".into())));
        s.pages.push_back(Err(Error::Offline("down".into())));
    }
    fake.full_page("f1");
    t.engine.wake(t.account);
    run_for(1).await;
    // Now the old cursor works again, and would show only the newest Message.
    fake.script().by_cursor.push((
        SyncCursor("c1".into()),
        hyperbox_core::contract::source::Changes {
            changes: vec![inbox(4)],
            cursor: SyncCursor("c2".into()),
            more: false,
            unopened: Vec::new(),
        },
    ));
    run_for(60).await;

    assert_eq!(
        fake.script().sync_cursors[..4],
        [None, cursor("c1"), None, None],
        "the full sync started again from None, not from the old cursor"
    );
    let mut ids = t.engine.read(|s| s.remote_ids(AccountId(1))).await.unwrap();
    ids.sort();
    assert_eq!(ids, ["m1", "m2", "m3", "m4"]);
}

#[tokio::test(start_paused = true)]
async fn the_sweep_keeps_a_message_with_a_queued_action() {
    let fake = Fake::new(gmail_folders());
    fake.page(vec![inbox(1), inbox(2)], "c1", false);
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    // A slow full sync that does not list message 2 (the server lost it meanwhile).
    {
        let mut s = fake.script();
        s.sync_delay = Some(std::time::Duration::from_secs(5));
        s.pages
            .push_back(Err(Error::CursorExpired("too old".into())));
    }
    fake.page(vec![inbox(1)], "f1", false);
    t.engine.wake(t.account);
    run_for(7).await;
    // The user stars message 2 while the full page is on its way.
    let id = t.message_id(2).await;
    let star = hyperbox_core::contract::model::FlagChanges {
        starred: Some(true),
        ..Default::default()
    };
    // Keep the star queued: the server refuses actions for now.
    fake.script().apply_answers.extend([Err(Error::Server {
        message: "busy".into(),
        retry_after: Some(600),
    })]);
    t.engine.set_flags(id, star).await.unwrap();
    run_for(5).await;
    assert_eq!(fake.calls("sync").len(), 3, "the full sync ended");
    let mut ids = t.engine.read(|s| s.remote_ids(AccountId(1))).await.unwrap();
    ids.sort();
    assert_eq!(
        ids,
        ["m1", "m2"],
        "message 2 has a queued action: not swept"
    );
}

#[tokio::test(start_paused = true)]
async fn opening_and_reopening_sent_preempts_background_and_keeps_saved_mail_through_sweep() {
    use hyperbox_core::contract::source::Changes;
    let fake = Fake::new(gmail_folders());
    fake.page(vec![inbox(1)], "account", false);
    fake.script().sync_delay = Some(Duration::from_secs(20));
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    let read_sent = |seen| {
        Ok(Changes {
            changes: vec![new(
                33,
                &["SENT"],
                Flags {
                    seen,
                    ..Flags::default()
                },
                None,
            )],
            more: false,
            cursor: SyncCursor("end-of-sent".into()),
            unopened: Vec::new(),
        })
    };
    for seen in [false, true] {
        t.engine.select_folder(t.account, Some("SENT".into()));
        fake.script().folder_pages.push_back(read_sent(seen));
        let page = t.engine.folder_page(t.account, "SENT".into(), None);
        assert!(
            tokio::time::timeout(Duration::from_secs(3), page)
                .await
                .unwrap()
                .unwrap()
                .is_none()
        );
        assert_eq!(t.find(33).await.1.flags.seen, seen);
        assert_eq!(
            t.cursor().await,
            None,
            "folder reads do not advance history"
        );
        t.engine.select_folder(t.account, None);
    }
    run_for(22).await;
    assert_eq!(t.cursor().await, cursor("account"));
    assert_eq!(t.threads(Query::default()).await.len(), 2);
    assert_eq!(
        fake.script().folder_reads,
        [("SENT".into(), None), ("SENT".into(), None)]
    );
}

#[tokio::test(start_paused = true)]
async fn server_notification_refreshes_only_while_its_folder_is_open() {
    use hyperbox_core::contract::source::Changes;
    use std::sync::Arc;
    let fake = Fake::new(gmail_folders());
    let push = Arc::new(tokio::sync::Notify::new());
    fake.script().folder_push = [("SENT".to_owned(), push.clone())].into();
    fake.script().push_many = true;
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    let page = |changes| {
        Ok(Changes {
            changes,
            more: false,
            cursor: SyncCursor("done".into()),
            unopened: Vec::new(),
        })
    };
    fake.script().folder_pages.push_back(page(vec![]));
    t.engine.select_folder(t.account, Some("SENT".into()));
    t.engine
        .folder_page(t.account, "SENT".into(), None)
        .await
        .unwrap();
    fake.script()
        .folder_pages
        .push_back(page(vec![new(21, &["SENT"], Flags::default(), None)]));
    push.notify_one();
    run_for(1).await;
    assert_eq!(t.find(21).await.1.remote_id, "m21");
    t.engine.select_folder(t.account, None);
    push.notify_one();
    run_for(1).await;
    assert_eq!(fake.script().folder_reads.len(), 2);
}

fn syncs(fake: &Fake) -> usize {
    fake.script()
        .calls
        .iter()
        .filter(|(name, _)| *name == "sync")
        .count()
}

/// IDLE on several connections (contract v14c): the Inbox and the open folder are watched.
/// A change in the Inbox syncs the account; one in the open folder reads its page. The folder
/// the person left is no longer watched.
#[tokio::test(start_paused = true)]
async fn the_inbox_is_watched_with_the_open_folder() {
    use hyperbox_core::contract::source::Changes;
    use std::sync::Arc;
    let fake = Fake::new(gmail_folders());
    let inbox_push = Arc::new(tokio::sync::Notify::new());
    let sent_push = Arc::new(tokio::sync::Notify::new());
    fake.script().folder_push = [
        ("INBOX".to_owned(), inbox_push.clone()),
        ("SENT".to_owned(), sent_push.clone()),
    ]
    .into();
    fake.script().push_many = true;
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    assert_eq!(fake.script().watched.last().unwrap(), &["INBOX"]);
    fake.script().folder_pages.push_back(Ok(Changes {
        changes: vec![],
        more: false,
        cursor: SyncCursor("done".into()),
        unopened: Vec::new(),
    }));
    t.engine.select_folder(t.account, Some("SENT".into()));
    t.engine
        .folder_page(t.account, "SENT".into(), None)
        .await
        .unwrap();
    run_for(1).await;
    assert_eq!(fake.script().watched.last().unwrap(), &["INBOX", "SENT"]);

    let before = syncs(&fake);
    inbox_push.notify_one();
    run_for(1).await;
    assert!(syncs(&fake) > before, "a change in the Inbox syncs");
    assert_eq!(
        fake.script().folder_reads.len(),
        1,
        "the open page is not read"
    );
    assert_eq!(
        fake.script().refreshes,
        0,
        "a push is not a person's refresh"
    );

    t.engine.select_folder(t.account, None);
    run_for(1).await;
    assert_eq!(fake.script().watched.last().unwrap(), &["INBOX"]);
}

/// IDLE on one connection only: the Inbox alone is watched, whatever folder is open.
#[tokio::test(start_paused = true)]
async fn without_many_the_inbox_alone_is_watched() {
    use hyperbox_core::contract::source::Changes;
    use std::sync::Arc;
    let fake = Fake::new(gmail_folders());
    fake.script().folder_push = [("INBOX".to_owned(), Arc::new(tokio::sync::Notify::new()))].into();
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    fake.script().folder_pages.push_back(Ok(Changes {
        changes: vec![],
        more: false,
        cursor: SyncCursor("done".into()),
        unopened: Vec::new(),
    }));
    t.engine.select_folder(t.account, Some("SENT".into()));
    t.engine
        .folder_page(t.account, "SENT".into(), None)
        .await
        .unwrap();
    run_for(1).await;
    assert_eq!(fake.script().watched, [vec!["INBOX".to_owned()]]);
}

/// One stream for the account (JMAP EventSource): the Inbox alone is watched whatever folder
/// is open, and a change syncs the account.
#[tokio::test(start_paused = true)]
async fn an_account_stream_watches_the_inbox_and_syncs_on_a_change() {
    use hyperbox_core::contract::source::Changes;
    use std::sync::Arc;
    let fake = Fake::new(gmail_folders());
    let push = Arc::new(tokio::sync::Notify::new());
    fake.script().folder_push = [("INBOX".to_owned(), push.clone())].into();
    fake.script().push_stream = true;
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    fake.script().folder_pages.push_back(Ok(Changes {
        changes: vec![],
        more: false,
        cursor: SyncCursor("done".into()),
        unopened: Vec::new(),
    }));
    t.engine.select_folder(t.account, Some("SENT".into()));
    t.engine
        .folder_page(t.account, "SENT".into(), None)
        .await
        .unwrap();
    run_for(1).await;
    assert_eq!(fake.script().watched, [vec!["INBOX".to_owned()]]);
    let before = syncs(&fake);
    push.notify_one();
    run_for(1).await;
    assert!(syncs(&fake) > before, "a change syncs the account");
    assert_eq!(
        fake.script().refreshes,
        0,
        "a push is not a person's refresh"
    );
}

/// While the account-wide stream is open, no timed sync runs: the stream says every change.
#[tokio::test(start_paused = true)]
async fn an_open_account_stream_replaces_the_timed_sync() {
    use std::sync::Arc;
    let fake = Fake::new(gmail_folders());
    fake.script().folder_push = [("INBOX".to_owned(), Arc::new(tokio::sync::Notify::new()))].into();
    fake.script().push_stream = true;
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    // The first round, then the timed one that was due before the stream opened.
    run_for(hyperbox_sync::DEFAULT_POLL.as_secs() + 1).await;
    let before = syncs(&fake);
    run_for(hyperbox_sync::DEFAULT_POLL.as_secs() * 3).await;
    assert_eq!(
        syncs(&fake),
        before,
        "no timed sync while the stream is open"
    );
}

/// A person's refresh (`Engine::wake`) asks the source for a full check (contract v14c); the
/// timed poll does not.
#[tokio::test(start_paused = true)]
async fn wake_asks_the_source_to_refresh_and_the_poll_does_not() {
    let fake = Fake::new(gmail_folders());
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    let before = syncs(&fake);
    run_for(hyperbox_sync::DEFAULT_POLL.as_secs() + 1).await;
    assert!(syncs(&fake) > before, "the poll synced");
    assert_eq!(fake.script().refreshes, 0);
    t.engine.wake(t.account);
    run_for(1).await;
    assert_eq!(fake.script().refreshes, 1);
}

#[tokio::test(start_paused = true)]
async fn warm_open_rechecks_cached_members_before_updating_the_folder() {
    use hyperbox_core::contract::source::Changes;
    let fake = Fake::new(gmail_folders());
    fake.page(vec![inbox(5), inbox(6)], "history", false);
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    fake.script().folder_pages.push_back(Ok(Changes {
        changes: vec![inbox(6)],
        cursor: SyncCursor("end".into()),
        more: false,
        unopened: Vec::new(),
    }));
    fake.script().rechecked_changes.push(Change::Folders {
        remote_id: "m5".into(),
        folders: vec!["Label_1".into()],
    });
    t.engine.select_folder(t.account, Some("INBOX".into()));
    t.engine
        .folder_page(t.account, "INBOX".into(), None)
        .await
        .unwrap();
    assert_eq!(fake.script().rechecks, [vec!["m5"]]);
    assert_eq!(t.threads(Query::unified_inbox()).await.len(), 1);
    assert_eq!(t.threads(Query::default()).await.len(), 2);
    assert_eq!(t.find(5).await.1.folders, [t.folder_id("Label_1").await]);
}

#[tokio::test(start_paused = true)]
async fn repeated_partial_page_backs_off_then_finishes_from_checkpoint() {
    let fake = Fake::new(gmail_folders());
    fake.page(vec![inbox(1)], "page", true);
    fake.page(vec![], "page", true);
    fake.page(vec![inbox(2)], "end", false);
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    assert!(matches!(
        t.engine.account_state(t.account),
        Some(AccountState::Offline(Error::Server { .. }))
    ));
    assert_eq!(fake.calls("sync").len(), 2);
    assert_eq!(t.cursor().await, cursor("page"));
    t.engine.wake(t.account);
    run_for(1).await;
    assert_eq!(t.engine.account_state(t.account), Some(AccountState::Idle));
    assert_eq!(t.cursor().await, cursor("end"));
    assert_eq!(t.threads(Query::default()).await.len(), 2);
}

#[tokio::test(start_paused = true)]
async fn server_body_match_opens_as_one_cached_thread_without_advancing_sync() {
    let fake = Fake::new(gmail_folders());
    fake.page(vec![inbox(1)], "checkpoint", false);
    let mut matches = vec![];
    for n in [2, 3] {
        let Change::Summary(mut m) = fake.summary(n, i64::from(n)) else {
            unreachable!()
        };
        m.provider_thread = Some("one conversation".into());
        matches.push(m);
    }
    fake.script().search_page = matches;
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    let query = hyperbox_core::contract::query::parse_search("onlyinbody").unwrap();
    let (hits, filled) = t.engine.search_remote(t.account, &query, 1).await.unwrap();
    assert!(filled);
    assert_eq!(hits.len(), 1);
    assert_eq!(
        t.engine.search_remote(t.account, &query, 10).await.unwrap(),
        (hits.clone(), false)
    );
    assert_eq!(fake.script().search_headers, ["m2", "m3"]);
    let other = hyperbox_core::contract::query::parse("another body match").unwrap();
    assert_eq!(
        t.engine.search_remote(t.account, &other, 10).await.unwrap(),
        (hits.clone(), false)
    );
    assert_eq!(fake.calls("search").len(), 3);
    assert_eq!(fake.script().search_headers, ["m2", "m3"]);
    assert_eq!(t.cursor().await, cursor("checkpoint"));
    assert!(t.threads(query).await.is_empty());
    assert_eq!(t.find(2).await.0, hits[0]);
    assert!(
        t.engine
            .read(move |s| s.body_missing(t.account, "m2"))
            .await
            .unwrap()
    );
    t.engine.fetch_bodies(hits[0]).await.unwrap();
    assert!(
        !t.engine
            .read(move |s| s.body_missing(t.account, "m2"))
            .await
            .unwrap()
    );
}

#[tokio::test(start_paused = true)]
async fn server_search_cache_shares_downloads_and_survives_an_offline_restart() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new(gmail_folders());
    let Change::Summary(hit) = fake.summary(7, 7) else {
        unreachable!()
    };
    fake.script().search_page.push(hit);
    let t = setup_on(gmail_account(), fake.clone(), file_store(&dir)).await;
    t.start();
    run_for(1).await;
    let query = hyperbox_core::contract::query::parse_search("onlyinbody").unwrap();
    let (a, b) = tokio::join!(
        t.engine.search_remote(t.account, &query, 25),
        t.engine.search_remote(t.account, &query, 25)
    );
    let hits = a.unwrap().0;
    assert_eq!(hits.len(), 1);
    assert_eq!(b.unwrap(), (hits.clone(), false));
    assert_eq!(fake.calls("search").len(), 1);
    assert!(t.threads(query.clone()).await.is_empty());
    assert!(
        t.engine
            .cached_search(t.account, &query)
            .await
            .unwrap()
            .unwrap()
            .fresh
    );
    t.engine.shutdown().await;
    let restarted = hyperbox_sync::Engine::open(
        file_store(&dir),
        t.dir.path().join("queue.sqlite3"),
        Duration::ZERO,
    )
    .await
    .unwrap();
    let cached = restarted
        .cached_search(t.account, &query)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(cached.threads, hits);

    assert!(!cached.more);

    restarted
        .start(
            t.account,
            Session::single(fake.clone()),
            Duration::from_secs(3600),
        )
        .unwrap();
    run_for(1).await;
    tokio::time::advance(Duration::from_secs(301)).await;
    fake.script().down = Some(Error::Offline("disconnected".into()));
    assert!(
        restarted
            .search_remote(t.account, &query, 25)
            .await
            .is_err()
    );
    let cached = restarted
        .cached_search(t.account, &query)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(cached.threads, hits);
    assert!(!cached.fresh);

    fake.script().down = None;
    fake.script().search_page.clear();
    assert_eq!(
        restarted
            .search_remote(t.account, &query, 25)
            .await
            .unwrap(),
        (vec![], false)
    );
    let calls = fake.calls("search").len();
    assert_eq!(
        restarted
            .search_remote(t.account, &query, 100)
            .await
            .unwrap(),
        (vec![], false)
    );
    assert_eq!(fake.calls("search").len(), calls);
    assert!(
        restarted
            .cached_search(t.account, &query)
            .await
            .unwrap()
            .unwrap()
            .threads
            .is_empty()
    );
}

/// Two Folders of one account can have the same name. A source knows only the name; the hits
/// belong to the Folder that was open.
#[tokio::test(start_paused = true)]
async fn a_server_search_in_a_folder_asks_for_its_name_and_is_kept_for_this_folder_only() {
    use hyperbox_core::contract::model::FolderId;
    use hyperbox_core::contract::query::{FolderRef, Term};
    let mut folders = imap_folders();
    folders.push(folder("Work/2026", "2026", None));
    folders.push(folder("Home/2026", "2026", None));
    let fake = Fake::new(folders);
    let Change::Summary(mut hit) = fake.summary(7, 7) else {
        unreachable!()
    };
    hit.folders = vec!["Work/2026".into()];
    fake.script().search_page.push(hit);
    let t = setup(imap_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    let work = t.folder_id("Work/2026").await;
    let home = t.folder_id("Home/2026").await;
    let words = || Query::default().and(Term::Text("onlyinbody".into()));
    let within = |folder| words().and(Term::In(folder));

    let (hits, more) = t
        .engine
        .search_remote(t.account, &within(FolderRef::Id(work)), 25)
        .await
        .unwrap();
    assert_eq!((hits.len(), more), (1, false));
    assert_eq!(
        fake.script().searches,
        [within(FolderRef::Name("2026".into()))]
    );
    let cached = |folder| t.engine.cached_search(t.account, folder);
    let of_work = within(FolderRef::Id(work));
    assert_eq!(cached(&of_work).await.unwrap().unwrap().threads, hits);
    let of_home = within(FolderRef::Id(home));
    assert_eq!(cached(&of_home).await.unwrap(), None);

    // The account has no such Folder: no mail can match, so there is nothing to ask.
    let gone = within(FolderRef::Id(FolderId(9_999)));
    assert_eq!(
        t.engine.search_remote(t.account, &gone, 25).await.unwrap(),
        (vec![], false)
    );
    assert_eq!(fake.calls("search").len(), 1);

    // Outside one Folder: its name would also leave out the mail of the other one.
    let mut outside = within(FolderRef::Id(work));
    outside.clauses.last_mut().unwrap().negated = true;
    t.engine
        .search_remote(t.account, &outside, 25)
        .await
        .unwrap();
    assert_eq!(fake.script().searches.last(), Some(&words()));
}

/// Gmail knows a label only by its complete name, so a source gets the path of the Folder, also
/// when the person typed only its own name.
#[tokio::test(start_paused = true)]
async fn a_server_search_asks_for_the_path_of_a_folder() {
    use hyperbox_core::contract::query::{FolderRef, Term};
    let mut folders = gmail_folders();
    for (id, name, parent) in [
        ("Label_90", "Work", None),
        ("Label_91", "Clients", Some("Label_90")),
        ("Label_92", "2026", Some("Label_90")),
        ("Label_93", "Home", None),
        ("Label_94", "2026", Some("Label_93")),
    ] {
        let mut label = folder(id, name, None);
        label.parent = parent.map(str::to_owned);
        folders.push(label);
    }
    let fake = Fake::new(folders);
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    let clients = t.folder_id("Label_91").await;
    let name = |name: &str| FolderRef::Name(name.into());
    for (asked, sent) in [
        (FolderRef::Id(clients), "Work/Clients"),
        (name("work/clients"), "Work/Clients"),
        (name("Clients"), "Work/Clients"),
        (name("Home/2026"), "Home/2026"),
        // Two labels, or none: as the person typed it.
        (name("2026"), "2026"),
        (name("Receipts/2019"), "Receipts/2019"),
    ] {
        let query = |folder| Query::default().and(Term::In(folder));
        t.engine
            .search_remote(t.account, &query(asked.clone()), 25)
            .await
            .unwrap();
        let last = fake.script().searches.last().cloned();
        assert_eq!(last, Some(query(name(sent))), "{asked:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn new_mail_is_a_delivery_after_the_initial_sync_once_across_folder_and_account_reads() {
    use hyperbox_core::contract::source::Changes;
    let fake = Fake::new(gmail_folders());
    let delivered = |n| {
        let Change::Summary(mut mail) = fake.summary(n, 1700000000 + n as i64) else {
            unreachable!()
        };
        mail.arrived = true;
        Change::Summary(mail)
    };
    // Automated Messages arrive too; the notifier applies the account's "Notify me about".
    let automated = |n| {
        let Change::Summary(mut mail) = delivered(n) else {
            unreachable!()
        };
        mail.headers = [
            b"Auto-Submitted: auto-generated\r\n".as_slice(),
            &mail.headers,
        ]
        .concat();
        Change::Summary(mail)
    };
    let arrivals = |events: Vec<Event>| {
        events
            .into_iter()
            .filter_map(|e| match e {
                Event::NewMail { messages, .. } => Some(messages),
                _ => None,
            })
            .flatten()
            .collect::<Vec<_>>()
    };
    fake.page(vec![delivered(1)], "baseline", false);
    let mut t = setup(imap_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    assert!(arrivals(t.events()).is_empty(), "first sync stays quiet");

    let changes = vec![delivered(1), fake.summary(2, 1500000000), delivered(3)];
    fake.script().folder_pages.push_back(Ok(Changes {
        changes,
        cursor: SyncCursor("folder".into()),
        more: false,
        unopened: Vec::new(),
    }));
    t.engine.select_folder(t.account, Some("INBOX".into()));
    t.engine
        .folder_page(t.account, "INBOX".into(), None)
        .await
        .unwrap();
    let third = t.find(3).await.1.id;
    assert_eq!(
        arrivals(t.events()),
        [(third, Some(1700000003))],
        "foreground IDLE delivery skips history and known headers"
    );

    fake.page(
        vec![
            delivered(3),
            delivered(4),
            automated(8),
            new(5, &["Label_1"], Flags::default(), None),
            new(
                6,
                &["INBOX"],
                Flags {
                    seen: true,
                    ..Flags::default()
                },
                None,
            ),
        ],
        "next",
        false,
    );
    t.engine.wake(t.account);
    run_for(1).await;
    let fourth = t.find(4).await.1.id;
    let eighth = t.find(8).await.1;
    assert!(eighth.automated);
    assert_eq!(
        arrivals(t.events()),
        [(fourth, Some(1700000004)), (eighth.id, Some(1700000008))],
        "committed Inbox deliveries, people and automated"
    );

    fake.script()
        .pages
        .push_back(Err(Error::CursorExpired("expired".into())));
    fake.page(vec![delivered(7)], "new-baseline", false);
    t.engine.wake(t.account);
    run_for(1).await;
    assert!(arrivals(t.events()).is_empty(), "rescan stays quiet");
}
