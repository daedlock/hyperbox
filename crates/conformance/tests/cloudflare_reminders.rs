//! "Remind me if no reply" with the whole engine, the real JMAP client and the Cloudflare mailbox
//! Worker (`services/mailbox`) on a local server. The mailbox gives each Message that leaves a
//! Message-ID of its own. Without `HYPERBOX_MAILBOX_SERVER` this test does nothing.
//!
//! ```sh
//! eval "$(node services/mailbox/test/serve.ts up)"
//! cargo test -p hyperbox-conformance --test cloudflare_reminders
//! kill "$HYPERBOX_MAILBOX_PID"
//! ```

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hyperbox_conformance::engine::imap_account;
use hyperbox_core::contract::model::{
    Account, Address, Draft, MailBackend, MessageMeta, ProfileId, SubmitBackend, ThreadId,
};
use hyperbox_core::contract::query::Query;
use hyperbox_core::contract::session::Session;
use hyperbox_core::contract::source::PasswordSource;
use hyperbox_core::contract::store::Page;
use hyperbox_core::contract::{BoxFuture, Result};
use hyperbox_jmap::{Jmap, SignIn};
use hyperbox_store::SqliteStore;
use hyperbox_sync::{DEFAULT_POLL, Engine, Event, Watch};
use serde_json::Value;

const HOUR: u64 = 3600;

struct Secret(String);

impl PasswordSource for Secret {
    fn password(&self) -> BoxFuture<'_, Result<String>> {
        Box::pin(async move { Ok(self.0.clone()) })
    }
}

/// The stored Message about `subject`, once a sync brought it.
async fn stored(engine: &Engine, subject: &str) -> (ThreadId, MessageMeta) {
    let page = Page {
        before: None,
        limit: 500,
    };
    for _ in 0..600 {
        let wanted = subject.to_owned();
        let found = engine
            .read(move |s| {
                for row in s.threads(&Query::default(), page)? {
                    let mut messages = s.thread(row.id)?.into_iter();
                    if let Some((meta, _)) = messages.find(|(m, _)| m.subject == wanted) {
                        return Ok(Some((row.id, meta)));
                    }
                }
                Ok(None)
            })
            .await
            .unwrap();
        if let Some(found) = found {
            return found;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{subject:?} did not sync in 30 s");
}

/// Two new Messages leave with the same reminder, and one gets an answer. Only the other one
/// comes back.
#[tokio::test]
async fn cloudflare_reminds_of_the_message_that_no_one_answered() {
    let var = |key: &str| std::env::var(key).unwrap();
    let Ok(origin) = std::env::var("HYPERBOX_MAILBOX_SERVER") else {
        eprintln!(
            "no HYPERBOX_MAILBOX_SERVER: run `services/mailbox/test/serve.ts up` first; skipped"
        );
        return;
    };
    let (session, user) = (
        var("HYPERBOX_MAILBOX_SESSION"),
        var("HYPERBOX_MAILBOX_USER"),
    );
    let sign_in = SignIn::Password {
        user: user.clone(),
        password: Arc::new(Secret(var("HYPERBOX_MAILBOX_PASSWORD"))),
    };
    let jmap = Jmap::routed(sign_in, &session, &[], &origin).unwrap();
    let mut account = Account {
        address: user,
        profile: ProfileId::Generic,
        ..imap_account()
    };
    account.mail.backend = MailBackend::Jmap { session };
    account.submit.backend = SubmitBackend::Jmap;

    let dir = tempfile::tempdir().unwrap();
    let store = Box::new(SqliteStore::in_memory().unwrap());
    let engine = Engine::open(store, dir.path().join("queue.sqlite3"), Duration::ZERO)
        .await
        .unwrap();
    let mut events = engine.events();
    let account = engine.add_account(account).await.unwrap();
    engine
        .start(account, Session::single(Arc::new(jmap)), DEFAULT_POLL)
        .unwrap();

    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let watch = Watch {
        remind_at: Some((now.as_secs() + HOUR) as i64),
        ..Watch::default()
    };
    let subject = |name: &str| format!("{name} {}", now.as_nanos());
    let (answered, quiet) = (subject("Answered"), subject("Quiet"));
    for subject in [&answered, &quiet] {
        let draft = Draft {
            to: vec![Address {
                name: None,
                email: "lina@example.com".into(),
            }],
            subject: subject.clone(),
            text: "Can you confirm the gate?".into(),
            ..Draft::default()
        };
        engine
            .send_watched(account, draft, None, None, watch, None)
            .await
            .unwrap();
    }
    let (_, copy) = stored(&engine, &answered).await;
    let (thread, _) = stored(&engine, &quiet).await;
    let given = copy.message_id.unwrap();
    let (_, outcomes) = engine.outbox_snapshot().await.unwrap();
    assert_eq!(outcomes.len(), 2);
    assert!(
        outcomes.iter().all(|o| o.message_id != given),
        "the mailbox gives a Message-ID of its own"
    );
    let left = reqwest::get(format!("{origin}/test/left")).await.unwrap();
    let left: Vec<Value> = serde_json::from_str(&left.text().await.unwrap()).unwrap();
    let id = format!("<{given}>");
    assert!(left.iter().any(|l| l["id"] == id.as_str()), "it left so");

    let reply = subject("Reply");
    let raw = format!(
        "From: Lina Haddad <lina@example.com>\r\nTo: Ada <ada@example.com>\r\n\
         Subject: {reply}\r\nMessage-ID: <reply.{}@example.com>\r\nIn-Reply-To: {id}\r\n\
         References: {id}\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nGate B4.\r\n",
        now.as_nanos()
    );
    let answer = reqwest::Client::new()
        .post(format!("{origin}/test/deliver"))
        .body(raw)
        .send()
        .await
        .unwrap();
    assert!(answer.status().is_success());
    engine.wake(account);
    stored(&engine, &reply).await;

    engine.advance_clock(Duration::from_secs(HOUR));
    engine.wake(account);
    // One check looks at both, the answered one first.
    let fired = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            if let Event::NoReply {
                thread, subject, ..
            } = events.recv().await.unwrap()
            {
                return (thread, subject);
            }
        }
    });
    assert_eq!(fired.await.unwrap(), (thread, quiet));
    let reminders = engine.reminders().await.unwrap();
    assert_eq!(reminders.len(), 1);
    assert_eq!(reminders[0].thread, thread);
    engine.shutdown().await;
}
