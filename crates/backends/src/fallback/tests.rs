//! The SMTP→Graph switch against the fake SMTP server and `FakeGraph`: what makes it switch,
//! what never does, and the interrupted sends through the engine's Outbox (the message is never
//! sent twice and never lost).

use std::sync::atomic::AtomicUsize;
use std::time::Duration;

use hyperbox_conformance::engine::imap_account;
use hyperbox_conformance::gmail::FakeToken;
use hyperbox_conformance::graph::{CALENDAR_ONLY_TOKEN, FakeGraph, TOKEN as GRAPH_TOKEN};
use hyperbox_conformance::imap::TOKEN as SMTP_TOKEN;
use hyperbox_conformance::mail::{Fake, imap_folders};
use hyperbox_conformance::servers::{Mode, closed_port, settings, submission, token};
use hyperbox_conformance::smtp::FakeSmtp;
use hyperbox_conformance::tls::{Tls, localhost};
use hyperbox_core::contract::model::{AccountId, Address, Draft};
use hyperbox_core::contract::session::Session;
use hyperbox_graph::Graph;
use hyperbox_store::SqliteStore;
use hyperbox_sync::{DEFAULT_POLL, Engine, Event, OutboxId, OutboxState, Service};

use super::*;

/// Microsoft's answer to AUTH when the tenant turned SMTP AUTH off.
const SMTP_AUTH_OFF: &str = "535 5.7.139 Authentication unsuccessful, SmtpClientAuthentication \
is disabled for the Tenant. Visit https://aka.ms/smtp_auth_disabled for more information.";
const CONSENT: &str = "https://login.example.com/organizations/adminconsent?client_id=fake";
const RAW: &[u8] = b"From: lina@example.com\r\nTo: sam@example.com\r\n\
Message-ID: <hb-224@example.com>\r\nSubject: Plans\r\n\r\nSee you there.\r\n";

struct Servers {
    tls: Tls,
    smtp: FakeSmtp,
    graph: FakeGraph,
}

impl Servers {
    async fn start(smtp_auth_off: bool) -> Self {
        let tls = localhost();
        let smtp = FakeSmtp::start(Mode::Tls, &tls).await;
        if smtp_auth_off {
            smtp.lock().sign_in_reply = Some(SMTP_AUTH_OFF.into());
        }
        Self {
            tls,
            smtp,
            graph: FakeGraph::start().await,
        }
    }

    /// The submission of one process: SMTP, then the Graph clients in `graphs`, one per send
    /// (the last one stays).
    fn fallback(&self, graphs: Vec<Graph>) -> FallbackSubmission {
        let settings = settings((closed_port(), Mode::Tls), (self.smtp.address, Mode::Tls));
        FallbackSubmission {
            primary: Arc::new(submission(&settings, token(SMTP_TOKEN), &self.tls)),
            secondary: Arc::new(InTurn {
                graphs,
                sends: AtomicUsize::new(0),
            }),
            smtp_off: Arc::default(),
            consent: Consent::fixed(false, Some(CONSENT.into())),
        }
    }

    fn graph(&self) -> Graph {
        Graph::routed(FakeToken::new(GRAPH_TOKEN), &self.graph.uri()).unwrap()
    }

    fn auth_count(&self) -> usize {
        let smtp = self.smtp.lock();
        smtp.log.iter().filter(|l| l.starts_with("AUTH")).count()
    }

    fn smtp_delivered(&self) -> usize {
        self.smtp.lock().delivered.len()
    }

    fn graph_sent(&self) -> usize {
        self.graph.state().sent.len()
    }
}

/// Graph clients used in turn, one per send; the last one stays. A cut request needs its own
/// one-request server, and the retry goes to the real fake.
struct InTurn {
    graphs: Vec<Graph>,
    sends: AtomicUsize,
}

impl MailSubmission for InTurn {
    fn send<'a>(
        &'a self,
        raw: &'a [u8],
        thread: Option<&'a str>,
    ) -> BoxFuture<'a, Result<SentCopy>> {
        let turn = self.sends.fetch_add(1, Ordering::Relaxed);
        let graph = &self.graphs[turn.min(self.graphs.len() - 1)];
        MailSubmission::send(graph, raw, thread)
    }
}

#[tokio::test]
async fn smtp_auth_off_sends_through_graph_until_the_process_ends() {
    let servers = Servers::start(true).await;
    let fallback = servers.fallback(vec![servers.graph()]);

    assert_eq!(
        fallback.send(RAW, None).await,
        Ok(SentCopy::ServerKept(None))
    );
    assert_eq!(servers.graph.state().sent, [RAW.to_vec()]);
    assert_eq!((servers.smtp_delivered(), servers.auth_count()), (0, 1));

    // The rest of the process: no SMTP sign-in again.
    assert_eq!(
        fallback.send(RAW, None).await,
        Ok(SentCopy::ServerKept(None))
    );
    assert_eq!((servers.graph_sent(), servers.auth_count()), (2, 1));

    // The next start tries SMTP again; the admin turned SMTP AUTH back on.
    servers.smtp.lock().sign_in_reply = None;
    let next_start = servers.fallback(vec![servers.graph()]);
    assert_eq!(next_start.send(RAW, None).await, Ok(SentCopy::AppendNeeded));
    assert_eq!((servers.smtp_delivered(), servers.graph_sent()), (1, 2));
}

#[tokio::test]
async fn send_unconfirmed_never_triggers_fallback() {
    let servers = Servers::start(false).await;
    let fallback = servers.fallback(vec![servers.graph()]);

    // The server took the message and the acknowledgment was lost.
    servers.smtp.lock().drop_after_delivery = true;
    assert_eq!(fallback.send(RAW, None).await, Err(Error::SendUnconfirmed));
    // Every other SMTP failure is its own answer too.
    servers.smtp.lock().drop_after_delivery = false;
    servers.smtp.lock().refuse = Some("sam@example.com".into());
    assert!(matches!(
        fallback.send(RAW, None).await,
        Err(Error::Rejected(_))
    ));
    servers.smtp.lock().refuse = None;
    servers.smtp.lock().refuse_sign_in = true;
    assert!(matches!(
        fallback.send(RAW, None).await,
        Err(Error::Auth(_))
    ));
    servers.smtp.lock().refuse_sign_in = false;
    servers.smtp.lock().greeting = Some("421 4.3.2 busy, try later".into());
    assert!(matches!(
        fallback.send(RAW, None).await,
        Err(Error::Server { .. })
    ));

    assert_eq!(servers.smtp_delivered(), 1);
    assert!(servers.graph.take_seen().is_empty());
    assert!(!fallback.smtp_off.load(Ordering::Relaxed));
    // The next message still goes over SMTP.
    servers.smtp.lock().greeting = None;
    assert_eq!(fallback.send(RAW, None).await, Ok(SentCopy::AppendNeeded));
    assert_eq!((servers.smtp_delivered(), servers.graph_sent()), (2, 0));
}

/// An engine on an in-memory store whose one Account sends through `submit`, with no undo
/// window. Real time: the fakes are real servers.
async fn engine(submit: FallbackSubmission) -> (Engine, AccountId, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::open(
        Box::new(SqliteStore::in_memory().unwrap()),
        dir.path().join("queue.sqlite3"),
        Duration::ZERO,
    )
    .await
    .unwrap();
    let account = engine.add_account(imap_account()).await.unwrap();
    let session = Session {
        mail: Fake::new(imap_folders()),
        submit: Arc::new(submit),
        calendar: None,
    };
    engine.start(account, session, DEFAULT_POLL).unwrap();
    (engine, account, dir)
}

fn draft() -> Draft {
    Draft {
        to: vec![Address {
            name: None,
            email: "sam@example.com".into(),
        }],
        subject: "Plans".into(),
        text: "See you there.".into(),
        ..Draft::default()
    }
}

/// The Message's state once `done` says so (an empty Outbox is `Sent`).
async fn wait_for(
    engine: &Engine,
    id: OutboxId,
    done: impl Fn(&OutboxState) -> bool,
) -> OutboxState {
    for _ in 0..500 {
        let outbox = engine.outbox().await.unwrap();
        let state = outbox
            .iter()
            .find(|item| item.id == id)
            .map_or(OutboxState::Sent, |item| item.state.clone());
        if done(&state) {
            return state;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the Outbox did not settle");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn smtp_auth_off_then_cut_graph_request_is_unconfirmed_and_sent_once_after_retry() {
    let servers = Servers::start(true).await;
    // The first Graph request is cut after a 503 status line: Graph may have taken it.
    let cut = servers.graph.cut_after_status(503, &[]).await;
    let cut = Graph::routed(FakeToken::new(GRAPH_TOKEN), &cut).unwrap();
    let (engine, account, _dir) = engine(servers.fallback(vec![cut, servers.graph()])).await;

    let id = engine.send(account, draft(), None, None).await.unwrap();
    let state = wait_for(&engine, id, |s| matches!(s, OutboxState::Failed(_))).await;
    assert_eq!(
        state,
        OutboxState::Failed(Error::SendUnconfirmed.to_string())
    );
    assert_eq!(servers.graph.take_seen().len(), 1);
    assert_eq!((servers.smtp_delivered(), servers.auth_count()), (0, 1));

    // Never sent again by itself, over SMTP or Graph.
    engine.wake(account);
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(servers.graph.take_seen().is_empty());
    assert_eq!(
        (
            servers.smtp_delivered(),
            servers.auth_count(),
            servers.graph_sent()
        ),
        (0, 1, 0)
    );

    // The person checked Sent and retries: it goes once, through Graph.
    engine.send_now(id).await.unwrap();
    assert_eq!(
        wait_for(&engine, id, |s| *s == OutboxState::Sent).await,
        OutboxState::Sent
    );
    assert_eq!(servers.graph_sent(), 1);
    assert_eq!((servers.smtp_delivered(), servers.auth_count()), (0, 1));
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_graph_token_without_mail_send_keeps_the_message_queued_until_consent() {
    let servers = Servers::start(true).await;
    let no_send = Graph::routed(FakeToken::new(CALENDAR_ONLY_TOKEN), &servers.graph.uri()).unwrap();
    let (engine, account, _dir) = engine(servers.fallback(vec![no_send, servers.graph()])).await;
    let mut events = engine.events();

    let id = engine.send(account, draft(), None, None).await.unwrap();
    let blocked = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(Event::ServiceBlocked {
                service,
                reason,
                help,
                ..
            }) = events.recv().await
            {
                return (service, reason, help);
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(
        blocked,
        (Service::Submit, Blocked::AdminConsent, Some(CONSENT.into()))
    );
    assert_eq!(
        wait_for(&engine, id, |s| *s == OutboxState::Queued).await,
        OutboxState::Queued
    );
    assert_eq!((servers.graph_sent(), servers.smtp_delivered()), (0, 0));

    // The admin consented; "Try again" sends it once.
    engine.retry_service(account, Service::Submit);
    assert_eq!(
        wait_for(&engine, id, |s| *s == OutboxState::Sent).await,
        OutboxState::Sent
    );
    assert_eq!((servers.graph_sent(), servers.smtp_delivered()), (1, 0));
    assert_eq!(servers.auth_count(), 1);
    engine.shutdown().await;
}
