//! The engine on `ImapSource` and a fake IMAP server: a queued move whose mailbox UID is gone
//! when it is sent (contract v13, docs/adr/0016 D3). No network, no real accounts.

use std::sync::Arc;
use std::time::Duration;

use hyperbox_conformance::engine::{action_failed, imap_account};
use hyperbox_conformance::imap::{FakeImap, PASSWORD};
use hyperbox_conformance::servers::{
    Mode, closed_port, message, password, settings, source, submission,
};
use hyperbox_conformance::store::file_store;
use hyperbox_conformance::tls::localhost;
use hyperbox_core::contract::model::{AccountId, FlagChanges, FolderId, MessageMeta};
use hyperbox_core::contract::query::parse;
use hyperbox_core::contract::session::Session;
use hyperbox_sync::{DEFAULT_POLL, Engine, Event};
use tempfile::TempDir;
use tokio::sync::broadcast::{Receiver, error::TryRecvError};

async fn open(dir: &TempDir) -> Engine {
    Engine::open(
        file_store(dir),
        dir.path().join("queue.sqlite3"),
        Duration::ZERO,
    )
    .await
    .unwrap()
}

/// Every stored Message of the Account, by `remote_id`.
async fn stored(engine: &Engine, account: AccountId) -> Vec<MessageMeta> {
    engine
        .read(move |s| {
            let remote = s.remote_ids(account)?;
            let mut rows = Vec::new();
            for thread in s.threads_for_remote(account, &remote)? {
                rows.extend(s.thread(thread)?.into_iter().map(|(m, _)| m));
            }
            rows.sort_by(|a, b| a.remote_id.cmp(&b.remote_id));
            rows.dedup_by(|a, b| a.remote_id == b.remote_id);
            Ok(rows)
        })
        .await
        .unwrap()
}

async fn folder(engine: &Engine, account: AccountId, remote_id: &str) -> FolderId {
    let remote_id = remote_id.to_owned();
    engine
        .read(move |s| s.folders(account))
        .await
        .unwrap()
        .into_iter()
        .find(|f| f.remote_id == remote_id)
        .unwrap()
        .id
}

/// Waits for `done`, and wakes the Account so a back-off after a cut-off does not slow the test.
async fn until<F: Future<Output = bool>>(
    what: &str,
    engine: &Engine,
    account: AccountId,
    mut done: impl FnMut() -> F,
) {
    tokio::time::timeout(Duration::from_secs(20), async {
        while !done().await {
            engine.wake(account);
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out: {what}"));
}

fn drain(events: &mut Receiver<Event>) -> Vec<Event> {
    let mut out = Vec::new();
    loop {
        match events.try_recv() {
            Ok(event) => out.push(event),
            Err(TryRecvError::Lagged(_)) => continue,
            Err(_) => return out,
        }
    }
}

/// What the person does offline to the message in Projects.
#[derive(Clone, Copy)]
enum Offline {
    Archive,
    Trash,
}

/// How another client makes the old mailbox UID go.
#[derive(Clone, Copy)]
enum Gone {
    /// It moves the message and deletes Projects (SELECT gives NO).
    Folder,
    /// It moves the message and Projects gets a new UIDVALIDITY.
    Uidvalidity,
}

/// The person moves a message out of Projects while offline. Meanwhile another client moves it
/// to the same place and its mailbox UID goes. Back online, the app quits while the move is on
/// its way, with a star queued after it. After a restart on the old cursor the move finds no
/// mailbox UID: the IMAP source answers `Applied::Unknown`, the engine holds the star with the
/// Message-ID header, and the next sync finds the moved copy, so the star reaches it and no
/// action is reported lost.
async fn held_until_rematch(offline: Offline, gone: Gone) {
    let (to, validity) = match offline {
        Offline::Archive => ("Archive", 102),
        Offline::Trash => ("Trash", 104),
    };
    let tls = localhost();
    let imap = FakeImap::start(Mode::Tls, &tls, &["UIDPLUS", "MOVE"]).await;
    {
        let mut s = imap.lock();
        s.add_mailbox("INBOX", &[], 101);
        s.add_mailbox("Archive", &["\\Archive"], 102);
        s.add_mailbox("Trash", &["\\Trash"], 104);
        s.add_mailbox("Projects", &[], 105);
        s.append(
            "Projects",
            &message("m1@example.com", "Plans"),
            "01-Nov-2026 10:00:00 +0000",
            &[],
        );
    }
    let servers = settings((imap.address, Mode::Tls), (closed_port(), Mode::Tls));
    let session = Session {
        mail: Arc::new(source(servers.clone(), password(PASSWORD), &tls)),
        submit: Arc::new(submission(&servers, password(PASSWORD), &tls)),
        calendar: None,
    };
    let dir = tempfile::tempdir().unwrap();

    // First run: the message syncs, then the app quits.
    let engine = open(&dir).await;
    let id = engine.add_account(imap_account()).await.unwrap();
    engine.start(id, session.clone(), DEFAULT_POLL).unwrap();
    until("first sync", &engine, id, || async {
        stored(&engine, id).await.len() == 1
    })
    .await;
    engine.shutdown().await;

    // Offline: the action changes only the store and the queue.
    let engine = open(&dir).await;
    let [moved] = stored(&engine, id).await.try_into().unwrap();
    assert_eq!(moved.remote_id, "Projects/105:1");
    let thread = engine
        .read(move |s| Ok(s.threads_for_remote(id, &["Projects/105:1".into()])?[0]))
        .await
        .unwrap();
    let destination = folder(&engine, id, to).await;
    match offline {
        Offline::Archive => {
            let projects = folder(&engine, id, "Projects").await;
            engine
                .move_to(thread, vec![destination], vec![projects])
                .await
                .unwrap();
        }
        Offline::Trash => engine.trash(thread).await.unwrap(),
    }
    engine.shutdown().await;

    // Meanwhile another client moves the message, and its mailbox UID goes.
    let (release, paused) = tokio::sync::oneshot::channel();
    {
        let mut s = imap.lock();
        s.copy("Projects", 1, to);
        match gone {
            Gone::Folder => s.mailboxes.retain(|m| m.path != "Projects"),
            Gone::Uidvalidity => {
                s.expunge("Projects", 1);
                s.mailbox("Projects").uidvalidity = 106;
            }
        }
        s.pause = Some(("SELECT Projects".into(), paused));
    }

    // Back online, the action is on its way when the person stars the message; then the app
    // quits before the server answers.
    let engine = open(&dir).await;
    engine.start(id, session.clone(), DEFAULT_POLL).unwrap();
    until("the action is in flight", &engine, id, || async {
        imap.lock().pause.is_none()
    })
    .await;
    let star = FlagChanges {
        starred: Some(true),
        ..FlagChanges::default()
    };
    engine.set_flags(moved.id, star).await.unwrap();
    engine.shutdown().await;
    drop(release);

    // Restart on the cursor of the first run: the action finds no mailbox UID.
    let engine = open(&dir).await;
    let mut events = engine.events();
    engine.start(id, session.clone(), DEFAULT_POLL).unwrap();
    until("the star reaches the moved copy", &engine, id, || async {
        imap.lock()
            .flags_of(to, 1)
            .contains(&"\\Flagged".to_owned())
    })
    .await;
    let new_id = format!("{to}/{validity}:1");
    until("the store follows the server", &engine, id, || async {
        let rows = stored(&engine, id).await;
        rows.len() == 1 && rows[0].remote_id == new_id
    })
    .await;
    let [kept] = stored(&engine, id).await.try_into().unwrap();
    assert!(kept.flags.starred);
    assert_eq!(kept.folders, [destination]);
    assert!(!action_failed(&drain(&mut events)));
    engine.shutdown().await;
}

#[tokio::test]
async fn imap_not_found_on_move_holds_header_until_rematch() {
    held_until_rematch(Offline::Archive, Gone::Folder).await;
}

#[tokio::test]
async fn imap_not_found_on_trash_holds_header_until_rematch() {
    held_until_rematch(Offline::Trash, Gone::Folder).await;
}

#[tokio::test]
async fn imap_new_uidvalidity_on_move_holds_header_until_rematch() {
    held_until_rematch(Offline::Archive, Gone::Uidvalidity).await;
}

#[tokio::test]
async fn imap_new_uidvalidity_on_trash_holds_header_until_rematch() {
    held_until_rematch(Offline::Trash, Gone::Uidvalidity).await;
}

/// The server refuses to open the Inbox while the person archives (a plain NO, the mailbox is
/// still there). The archive must reach the server at the next try, not end as if it was done.
#[tokio::test]
async fn an_archive_refused_at_the_select_reaches_the_server_later() {
    let tls = localhost();
    let imap = FakeImap::start(Mode::Tls, &tls, &["UIDPLUS", "MOVE"]).await;
    {
        let mut s = imap.lock();
        s.add_mailbox("INBOX", &[], 101);
        s.add_mailbox("Archive", &["\\Archive"], 102);
        s.append(
            "INBOX",
            &message("m1@example.com", "Plans"),
            "01-Nov-2026 10:00:00 +0000",
            &[],
        );
    }
    let servers = settings((imap.address, Mode::Tls), (closed_port(), Mode::Tls));
    let session = Session {
        mail: Arc::new(source(servers.clone(), password(PASSWORD), &tls)),
        submit: Arc::new(submission(&servers, password(PASSWORD), &tls)),
        calendar: None,
    };
    let dir = tempfile::tempdir().unwrap();
    let engine = open(&dir).await;
    let id = engine.add_account(imap_account()).await.unwrap();
    engine.start(id, session, DEFAULT_POLL).unwrap();
    until("first sync", &engine, id, || async {
        stored(&engine, id).await.len() == 1
    })
    .await;

    imap.lock().fail_next(
        "SELECT INBOX",
        "NO User is authenticated but not connected.",
    );
    let mut events = engine.events();
    let thread = engine
        .read(move |s| Ok(s.threads_for_remote(id, &["INBOX/101:1".into()])?[0]))
        .await
        .unwrap();
    engine.archive(thread).await.unwrap();
    until("the archive reaches the server", &engine, id, || async {
        imap.lock().uids("Archive").len() == 1
    })
    .await;
    assert!(imap.lock().uids("INBOX").is_empty());
    assert!(!action_failed(&drain(&mut events)));
    engine.shutdown().await;
}

/// A full sync resumed from a cursor that still has to deliver mail, with one UID whose
/// Message-ID the server never returns. The sync must finish, keep every local message, and
/// still send a star that was queued on one of them.
#[tokio::test]
async fn a_stuck_uid_during_a_full_sync_keeps_local_mail_and_a_queued_star() {
    let tls = localhost();
    let imap = FakeImap::start(Mode::Tls, &tls, &["UIDPLUS"]).await;
    {
        let mut server = imap.lock();
        server.add_mailbox("INBOX", &[], 101);
        server.add_mailbox("Archive", &["\\Archive"], 102);
        for n in 1..=4 {
            server.append(
                "INBOX",
                &message(&format!("{n}@example.com"), &format!("m{n}")),
                "01-Nov-2026 10:00:00 +0000",
                &[],
            );
        }
    }
    let servers = settings((imap.address, Mode::Tls), (closed_port(), Mode::Tls));
    let session = Session {
        mail: Arc::new(source(servers.clone(), password(PASSWORD), &tls)),
        submit: Arc::new(submission(&servers, password(PASSWORD), &tls)),
        calendar: None,
    };
    let dir = tempfile::tempdir().unwrap();
    let engine = open(&dir).await;
    let id = engine.add_account(imap_account()).await.unwrap();
    engine.start(id, session.clone(), DEFAULT_POLL).unwrap();
    until("first sync", &engine, id, || async {
        stored(&engine, id).await.len() == 4
    })
    .await;
    engine.shutdown().await;

    let mail_db = dir.path().join("mail.sqlite3");
    let queue_db = dir.path().join("queue.sqlite3");
    let cursor = account_cursor(&mail_db, id.0);
    let cursor = inbox_knows_only_the_first_uid(&cursor);
    write_account_cursor(&mail_db, id.0, &cursor);
    remember_full_sync(&queue_db, id.0, &cursor, &["INBOX/101:1"]);
    imap.lock().message("INBOX", 1).stuck_message_id = true;

    let engine = open(&dir).await;
    let starred = stored(&engine, id)
        .await
        .into_iter()
        .find(|message| message.remote_id == "INBOX/101:4")
        .unwrap();
    engine
        .set_flags(
            starred.id,
            FlagChanges {
                starred: Some(true),
                ..FlagChanges::default()
            },
        )
        .await
        .unwrap();
    let mut events = engine.events();
    engine.start(id, session, DEFAULT_POLL).unwrap();
    tokio::time::timeout(Duration::from_secs(60), async {
        while !(backfill_ran(&imap)
            && engine.sync_phase(id).is_none()
            && stored(&engine, id).await.len() == 4
            && imap
                .lock()
                .flags_of("INBOX", 4)
                .contains(&"\\Flagged".to_owned()))
        {
            engine.wake(id);
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("a stuck id deleted local mail or dropped the star");
    assert!(!action_failed(&drain(&mut events)));
    engine.shutdown().await;
}

/// A copy saved before its older UID is indexed is merged later. A star on either copy, and an
/// archive of the older one, are sent. Neither is reported failed.
#[tokio::test]
async fn a_star_and_archive_on_a_temporary_duplicate_are_not_dropped() {
    let tls = localhost();
    let imap = FakeImap::start(Mode::Tls, &tls, &["UIDPLUS", "MOVE"]).await;
    {
        let mut server = imap.lock();
        server.add_mailbox("INBOX", &[], 101);
        server.add_mailbox("Archive", &["\\Archive"], 102);
        for n in 1..=201 {
            server.append(
                "INBOX",
                &message(&format!("{n}@example.com"), &format!("m{n}")),
                "01-Nov-2026 10:00:00 +0000",
                &[],
            );
        }
    }
    let servers = settings((imap.address, Mode::Tls), (closed_port(), Mode::Tls));
    let session = Session {
        mail: Arc::new(source(servers.clone(), password(PASSWORD), &tls)),
        submit: Arc::new(submission(&servers, password(PASSWORD), &tls)),
        calendar: None,
    };
    let dir = tempfile::tempdir().unwrap();
    let engine = open(&dir).await;
    let id = engine.add_account(imap_account()).await.unwrap();
    engine.start(id, session.clone(), DEFAULT_POLL).unwrap();
    tokio::time::timeout(Duration::from_secs(90), async {
        while stored(&engine, id).await.len() != 201 {
            engine.wake(id);
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the first sync did not store every message");
    engine.shutdown().await;

    let mail_db = dir.path().join("mail.sqlite3");
    let cursor = strip_message_id_index(&account_cursor(&mail_db, id.0));
    write_account_cursor(&mail_db, id.0, &cursor);
    imap.lock().copy("INBOX", 201, "Archive");
    let (release, paused) = tokio::sync::oneshot::channel();
    imap.lock().pause = Some((
        "UID FETCH 201 (UID BODY.PEEK[HEADER.FIELDS (MESSAGE-ID)])".into(),
        paused,
    ));

    let engine = open(&dir).await;
    engine.start(id, session, DEFAULT_POLL).unwrap();
    tokio::time::timeout(Duration::from_secs(90), async {
        while imap.lock().pause.is_some() || stored(&engine, id).await.len() != 202 {
            engine.wake(id);
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the copy was not saved before the older id was indexed");

    let rows = stored(&engine, id).await;
    let duplicate = rows
        .iter()
        .find(|message| message.remote_id == "Archive/102:1")
        .unwrap()
        .id;
    let older = rows
        .iter()
        .find(|message| message.remote_id == "INBOX/101:201")
        .unwrap()
        .id;
    let star = FlagChanges {
        starred: Some(true),
        ..FlagChanges::default()
    };
    engine.set_flags(duplicate, star).await.unwrap();
    engine.set_flags(older, star).await.unwrap();
    let thread = engine
        .read(move |s| Ok(s.threads_for_remote(id, &["INBOX/101:201".into()])?[0]))
        .await
        .unwrap();
    engine.archive(thread).await.unwrap();
    // Subscribe before the paused fetch returns, so a failure during the merge is kept.
    let mut events = engine.events();
    drop(release);

    // The archive move removes the older UID. The copy that remains then names the
    // message, so its remote id can be the one the duplicate used. What must hold is
    // one local message, both stars sent, and the move sent, with no failed action.
    tokio::time::timeout(Duration::from_secs(45), async {
        loop {
            let phase = engine.sync_phase(id);
            let rows = stored(&engine, id).await;
            let archive_rows = rows
                .iter()
                .filter(|message| message.remote_id.starts_with("Archive/"))
                .count();
            let flagged = imap
                .lock()
                .flags_of("Archive", 1)
                .contains(&"\\Flagged".to_owned());
            let inbox = imap.lock().uids("INBOX").contains(&201);
            if phase.is_none() && rows.len() == 201 && archive_rows == 1 && flagged && !inbox {
                break;
            }
            engine.wake(id);
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the merge dropped a queued star or archive");
    let log = imap.lock().log.clone();
    assert!(
        log.iter()
            .any(|line| line == "UID STORE 1 +FLAGS.SILENT (\\Flagged)"),
        "the star queued on the temporary copy was not sent: {log:?}"
    );
    assert!(
        log.iter()
            .any(|line| line == "UID STORE 201 +FLAGS.SILENT (\\Flagged)"),
        "the star queued on the older copy was not sent: {log:?}"
    );
    assert!(
        log.iter().any(|line| line == "UID MOVE 201 Archive"),
        "the archive queued on the older copy was not sent: {log:?}"
    );
    assert!(!action_failed(&drain(&mut events)));
    engine.shutdown().await;
}

/// Search learns Sent while Archive is still a temporary duplicate of an unindexed UID.
/// The next sync must keep one local message that lists the copies still on the server.
#[tokio::test]
async fn a_search_with_a_third_copy_keeps_the_local_message() {
    let tls = localhost();
    let imap = FakeImap::start(Mode::Tls, &tls, &["UIDPLUS", "MOVE"]).await;
    {
        let mut server = imap.lock();
        server.add_mailbox("INBOX", &[], 101);
        server.add_mailbox("Archive", &["\\Archive"], 102);
        server.add_mailbox("Sent", &["\\Sent"], 103);
        for n in 1..=3 {
            server.append(
                "INBOX",
                &message(&format!("{n}@example.com"), &format!("m{n}")),
                "01-Nov-2026 10:00:00 +0000",
                &[],
            );
        }
    }
    let servers = settings((imap.address, Mode::Tls), (closed_port(), Mode::Tls));
    let session = Session {
        mail: Arc::new(source(servers.clone(), password(PASSWORD), &tls)),
        submit: Arc::new(submission(&servers, password(PASSWORD), &tls)),
        calendar: None,
    };
    let dir = tempfile::tempdir().unwrap();
    let engine = open(&dir).await;
    let id = engine.add_account(imap_account()).await.unwrap();
    engine.start(id, session.clone(), DEFAULT_POLL).unwrap();
    until("first sync", &engine, id, || async {
        stored(&engine, id).await.len() == 3
    })
    .await;
    engine.shutdown().await;

    let mail_db = dir.path().join("mail.sqlite3");
    let cursor = strip_message_id_index(&account_cursor(&mail_db, id.0));
    write_account_cursor(&mail_db, id.0, &cursor);
    imap.lock().message("INBOX", 3).stuck_message_id = true;
    imap.lock().copy("INBOX", 3, "Archive");

    let engine = open(&dir).await;
    engine.start(id, session.clone(), DEFAULT_POLL).unwrap();
    // Stop once sync is idle, so the Sent copy is learned by search and not by the
    // poll. The poll interval is one minute, and this wait does not wake on success.
    until("the temporary copy is saved", &engine, id, || async {
        let rows = stored(&engine, id).await;
        engine.sync_phase(id).is_none()
            && rows
                .iter()
                .any(|message| message.remote_id == "Archive/102:1")
            && rows
                .iter()
                .any(|message| message.remote_id == "INBOX/101:3")
    })
    .await;
    imap.lock().copy("INBOX", 3, "Sent");
    engine
        .search_remote(id, &parse("m3").unwrap(), 20)
        .await
        .unwrap();
    let settled = tokio::time::timeout(Duration::from_secs(45), async {
        loop {
            engine.wake(id);
            tokio::time::sleep(Duration::from_millis(50)).await;
            if engine.sync_phase(id).is_none()
                && copies_of(&engine, id, "m3").await == expected_m3()
            {
                break;
            }
        }
    })
    .await;
    let after_sync = copies_of(&engine, id, "m3").await;
    assert!(
        settled.is_ok(),
        "search dropped m3: {after_sync:?} phase={:?}",
        engine.sync_phase(id)
    );
    engine.shutdown().await;
    let engine = open(&dir).await;
    let after_restart = copies_of(&engine, id, "m3").await;
    engine.shutdown().await;
    assert_eq!(after_sync, expected_m3());
    assert_eq!(after_restart, expected_m3());
    assert!(imap.lock().uids("INBOX").contains(&3));
    assert_eq!(imap.lock().uids("Archive"), [1]);
    assert_eq!(imap.lock().uids("Sent"), [1]);
}

fn expected_m3() -> Vec<(String, Vec<String>)> {
    vec![(
        "INBOX/101:3".to_owned(),
        vec!["Archive".to_owned(), "INBOX".to_owned(), "Sent".to_owned()],
    )]
}

/// Search stashes a delete of the temporary duplicate, then the survivor is expunged
/// before the next sync emits that delete. The promoted copy must stay after sync and
/// after a restart. Archive and Sent are still on the server.
#[tokio::test]
async fn expunging_the_survivor_keeps_the_promoted_copy() {
    let tls = localhost();
    let imap = FakeImap::start(Mode::Tls, &tls, &["UIDPLUS", "MOVE"]).await;
    {
        let mut server = imap.lock();
        server.add_mailbox("INBOX", &[], 101);
        server.add_mailbox("Archive", &["\\Archive"], 102);
        server.add_mailbox("Sent", &["\\Sent"], 103);
        for n in 1..=3 {
            server.append(
                "INBOX",
                &message(&format!("{n}@example.com"), &format!("m{n}")),
                "01-Nov-2026 10:00:00 +0000",
                &[],
            );
        }
    }
    let servers = settings((imap.address, Mode::Tls), (closed_port(), Mode::Tls));
    let session = Session {
        mail: Arc::new(source(servers.clone(), password(PASSWORD), &tls)),
        submit: Arc::new(submission(&servers, password(PASSWORD), &tls)),
        calendar: None,
    };
    let dir = tempfile::tempdir().unwrap();
    let engine = open(&dir).await;
    let id = engine.add_account(imap_account()).await.unwrap();
    engine.start(id, session.clone(), DEFAULT_POLL).unwrap();
    until("first sync", &engine, id, || async {
        stored(&engine, id).await.len() == 3
    })
    .await;
    engine.shutdown().await;

    let mail_db = dir.path().join("mail.sqlite3");
    let cursor = strip_message_id_index(&account_cursor(&mail_db, id.0));
    write_account_cursor(&mail_db, id.0, &cursor);
    imap.lock().message("INBOX", 3).stuck_message_id = true;
    imap.lock().copy("INBOX", 3, "Archive");

    let engine = open(&dir).await;
    engine.start(id, session.clone(), DEFAULT_POLL).unwrap();
    until("the temporary copy is saved", &engine, id, || async {
        let rows = stored(&engine, id).await;
        engine.sync_phase(id).is_none()
            && rows
                .iter()
                .any(|message| message.remote_id == "Archive/102:1")
            && rows
                .iter()
                .any(|message| message.remote_id == "INBOX/101:3")
    })
    .await;
    imap.lock().copy("INBOX", 3, "Sent");
    engine
        .search_remote(id, &parse("m3").unwrap(), 20)
        .await
        .unwrap();
    // Stop before the poll emits the stashed delete. The expunge has to meet that cursor.
    engine.shutdown().await;

    let cursor = account_cursor(&mail_db, id.0);
    assert!(
        cursor.contains("pending_deletes") && cursor.contains("Archive/102:1"),
        "search did not leave the stashed delete: {cursor}"
    );
    imap.lock().expunge("INBOX", 3);

    let engine = open(&dir).await;
    engine.start(id, session.clone(), DEFAULT_POLL).unwrap();
    until("the promoted copy is kept", &engine, id, || async {
        engine.sync_phase(id).is_none() && copies_of(&engine, id, "m3").await == expected_promoted()
    })
    .await;
    let after_sync = copies_of(&engine, id, "m3").await;
    engine.shutdown().await;

    let engine = open(&dir).await;
    let after_restart = copies_of(&engine, id, "m3").await;
    engine.shutdown().await;
    assert_eq!(after_sync, expected_promoted());
    assert_eq!(after_restart, expected_promoted());
    assert!(!imap.lock().uids("INBOX").contains(&3));
    assert_eq!(imap.lock().uids("Archive"), [1]);
    assert_eq!(imap.lock().uids("Sent"), [1]);
}

fn expected_promoted() -> Vec<(String, Vec<String>)> {
    vec![(
        "Archive/102:1".to_owned(),
        vec!["Archive".to_owned(), "Sent".to_owned()],
    )]
}

async fn copies_of(
    engine: &Engine,
    account: AccountId,
    subject: &str,
) -> Vec<(String, Vec<String>)> {
    let subject = subject.to_owned();
    engine
        .read(move |store| {
            let folders = store.folders(account)?;
            let remote = store.remote_ids(account)?;
            let mut rows = Vec::new();
            for thread in store.threads_for_remote(account, &remote)? {
                for (message, _) in store.thread(thread)? {
                    if message.subject != subject {
                        continue;
                    }
                    let mut names: Vec<String> = message
                        .folders
                        .iter()
                        .filter_map(|folder| {
                            folders
                                .iter()
                                .find(|known| known.id == *folder)
                                .map(|known| known.remote_id.clone())
                        })
                        .collect();
                    names.sort();
                    rows.push((message.remote_id, names));
                }
            }
            rows.sort();
            rows.dedup();
            Ok(rows)
        })
        .await
        .unwrap()
}

fn backfill_ran(imap: &FakeImap) -> bool {
    imap.lock().log.iter().any(|line| {
        line.starts_with("UID FETCH")
            && line.contains("BODY.PEEK[HEADER.FIELDS (MESSAGE-ID)]")
            && !line.contains("FLAGS")
    })
}

fn account_cursor(db: &std::path::Path, account: i64) -> String {
    let conn = rusqlite::Connection::open(db).unwrap();
    conn.query_row(
        "SELECT cursor FROM accounts WHERE id = ?1",
        [account],
        |row| row.get(0),
    )
    .unwrap()
}

fn write_account_cursor(db: &std::path::Path, account: i64, cursor: &str) {
    let conn = rusqlite::Connection::open(db).unwrap();
    conn.execute(
        "UPDATE accounts SET cursor = ?1 WHERE id = ?2",
        rusqlite::params![cursor, account],
    )
    .unwrap();
}

fn remember_full_sync(queue: &std::path::Path, account: i64, cursor: &str, seen: &[&str]) {
    let conn = rusqlite::Connection::open(queue).unwrap();
    conn.execute(
        "INSERT OR REPLACE INTO full_sync (account, messages, cursor) VALUES (?1, ?2, ?3)",
        rusqlite::params![account, seen.len() as i64, cursor],
    )
    .unwrap();
    for remote_id in seen {
        conn.execute(
            "INSERT INTO seen (account, remote_id, counted) VALUES (?1, ?2, 1)",
            rusqlite::params![account, remote_id],
        )
        .unwrap();
    }
}

/// The full sync has seen only UID 1. The other UIDs must be delivered again, and the
/// Message-ID index is gone so the stuck UID is fetched.
fn inbox_knows_only_the_first_uid(cursor: &str) -> String {
    let mut json: serde_json::Value = serde_json::from_str(cursor).unwrap();
    for folder in json["folders"].as_array_mut().unwrap() {
        if folder["path"] == "INBOX" {
            let folder = folder.as_object_mut().unwrap();
            folder.remove("message_ids");
            folder.remove("ids_indexed");
            folder.remove("exists");
            folder.remove("checked");
            folder.remove("id_after");
            folder.insert("flags".into(), serde_json::json!({"0": "1"}));
        }
    }
    json.to_string()
}

fn strip_message_id_index(cursor: &str) -> String {
    let mut json: serde_json::Value = serde_json::from_str(cursor).unwrap();
    for folder in json["folders"].as_array_mut().unwrap() {
        let folder = folder.as_object_mut().unwrap();
        folder.remove("message_ids");
        folder.remove("ids_indexed");
        folder.remove("id_after");
    }
    json.to_string()
}
