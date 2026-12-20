//! `connect` (contract v14b): the capabilities after sign-in, and the STATUS check of a server
//! without CONDSTORE (`DeltaKind::FullDiff`). A skipped mailbox that did change is mail loss
//! from the person's view, so every way a mailbox can change is tested against the check.
//! The age of the last full check moves with a fake clock.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use hyperbox_conformance::servers::message;
use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::Flags;
use hyperbox_core::contract::source::{
    Change, DeltaKind, MailCapabilities, MailSource, PushKind, SyncCursor,
};

use crate::imap::{PLAIN, World, new_messages, subject, sync_all};

/// 2026-11-19 12:00 UTC, moved only by the test.
pub(crate) struct FakeClock(AtomicU64);

impl FakeClock {
    pub(crate) const START: u64 = 1_795_089_600;

    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self(AtomicU64::new(Self::START)))
    }

    pub(crate) fn set(&self, secs: u64) {
        self.0.store(secs, Ordering::Relaxed);
    }
}

impl hyperbox_imap::Clock for FakeClock {
    fn now(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

async fn capabilities(server: &[&str], gmail: bool) -> MailCapabilities {
    let world = World::new(server).await;
    let source = if gmail {
        world.source().with_gmail_extensions()
    } else {
        world.source()
    };
    source.connect().await.unwrap()
}

#[tokio::test]
async fn capabilities_come_from_capability_after_sign_in() {
    let plain = capabilities(&[], false).await;
    assert_eq!(
        plain,
        MailCapabilities {
            moves: false,
            object_ids: false,
            delta: DeltaKind::FullDiff,
            push: PushKind::None,
            server_search: true,
            draft_mirror: true,
            body_on_demand: true,
        }
    );
    assert!(capabilities(&["UIDPLUS"], false).await.moves);
    assert!(capabilities(&["MOVE"], false).await.moves);
    assert_eq!(
        capabilities(&["CONDSTORE"], false).await.delta,
        DeltaKind::Modseq
    );
    let qresync = &["CONDSTORE", "QRESYNC", "ENABLE"];
    assert_eq!(capabilities(qresync, false).await.delta, DeltaKind::Qresync);
    // QRESYNC that cannot be enabled is CONDSTORE only.
    assert_eq!(
        capabilities(&["CONDSTORE", "QRESYNC"], false).await.delta,
        DeltaKind::Modseq
    );
    // Without limits the source keeps one IDLE connection (`limits.rs` has the caps).
    assert_eq!(
        capabilities(&["IDLE"], false).await.push,
        PushKind::Idle { many: false }
    );
    // OBJECTID alone: the source's ids are still mailbox UIDs, which change on a move.
    assert!(!capabilities(&["OBJECTID"], false).await.object_ids);
    assert!(
        capabilities(&["X-GM-EXT-1", "CONDSTORE"], true)
            .await
            .object_ids
    );
    // Gmail's extensions without Gmail mode: the ids are mailbox UIDs.
    assert!(
        !capabilities(&["X-GM-EXT-1", "CONDSTORE"], false)
            .await
            .object_ids
    );
}

#[tokio::test]
async fn connect_failures_are_errors_of_their_kind() {
    let world = World::new(PLAIN).await;
    let refused = world.source_with(hyperbox_conformance::servers::password("wrong"));
    assert!(matches!(refused.connect().await, Err(Error::Auth(_))));
    world.imap.lock().greeting = "* BYE too many connections".into();
    let result = world.source().connect().await;
    assert!(
        result.as_ref().is_err_and(Error::is_transient),
        "{result:?}"
    );
}

/// INBOX with two messages and Archive with one, synced to the end at `FakeClock::START`.
async fn synced() -> (World, hyperbox_imap::ImapSource, SyncCursor, Arc<FakeClock>) {
    synced_in(None).await
}

/// `synced`, with a sync window of `window` days.
async fn synced_in(
    window: Option<u32>,
) -> (World, hyperbox_imap::ImapSource, SyncCursor, Arc<FakeClock>) {
    let world = World::new(PLAIN).await;
    {
        let mut s = world.imap.lock();
        for (n, day) in [(1, "01"), (2, "02")] {
            s.append(
                "INBOX",
                &message(&format!("{n}@example.com"), &format!("in{n}")),
                &format!("{day}-Nov-2026 10:00:00 +0000"),
                &[],
            );
        }
        s.append(
            "Archive",
            &message("3@example.com", "kept"),
            "03-Nov-2026 10:00:00 +0000",
            &[],
        );
    }
    let clock = FakeClock::new();
    let source = world.source().with_clock(clock.clone());
    let source = match window {
        Some(days) => source.with_window(days),
        None => source,
    };
    let (_, cursor) = sync_all(&source, None, 10).await;
    world.imap.lock().log.clear();
    (world, source, cursor, clock)
}

/// The mailboxes that the scan diffed: an EXAMINE right before a flag fetch of every UID.
/// Other EXAMINEs check the selected mailbox, fetch headers or look for copies by Message-ID.
fn opened(world: &World) -> Vec<String> {
    let log = world.imap.lock().log.clone();
    log.windows(2)
        .filter(|w| w[0].starts_with("EXAMINE ") && w[1].ends_with(":* (UID FLAGS)"))
        .map(|w| w[0].clone())
        .collect()
}

#[tokio::test]
async fn full_diff_skips_folders_whose_status_is_unchanged() {
    let (world, source, cursor, _) = synced().await;
    let (calls, cursor) = sync_all(&source, Some(cursor), 10).await;
    assert_eq!(calls.concat(), []);
    assert_eq!(
        world.imap.lock().logged("STATUS").len(),
        3,
        "one per mailbox, but none for the selected one"
    );
    assert_eq!(opened(&world), Vec::<String>::new());
    assert!(world.imap.lock().logged("UID FETCH").is_empty());

    // New mail in Archive opens Archive only.
    world.imap.lock().log.clear();
    world.imap.lock().append(
        "Archive",
        &message("4@example.com", "new"),
        "04-Nov-2026 10:00:00 +0000",
        &[],
    );
    let (calls, cursor) = sync_all(&source, Some(cursor), 10).await;
    let changes = calls.concat();
    let new = new_messages(&changes);
    assert_eq!(new.len(), 1, "{changes:?}");
    assert_eq!(subject(new[0]), "new");
    assert_eq!(opened(&world), ["EXAMINE Archive"]);

    // The scan that found it is complete: the next round skips Archive again.
    world.imap.lock().log.clear();
    let (calls, _) = sync_all(&source, Some(cursor), 10).await;
    assert_eq!(calls.concat(), []);
    assert_eq!(opened(&world), Vec::<String>::new());
}

#[tokio::test]
async fn full_diff_rescans_a_folder_whose_uidnext_moved_with_the_same_count() {
    let (world, source, cursor, _) = synced().await;
    {
        let mut s = world.imap.lock();
        s.expunge("INBOX", 1);
        s.append(
            "INBOX",
            &message("5@example.com", "swap"),
            "05-Nov-2026 10:00:00 +0000",
            &[],
        );
        assert_eq!(
            s.mailbox("INBOX").messages.len(),
            2,
            "the count is unchanged"
        );
    }
    let (calls, _) = sync_all(&source, Some(cursor), 10).await;
    let changes = calls.concat();
    assert!(changes.contains(&Change::Deleted {
        remote_id: "INBOX/101:1".into()
    }));
    let new = new_messages(&changes);
    assert_eq!(new.len(), 1, "{changes:?}");
    assert_eq!(subject(new[0]), "swap");
}

#[tokio::test]
async fn full_diff_rescans_a_folder_whose_count_fell() {
    let (world, source, cursor, _) = synced().await;
    world.imap.lock().expunge("INBOX", 2);
    let (calls, _) = sync_all(&source, Some(cursor), 10).await;
    assert_eq!(
        calls.concat(),
        [Change::Deleted {
            remote_id: "INBOX/101:2".into()
        }]
    );
}

#[tokio::test]
async fn full_diff_rescans_when_status_reports_a_new_highestmodseq() {
    let (world, source, cursor, _) = synced().await;
    {
        let mut s = world.imap.lock();
        // Not in CAPABILITY, but in the STATUS answer: a flag change shows in it.
        s.status_modseq = true;
        s.set_flags("INBOX", 1, &["\\Seen"]);
    }
    let (calls, _) = sync_all(&source, Some(cursor), 10).await;
    assert!(calls.concat().contains(&Change::Flags {
        remote_id: "INBOX/101:1".into(),
        flags: Flags {
            seen: true,
            ..Flags::default()
        },
    }));
}

#[tokio::test]
async fn full_diff_opens_a_folder_when_status_cannot_tell() {
    let (world, source, cursor, _) = synced().await;
    world.imap.lock().status_partial = true;
    world.imap.lock().append(
        "INBOX",
        &message("6@example.com", "partial"),
        "06-Nov-2026 10:00:00 +0000",
        &[],
    );
    let (calls, cursor) = sync_all(&source, Some(cursor), 10).await;
    assert_eq!(subject(new_messages(&calls.concat())[0]), "partial");
    let examined = world.imap.lock().logged("EXAMINE");
    for path in ["INBOX", "Archive", "Sent", "Trash"] {
        assert!(examined.contains(&format!("EXAMINE {path}")), "{path}");
    }
    // EXAMINE gives the true answer: only INBOX changed.
    assert_eq!(opened(&world), ["EXAMINE INBOX"]);

    // A refused STATUS opens the mailbox too.
    {
        let mut s = world.imap.lock();
        s.status_partial = false;
        s.fail_next("STATUS", "NO [CANNOT] status is off");
        s.append(
            "INBOX",
            &message("7@example.com", "refused"),
            "07-Nov-2026 10:00:00 +0000",
            &[],
        );
        s.log.clear();
    }
    let (calls, _) = sync_all(&source, Some(cursor), 10).await;
    assert_eq!(subject(new_messages(&calls.concat())[0]), "refused");
    assert_eq!(opened(&world), ["EXAMINE INBOX"]);
}

#[tokio::test]
async fn full_diff_cut_at_status_keeps_the_change_for_the_next_round() {
    let (world, source, cursor, _) = synced().await;
    {
        let mut s = world.imap.lock();
        s.append(
            "Archive",
            &message("8@example.com", "after the cut"),
            "08-Nov-2026 10:00:00 +0000",
            &[],
        );
        // INBOX answers, then the connection drops at Archive's STATUS.
        s.fail_after("STATUS", 1, "* BYE the server is shutting down");
    }
    let result = source.sync(Some(&cursor), 10).await;
    assert!(
        result.as_ref().is_err_and(Error::is_transient),
        "{result:?}"
    );
    // The engine keeps the old cursor; the next round still finds the new mail.
    let (calls, _) = sync_all(&source, Some(cursor), 10).await;
    assert_eq!(subject(new_messages(&calls.concat())[0]), "after the cut");
}

/// The cursor without the check times, as from before they were kept.
fn without_check_times(cursor: &SyncCursor) -> SyncCursor {
    let mut json: serde_json::Value = serde_json::from_str(&cursor.0).unwrap();
    for folder in json["folders"].as_array_mut().unwrap() {
        folder.as_object_mut().unwrap().remove("checked");
    }
    SyncCursor(json.to_string())
}

/// The time of the last full check of `path` in the cursor.
fn checked(cursor: &SyncCursor, path: &str) -> Option<u64> {
    let json: serde_json::Value = serde_json::from_str(&cursor.0).unwrap();
    json["folders"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["path"] == path)
        .unwrap_or_else(|| panic!("{path} is in the cursor"))["checked"]
        .as_u64()
}

/// Freezes the STATUS of INBOX and appends a mail behind it.
fn hide_new_mail_in_inbox(world: &World) {
    let mut s = world.imap.lock();
    let inbox = s.mailbox("INBOX");
    let frozen = ("INBOX".to_owned(), inbox.uidnext, inbox.messages.len());
    s.stale_status.push(frozen);
    s.append(
        "INBOX",
        &message("9@example.com", "behind the cache"),
        "09-Nov-2026 10:00:00 +0000",
        &[],
    );
}

#[tokio::test]
async fn a_stale_status_hides_changes_for_at_most_fifteen_minutes() {
    let (world, source, cursor, clock) = synced().await;
    // The server answers STATUS from a cache that does not move.
    hide_new_mail_in_inbox(&world);
    // A flag changed on another device shows in no STATUS item.
    world.imap.lock().set_flags("Archive", 1, &["\\Seen"]);

    // Within 15 minutes of the last full check, both mailboxes are skipped.
    clock.set(FakeClock::START + 14 * 60 + 59);
    let (calls, cursor) = sync_all(&source, Some(cursor), 10).await;
    assert_eq!(calls.concat(), []);
    assert_eq!(opened(&world), Vec::<String>::new());
    assert_eq!(
        world.imap.lock().logged("STATUS").len(),
        3,
        "one per mailbox, but none for the selected one"
    );

    // At 15 minutes every mailbox gets a full check again.
    world.imap.lock().log.clear();
    clock.set(FakeClock::START + 15 * 60);
    let (calls, cursor) = sync_all(&source, Some(cursor), 10).await;
    let changes = calls.concat();
    assert_eq!(subject(new_messages(&changes)[0]), "behind the cache");
    assert!(
        changes.contains(&Change::Flags {
            remote_id: "Archive/102:1".into(),
            flags: Flags {
                seen: true,
                ..Flags::default()
            },
        }),
        "{changes:?}"
    );
    assert!(
        world.imap.lock().logged("STATUS").is_empty(),
        "no check is recent"
    );

    // That check is recent and the cache caught up: the next round skips again.
    {
        let mut s = world.imap.lock();
        s.stale_status.clear();
        s.log.clear();
    }
    let (calls, _) = sync_all(&source, Some(cursor), 10).await;
    assert_eq!(calls.concat(), []);
    assert_eq!(opened(&world), Vec::<String>::new());
}

#[tokio::test]
async fn a_cursor_without_check_times_scans_every_mailbox_once() {
    let (world, source, cursor, _) = synced().await;
    let (calls, cursor) = sync_all(&source, Some(without_check_times(&cursor)), 10).await;
    assert_eq!(calls.concat(), []);
    {
        let s = world.imap.lock();
        assert!(s.logged("STATUS").is_empty());
        assert_eq!(s.logged("EXAMINE").len(), 4, "every mailbox is opened");
        assert_eq!(
            s.logged("UID FETCH").len(),
            2,
            "a flag diff per mailbox with mail"
        );
    }
    world.imap.lock().log.clear();
    let (calls, _) = sync_all(&source, Some(cursor), 10).await;
    assert_eq!(calls.concat(), []);
    assert_eq!(
        world.imap.lock().logged("STATUS").len(),
        3,
        "not the selected one"
    );
    assert!(world.imap.lock().logged("UID FETCH").is_empty());
}

#[tokio::test]
async fn status_is_not_sent_to_the_selected_mailbox() {
    let (world, source, cursor, _) = synced().await;
    world.imap.lock().append(
        "Archive",
        &message("10@example.com", "first"),
        "10-Nov-2026 10:00:00 +0000",
        &[],
    );
    let (_, cursor) = sync_all(&source, Some(cursor), 10).await;
    // The round ended with a mailbox selected on the kept connection.
    let selected = {
        let s = world.imap.lock();
        let last = s.logged("EXAMINE").pop().unwrap();
        last.strip_prefix("EXAMINE ").unwrap().to_owned()
    };
    {
        let mut s = world.imap.lock();
        s.log.clear();
        s.append(
            &selected,
            &message("11@example.com", "second"),
            "11-Nov-2026 10:00:00 +0000",
            &[],
        );
    }
    let (calls, _) = sync_all(&source, Some(cursor), 10).await;
    assert_eq!(subject(new_messages(&calls.concat())[0]), "second");
    let log = world.imap.lock().log.clone();
    assert!(
        !log.iter()
            .any(|l| l.starts_with(&format!("STATUS {selected} "))),
        "{selected} is selected: {log:?}"
    );
    assert_eq!(
        log.iter().position(|l| *l == format!("EXAMINE {selected}")),
        log.iter().position(|l| l.starts_with("EXAMINE ")),
        "{selected} is examined first: {log:?}"
    );
}

#[tokio::test]
async fn a_clock_that_jumps_back_cannot_skip_forever() {
    let (world, source, cursor, clock) = synced().await;
    hide_new_mail_in_inbox(&world);
    // NTP moves the clock back: every check time in the cursor is in the future.
    for back in [60, 365 * 24 * 60 * 60] {
        world.imap.lock().log.clear();
        let now = FakeClock::START - back;
        clock.set(now);
        let (calls, after) = sync_all(&source, Some(cursor.clone()), 10).await;
        assert_eq!(
            subject(new_messages(&calls.concat())[0]),
            "behind the cache",
            "{back} s back"
        );
        assert!(
            world.imap.lock().logged("STATUS").is_empty(),
            "a check time in the future is not recent ({back} s back)"
        );
        for path in ["INBOX", "Archive", "Sent", "Trash"] {
            assert_eq!(checked(&after, path), Some(now), "{path}, {back} s back");
        }
    }
}

#[tokio::test]
async fn a_cut_scan_leaves_the_check_time() {
    let (world, source, cursor, clock) = synced().await;
    {
        let mut s = world.imap.lock();
        for n in 4..7 {
            s.append(
                "INBOX",
                &message(&format!("{n}@example.com"), &format!("new{n}")),
                &format!("1{n}-Nov-2026 10:00:00 +0000"),
                &[],
            );
        }
    }
    let later = FakeClock::START + 20 * 60;
    clock.set(later);
    let page = source.sync(Some(&cursor), 1).await.unwrap();
    assert!(page.more, "two new mails wait");
    assert_eq!(
        checked(&page.cursor, "INBOX"),
        Some(FakeClock::START),
        "INBOX was cut"
    );
    assert_eq!(checked(&page.cursor, "Archive"), Some(later), "complete");

    let (calls, cursor) = sync_all(&source, Some(page.cursor), 1).await;
    assert_eq!(new_messages(&calls.concat()).len(), 2);
    assert_eq!(
        checked(&cursor, "INBOX"),
        Some(later),
        "complete at the end"
    );
}

/// A person's refresh (contract v14c) opens every mailbox in the next sync, though the last
/// full check is recent. The timed rounds after it skip again, and a refresh in a round that
/// fails is kept for the next one.
#[tokio::test]
async fn a_refresh_checks_every_mailbox_in_full_once() {
    let (world, source, cursor, clock) = synced().await;
    hide_new_mail_in_inbox(&world);
    world.imap.lock().set_flags("Archive", 1, &["\\Seen"]);
    let read_elsewhere = Change::Flags {
        remote_id: "Archive/102:1".into(),
        flags: Flags {
            seen: true,
            ..Flags::default()
        },
    };

    // A timed round inside 15 minutes skips both mailboxes.
    clock.set(FakeClock::START + 5 * 60);
    let (calls, cursor) = sync_all(&source, Some(cursor), 10).await;
    assert_eq!(calls.concat(), []);

    // The refresh survives a round that is cut at its first command.
    source.refresh();
    world
        .imap
        .lock()
        .fail_next("LIST", "* BYE the server is shutting down");
    let cut = source.sync(Some(&cursor), 10).await;
    assert!(cut.as_ref().is_err_and(Error::is_transient), "{cut:?}");

    world.imap.lock().log.clear();
    let (calls, cursor) = sync_all(&source, Some(cursor), 10).await;
    let changes = calls.concat();
    assert_eq!(subject(new_messages(&changes)[0]), "behind the cache");
    assert!(changes.contains(&read_elsewhere), "{changes:?}");
    assert!(world.imap.lock().logged("STATUS").is_empty());

    // The cache caught up: the next timed round skips again.
    {
        let mut s = world.imap.lock();
        s.stale_status.clear();
        s.log.clear();
    }
    let (calls, _) = sync_all(&source, Some(cursor), 10).await;
    assert_eq!(calls.concat(), []);
    assert_eq!(opened(&world), Vec::<String>::new());
}

/// The engine drops a running `sync` when a person's read needs the connection. A refresh that
/// such a call took is still done by the next call.
#[tokio::test]
async fn a_refresh_survives_a_dropped_sync() {
    let (world, source, cursor, clock) = synced().await;
    hide_new_mail_in_inbox(&world);
    clock.set(FakeClock::START + 5 * 60);
    source.refresh();

    let (resume, held) = tokio::sync::oneshot::channel();
    world.imap.lock().pause = Some(("LIST".into(), held));
    {
        let mut call = std::pin::pin!(source.sync(Some(&cursor), 10));
        let at_list = async {
            while world.imap.lock().pause.is_some() {
                let poll = tokio::time::timeout(Duration::from_millis(5), &mut call).await;
                assert!(poll.is_err(), "the call waits at LIST");
            }
        };
        tokio::time::timeout(Duration::from_secs(2), at_list)
            .await
            .unwrap();
    }
    drop(resume);

    world.imap.lock().log.clear();
    let (calls, _) = sync_all(&source, Some(cursor), 10).await;
    assert_eq!(
        subject(new_messages(&calls.concat())[0]),
        "behind the cache"
    );
    assert!(world.imap.lock().logged("STATUS").is_empty());
}

/// While a wider sync window drains one mailbox, a call defers the others. A refresh in that
/// time is done only by a call that scanned every mailbox.
#[tokio::test]
async fn a_refresh_during_a_window_drain_waits_for_every_mailbox() {
    let (world, _, cursor, clock) = synced_in(Some(30)).await;
    let source = world.source().with_clock(clock.clone()).with_window(60);
    clock.set(FakeClock::START + 5 * 60);
    let first = source.sync(Some(&cursor), 10).await.unwrap();
    assert!(first.more, "the other mailboxes wait for the drain");
    assert_eq!(opened(&world), ["EXAMINE INBOX"]);

    hide_new_mail_in_inbox(&world);
    source.refresh();
    let draining = source.sync(Some(&first.cursor), 10).await.unwrap();
    assert!(draining.more);
    assert!(new_messages(&draining.changes).is_empty(), "INBOX waits");

    let (calls, _) = sync_all(&source, Some(draining.cursor), 10).await;
    assert_eq!(
        subject(new_messages(&calls.concat())[0]),
        "behind the cache"
    );
}
