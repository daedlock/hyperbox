//! Attachment bytes: the engine finds the Message's Account and server id, and asks its source.

use hyperbox_conformance::engine::*;
use hyperbox_conformance::mail::*;
use hyperbox_conformance::store::*;
use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::{Address, Draft, DraftAttachment, Flags, MessageId};
use hyperbox_core::contract::query::Query;
use hyperbox_core::contract::session::Session;
use hyperbox_core::contract::source::{Change, RemoteMessage};
use hyperbox_core::contract::store::Page;
use hyperbox_sync::{DEFAULT_POLL, DEFAULT_UNDO_WINDOW, Engine};

const PDF: &[u8] = b"%PDF-1.4\n% boarding pass\n%%EOF\n";

/// A Message from Lina with one PDF: `multipart/mixed`, the file is part 2.
fn with_file() -> Change {
    let draft = Draft {
        from: Some(Address {
            name: Some("Lina Haddad".into()),
            email: "lina@example.com".into(),
        }),
        to: vec![Address {
            name: None,
            email: "omar@example.org".into(),
        }],
        subject: "Boarding pass".into(),
        text: "Here it is.".into(),
        attachments: vec![DraftAttachment {
            name: "boarding-pass.pdf".into(),
            mime_type: "application/pdf".into(),
            data: PDF.to_vec(),
            content_id: None,
        }],
        ..Draft::default()
    };
    Change::New(RemoteMessage {
        remote_id: "m1".into(),
        provider_thread: None,
        folders: vec!["INBOX".into()],
        flags: Flags::default(),
        received: None,
        raw: hyperbox_mime::build(&draft, 1_794_304_800, "pass-1@mail.example.com").unwrap(),
    })
}

/// Synced with the Message that has the file; the server has the file's bytes.
async fn synced() -> (Setup, MessageId, String) {
    let fake = Fake::new(gmail_folders());
    fake.page(vec![with_file()], "c1", false);
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    let (_, meta) = t.find_remote("m1").await;
    let part = meta.attachments[0].part.clone();
    fake.script()
        .files
        .insert(("m1".into(), part.clone()), PDF.to_vec());
    (t, meta.id, part)
}

#[tokio::test(start_paused = true)]
async fn the_bytes_come_from_the_messages_account_and_server_id() {
    let (t, message, part) = synced().await;
    assert_eq!(part, "2");
    assert_eq!(t.engine.attachment(message, &part).await.unwrap(), PDF);
    assert_eq!(t.fake.calls("attachment").len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_part_the_message_does_not_have_never_reaches_the_server() {
    let (t, message, _) = synced().await;
    for part in ["3", "", "1", "../2"] {
        let e = t.engine.attachment(message, part).await.unwrap_err();
        assert!(matches!(e, Error::NotFound(_)), "{part:?}: {e:?}");
    }
    let e = t.engine.attachment(MessageId(9999), "2").await.unwrap_err();
    assert!(matches!(e, Error::NotFound(_)), "{e:?}");
    assert!(t.fake.calls("attachment").is_empty());
}

#[tokio::test(start_paused = true)]
async fn offline_is_reported_so_the_app_can_retry() {
    let (t, message, part) = synced().await;
    t.fake.script().down = Some(Error::Offline("no network".into()));
    let e = t.engine.attachment(message, &part).await.unwrap_err();
    assert!(matches!(e, Error::Offline(_)), "{e:?}");

    t.fake.script().down = None;
    assert_eq!(t.engine.attachment(message, &part).await.unwrap(), PDF);
}

#[tokio::test(start_paused = true)]
async fn an_account_whose_loop_is_not_started_has_no_source() {
    let dir = tempfile::tempdir().unwrap();
    let queue = dir.path().join("queue.sqlite3");
    let fake = Fake::new(gmail_folders());
    fake.page(vec![with_file()], "c1", false);
    {
        let engine = Engine::open(file_store(&dir), &queue, DEFAULT_UNDO_WINDOW)
            .await
            .unwrap();
        let account = engine.add_account(gmail_account()).await.unwrap();
        engine
            .start(account, Session::single(fake.clone()), DEFAULT_POLL)
            .unwrap();
        run_for(1).await;
        engine.shutdown().await;
    }
    // After a restart, before the app starts the Account's loop.
    let engine = Engine::open(file_store(&dir), &queue, DEFAULT_UNDO_WINDOW)
        .await
        .unwrap();
    let rows = engine
        .read(|s| {
            s.threads(
                &Query::default(),
                Page {
                    before: None,
                    limit: 10,
                },
            )
        })
        .await
        .unwrap();
    let thread = rows[0].id;
    let messages = engine.read(move |s| s.thread(thread)).await.unwrap();
    let e = engine.attachment(messages[0].0.id, "2").await.unwrap_err();
    assert!(matches!(e, Error::Invalid(_)), "{e:?}");
    assert!(fake.calls("attachment").is_empty());
}
