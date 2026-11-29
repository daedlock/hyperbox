//! Mail conformance cases shared by backend integration tests. A fixture gives the parts of
//! its backend (a [`MailSource`] and a [`MailSubmission`]); the suite builds the [`Session`].
use crate::store::file_store;
use hyperbox_core::contract::{
    Error,
    model::{Account, Address, Draft},
    session::Session,
    source::{MailSource, MailSubmission},
};
use hyperbox_sync::{DEFAULT_POLL, Engine, OutboxState};
use std::{sync::Arc, time::Duration};

pub use crate::mail_suite as mail;

#[macro_export]
macro_rules! mail_suite {
    ($builder:expr) => {
        #[tokio::test]
        async fn cold_sync() {
            $crate::suite::cold_sync(&($builder)().await).await;
        }
        #[tokio::test]
        async fn page_cut_mid_way_then_resumed() {
            $crate::suite::page_cut_mid_way_then_resumed(&($builder)().await).await;
        }
        #[tokio::test]
        async fn restart_with_old_cursor_is_idempotent() {
            $crate::suite::restart_with_old_cursor_is_idempotent(&($builder)().await).await;
        }
        #[tokio::test]
        async fn auth_401_on_page_3_stops_the_batch() {
            $crate::suite::auth_401_on_page_3_stops_the_batch(&($builder)().await).await;
        }
        #[tokio::test]
        async fn uidvalidity_change_keeps_rows_and_pending_jobs() {
            $crate::suite::uidvalidity_change_keeps_rows_and_pending_jobs(&($builder)().await)
                .await;
        }
        #[tokio::test]
        async fn full_sync_sweep_keeps_rows_with_pending_jobs() {
            $crate::suite::full_sync_sweep_keeps_rows_with_pending_jobs(&($builder)().await).await;
        }
        #[tokio::test]
        async fn connect_is_called_once_per_round() {
            $crate::suite::connect_is_called_once_per_round(&($builder)().await).await;
        }
        #[tokio::test]
        async fn send_cut_between_auth_and_data_is_unconfirmed_and_never_sent_twice() {
            let fixture = ($builder)().await;
            $crate::suite::interrupted_send(&fixture).await;
        }
    };
}

#[allow(async_fn_in_trait)]
pub trait MailFixture {
    fn cut_next_fetch(&self) -> Box<dyn Fn() + Send + Sync>;
    async fn seed(&self);
    async fn expire_and_remove_two(&self);
    fn ids(&self) -> Vec<String>;
    fn ids_after_sweep(&self) -> Vec<String>;
    fn refused_source(&self) -> Arc<dyn MailSource>;
    /// The Account the source belongs to.
    fn account(&self) -> Account;
    fn source(&self) -> Arc<dyn MailSource>;
    /// How the Account sends. The interrupted-send case cuts it between AUTH and DATA.
    fn submission(&self) -> Arc<dyn MailSubmission>;
    async fn at_gate(&self);
    async fn read_started(&self) -> bool;
    async fn attempts(&self) -> usize;
}

/// A backend that pushes changes on several connections at once (contract v14c,
/// `PushKind::Idle { many: true }`).
#[allow(async_fn_in_trait)]
pub trait PushFixture: MailFixture {
    /// A Folder other than the Inbox, by remote id.
    fn other_folder(&self) -> String;
    /// A new Message arrives in the Inbox on the server; returns its remote id.
    async fn deliver_to_inbox(&self) -> String;
}

/// Push (contract v14c): while a person reads another Folder, new mail in the Inbox shows
/// within 2 s, long before the poll (60 s).
pub async fn new_mail_in_inbox_shows_within_2_s_while_another_folder_is_open(f: &impl PushFixture) {
    f.seed().await;
    let dir = tempfile::tempdir().unwrap();
    let engine = Run::open(&dir).await;
    let id = engine.add_account(f.account()).await.unwrap();
    engine.start(id, session(f), DEFAULT_POLL).unwrap();
    let rows = || async {
        let mut rows = engine.read(move |s| s.remote_ids(id)).await.unwrap();
        rows.sort();
        rows
    };
    tokio::time::timeout(Duration::from_secs(8), async {
        while rows().await != f.ids() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the first sync");
    let other = f.other_folder();
    engine.select_folder(id, Some(other.clone()));
    engine.folder_page(id, other, None).await.unwrap();

    let arrived = f.deliver_to_inbox().await;
    tokio::time::timeout(Duration::from_secs(2), async {
        while !rows().await.contains(&arrived) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the new mail shows within 2 s");
    engine.shutdown().await;
}

/// The fixture's parts as the Session the engine runs.
fn session(fixture: &impl MailFixture) -> Session {
    Session {
        mail: fixture.source(),
        submit: fixture.submission(),
        calendar: None,
    }
}

pub async fn interrupted_send(fixture: &impl MailFixture) {
    let dir = tempfile::tempdir().unwrap();
    let queue = dir.path().join("queue.sqlite3");
    let open = || Engine::open(file_store(&dir), &queue, Duration::ZERO);
    let engine = open().await.unwrap();
    let id = engine.add_account(fixture.account()).await.unwrap();
    let draft = Draft {
        to: vec![Address {
            name: None,
            email: "reader@example.com".into(),
        }],
        subject: "Interrupted submission".into(),
        text: "Hello.".into(),
        ..Draft::default()
    };
    engine.send(id, draft, None, None).await.unwrap();
    engine.start(id, session(fixture), DEFAULT_POLL).unwrap();
    tokio::time::timeout(Duration::from_secs(10), fixture.at_gate())
        .await
        .expect("pre-submission gate");
    assert_eq!(
        engine.outbox().await.unwrap()[0].state,
        OutboxState::Sending
    );
    assert!(!fixture.read_started().await);
    engine.shutdown().await;
    drop(engine);
    let engine = open().await.unwrap();
    assert_eq!(
        engine.outbox().await.unwrap()[0].state,
        OutboxState::Failed(Error::SendUnconfirmed.to_string())
    );
    engine.start(id, session(fixture), DEFAULT_POLL).unwrap();
    // The account worker drains due submissions before its first folder read.
    tokio::time::timeout(Duration::from_secs(10), async {
        while !fixture.read_started().await {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("restart reached sync");
    let outbox = engine.outbox().await.unwrap();
    assert_eq!(outbox.len(), 1);
    assert_eq!(
        outbox[0].state,
        OutboxState::Failed(Error::SendUnconfirmed.to_string())
    );
    assert_eq!(fixture.attempts().await, 0);
    engine.shutdown().await;
}

use hyperbox_core::contract::{
    BoxFuture, Result,
    model::{AccountId, FlagChanges, Flags},
    source::{Action, Applied, Changes, MailCapabilities, RemoteFolder, SyncCursor},
};
use hyperbox_sync::AccountState;
use std::sync::Mutex;
use tokio::sync::Notify;

// Ask the real source for one message per page so a small mailbox crosses checkpoints.
struct Pages {
    source: Arc<dyn MailSource>,
    refused: Arc<dyn MailSource>,
    cut_next_fetch: Box<dyn Fn() + Send + Sync>,
    fault: Fault,
    cursors: Mutex<Vec<Option<SyncCursor>>>,
    /// For each `connect`: how many `sync` calls came before it.
    connects: Mutex<Vec<usize>>,
    entered: Notify,
    actions: Mutex<Vec<Action>>,
    release: Notify,
}
#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    CutSecond,
    RefuseThird,
    HoldRescan,
}
impl MailSource for Pages {
    fn connect(&self) -> BoxFuture<'_, Result<MailCapabilities>> {
        let syncs = self.cursors.lock().unwrap().len();
        self.connects.lock().unwrap().push(syncs);
        self.source.connect()
    }
    fn folders(&self) -> BoxFuture<'_, Result<Vec<RemoteFolder>>> {
        self.source.folders()
    }
    fn sync<'a>(
        &'a self,
        since: Option<&'a SyncCursor>,
        _: usize,
    ) -> BoxFuture<'a, Result<Changes>> {
        Box::pin(async move {
            let n = {
                let mut list = self.cursors.lock().unwrap();
                list.push(since.cloned());
                list.len()
            };
            if n == 3 && self.fault == Fault::RefuseThird {
                return self.refused.sync(since, 1).await;
            }
            if n > 1 && since.is_none() && self.fault == Fault::HoldRescan {
                self.entered.notify_one();
                self.release.notified().await;
            }
            if n == 2 && self.fault == Fault::CutSecond {
                (self.cut_next_fetch)();
                let error = self
                    .source
                    .sync(since, 1)
                    .await
                    .expect_err("interrupted fetch");
                self.entered.notify_one();
                return Err(error);
            }
            self.source.sync(since, 1).await
        })
    }
    fn apply<'a>(&'a self, action: &'a Action) -> BoxFuture<'a, Result<Applied>> {
        self.actions.lock().unwrap().push(action.clone());
        Box::pin(async { Err(Error::Offline("action held".into())) })
    }
    fn attachment<'a>(&'a self, id: &'a str, part: &'a str) -> BoxFuture<'a, Result<Vec<u8>>> {
        self.source.attachment(id, part)
    }
    fn append<'a>(&'a self, f: &'a str, raw: &'a [u8], flags: Flags) -> BoxFuture<'a, Result<()>> {
        self.source.append(f, raw, flags)
    }
}

struct Run {
    dir: tempfile::TempDir,
    id: AccountId,
    engine: Engine,
    pages: Arc<Pages>,
    submit: Arc<dyn MailSubmission>,
}
impl Run {
    async fn new(f: &impl MailFixture, fault: Fault) -> Self {
        f.seed().await;
        let dir = tempfile::tempdir().unwrap();
        let engine = Self::open(&dir).await;
        let id = engine.add_account(f.account()).await.unwrap();
        let pages = Arc::new(Pages {
            source: f.source(),
            refused: f.refused_source(),
            cut_next_fetch: f.cut_next_fetch(),
            fault,
            cursors: Mutex::default(),
            connects: Mutex::default(),
            entered: Notify::new(),
            actions: Mutex::default(),
            release: Notify::new(),
        });
        let run = Self {
            dir,
            id,
            engine,
            pages,
            submit: f.submission(),
        };
        run.engine.start(id, run.session(), DEFAULT_POLL).unwrap();
        run
    }
    fn session(&self) -> Session {
        Session {
            mail: self.pages.clone(),
            submit: self.submit.clone(),
            calendar: None,
        }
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
    async fn state(&self, wanted: AccountState) {
        tokio::time::timeout(Duration::from_secs(8), async {
            while self.engine.account_state(self.id) != Some(wanted.clone()) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap_or_else(|_| {
            panic!(
                "wanted {wanted:?}, saw {:?}",
                self.engine.account_state(self.id)
            )
        });
    }
    async fn local_ids(&self) -> Vec<(String, i64)> {
        let account = self.id;
        self.engine
            .read(move |s| {
                let remote = s.remote_ids(account)?;
                let mut rows = Vec::new();
                for thread in s.threads_for_remote(account, &remote)? {
                    for (message, _) in s.thread(thread)? {
                        rows.push((message.remote_id, message.id.0));
                    }
                }
                rows.sort();
                Ok(rows)
            })
            .await
            .unwrap()
    }
    async fn rows(&self) -> Vec<String> {
        let id = self.id;
        let mut rows = self.engine.read(move |s| s.remote_ids(id)).await.unwrap();
        rows.sort();
        rows
    }
    async fn reopen_and_start(&mut self) {
        self.engine = Self::open(&self.dir).await;
        self.engine
            .start(self.id, self.session(), DEFAULT_POLL)
            .unwrap();
    }
}
pub async fn cold_sync(f: &impl MailFixture) {
    let run = Run::new(f, Fault::None).await;
    run.state(AccountState::Idle).await;
    assert_eq!(run.rows().await, f.ids());
    run.engine.shutdown().await;
}
/// The engine asks the source what it offers at the start of each sync round, before the
/// round's first page, and never between pages.
pub async fn connect_is_called_once_per_round(f: &impl MailFixture) {
    let run = Run::new(f, Fault::None).await;
    run.state(AccountState::Idle).await;
    let first = run.pages.cursors.lock().unwrap().len();
    assert!(first > 1, "the first round has several pages");
    assert_eq!(*run.pages.connects.lock().unwrap(), [0]);
    run.engine.wake(run.id);
    tokio::time::timeout(Duration::from_secs(8), async {
        while run.pages.cursors.lock().unwrap().len() == first {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("a second round");
    run.state(AccountState::Idle).await;
    assert_eq!(*run.pages.connects.lock().unwrap(), [0, first]);
    run.engine.shutdown().await;
}
pub async fn page_cut_mid_way_then_resumed(f: &impl MailFixture) {
    let mut run = Run::new(f, Fault::CutSecond).await;
    tokio::time::timeout(Duration::from_secs(8), run.pages.entered.notified())
        .await
        .unwrap();
    run.engine.shutdown().await;
    assert_eq!(file_store(&run.dir).remote_ids(run.id).unwrap().len(), 1);
    run.reopen_and_start().await;
    run.state(AccountState::Idle).await;
    assert_eq!(run.rows().await, f.ids());
    let cursors = run.pages.cursors.lock().unwrap().clone();
    assert!(cursors[1].is_some());
    assert_eq!(cursors[1], cursors[2]);
    run.engine.shutdown().await;
}
pub async fn restart_with_old_cursor_is_idempotent(f: &impl MailFixture) {
    let mut run = Run::new(f, Fault::None).await;
    run.state(AccountState::Idle).await;
    let stable = run.local_ids().await;
    let old = run.pages.cursors.lock().unwrap()[1].clone().unwrap();
    run.engine.shutdown().await;
    file_store(&run.dir).set_cursor(run.id, &old).unwrap();
    let count = run.pages.cursors.lock().unwrap().len();
    run.reopen_and_start().await;
    run.state(AccountState::Idle).await;
    assert_eq!(run.pages.cursors.lock().unwrap()[count], Some(old));
    assert_eq!(run.local_ids().await, stable);
    assert_eq!(run.rows().await, f.ids());
    run.engine.shutdown().await;
}
pub async fn auth_401_on_page_3_stops_the_batch(f: &impl MailFixture) {
    let run = Run::new(f, Fault::RefuseThird).await;
    run.state(AccountState::SignInNeeded).await;
    assert_eq!(run.pages.cursors.lock().unwrap().len(), 3);
    assert_eq!(run.rows().await.len(), 2);
    run.engine.shutdown().await;
}
async fn expired(f: &impl MailFixture, check_midway: bool) {
    let mut run = Run::new(
        f,
        if check_midway {
            Fault::HoldRescan
        } else {
            Fault::None
        },
    )
    .await;
    run.state(AccountState::Idle).await;
    run.engine.shutdown().await;
    run.engine = Run::open(&run.dir).await;
    let ids = f.ids();
    let account = run.id;
    let first = ids[0].clone();
    let message = run
        .engine
        .read(move |s| {
            let thread = s.threads_for_remote(account, &[first])?[0];
            Ok(s.thread(thread)?[0].0.id)
        })
        .await
        .unwrap();
    run.engine
        .set_flags(
            message,
            FlagChanges {
                starred: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    f.expire_and_remove_two().await;
    run.engine
        .start(run.id, run.session(), DEFAULT_POLL)
        .unwrap();
    if check_midway {
        tokio::time::timeout(Duration::from_secs(8), run.pages.entered.notified())
            .await
            .expect("full scan started after cursor expiry");
        assert_eq!(run.rows().await, ids);
        run.pages.release.notify_one();
    }
    tokio::time::timeout(Duration::from_secs(8), async {
        while run.rows().await.contains(&ids[1]) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("sweep removed the unprotected row");
    assert_eq!(run.rows().await, f.ids_after_sweep());
    assert!(
        run.engine
            .read(move |s| Ok(s.message(message)?.1.flags.starred))
            .await
            .unwrap()
    );
    // Reopen after the sweep. The worker must still have the exact star job to retry.
    run.engine.shutdown().await;
    run.pages.actions.lock().unwrap().clear();
    run.reopen_and_start().await;
    tokio::time::timeout(Duration::from_secs(8), async {
        while run.pages.actions.lock().unwrap().is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("pending job replayed");
    let expected = Action::SetFlags {
        remote_id: ids[0].clone(),
        changes: FlagChanges {
            starred: Some(true),
            ..Default::default()
        },
    };
    assert_eq!(run.pages.actions.lock().unwrap()[0], expected);
    run.engine.shutdown().await;
}
pub async fn uidvalidity_change_keeps_rows_and_pending_jobs(f: &impl MailFixture) {
    expired(f, true).await;
}
pub async fn full_sync_sweep_keeps_rows_with_pending_jobs(f: &impl MailFixture) {
    expired(f, false).await;
}
