//! An engine on a store with one account and a scripted source, and helpers to read it back.

use std::sync::Arc;
use std::time::Duration;

use hyperbox_core::contract::calendar::CalendarSource;
use hyperbox_core::contract::model::{
    Account, AccountId, CredentialRef, Endpoint, FolderId, GrantId, MailBackend, MailSemantics,
    MessageId, MessageMeta, ProfileId, Security, ServiceConfig, Smtp, SubmitBackend, ThreadId,
    ThreadRow,
};
use hyperbox_core::contract::query::Query;
use hyperbox_core::contract::session::Session;
use hyperbox_core::contract::source::SyncCursor;
use hyperbox_core::contract::store::{Page, Store};
use hyperbox_store::SqliteStore;
use hyperbox_sync::{DEFAULT_POLL, DEFAULT_UNDO_WINDOW, Engine, Event};
use tempfile::TempDir;
use tokio::sync::broadcast;

use crate::mail::Fake;

pub struct Setup {
    pub engine: Engine,
    pub account: AccountId,
    pub fake: Arc<Fake>,
    pub events: broadcast::Receiver<Event>,
    pub dir: TempDir,
}

/// A password IMAP Account.
pub fn imap_account() -> Account {
    let endpoint = |host: &str, port| Endpoint {
        host: host.into(),
        port,
        security: Security::Tls,
        user: "omar@example.org".into(),
    };
    Account {
        id: AccountId(0),
        address: "omar@example.org".into(),
        name: "Work".into(),
        tone: 1,
        profile: ProfileId::Generic,
        identities: Vec::new(),
        mail: ServiceConfig::new(
            MailBackend::Imap(endpoint("imap.example.org", 993)),
            CredentialRef::Password,
        ),
        submit: ServiceConfig::new(
            SubmitBackend::Smtp(Smtp {
                endpoint: endpoint("smtp.example.org", 465),
                saves_sent: false,
            }),
            CredentialRef::Password,
        ),
        calendar: None,
        semantics: MailSemantics::folders(),
        settings: serde_json::Value::Null,
    }
}

/// An Account on the Gmail API.
pub fn gmail_account() -> Account {
    let oauth = CredentialRef::OAuth {
        grant: GrantId::Mail,
    };
    Account {
        profile: ProfileId::Google,
        mail: ServiceConfig::new(MailBackend::GmailRest, oauth.clone()),
        submit: ServiceConfig::new(SubmitBackend::GmailRest, oauth),
        semantics: MailSemantics::gmail(),
        ..imap_account()
    }
}

/// An IMAP Account signed in with Google (Gmail over IMAP): Gmail labels, archive removes the
/// Inbox label.
pub fn google_imap_account() -> Account {
    let oauth = CredentialRef::OAuth {
        grant: GrantId::Mail,
    };
    let imap = imap_account();
    Account {
        profile: ProfileId::Google,
        mail: ServiceConfig::new(imap.mail.backend, oauth.clone()),
        submit: ServiceConfig::new(imap.submit.backend, oauth),
        semantics: MailSemantics::gmail(),
        ..imap
    }
}

/// The Session of a fake that reads and sends, with `calendar`.
pub fn with_calendar(fake: Arc<Fake>, calendar: Option<Arc<dyn CalendarSource>>) -> Session {
    Session {
        calendar,
        ..Session::single(fake)
    }
}

/// An engine on an in-memory store with `account` (not started).
pub async fn setup(account: Account, fake: Arc<Fake>) -> Setup {
    setup_on(account, fake, Box::new(SqliteStore::in_memory().unwrap())).await
}

/// [`setup`] on a given store.
pub async fn setup_on(account: Account, fake: Arc<Fake>, store: Box<dyn Store>) -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::open(store, dir.path().join("queue.sqlite3"), DEFAULT_UNDO_WINDOW)
        .await
        .unwrap();
    let events = engine.events();
    let account = engine.add_account(account).await.unwrap();
    Setup {
        engine,
        account,
        fake,
        events,
        dir,
    }
}

impl Setup {
    pub fn start(&self) {
        self.engine
            .start(
                self.account,
                Session::single(self.fake.clone()),
                DEFAULT_POLL,
            )
            .unwrap();
    }

    pub fn events(&mut self) -> Vec<Event> {
        let mut out = Vec::new();
        while let Ok(e) = self.events.try_recv() {
            out.push(e);
        }
        out
    }

    pub async fn threads(&self, query: Query) -> Vec<ThreadRow> {
        self.engine
            .read(move |s| {
                s.threads(
                    &query,
                    Page {
                        before: None,
                        limit: 500,
                    },
                )
            })
            .await
            .unwrap()
    }

    /// The Thread and its Messages that hold message `n`.
    pub async fn find(&self, n: u32) -> (ThreadId, MessageMeta) {
        self.find_remote(&format!("m{n}")).await
    }

    /// The Thread and the Message with this `remote_id`.
    pub async fn find_remote(&self, remote_id: &str) -> (ThreadId, MessageMeta) {
        let remote_id = remote_id.to_string();
        for row in self.threads(Query::default()).await {
            let messages = self.engine.read(move |s| s.thread(row.id)).await.unwrap();
            if let Some((m, _)) = messages.into_iter().find(|(m, _)| m.remote_id == remote_id) {
                return (row.id, m);
            }
        }
        panic!("message {remote_id} is not in the store");
    }

    pub async fn message_id(&self, n: u32) -> MessageId {
        self.find(n).await.1.id
    }

    pub async fn folder_id(&self, remote_id: &str) -> FolderId {
        let (account, remote_id) = (self.account, remote_id.to_string());
        self.engine
            .read(move |s| s.folders(account))
            .await
            .unwrap()
            .into_iter()
            .find(|f| f.remote_id == remote_id)
            .unwrap()
            .id
    }

    pub async fn cursor(&self) -> Option<SyncCursor> {
        let account = self.account;
        self.engine.read(move |s| s.cursor(account)).await.unwrap()
    }
}

/// Lets the engine run for `secs` of (paused) tokio time.
pub async fn run_for(secs: u64) {
    tokio::time::sleep(Duration::from_secs(secs)).await;
}

/// Whether the events report a dropped action.
pub fn action_failed(events: &[Event]) -> bool {
    events
        .iter()
        .any(|e| matches!(e, Event::ActionFailed { .. }))
}
