//! The move of an IMAP Microsoft Account to Graph: nothing lost, nothing doubled,
//! no body downloaded again, and each interrupted case.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use hyperbox_conformance::engine::*;
use hyperbox_conformance::mail::*;
use hyperbox_core::contract::model::{
    AccountId, CredentialRef, FolderRole, GrantId, MailBackend, ProfileId, SubmitBackend,
};
use hyperbox_core::contract::session::Session;
use hyperbox_core::contract::source::{Change, RemoteFolder, RemoteSummary};
use hyperbox_core::contract::{BoxFuture, Error, Result};
use hyperbox_store::SqliteStore;
use hyperbox_sync::{
    DEFAULT_POLL, DEFAULT_UNDO_WINDOW, Engine, KeyListing, KeyPage, MessageKey, Switched,
};

/// An Outlook.com Account as a build before the move to Graph saved it: mail and sending on IMAP.
fn outlook() -> hyperbox_core::contract::model::Account {
    let oauth = CredentialRef::OAuth {
        grant: GrantId::Mail,
    };
    let imap = imap_account();
    hyperbox_core::contract::model::Account {
        address: "omar@outlook.com".into(),
        profile: ProfileId::Microsoft,
        mail: hyperbox_core::contract::model::ServiceConfig::new(imap.mail.backend, oauth.clone()),
        submit: hyperbox_core::contract::model::ServiceConfig::new(imap.submit.backend, oauth),
        ..imap
    }
}

fn graph_folders() -> Vec<RemoteFolder> {
    vec![
        folder("gInbox", "Inbox", Some(FolderRole::Inbox)),
        folder("gSent", "Sent Items", Some(FolderRole::Sent)),
        folder("gTrash", "Deleted Items", Some(FolderRole::Trash)),
        folder("gArchive", "Archive", Some(FolderRole::Archive)),
        folder("gTravel", "Travel", None),
    ]
}

fn key(id: &str, n: u32, folder: &str) -> MessageKey {
    MessageKey {
        remote_id: id.into(),
        message_id: Some(format!("msg-{n}@mail.example.com")),
        folder: folder.into(),
    }
}

/// Graph's headers-only answer for message `n` under the id `id`.
fn graph_summary(id: &str, n: u32, folder: &str) -> Change {
    let text = String::from_utf8(raw(n)).unwrap();
    let (head, _) = text.split_once("\r\n\r\n").unwrap();
    Change::Summary(RemoteSummary {
        arrived: false,
        remote_id: id.into(),
        provider_thread: None,
        folders: vec![folder.into()],
        flags: Default::default(),
        received: None,
        headers: format!("{head}\r\n\r\n").into_bytes(),
        snippet: format!("The gate moved to B{n}."),
        size: text.len() as u64,
    })
}

/// A scripted Graph listing: its pages in order, and the `from` of each call.
#[derive(Default)]
struct Listing {
    pages: Mutex<VecDeque<Result<KeyPage>>>,
    asked: Mutex<Vec<Option<String>>>,
}

impl Listing {
    fn new(pages: Vec<Result<KeyPage>>) -> Arc<Self> {
        Arc::new(Self {
            pages: Mutex::new(pages.into()),
            ..Self::default()
        })
    }

    fn one(keys: Vec<MessageKey>) -> Arc<Self> {
        Self::new(vec![Ok(KeyPage { keys, next: None })])
    }
}

impl KeyListing for Listing {
    fn folders(&self) -> BoxFuture<'_, Result<Vec<RemoteFolder>>> {
        Box::pin(async { Ok(graph_folders()) })
    }

    fn keys<'a>(&'a self, from: Option<&'a str>) -> BoxFuture<'a, Result<KeyPage>> {
        self.asked.lock().unwrap().push(from.map(str::to_owned));
        let page = self.pages.lock().unwrap().pop_front();
        Box::pin(async move { page.expect("no more pages scripted") })
    }
}

/// An Outlook Account on a file store (in the second value), synced on IMAP with these
/// changes.
async fn synced(changes: Vec<Change>) -> (Setup, tempfile::TempDir) {
    let fake = Fake::new(imap_folders());
    fake.page(changes, "imap-1", false);
    let files = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&files.path().join("mail.sqlite")).unwrap();
    let t = setup_on(outlook(), fake, Box::new(store)).await;
    t.start();
    run_for(1).await;
    (t, files)
}

/// The same files opened again, as after a restart.
async fn reopen(t: &Setup, files: &tempfile::TempDir) -> Engine {
    t.engine.shutdown().await;
    let store = SqliteStore::open(&files.path().join("mail.sqlite")).unwrap();
    Engine::open(
        Box::new(store),
        t.dir.path().join("queue.sqlite3"),
        DEFAULT_UNDO_WINDOW,
    )
    .await
    .unwrap()
}

/// Every stored Message of the Account: (remote id, local id, body text).
async fn stored(engine: &Engine, account: AccountId) -> Vec<(String, i64, Option<String>)> {
    let mut out = engine
        .read(move |s| {
            let ids = s.remote_ids(account)?;
            let mut out = Vec::new();
            for thread in s.threads_for_remote(account, &ids)? {
                for (meta, body) in s.thread(thread)? {
                    out.push((meta.remote_id, meta.id.0, body.text));
                }
            }
            Ok(out)
        })
        .await
        .unwrap();
    out.sort();
    out
}

async fn record(engine: &Engine, account: AccountId) -> hyperbox_core::contract::model::Account {
    engine
        .read(move |s| s.accounts())
        .await
        .unwrap()
        .into_iter()
        .find(|a| a.id == account)
        .unwrap()
}

/// Starts the Account on a Graph fake that answers the full sync with `changes`.
fn start_graph(engine: &Engine, account: AccountId, changes: Vec<Change>) -> Arc<Fake> {
    let graph = Fake::new(graph_folders());
    graph.page(changes, "graph-1", false);
    engine
        .start(account, Session::single(graph.clone()), DEFAULT_POLL)
        .unwrap();
    graph
}

#[tokio::test(start_paused = true)]
async fn the_move_keeps_every_message_its_body_and_its_local_id() {
    let (t, _files) = synced(vec![
        inbox(1),
        new(2, &["Archive"], Default::default(), None),
    ])
    .await;
    let before = stored(&t.engine, t.account).await;
    assert_eq!(before.len(), 2);
    assert!(before.iter().all(|(_, _, body)| body.is_some()));

    let listing = Listing::one(vec![
        key("g1", 1, "gInbox"),
        key("g2", 2, "gArchive"),
        key("g3", 3, "gArchive"),
    ]);
    t.engine.list_for_move(t.account, &*listing).await.unwrap();
    // Until the switch the Account is on IMAP with its IMAP ids.
    assert!(matches!(
        record(&t.engine, t.account).await.mail.backend,
        MailBackend::Imap(_)
    ));
    assert_eq!(stored(&t.engine, t.account).await, before);

    assert_eq!(
        t.engine.switch_to_graph(t.account).await.unwrap(),
        Switched::Done
    );
    let account = record(&t.engine, t.account).await;
    assert_eq!(account.mail.backend, MailBackend::Graph);
    assert_eq!(account.submit.backend, SubmitBackend::Graph);
    assert_eq!(account.mail.credential, outlook().mail.credential);
    let after = stored(&t.engine, t.account).await;
    assert_eq!(
        after
            .iter()
            .map(|(id, local, body)| (id.as_str(), *local, body.is_some()))
            .collect::<Vec<_>>(),
        [("g1", before[0].1, true), ("g2", before[1].1, true)]
    );
    assert_eq!(t.folder_id("gArchive").await, {
        let (_, m) = t.find_remote("g2").await;
        m.folders[0]
    });

    let graph = start_graph(
        &t.engine,
        t.account,
        vec![
            graph_summary("g1", 1, "gInbox"),
            graph_summary("g2", 2, "gArchive"),
            graph_summary("g3", 3, "gArchive"),
        ],
    );
    run_for(5).await;
    // The first Graph sync is a full one: it never reads the IMAP cursor.
    assert_eq!(graph.script().sync_cursors[0], None);
    let synced = stored(&t.engine, t.account).await;
    assert_eq!(
        synced
            .iter()
            .map(|(id, _, body)| (id.as_str(), body.is_some()))
            .collect::<Vec<_>>(),
        [("g1", true), ("g2", true), ("g3", false)],
        "no Message doubled, no body lost"
    );
    assert!(
        graph.script().body_started.iter().all(|id| id == "g3"),
        "no body downloaded again"
    );
    assert_eq!(t.threads(Default::default()).await.len(), 3);
}

#[tokio::test(start_paused = true)]
async fn a_cut_listing_goes_on_from_its_last_saved_page_after_a_restart() {
    let (t, files) = synced(vec![inbox(1), inbox(2)]).await;
    let first = Listing::new(vec![
        Ok(KeyPage {
            keys: vec![key("g1", 1, "gInbox")],
            next: Some("page-2".into()),
        }),
        Err(Error::Offline("the network is down".into())),
    ]);
    let cut = t.engine.list_for_move(t.account, &*first).await;
    assert!(matches!(cut, Err(Error::Offline(_))));
    assert!(matches!(
        t.engine.switch_to_graph(t.account).await,
        Err(Error::Invalid(_))
    ));

    let engine = reopen(&t, &files).await;
    let second = Listing::new(vec![Ok(KeyPage {
        keys: vec![key("g2", 2, "gInbox")],
        next: None,
    })]);
    engine.list_for_move(t.account, &*second).await.unwrap();
    assert_eq!(*second.asked.lock().unwrap(), [Some("page-2".to_owned())]);
    // A listing that is done asks nothing more.
    engine.list_for_move(t.account, &*second).await.unwrap();
    assert_eq!(second.asked.lock().unwrap().len(), 1);

    assert_eq!(
        engine.switch_to_graph(t.account).await.unwrap(),
        Switched::Done
    );
    let ids: Vec<String> = stored(&engine, t.account)
        .await
        .into_iter()
        .map(|m| m.0)
        .collect();
    assert_eq!(ids, ["g1", "g2"], "the page before the cut was kept");
}

#[tokio::test(start_paused = true)]
async fn a_queued_action_keeps_the_account_on_imap_until_imap_sent_it() {
    let (t, _files) = synced(vec![inbox(1)]).await;
    t.engine
        .list_for_move(t.account, &*Listing::one(vec![key("g1", 1, "gInbox")]))
        .await
        .unwrap();
    t.fake.script().down = Some(Error::Offline("down".into()));
    let (thread, _) = t.find(1).await;
    t.engine.archive(thread).await.unwrap();

    assert_eq!(
        t.engine.switch_to_graph(t.account).await.unwrap(),
        Switched::Waits("queued actions")
    );
    assert!(matches!(
        record(&t.engine, t.account).await.mail.backend,
        MailBackend::Imap(_)
    ));
    assert_eq!(t.find(1).await.1.remote_id, "m1");

    // IMAP still runs: the archive reaches the IMAP server first.
    t.fake.script().down = None;
    run_for(300).await;
    assert_eq!(t.fake.remote("m1").unwrap().folders, ["Archive"]);
    assert_eq!(
        t.engine.switch_to_graph(t.account).await.unwrap(),
        Switched::Done
    );
    let (_, moved) = t.find_remote("g1").await;
    assert_eq!(moved.folders, [t.folder_id("gArchive").await]);
}

#[tokio::test(start_paused = true)]
async fn a_row_with_no_graph_match_stays_until_the_full_graph_sync_ends_without_it() {
    // m2 arrived over IMAP after the listing; m3 is gone from the server.
    let (t, _files) = synced(vec![inbox(1), inbox(2), inbox(3)]).await;
    t.engine
        .list_for_move(t.account, &*Listing::one(vec![key("g1", 1, "gInbox")]))
        .await
        .unwrap();
    assert_eq!(
        t.engine.switch_to_graph(t.account).await.unwrap(),
        Switched::Done
    );
    let left = stored(&t.engine, t.account).await;
    assert_eq!(
        left.iter().map(|m| m.0.as_str()).collect::<Vec<_>>(),
        ["g1", "m2", "m3"],
        "a failed match removes nothing"
    );
    // The left rows still show in their folder.
    assert_eq!(t.find(2).await.1.folders, [t.folder_id("gInbox").await]);

    // The Graph sync is cut before its last page: nothing is swept yet.
    let graph = Fake::new(graph_folders());
    graph.page(vec![graph_summary("g1", 1, "gInbox")], "graph-1", true);
    for _ in 0..20 {
        graph
            .script()
            .pages
            .push_back(Err(Error::Offline("down".into())));
    }
    t.engine
        .start(t.account, Session::single(graph.clone()), DEFAULT_POLL)
        .unwrap();
    run_for(5).await;
    assert_eq!(stored(&t.engine, t.account).await.len(), 3);

    // Its last page brings m2 under its Graph id, and not m3.
    graph.script().pages.clear();
    graph.page(vec![graph_summary("g2", 2, "gInbox")], "graph-2", false);
    run_for(600).await;
    let end = stored(&t.engine, t.account).await;
    assert_eq!(
        end.iter()
            .map(|(id, local, body)| (id.as_str(), *local, body.is_some()))
            .collect::<Vec<_>>(),
        [("g1", left[0].1, true), ("g2", left[1].1, true)],
        "m2 was re-keyed with its body; m3 went at the end of the full sync"
    );
    assert!(graph.script().body_started.is_empty());
}

#[tokio::test(start_paused = true)]
async fn two_messages_with_one_message_id_pair_by_folder() {
    let Change::New(mut copy) = new(1, &["Archive"], Default::default(), None) else {
        unreachable!()
    };
    copy.remote_id = "m1-copy".into();
    let (t, _files) = synced(vec![inbox(1), Change::New(copy), inbox(2)]).await;
    t.engine
        .list_for_move(
            t.account,
            &*Listing::one(vec![
                key("gA", 1, "gArchive"),
                key("gB", 1, "gInbox"),
                // Two Graph Messages for m2's Message-ID: one pairs, one comes with the sync.
                key("gC", 2, "gTravel"),
                key("gD", 2, "gInbox"),
            ]),
        )
        .await
        .unwrap();
    assert_eq!(
        t.engine.switch_to_graph(t.account).await.unwrap(),
        Switched::Done
    );
    let inbox = t.folder_id("gInbox").await;
    let archive = t.folder_id("gArchive").await;
    assert_eq!(t.find_remote("gB").await.1.folders, [inbox]);
    assert_eq!(t.find_remote("gA").await.1.folders, [archive]);
    assert_eq!(t.find_remote("gD").await.1.folders, [inbox]);
    assert_eq!(stored(&t.engine, t.account).await.len(), 3);
}

#[tokio::test(start_paused = true)]
async fn an_expired_graph_cursor_during_the_first_sync_keeps_the_left_rows() {
    let (t, _files) = synced(vec![inbox(1), inbox(2)]).await;
    t.engine
        .list_for_move(t.account, &*Listing::one(vec![key("g1", 1, "gInbox")]))
        .await
        .unwrap();
    t.engine.switch_to_graph(t.account).await.unwrap();
    let graph = Fake::new(graph_folders());
    graph.page(vec![graph_summary("g1", 1, "gInbox")], "graph-1", true);
    graph
        .script()
        .pages
        .push_back(Err(Error::CursorExpired("syncStateNotFound".into())));
    graph.page(
        vec![
            graph_summary("g1", 1, "gInbox"),
            graph_summary("g2", 2, "gInbox"),
        ],
        "graph-2",
        false,
    );
    t.engine
        .start(t.account, Session::single(graph.clone()), DEFAULT_POLL)
        .unwrap();
    run_for(5).await;
    let end: Vec<(String, bool)> = stored(&t.engine, t.account)
        .await
        .into_iter()
        .map(|(id, _, body)| (id, body.is_some()))
        .collect();
    assert_eq!(
        end,
        [("g1".to_owned(), true), ("g2".to_owned(), true)],
        "the restarted full sync still re-keyed m2"
    );
}

#[tokio::test(start_paused = true)]
async fn the_move_survives_a_restart_after_the_switch() {
    let (t, files) = synced(vec![inbox(1)]).await;
    t.engine
        .list_for_move(t.account, &*Listing::one(vec![key("g1", 1, "gInbox")]))
        .await
        .unwrap();
    t.engine.switch_to_graph(t.account).await.unwrap();
    let engine = reopen(&t, &files).await;
    assert_eq!(
        record(&engine, t.account).await.mail.backend,
        MailBackend::Graph
    );
    let graph = start_graph(&engine, t.account, vec![graph_summary("g1", 1, "gInbox")]);
    run_for(5).await;
    assert_eq!(graph.script().sync_cursors[0], None);
    let end = stored(&engine, t.account).await;
    assert_eq!(end.len(), 1);
    assert_eq!(end[0].0, "g1");
    assert!(end[0].2.is_some());
}
