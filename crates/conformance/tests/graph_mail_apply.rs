//! `GraphMail::apply` on the fake Graph mail service: read, flag, move, archive and
//! trash; errors by kind; the interrupted cases (a change Graph stored but did not confirm,
//! offline, an old cursor, an app restart); and, through the engine, a refused sign-in that
//! stops the queue, a move during a full sync's sweep and a message Graph refuses to show.
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hyperbox_conformance::gmail::FakeToken;
use hyperbox_conformance::graph_mail::{
    FakeFolder, FakeGraphMail, INBOX, JUNK, PROJECTS, SENT, TOKEN, TRASH,
};
use hyperbox_conformance::store::file_store;
use hyperbox_core::contract::model::{
    Account, AccountId, CredentialRef, FlagChanges, Flags, GrantId, MailBackend, MailSemantics,
    ProfileId, ServiceConfig, SubmitBackend,
};
use hyperbox_core::contract::session::Session;
use hyperbox_core::contract::source::{
    Action, Applied, Change, Changes, MailCapabilities, MailSource, RemoteFolder, SyncCursor,
};
use hyperbox_core::contract::{BoxFuture, Error, Result};
use hyperbox_graph::{Graph, GraphMail, MailboxLimit};
use hyperbox_sync::{DEFAULT_POLL, Engine};
use serde_json::{Value, json};
use tokio::sync::Notify;

fn source(fake: &FakeGraphMail) -> GraphMail {
    source_with(fake, TOKEN)
}

fn source_with(fake: &FakeGraphMail, token: &str) -> GraphMail {
    GraphMail::routed(FakeToken::new(token), &fake.uri(), &MailboxLimit::new()).unwrap()
}

/// Graph refuses every read of one message from now on (403 `ErrorAccessDenied`).
fn refuse_message_reads(fake: &FakeGraphMail) {
    let mut state = fake.state();
    state.failed_message_reads = usize::MAX;
    state.message_read_failure = Some((403, "ErrorAccessDenied"));
}

/// Every call until `more` is false; the changes in order and the last cursor.
async fn drain(mail: &GraphMail, since: Option<&SyncCursor>) -> (Vec<Change>, SyncCursor) {
    let mut changes = Vec::new();
    let mut cursor = since.cloned();
    for _ in 0..1_000 {
        let page = mail.sync(cursor.as_ref(), 100).await.unwrap();
        changes.extend(page.changes);
        cursor = Some(page.cursor);
        if !page.more {
            return (changes, cursor.unwrap());
        }
    }
    panic!("the sync never ended");
}

fn flags(seen: Option<bool>, starred: Option<bool>, answered: Option<bool>) -> Action {
    Action::SetFlags {
        remote_id: "m1".into(),
        changes: FlagChanges {
            seen,
            starred,
            answered,
        },
    }
}

fn move_to(id: &str, add: &[&str], remove: &[&str]) -> Action {
    Action::Move {
        remote_id: id.into(),
        add: add.iter().map(|s| s.to_string()).collect(),
        remove: remove.iter().map(|s| s.to_string()).collect(),
    }
}

/// The writes the fake saw: method, path and body.
fn writes(fake: &FakeGraphMail) -> Vec<(String, String, Value)> {
    fake.take_seen()
        .into_iter()
        .filter(|s| s.method != "GET")
        .map(|s| (s.method, s.path, s.body))
        .collect()
}

fn folder_of(fake: &FakeGraphMail, id: &str) -> String {
    fake.state().messages[id].folder.clone()
}

#[tokio::test]
async fn a_flag_change_sends_only_the_flags_that_changed() {
    let fake = FakeGraphMail::start().await;
    fake.deliver(INBOX, "m1", "Hello", "2026-11-20T09:00:00Z");
    let mail = source(&fake);

    let read = mail.apply(&flags(Some(true), None, None)).await.unwrap();
    let starred = mail
        .apply(&flags(None, Some(true), Some(true)))
        .await
        .unwrap();
    assert_eq!((read, starred), (Applied::Unchanged, Applied::Unchanged));
    let m1 = fake.state().messages["m1"].json.clone();
    assert_eq!(m1["isRead"], json!(true));
    assert_eq!(m1["flag"], json!({ "flagStatus": "flagged" }));
    assert_eq!(
        writes(&fake),
        [
            (
                "PATCH".into(),
                "/v1.0/me/messages/m1".into(),
                json!({ "isRead": true })
            ),
            (
                "PATCH".into(),
                "/v1.0/me/messages/m1".into(),
                json!({ "flag": { "flagStatus": "flagged" } })
            ),
        ]
    );

    mail.apply(&flags(Some(false), Some(false), None))
        .await
        .unwrap();
    let m1 = fake.state().messages["m1"].json.clone();
    assert_eq!(m1["isRead"], json!(false));
    assert_eq!(m1["flag"], json!({ "flagStatus": "notFlagged" }));
    fake.take_seen();

    // Graph has no answered state to write: no request.
    assert_eq!(
        mail.apply(&flags(None, None, Some(true))).await.unwrap(),
        Applied::Unchanged
    );
    assert!(fake.take_seen().is_empty());
}

#[tokio::test]
async fn move_archive_and_trash_keep_the_id_and_never_delete() {
    let fake = FakeGraphMail::start().await;
    fake.state().folders.push(FakeFolder {
        well_known: Some("archive"),
        ..FakeFolder::new("f-archive", "Archive", None)
    });
    fake.deliver(INBOX, "m1", "One", "2026-11-20T09:00:00Z");
    fake.deliver(INBOX, "m2", "Two", "2026-11-20T10:00:00Z");
    let mail = source(&fake);

    let moved = mail
        .apply(&move_to("m1", &[PROJECTS], &[INBOX]))
        .await
        .unwrap();
    let archived = mail
        .apply(&move_to("m2", &["f-archive"], &[INBOX]))
        .await
        .unwrap();
    let trashed = mail
        .apply(&Action::Trash {
            remote_id: "m1".into(),
        })
        .await
        .unwrap();

    assert_eq!(
        [moved, archived, trashed],
        [Applied::Unchanged, Applied::Unchanged, Applied::Unchanged]
    );
    assert_eq!(folder_of(&fake, "m1"), TRASH);
    assert_eq!(folder_of(&fake, "m2"), "f-archive");
    assert!(fake.state().messages.values().all(|m| !m.deleted));
    assert_eq!(
        writes(&fake),
        [
            ("m1", json!({ "destinationId": PROJECTS })),
            ("m2", json!({ "destinationId": "f-archive" })),
            ("m1", json!({ "destinationId": "deleteditems" })),
        ]
        .map(|(id, body)| (
            "POST".to_owned(),
            format!("/v1.0/me/messages/{id}/move"),
            body
        ))
    );
}

#[tokio::test]
async fn a_move_to_two_folders_or_to_none_is_refused_before_any_request() {
    let fake = FakeGraphMail::start().await;
    fake.deliver(INBOX, "m1", "One", "2026-11-20T09:00:00Z");
    let mail = source(&fake);

    for action in [
        move_to("m1", &[PROJECTS, TRASH], &[INBOX]),
        move_to("m1", &[], &[INBOX]),
    ] {
        let result = mail.apply(&action).await;
        assert!(matches!(result, Err(Error::Rejected(_))), "{result:?}");
    }
    // Nothing to do: no request.
    assert_eq!(
        mail.apply(&move_to("m1", &[INBOX], &[INBOX]))
            .await
            .unwrap(),
        Applied::Unchanged
    );
    assert!(fake.take_seen().is_empty());
    assert_eq!(folder_of(&fake, "m1"), INBOX);
}

#[tokio::test]
async fn errors_map_to_what_the_engine_does() {
    let fake = FakeGraphMail::start().await;
    fake.deliver(INBOX, "m1", "One", "2026-11-20T09:00:00Z");
    let mail = source(&fake);
    let trash = Action::Trash {
        remote_id: "m1".into(),
    };

    // A refused sign-in: one refresh, then Auth, after exactly two requests.
    let refused = source_with(&fake, "refused");
    let result = refused.apply(&trash).await;
    assert!(matches!(result, Err(Error::Auth(_))), "{result:?}");
    assert_eq!(fake.take_seen().len(), 2);

    fake.fault(429, Some("1"), Some("ApplicationThrottled"));
    let result = mail.apply(&trash).await;
    assert!(
        matches!(
            result,
            Err(Error::Server {
                retry_after: Some(1),
                ..
            })
        ),
        "{result:?}"
    );

    fake.fault(403, None, Some("ErrorAccessDenied"));
    let result = mail.apply(&trash).await;
    assert!(matches!(result, Err(Error::Rejected(_))), "{result:?}");
    assert_eq!(folder_of(&fake, "m1"), INBOX);

    // Another 404: the message may be in another mailbox. Not a success.
    fake.fault(404, None, Some("ResourceNotFound"));
    let result = mail.apply(&trash).await;
    assert!(matches!(result, Err(Error::NotFound(_))), "{result:?}");

    // Graph has the message no more: a trash has reached its goal, other changes have not.
    fake.delete("m1");
    assert_eq!(mail.apply(&trash).await.unwrap(), Applied::Unchanged);
    for action in [
        flags(Some(true), None, None),
        move_to("m1", &[PROJECTS], &[INBOX]),
    ] {
        let result = mail.apply(&action).await;
        assert!(matches!(result, Err(Error::NotFound(_))), "{result:?}");
    }

    // Nothing listens on the port: offline, which the engine retries.
    let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = closed.local_addr().unwrap();
    drop(closed);
    let offline = GraphMail::routed(
        FakeToken::new(TOKEN),
        &format!("http://{address}"),
        &MailboxLimit::new(),
    )
    .unwrap();
    let result = offline.apply(&flags(Some(true), None, None)).await;
    assert!(
        matches!(&result, Err(e @ Error::Offline(_)) if e.is_transient()),
        "{result:?}"
    );
}

/// The worst case of a change that moves mail: Graph stored it, and the answer was lost. The
/// engine sends it again; the message is in the target once, nothing is deleted, and a sync
/// from a cursor older than both changes (an app restart with an old cursor) gives where it
/// is, never a delete.
#[tokio::test]
async fn a_move_or_trash_that_graph_stored_without_an_answer_is_safe_to_send_again() {
    let fake = FakeGraphMail::start().await;
    fake.deliver(INBOX, "m1", "One", "2026-11-20T09:00:00Z");
    fake.deliver(INBOX, "m2", "Two", "2026-11-20T10:00:00Z");
    let mail = source(&fake);
    let (_, old) = drain(&mail, None).await;

    for (action, target) in [
        (move_to("m1", &[PROJECTS], &[INBOX]), PROJECTS),
        (
            Action::Trash {
                remote_id: "m2".into(),
            },
            TRASH,
        ),
    ] {
        fake.state().lost_writes = 1;
        let lost = mail.apply(&action).await;
        assert!(
            matches!(&lost, Err(e @ Error::Server { .. }) if e.is_transient()),
            "{lost:?}"
        );
        assert_eq!(mail.apply(&action).await.unwrap(), Applied::Unchanged);
        assert_eq!(folder_of(&fake, action_id(&action)), target);
    }
    assert_eq!(fake.state().messages.len(), 2);
    assert!(fake.state().messages.values().all(|m| !m.deleted));

    for _ in 0..2 {
        let (changes, _) = drain(&source(&fake), Some(&old)).await;
        assert!(
            !changes.iter().any(|c| matches!(c, Change::Deleted { .. })),
            "{changes:?}"
        );
        for (id, folder) in [("m1", PROJECTS), ("m2", TRASH)] {
            assert_eq!(last_folder(&changes, id).as_deref(), Some(folder), "{id}");
        }
    }
}

fn action_id(action: &Action) -> &str {
    match action {
        Action::SetFlags { remote_id, .. }
        | Action::Move { remote_id, .. }
        | Action::Trash { remote_id } => remote_id,
    }
}

/// The folder the last change of `id` puts it in.
fn last_folder(changes: &[Change], id: &str) -> Option<String> {
    changes.iter().rev().find_map(|c| match c {
        Change::Summary(s) if s.remote_id == id => s.folders.first().cloned(),
        Change::Folders { remote_id, folders } if remote_id == id => folders.first().cloned(),
        _ => None,
    })
}

/// A move during a first round makes no extra read: a message read that fails for good
/// (404 `ResourceNotFound`) cannot stop the sync. The engine keeps the
/// message through the sweep (`a_move_during_a_full_sync_keeps_the_message_through_the_sweep`).
#[tokio::test]
async fn a_move_during_a_first_round_needs_no_extra_read() {
    let fake = FakeGraphMail::start().await;
    fake.deliver(INBOX, "i1", "Inbox", "2026-11-20T09:00:00Z");
    fake.deliver(PROJECTS, "p1", "Project", "2026-11-20T10:00:00Z");
    let mail = source(&fake);
    let first = mail.sync(None, 100).await.unwrap();
    assert!(first.more);

    // From a folder not read yet to the Inbox, read already.
    mail.apply(&move_to("p1", &[INBOX], &[PROJECTS]))
        .await
        .unwrap();
    {
        let mut state = fake.state();
        state.failed_message_reads = usize::MAX;
        state.message_read_failure = Some((404, "ResourceNotFound"));
    }
    fake.take_seen();
    drain(&mail, Some(&first.cursor)).await;
    assert!(
        fake.take_seen()
            .iter()
            .all(|s| s.path != "/v1.0/me/messages/p1"),
        "a message read after a move"
    );
}

// The engine.

fn graph_account() -> Account {
    let oauth = CredentialRef::OAuth {
        grant: GrantId::Mail,
    };
    Account {
        profile: ProfileId::Microsoft,
        mail: ServiceConfig::new(MailBackend::Graph, oauth.clone()),
        submit: ServiceConfig::new(SubmitBackend::Graph, oauth),
        semantics: MailSemantics::folders(),
        ..hyperbox_conformance::engine::imap_account()
    }
}

/// `GraphMail` for the engine. Armed, it holds the second call of a full sync (the Inbox is
/// read, the other folders are not), and the first call after that round (its sweep is done),
/// each until `release`.
/// A `GraphMail` in `restart` takes the place of the current one right after the next
/// change, as after an app stop: nothing the old one held in memory stays.
struct Held {
    inner: Mutex<Arc<GraphMail>>,
    restart: Mutex<Option<GraphMail>>,
    armed: Mutex<Option<usize>>,
    calls: AtomicUsize,
    round_end: Mutex<Option<usize>>,
    entered: Notify,
    release: Notify,
}

impl Held {
    fn new(inner: GraphMail) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(Arc::new(inner)),
            restart: Mutex::default(),
            armed: Mutex::default(),
            calls: AtomicUsize::new(0),
            round_end: Mutex::default(),
            entered: Notify::new(),
            release: Notify::new(),
        })
    }

    fn inner(&self) -> Arc<GraphMail> {
        self.inner.lock().unwrap().clone()
    }
}

impl MailSource for Held {
    fn connect(&self) -> BoxFuture<'_, Result<MailCapabilities>> {
        let inner = self.inner();
        Box::pin(async move { inner.connect().await })
    }
    fn folders(&self) -> BoxFuture<'_, Result<Vec<RemoteFolder>>> {
        let inner = self.inner();
        Box::pin(async move { inner.folders().await })
    }
    fn sync<'a>(
        &'a self,
        since: Option<&'a SyncCursor>,
        limit: usize,
    ) -> BoxFuture<'a, Result<Changes>> {
        Box::pin(async move {
            let n = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
            let hold = {
                let mut armed = self.armed.lock().unwrap();
                match *armed {
                    Some(0) if since.is_none() => {
                        *armed = Some(n);
                        false
                    }
                    Some(start) if start > 0 && n == start + 1 => true,
                    _ => self
                        .round_end
                        .lock()
                        .unwrap()
                        .is_some_and(|end| n == end + 1),
                }
            };
            if hold {
                self.entered.notify_one();
                self.release.notified().await;
            }
            let page = self.inner().sync(since, limit).await?;
            let started = self.armed.lock().unwrap().filter(|s| *s > 0);
            if started.is_some() && !page.more {
                self.round_end.lock().unwrap().get_or_insert(n);
            }
            Ok(page)
        })
    }
    fn apply<'a>(&'a self, action: &'a Action) -> BoxFuture<'a, Result<Applied>> {
        Box::pin(async move {
            let applied = self.inner().apply(action).await;
            if let Some(mail) = self.restart.lock().unwrap().take() {
                *self.inner.lock().unwrap() = Arc::new(mail);
            }
            applied
        })
    }
    fn attachment<'a>(&'a self, id: &'a str, part: &'a str) -> BoxFuture<'a, Result<Vec<u8>>> {
        Box::pin(async move { self.inner().attachment(id, part).await })
    }
    fn append<'a>(&'a self, f: &'a str, raw: &'a [u8], flags: Flags) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move { self.inner().append(f, raw, flags).await })
    }
}

struct Run {
    dir: tempfile::TempDir,
    engine: Engine,
    id: AccountId,
}

impl Run {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let engine = Self::open(&dir).await;
        let id = engine.add_account(graph_account()).await.unwrap();
        Self { dir, engine, id }
    }

    async fn open(dir: &tempfile::TempDir) -> Engine {
        Engine::open(
            file_store(dir),
            dir.path().join("queue.sqlite3"),
            Duration::ZERO,
        )
        .await
        .unwrap()
    }

    fn start(&self, fake: &FakeGraphMail, mail: Arc<dyn MailSource>) {
        let session = Session {
            mail,
            submit: Arc::new(Graph::routed(FakeToken::new(TOKEN), &fake.uri()).unwrap()),
            calendar: None,
        };
        self.engine.start(self.id, session, DEFAULT_POLL).unwrap();
    }

    fn idle(&self) -> bool {
        self.engine.account_state(self.id) == Some(hyperbox_sync::AccountState::Idle)
    }

    async fn rows(&self) -> Vec<String> {
        let id = self.id;
        let mut rows = self.engine.read(move |s| s.remote_ids(id)).await.unwrap();
        rows.sort();
        rows
    }

    async fn until(&self, what: &str, mut done: impl AsyncFnMut(&Self) -> bool) {
        tokio::time::timeout(Duration::from_secs(10), async {
            while !done(self).await {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("timed out: {what}"));
    }

    /// The store's folders of the message `remote`, by remote id.
    async fn folders_of(&self, remote: &str) -> Vec<String> {
        let (id, remote) = (self.id, remote.to_owned());
        self.engine
            .read(move |s| {
                let folders = s.folders(id)?;
                let thread = s.threads_for_remote(id, std::slice::from_ref(&remote))?[0];
                let meta = s
                    .thread(thread)?
                    .into_iter()
                    .map(|(m, _)| m)
                    .find(|m| m.remote_id == remote)
                    .unwrap();
                Ok(folders
                    .into_iter()
                    .filter(|f| meta.folders.contains(&f.id))
                    .map(|f| f.remote_id)
                    .collect())
            })
            .await
            .unwrap()
    }

    /// Moves the thread of the message `remote` from `from` to `to` (remote folder ids).
    async fn move_message(&self, remote: &str, from: &str, to: &str) {
        let (id, remote) = (self.id, remote.to_owned());
        let (from, to) = (from.to_owned(), to.to_owned());
        let (thread, add, remove) = self
            .engine
            .read(move |s| {
                let folders = s.folders(id)?;
                let local = |r: &str| folders.iter().find(|f| f.remote_id == r).unwrap().id;
                let thread = s.threads_for_remote(id, &[remote])?[0];
                Ok((thread, vec![local(&to)], vec![local(&from)]))
            })
            .await
            .unwrap();
        self.engine.move_to(thread, add, remove).await.unwrap();
    }
}

/// A move made while a full sync runs, from a folder not read yet to one read already, is
/// in no page of that round. The engine notes its id as seen when the job ends, in the queue's
/// database, so the sweep keeps it, also when the app stops right after the move.
#[tokio::test]
async fn a_move_during_a_full_sync_keeps_the_message_through_the_sweep() {
    let fake = FakeGraphMail::start().await;
    fake.deliver(INBOX, "i1", "Inbox", "2026-11-20T09:00:00Z");
    fake.deliver(PROJECTS, "p1", "Project", "2026-11-20T10:00:00Z");
    let run = Run::new().await;
    let held = Held::new(source(&fake));
    run.start(&fake, held.clone());
    run.until("the first sync", async |r| r.rows().await == ["i1", "p1"])
        .await;

    *held.armed.lock().unwrap() = Some(0);
    fake.expire_links();
    run.engine.wake(run.id);
    tokio::time::timeout(Duration::from_secs(10), held.entered.notified())
        .await
        .expect("the full sync read the Inbox");
    // A restart right after the move: a new `GraphMail`, the queue's database stays.
    *held.restart.lock().unwrap() = Some(source(&fake));
    run.move_message("p1", PROJECTS, INBOX).await;
    held.release.notify_one();
    run.until("the round ended", async |_| {
        held.round_end.lock().unwrap().is_some()
    })
    .await;
    // The call after the round is held: the sweep is done, and no later round gave p1 again.
    run.engine.wake(run.id);
    tokio::time::timeout(Duration::from_secs(10), held.entered.notified())
        .await
        .expect("a call after the sweep");

    assert_eq!(folder_of(&fake, "p1"), INBOX);
    assert_eq!(run.rows().await, ["i1", "p1"]);
    assert_eq!(run.folders_of("p1").await, [INBOX]);
    held.release.notify_one();
    run.engine.shutdown().await;
}

/// A Graph message is in one folder. A thread move takes only the messages in the folder it
/// leaves, as Outlook does: the person's reply in Sent stays in Sent, on the server and in the
/// local view, also after the next sync.
#[tokio::test]
async fn a_thread_move_leaves_the_sent_reply_in_sent() {
    const ARCHIVE: &str = "f-archive";
    let fake = FakeGraphMail::start().await;
    fake.state().folders.push(FakeFolder {
        well_known: Some("archive"),
        ..FakeFolder::new(ARCHIVE, "Archive", None)
    });
    fake.deliver(INBOX, "i1", "Plan", "2026-11-20T09:00:00Z");
    fake.deliver(SENT, "s1", "Re: Plan", "2026-11-20T10:00:00Z");
    fake.state().messages.get_mut("s1").unwrap().json["conversationId"] = json!("conv-i1");
    let run = Run::new().await;
    run.start(&fake, Arc::new(source(&fake)));
    run.until("the first sync", async |r| r.rows().await == ["i1", "s1"])
        .await;
    let id = run.id;
    let threads = run
        .engine
        .read(move |s| {
            Ok([
                s.threads_for_remote(id, &["i1".into()])?,
                s.threads_for_remote(id, &["s1".into()])?,
            ])
        })
        .await
        .unwrap();
    assert_eq!(threads[0], threads[1], "one thread");

    fake.take_seen();
    run.move_message("i1", INBOX, ARCHIVE).await;
    assert_eq!(run.folders_of("i1").await, [ARCHIVE]);
    assert_eq!(run.folders_of("s1").await, [SENT]);
    run.until("Graph made the move", async |_| {
        folder_of(&fake, "i1") == ARCHIVE
    })
    .await;
    run.engine.wake(run.id);
    run.until("the next sync", async |_| {
        fake.state()
            .seen
            .iter()
            .any(|s| s.method == "GET" && s.path.contains("messages/delta"))
    })
    .await;
    run.until("idle", async |r| {
        r.engine.account_state(r.id) == Some(hyperbox_sync::AccountState::Idle)
    })
    .await;

    let writes = writes(&fake);
    assert_eq!(writes.len(), 1, "{writes:?}");
    assert_eq!(folder_of(&fake, "s1"), SENT);
    assert_eq!(run.folders_of("i1").await, [ARCHIVE]);
    assert_eq!(run.folders_of("s1").await, [SENT]);
    run.engine.shutdown().await;
}

/// Queued changes with a refused sign-in: the first one stops the queue (one refresh, two
/// requests), and none of the others is sent.
#[tokio::test]
async fn a_refused_sign_in_stops_the_queued_changes_at_the_first() {
    let fake = FakeGraphMail::start().await;
    for id in ["m1", "m2", "m3"] {
        fake.deliver(INBOX, id, id, "2026-11-20T09:00:00Z");
    }
    let run = Run::new().await;
    run.start(&fake, Arc::new(source(&fake)));
    run.until("the first sync", async |r| r.rows().await.len() == 3)
        .await;
    run.engine.shutdown().await;

    let engine = Run::open(&run.dir).await;
    for id in ["m1", "m2", "m3"] {
        let remote = id.to_owned();
        let account = run.id;
        let thread = engine
            .read(move |s| Ok(s.threads_for_remote(account, &[remote])?[0]))
            .await
            .unwrap();
        engine.trash(thread).await.unwrap();
    }
    fake.take_seen();
    let run = Run { engine, ..run };
    run.start(&fake, Arc::new(source_with(&fake, "refused")));
    run.until("sign-in needed", async |r| {
        r.engine.account_state(r.id) == Some(hyperbox_sync::AccountState::SignInNeeded)
    })
    .await;

    let writes = writes(&fake);
    assert_eq!(writes.len(), 2, "{writes:?}");
    assert!(writes.iter().all(|(_, path, _)| path.ends_with("/move")));
    assert!(fake.state().messages.values().all(|m| m.folder == INBOX));
    run.engine.shutdown().await;
}

/// A move Graph stored without an answer, then the app stops with the job pending and starts
/// again with an old cursor: the job is sent again (to the same folder), the message is there
/// once, in the target, and nothing is deleted.
#[tokio::test]
async fn a_lost_move_answer_then_a_restart_with_an_old_cursor_loses_nothing() {
    let fake = FakeGraphMail::start().await;
    fake.deliver(INBOX, "m1", "One", "2026-11-20T09:00:00Z");
    fake.deliver(INBOX, "m2", "Two", "2026-11-20T10:00:00Z");
    let run = Run::new().await;
    run.start(&fake, Arc::new(source(&fake)));
    run.until("the first sync", async |r| r.rows().await == ["m1", "m2"])
        .await;
    let id = run.id;
    let old = run
        .engine
        .read(move |s| s.cursor(id))
        .await
        .unwrap()
        .unwrap();

    fake.state().lost_writes = usize::MAX;
    run.move_message("m1", INBOX, PROJECTS).await;
    run.until("Graph stored the move", async |_| {
        folder_of(&fake, "m1") == PROJECTS
    })
    .await;
    run.engine.shutdown().await;
    fake.state().lost_writes = 0;

    file_store(&run.dir).set_cursor(run.id, &old).unwrap();
    let engine = Run::open(&run.dir).await;
    let run = Run { engine, ..run };
    fake.take_seen();
    run.start(&fake, Arc::new(source(&fake)));
    run.until("the move again", async |_| {
        fake.state()
            .seen
            .iter()
            .any(|s| s.method == "POST" && s.path.ends_with("/m1/move"))
    })
    .await;
    run.until("the store has the move", async |r| {
        r.folders_of("m1").await == [PROJECTS]
    })
    .await;
    run.until("the sync from the old cursor", async |_| {
        fake.state()
            .seen
            .iter()
            .any(|s| s.method == "GET" && s.path.contains("messages/delta"))
    })
    .await;
    run.until("idle", async |r| {
        r.engine.account_state(r.id) == Some(hyperbox_sync::AccountState::Idle)
    })
    .await;

    assert_eq!(run.rows().await, ["m1", "m2"]);
    assert_eq!(run.folders_of("m1").await, [PROJECTS]);
    assert_eq!(fake.state().messages.len(), 2);
    assert!(fake.state().messages.values().all(|m| !m.deleted));
    assert_eq!(folder_of(&fake, "m1"), PROJECTS);
    run.engine.shutdown().await;
}

/// A message that left Junk, and Graph refuses to say more (403 `ErrorAccessDenied`): it leaves
/// Junk in the store and is not deleted, and the folders after Junk still sync.
#[tokio::test]
async fn a_removed_message_graph_refuses_leaves_its_folder_and_later_folders_sync() {
    let fake = FakeGraphMail::start().await;
    fake.deliver(JUNK, "j1", "Offer", "2026-11-20T09:00:00Z");
    fake.deliver(JUNK, "j2", "Prize", "2026-11-20T10:00:00Z");
    let run = Run::new().await;
    run.start(&fake, Arc::new(source(&fake)));
    run.until("the first sync", async |r| {
        r.rows().await == ["j1", "j2"] && r.idle()
    })
    .await;

    fake.delete("j1");
    fake.deliver(PROJECTS, "p1", "Project", "2026-11-20T11:00:00Z");
    refuse_message_reads(&fake);
    run.engine.wake(run.id);
    run.until("the mail of a folder after Junk", async |r| {
        r.rows().await == ["j1", "j2", "p1"]
    })
    .await;

    assert!(run.folders_of("j1").await.is_empty());
    assert_eq!(run.folders_of("j2").await, [JUNK]);
    run.engine.shutdown().await;
}

/// A message moved to the Inbox, whose page comes first. The app stops before the old folder's
/// page is saved, and Graph then refuses the message: it stays in the Inbox, also when the app
/// stops again after the page's changes were saved and before its cursor was.
#[tokio::test]
async fn a_moved_message_graph_refuses_after_a_restart_stays_in_its_new_folder() {
    let fake = FakeGraphMail::start().await;
    fake.deliver(PROJECTS, "p1", "Project", "2026-11-20T09:00:00Z");
    let run = Run::new().await;
    run.start(&fake, Arc::new(source(&fake)));
    run.until("the first sync", async |r| {
        r.rows().await == ["p1"] && r.idle()
    })
    .await;
    fake.state().failed_message_reads = usize::MAX;
    fake.move_to("p1", INBOX);
    run.engine.wake(run.id);
    run.until("the old folder's page failed", async |r| {
        matches!(
            r.engine.account_state(r.id),
            Some(hyperbox_sync::AccountState::Offline(_))
        )
    })
    .await;
    assert_eq!(run.folders_of("p1").await, [INBOX]);
    run.engine.shutdown().await;
    let cut = file_store(&run.dir).cursor(run.id).unwrap().unwrap();

    refuse_message_reads(&fake);
    let mut run = run;
    for time in ["the page", "the page again"] {
        file_store(&run.dir).set_cursor(run.id, &cut).unwrap();
        run.engine = Run::open(&run.dir).await;
        run.start(&fake, Arc::new(source(&fake)));
        let id = run.id;
        run.until(time, async |r| {
            r.engine.read(move |s| s.cursor(id)).await.unwrap() != Some(cut.clone()) && r.idle()
        })
        .await;
        assert_eq!(run.folders_of("p1").await, [INBOX], "{time}");
        run.engine.shutdown().await;
    }
}
