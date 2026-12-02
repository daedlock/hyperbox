//! Compose → Outbox → the server, through the real sync engine and the demo source (nothing
//! leaves the process): a reply all carries the right recipients, subject, quote and threading
//! headers; an undone send never reaches the server; an expedited reply survives a missing original.

use std::sync::Arc;
use std::time::Duration;

use hyperbox::compose::{Kind, Request, Start};
use hyperbox_core::contract::model::{AccountId, MessageBody, MessageMeta};
use hyperbox_core::contract::query::Query;
use hyperbox_core::contract::session::Session;
use hyperbox_core::contract::store::{Page, Store};
use hyperbox_demo::{DemoSource, demo_accounts};
use hyperbox_store::SqliteStore;
use hyperbox_sync::{DEFAULT_POLL, Engine};

const UNDO: Duration = Duration::from_millis(100);

/// Waits until `ready` holds, at most 5 s.
async fn until(what: &str, mut ready: impl AsyncFnMut() -> bool) {
    for _ in 0..500 {
        if ready().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out: {what}");
}

/// The engine with the first demo Account synced, its id and its source.
async fn demo(queue: &std::path::Path) -> (Engine, AccountId, Arc<DemoSource>) {
    let engine = Engine::open(Box::new(SqliteStore::in_memory().unwrap()), queue, UNDO)
        .await
        .unwrap();
    let account = demo_accounts().remove(0);
    let source = Arc::new(DemoSource::new(account.tone));
    let id = engine.add_account(account).await.unwrap();
    engine
        .start(id, Session::single(source.clone()), DEFAULT_POLL)
        .unwrap();
    (engine, id, source)
}

/// The newest Message of the thread with `subject`, once it is synced.
async fn newest(engine: &Engine, subject: &str) -> (MessageMeta, MessageBody) {
    let subject = subject.to_string();
    let mut found = None;
    until("the demo thread syncs", async || {
        let subject = subject.clone();
        found = engine
            .read(move |store| {
                let page = Page {
                    before: None,
                    limit: 50,
                };
                let rows = store.threads(&Query::unified_inbox(), page)?;
                match rows.iter().find(|r| r.subject == subject) {
                    Some(row) => Ok(store.thread(row.id)?.pop()),
                    None => Ok(None),
                }
            })
            .await
            .unwrap();
        found.is_some()
    })
    .await;
    found.unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reply_all_reaches_the_server_with_its_headers_and_an_undone_one_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, account, source) = demo(&dir.path().join("queue.sqlite3")).await;
    let own = engine.read(move |s| s.accounts()).await.unwrap()[0]
        .address
        .clone();
    let (meta, body) = newest(&engine, "Flight change for Friday").await;

    let start = Start::of(Kind::ReplyAll, &meta, &[own.as_str()], own.clone());
    let request = Request {
        quote_in_text: false,
        inline_files: vec![],
        kind: Kind::ReplyAll,
        account: account.0,
        recipients: start.reply_all.clone(),
        subject: start.subject.clone(),
        text: "Push it to 10:30, please.".into(),
        message: meta.id.0,
        at: None,
        from: None,
        signature: None,
        html: None,
        plain: false,
    };
    let draft = request.draft(Some((&meta, &body)), 0).unwrap();
    engine
        .send(account, draft, Some(meta.id), None)
        .await
        .unwrap();
    until("the reply is sent", async || {
        source.recorded().sent.len() == 1
    })
    .await;

    let (raw, thread) = source.recorded().sent.remove(0);
    assert_eq!(
        thread, meta.provider_thread,
        "the reply stays in its provider thread"
    );
    let (sent, sent_body) = hyperbox_mime::parse(&raw, account, "sent", None).unwrap();
    assert_eq!(sent.subject, "Re: Flight change for Friday");
    assert_eq!(sent.in_reply_to, meta.message_id);
    assert_eq!(sent.references.last(), meta.message_id.as_ref());
    let emails = |list: &[hyperbox_core::contract::model::Address]| -> Vec<String> {
        list.iter().map(|a| a.email.clone()).collect()
    };
    assert_eq!(emails(&sent.to), emails(std::slice::from_ref(&meta.from)));
    assert_eq!(
        emails(&sent.cc),
        emails(&meta.to[1..]),
        "the others in Cc, without me"
    );
    assert!(!emails(&sent.to).contains(&own) && !emails(&sent.cc).contains(&own));
    let text = sent_body.text.unwrap().replace("\r\n", "\n");
    assert!(
        text.starts_with("Push it to 10:30, please.\n\nOn "),
        "{text}"
    );
    assert!(
        text.contains("> Hi! Quick heads-up"),
        "the original is quoted: {text}"
    );

    // Undo in the window: it never leaves.
    let mut draft = request.draft(Some((&meta, &body)), 0).unwrap();
    draft.text = "Never mind.".into();
    let id = engine
        .send(account, draft, Some(meta.id), None)
        .await
        .unwrap();
    let back = engine.undo(id).await.unwrap();
    assert_eq!(back.text, "Never mind.");
    tokio::time::sleep(UNDO * 5).await;
    assert_eq!(source.recorded().sent.len(), 1);
    assert!(engine.outbox().await.unwrap().is_empty());
    engine.shutdown().await;
}

/// Expediting a queued reply after its original leaves SQLite keeps the original provider
/// thread and RFC headers that were recorded at compose time.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sending_now_preserves_the_original_reply_after_a_server_delete() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("store.sqlite3");
    // A long undo window: only the resend makes it leave.
    let engine = Engine::open(
        Box::new(SqliteStore::open(&store).unwrap()),
        &dir.path().join("queue.sqlite3"),
        Duration::from_secs(600),
    )
    .await
    .unwrap();
    let account = demo_accounts().remove(0);
    let source = Arc::new(DemoSource::new(account.tone));
    let account = engine.add_account(account).await.unwrap();
    engine
        .start(account, Session::single(source.clone()), DEFAULT_POLL)
        .unwrap();
    let (meta, body) = newest(&engine, "Flight change for Friday").await;

    let request = Request {
        quote_in_text: false,
        inline_files: vec![],
        kind: Kind::Reply,
        account: account.0,
        recipients: Start::of(Kind::Reply, &meta, &[], String::new()).reply,
        subject: "Re: Flight change for Friday".into(),
        text: "Sounds good.".into(),
        message: meta.id.0,
        at: None,
        from: None,
        signature: None,
        html: None,
        plain: false,
    };
    let draft = request.draft(Some((&meta, &body)), 0).unwrap();
    let id = engine
        .send(account, draft, Some(meta.id), None)
        .await
        .unwrap();

    // The original leaves the store, as a sync does after a delete on the server.
    SqliteStore::open(&store)
        .unwrap()
        .delete_message(account, &meta.remote_id)
        .unwrap();
    let gone = meta.id;
    assert!(
        engine.read(move |s| s.message(gone)).await.is_err(),
        "the original is gone"
    );

    engine.send_now(id).await.unwrap();
    until("the reply is sent", async || {
        source.recorded().sent.len() == 1
    })
    .await;
    let (raw, thread) = source.recorded().sent.remove(0);
    assert_eq!(thread, meta.provider_thread);
    let (sent, sent_body) = hyperbox_mime::parse(&raw, account, "sent", None).unwrap();
    assert_eq!(sent.in_reply_to, meta.message_id);
    assert_eq!(sent.references.last(), meta.message_id.as_ref());
    assert!(sent_body.text.unwrap().starts_with("Sounds good."));
    assert!(engine.outbox().await.unwrap().is_empty());
    engine.shutdown().await;
}

/// An HTML forward saved as a draft keeps its HTML and inline image across a restart,
/// and the send is the MIME the server draft had.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_html_forward_draft_survives_a_restart_and_sends_its_server_draft_mime() {
    use hyperbox::compose::Recipient;
    use hyperbox_core::contract::model::{Address, DraftAttachment};
    use hyperbox_sync::EditorDraft;
    const KEY: &str = "01234567-89ab-4cde-8fab-0123456789ab";
    const INLINE: i64 = 1_000_000;
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("store.sqlite3");
    let queue = dir.path().join("queue.sqlite3");
    let open = async || {
        Engine::open(Box::new(SqliteStore::open(&store).unwrap()), &queue, UNDO)
            .await
            .unwrap()
    };
    let engine = open().await;
    let account = demo_accounts().remove(0);
    let source = Arc::new(DemoSource::new(account.tone));
    let account = engine.add_account(account).await.unwrap();
    engine
        .start(account, Session::single(source.clone()), DEFAULT_POLL)
        .unwrap();
    let (meta, _) = newest(&engine, "Flight change for Friday").await;
    // A written HTML original with an inline image: the demo mail has none.
    let body = MessageBody {
        text: None,
        html: Some(
            "<html><body><table width=\"600\"><tr><td><img src=\"cid:logo@example.com\">\
             Receipt</td></tr></table><script>steal()</script></body></html>"
                .into(),
        ),
        missing: false,
    };
    let request = Request {
        quote_in_text: false,
        inline_files: vec![],
        kind: Kind::Forward,
        account: account.0,
        recipients: vec![Recipient::typed("sara@example.com")],
        subject: "Fwd: Receipt".into(),
        text: "FYI".into(),
        message: meta.id.0,
        at: None,
        from: None,
        signature: None,
        html: None,
        plain: false,
    };
    let logo = DraftAttachment {
        name: "logo.png".into(),
        mime_type: "image/png".into(),
        data: vec![0x89, b'P', b'N', b'G'],
        content_id: Some("logo@example.com".into()),
    };
    let own = engine.read(move |s| s.accounts()).await.unwrap()[0]
        .address
        .clone();
    let mut content = request.draft(Some((&meta, &body)), 0).unwrap();
    content.from = Some(Address {
        name: None,
        email: own,
    });
    let saved = EditorDraft {
        key: KEY.into(),
        account,
        revision: 1,
        updated: 100,
        editor: "{}".into(),
        summary: "{}".into(),
        content,
    };
    engine
        .save_editor_files(saved, None, vec![INLINE], vec![(INLINE, logo.clone())])
        .await
        .unwrap();
    until("the draft is on the server", async || {
        !source.recorded().drafts.is_empty()
    })
    .await;
    let mirrored = source.recorded().drafts.values().next().unwrap().clone();

    // A restart: the draft and its inline image come back from disk.
    engine.shutdown().await;
    let engine = open().await;
    engine
        .start(account, Session::single(source.clone()), DEFAULT_POLL)
        .unwrap();
    assert_eq!(engine.editor_file(KEY.into(), INLINE).await.unwrap(), logo);
    engine
        .send_editor(
            KEY.into(),
            account,
            request.draft(Some((&meta, &body)), 0).unwrap(),
            None,
            None,
            Default::default(),
        )
        .await
        .unwrap();
    until("the forward is sent", async || {
        source.recorded().sent.len() == 1
    })
    .await;
    let (raw, _) = source.recorded().sent.remove(0);
    let sent = hyperbox_mime::parse_draft(&raw).unwrap();
    let server = hyperbox_mime::parse_draft(&mirrored).unwrap();
    let html = sent.html.clone().unwrap();
    assert!(
        html.contains("<table width=\"600\">")
            && html.contains("src=\"cid:logo@example.com\"")
            && html.contains("Forwarded message")
            && !html.contains("steal"),
        "{html}"
    );
    assert_eq!(sent.attachments, vec![logo]);
    assert_eq!(
        (&sent.text, &sent.html, &sent.attachments, &sent.subject),
        (
            &server.text,
            &server.html,
            &server.attachments,
            &server.subject
        ),
        "the server draft is the sent MIME"
    );
    engine.shutdown().await;
}

/// What the reader has for a Message you sent, right after the sync brings the server's copy and
/// before any body download: the body of the bytes that left, as a download would give it.
/// Before, the store had only the server's headers and preview, and the reader showed that
/// preview (its line breaks gone) until the body came from the server.
#[tokio::test(start_paused = true)]
async fn a_sent_message_reads_as_the_bytes_that_left_before_any_download() {
    use hyperbox::compose::Recipient;
    use hyperbox_conformance::engine::{gmail_account, run_for, setup};
    use hyperbox_conformance::mail::{Fake, gmail_folders, inbox};
    use hyperbox_core::contract::model::Flags;
    use hyperbox_core::contract::source::{Change, RemoteSummary};

    let fake = Fake::new(gmail_folders());
    fake.script().send_keeps_copy = true;
    // No body download answers during the test: only the sent bytes can fill a body.
    fake.script().body_delay = Some(Duration::from_secs(24 * 3600));
    fake.page(vec![inbox(1)], "c1", false);
    let t = setup(gmail_account(), fake).await;
    t.start();
    run_for(1).await;
    let (_, original) = t.find(1).await;
    let id = original.id;
    let (_, meta, body) = t.engine.read(move |s| s.message(id)).await.unwrap();

    let typed = "Hello Sara,\nLine one\nLine two\n\nAfter a blank line\n\n\nAfter two";
    let editor = "<p>Hello Sara,</p><p>Line one<br>Line two</p>\
        <p style=\"-qt-paragraph-type:empty;\"><br></p><p>After a blank line</p>\
        <p style=\"-qt-paragraph-type:empty;\"><br></p><p style=\"-qt-paragraph-type:empty;\"><br></p>\
        <p>After two</p>";
    let request = |kind: Kind, plain: bool| Request {
        kind,
        account: t.account.0,
        recipients: match kind {
            Kind::New => vec![Recipient::typed("sara@example.com")],
            _ => Start::of(kind, &meta, &[], String::new()).reply,
        },
        subject: "Lines".into(),
        text: typed.into(),
        message: if matches!(kind, Kind::New) {
            -1
        } else {
            meta.id.0
        },
        at: None,
        from: None,
        signature: None,
        html: (!plain).then(|| editor.into()),
        plain,
        quote_in_text: false,
        inline_files: Vec::new(),
    };
    let cases = [
        ("plain text", request(Kind::New, true), None),
        ("rich text", request(Kind::New, false), None),
        (
            "a reply with its quote",
            request(Kind::Reply, false),
            Some((&meta, &body)),
        ),
        (
            "a plain reply with its quote",
            request(Kind::Reply, true),
            Some((&meta, &body)),
        ),
    ];
    for (n, (case, request, original)) in cases.into_iter().enumerate() {
        let draft = request.draft(original, 0).unwrap();
        t.engine
            .send(t.account, draft, original.map(|(m, _)| m.id), None)
            .await
            .unwrap();
        // Sent and done with: the server's copy can come in any sync after this.
        while !t.engine.outbox().await.unwrap().is_empty() {
            run_for(1).await;
        }
        let (raw, _) = t.fake.script().sent[n].clone();
        let (sent, want) = hyperbox_mime::parse(&raw, t.account, "sent", None).unwrap();

        // Gmail's copy in Sent: its headers and a one-line preview, the body still on the server.
        let text = String::from_utf8(raw.clone()).unwrap();
        let (head, _) = text.split_once("\r\n\r\n").unwrap();
        let remote = format!("sent-{n}");
        t.fake.script().bodies.insert(remote.clone(), raw.clone());
        t.fake.page(
            vec![Change::Summary(RemoteSummary {
                arrived: false,
                remote_id: remote.clone(),
                provider_thread: None,
                folders: vec!["SENT".into()],
                flags: Flags {
                    seen: true,
                    ..Flags::default()
                },
                received: None,
                headers: format!("{head}\r\n\r\n").into_bytes(),
                snippet: "Hello Sara, Line one Line two After a blank line After two".into(),
                size: raw.len() as u64,
            })],
            &format!("c{}", n + 2),
            false,
        );
        run_for(120).await;

        let (_, stored) = t.find_remote(&remote).await;
        let id = stored.id;
        let (_, _, got) = t.engine.read(move |s| s.message(id)).await.unwrap();
        assert!(
            !got.missing,
            "{case}: the body is there before any download"
        );
        assert_eq!(
            (&got.text, &got.html),
            (&want.text, &want.html),
            "{case}: the body of the bytes that left"
        );
        assert_eq!(stored.attachments, sent.attachments, "{case}");
        assert_eq!(
            hyperbox::html::message_document(&got, false, "", false),
            hyperbox::html::message_document(&want, false, "", false),
            "{case}: the reader's page"
        );
    }
    assert!(
        t.fake.script().body_ids.is_empty(),
        "nothing was downloaded: {:?}",
        t.fake.script().body_ids
    );
    t.engine.shutdown().await;
}
