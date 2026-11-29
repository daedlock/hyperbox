//! `GraphMail` as the account's submission (P-26d1, `SubmitBackend::Graph`) on the fake Graph
//! mail service: the message goes out unchanged through `sendMail`, Exchange keeps the one
//! Sent Items copy, and the interrupted cases (an answer lost after Graph took the message,
//! offline, 401, 429, a message over the limit, a token without `Mail.Send`) never send it
//! twice.
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use hyperbox_conformance::gmail::FakeToken;
use hyperbox_conformance::graph_mail::{FakeGraphMail, NO_SEND_TOKEN, SENT, TOKEN};
use hyperbox_conformance::store::file_store;
use hyperbox_core::contract::model::{
    Account, Address, CredentialRef, Draft, Flags, GrantId, MailBackend, MailSemantics, ProfileId,
    ServiceConfig, SubmitBackend,
};
use hyperbox_core::contract::session::Session;
use hyperbox_core::contract::source::{
    Action, Applied, Change, Changes, MailCapabilities, MailSource, MailSubmission, RemoteFolder,
    SentCopy, SyncCursor,
};
use hyperbox_core::contract::{Blocked, BoxFuture, Error, Result};
use hyperbox_graph::{Graph, GraphMail, MailboxLimit};
use hyperbox_sync::Engine;

const SEND: &str = "/v1.0/me/sendMail";

fn source(fake: &FakeGraphMail) -> GraphMail {
    source_with(fake, FakeToken::new(TOKEN))
}

fn source_with(fake: &FakeGraphMail, token: Arc<FakeToken>) -> GraphMail {
    GraphMail::routed(token, &fake.uri(), &MailboxLimit::new()).unwrap()
}

/// A reply with a binary attachment, as the composer builds it.
fn message(attachment: &[u8]) -> Vec<u8> {
    let mut raw = b"From: Lina <lina@example.com>\r\n\
To: Sam <sam@example.com>\r\n\
Subject: Plan for Friday\r\n\
Message-ID: <hb-262-1@example.com>\r\n\
In-Reply-To: <thread-1@example.com>\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"b1\"\r\n\
\r\n\
--b1\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
See you at the caf\xc3\xa9.\r\n\
--b1\r\n\
Content-Type: application/octet-stream; name=\"plan.bin\"\r\n\
Content-Transfer-Encoding: binary\r\n\
\r\n"
        .to_vec();
    raw.extend_from_slice(attachment);
    raw.extend_from_slice(b"\r\n--b1--\r\n");
    raw
}

fn sends(fake: &FakeGraphMail) -> usize {
    fake.state().seen.iter().filter(|s| s.path == SEND).count()
}

/// The messages the fake keeps in Sent Items.
fn sent_items(fake: &FakeGraphMail) -> Vec<String> {
    let state = fake.state();
    state
        .messages
        .iter()
        .filter(|(_, m)| m.folder == SENT && !m.deleted)
        .map(|(id, _)| id.clone())
        .collect()
}

/// Every sync page until `more` is false.
async fn drain(mail: &GraphMail) -> Vec<Change> {
    let mut changes = Vec::new();
    let mut cursor: Option<SyncCursor> = None;
    for _ in 0..1_000 {
        let page = mail.sync(cursor.as_ref(), 100).await.unwrap();
        changes.extend(page.changes);
        cursor = Some(page.cursor);
        if !page.more {
            return changes;
        }
    }
    panic!("the sync never ended");
}

#[tokio::test]
async fn a_message_goes_out_unchanged_and_sent_items_holds_one_copy() {
    let fake = FakeGraphMail::start().await;
    let mail = source(&fake);
    let raw = message(&(0..=255).collect::<Vec<u8>>());

    let sent = MailSubmission::send(&mail, &raw, Some("conv-thread-1")).await;

    assert_eq!(sent, Ok(SentCopy::ServerKept(None)));
    assert_eq!(fake.state().sent, [raw]);
    let seen = fake.take_seen();
    assert_eq!(seen.len(), 1);
    assert_eq!(
        (seen[0].method.as_str(), seen[0].path.as_str()),
        ("POST", SEND)
    );
    assert!(seen[0].prefer.contains(r#"IdType="ImmutableId""#));
    // The next sync finds the one copy Exchange saved, in Sent Items.
    let copies: Vec<_> = drain(&mail)
        .await
        .into_iter()
        .filter_map(|c| match c {
            Change::Summary(s) if s.remote_id.starts_with("sent-") => Some(s),
            _ => None,
        })
        .collect();
    assert_eq!(copies.len(), 1);
    assert_eq!(copies[0].folders, [SENT]);
}

#[tokio::test]
async fn through_the_engine_the_server_copy_is_the_only_one() {
    let fake = FakeGraphMail::start().await;
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::open(
        file_store(&dir),
        dir.path().join("queue.sqlite3"),
        Duration::ZERO,
    )
    .await
    .unwrap();
    let id = engine.add_account(graph_account()).await.unwrap();
    let draft = Draft {
        to: vec![Address {
            name: None,
            email: "sam@example.com".into(),
        }],
        subject: "Sent through Graph".into(),
        text: "Hello.".into(),
        ..Draft::default()
    };
    let mail = Arc::new(source(&fake));
    let counted = Arc::new(Appends {
        inner: mail.clone(),
        calls: AtomicUsize::new(0),
    });
    let session = Session {
        mail: counted.clone(),
        submit: mail,
        calendar: None,
    };
    // A short poll: the next rounds send the message and then read its Sent Items copy.
    engine
        .start(id, session, Duration::from_millis(100))
        .unwrap();
    // The first sync names Sent: from then on the engine could append a copy there.
    tokio::time::timeout(Duration::from_secs(10), async {
        while !engine
            .read(move |s| s.folders(id))
            .await
            .unwrap()
            .iter()
            .any(|f| f.remote_id == SENT)
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the first sync");
    engine.send(id, draft, None, None).await.unwrap();

    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let rows = engine.read(move |s| s.remote_ids(id)).await.unwrap();
            if rows.iter().any(|r| r == "sent-1") && engine.outbox().await.unwrap().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the sent message is in the store");
    let rows = engine.read(move |s| s.remote_ids(id)).await.unwrap();
    engine.shutdown().await;

    assert_eq!(
        counted.calls.load(Ordering::SeqCst),
        0,
        "the engine appended a copy"
    );
    assert_eq!(fake.state().sent.len(), 1);
    assert_eq!(sent_items(&fake), ["sent-1"]);
    let raw = String::from_utf8_lossy(&fake.state().sent[0]).into_owned();
    assert!(raw.contains("Subject: Sent through Graph"), "{raw}");
    assert_eq!(rows, ["sent-1"], "the store holds the server's copy only");
}

/// The engine's `GraphMail`, with a count of the copies it asks to append.
struct Appends {
    inner: Arc<GraphMail>,
    calls: AtomicUsize,
}

impl MailSource for Appends {
    fn connect(&self) -> BoxFuture<'_, Result<MailCapabilities>> {
        self.inner.connect()
    }
    fn folders(&self) -> BoxFuture<'_, Result<Vec<RemoteFolder>>> {
        self.inner.folders()
    }
    fn sync<'a>(
        &'a self,
        since: Option<&'a SyncCursor>,
        limit: usize,
    ) -> BoxFuture<'a, Result<Changes>> {
        self.inner.sync(since, limit)
    }
    fn attachment<'a>(&'a self, id: &'a str, part: &'a str) -> BoxFuture<'a, Result<Vec<u8>>> {
        self.inner.attachment(id, part)
    }
    fn body<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<Vec<u8>>> {
        self.inner.body(id)
    }
    fn prefetch_body<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<Vec<u8>>> {
        self.inner.prefetch_body(id)
    }
    fn apply<'a>(&'a self, action: &'a Action) -> BoxFuture<'a, Result<Applied>> {
        self.inner.apply(action)
    }
    fn append<'a>(&'a self, f: &'a str, raw: &'a [u8], flags: Flags) -> BoxFuture<'a, Result<()>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.inner.append(f, raw, flags)
    }
}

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

#[tokio::test]
async fn an_answer_lost_after_graph_took_the_message_is_unconfirmed() {
    // Graph took the message and its answer became a 504.
    let fake = FakeGraphMail::start().await;
    fake.state().lost_writes = 1;
    let raw = message(b"x");

    let err = MailSubmission::send(&source(&fake), &raw, None).await;

    assert_eq!(err, Err(Error::SendUnconfirmed));
    assert_eq!(sends(&fake), 1, "never sent a second time");
    assert_eq!(fake.state().sent, std::slice::from_ref(&raw));
    assert_eq!(sent_items(&fake), ["sent-1"]);

    // The connection closed before any status line.
    let fake = FakeGraphMail::start().await;
    let origin = fake.close_before_status().await;
    let mail = GraphMail::routed(FakeToken::new(TOKEN), &origin, &MailboxLimit::new()).unwrap();

    let err = MailSubmission::send(&mail, &raw, None).await;

    assert_eq!(err, Err(Error::SendUnconfirmed));
    assert_eq!(sends(&fake), 1, "never sent a second time");
    assert_eq!(sent_items(&fake), ["sent-1"]);
}

#[tokio::test]
async fn offline_sends_nothing_and_says_so() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let mail = GraphMail::routed(FakeToken::new(TOKEN), &origin, &MailboxLimit::new()).unwrap();

    let err = MailSubmission::send(&mail, &message(b"x"), None)
        .await
        .unwrap_err();

    assert!(matches!(err, Error::Offline(_)), "{err:?}");
    assert!(err.is_transient(), "the Outbox may send it later");
}

#[tokio::test]
async fn a_refused_token_is_refreshed_once_and_the_message_sent_once() {
    let fake = FakeGraphMail::start().await;
    let token = FakeToken::rotating(&["stale-token", TOKEN]);

    let sent = MailSubmission::send(&source_with(&fake, token.clone()), &message(b"x"), None).await;

    assert_eq!(sent, Ok(SentCopy::ServerKept(None)));
    assert_eq!(fake.state().sent, [message(b"x")]);
    assert_eq!(sends(&fake), 2);
    assert_eq!(token.invalidated(), ["stale-token"]);
    assert_eq!(sent_items(&fake), ["sent-1"]);
}

#[tokio::test]
async fn a_token_refused_twice_is_auth_and_nothing_is_sent() {
    let fake = FakeGraphMail::start().await;
    let mail = source_with(&fake, FakeToken::new("refused"));

    let err = MailSubmission::send(&mail, &message(b"x"), None)
        .await
        .unwrap_err();

    assert!(matches!(err, Error::Auth(_)), "{err:?}");
    assert_eq!(sends(&fake), 2);
    assert!(fake.state().sent.is_empty());
}

#[tokio::test]
async fn a_429_names_its_wait_and_holds_every_client_of_the_mailbox() {
    let fake = FakeGraphMail::start().await;
    fake.fault(429, Some("2"), Some("ApplicationThrottled"));
    let limit = MailboxLimit::new();
    let mail = GraphMail::routed(FakeToken::new(TOKEN), &fake.uri(), &limit).unwrap();
    // The SMTP fallback's client of the same mailbox.
    let fallback = Graph::routed_with(FakeToken::new(TOKEN), &fake.uri(), &limit).unwrap();

    let err = MailSubmission::send(&mail, &message(b"x"), None).await;
    fallback.send_mime(&message(b"y")).await.unwrap();

    assert_eq!(
        err,
        Err(Error::Server {
            message: "Microsoft Graph answered 429 Too Many Requests (ApplicationThrottled)".into(),
            retry_after: Some(2),
        })
    );
    assert_eq!(fake.state().sent, [message(b"y")]);
    let seen = fake.take_seen();
    let waited = seen[1].arrived.duration_since(seen[0].arrived);
    assert!(waited >= Duration::from_millis(1900), "{waited:?}");
}

#[tokio::test]
async fn a_message_over_the_limit_is_refused_before_any_request() {
    let fake = FakeGraphMail::start().await;
    let mail = source(&fake);
    // Base64 makes 3 bytes 4: 3,000,000 bytes are Graph's 4,000,000-byte request. A larger
    // message goes through a draft (HB-247), but text without attachments cannot be cut.
    let largest = vec![b'a'; 3_000_000];
    let larger = vec![b'a'; 3_000_001];

    MailSubmission::send(&mail, &largest, None).await.unwrap();
    let err = MailSubmission::send(&mail, &larger, None)
        .await
        .unwrap_err();

    assert_eq!(
        err,
        Error::Invalid(
            "The text of this message is too large to send through Microsoft (about 3 MB \
             without attachments). It was not sent."
                .into()
        )
    );
    assert!(!err.is_transient(), "the Outbox never sends it again");
    assert_eq!(sends(&fake), 1);
    assert_eq!(fake.state().sent, [largest]);
}

#[tokio::test]
async fn a_token_without_mail_send_needs_admin_consent() {
    let fake = FakeGraphMail::start().await;
    let mail = source_with(&fake, FakeToken::new(NO_SEND_TOKEN));

    let err = MailSubmission::send(&mail, &message(b"x"), None).await;

    assert_eq!(
        err,
        Err(Error::Blocked {
            reason: Blocked::AdminConsent,
            help: None
        })
    );
    assert!(fake.state().sent.is_empty());
    assert!(sent_items(&fake).is_empty());
}

/// Graph keeps the Sent copy itself, so the engine never asks for one: `append` makes no
/// request and refuses.
#[tokio::test]
async fn append_is_not_needed_and_makes_no_request() {
    let fake = FakeGraphMail::start().await;

    let err = source(&fake)
        .append(SENT, &message(b"x"), Flags::default())
        .await
        .unwrap_err();

    assert!(matches!(err, Error::Rejected(_)), "{err:?}");
    assert!(fake.take_seen().is_empty());
}
