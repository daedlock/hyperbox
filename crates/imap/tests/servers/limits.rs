//! The account's IMAP limits (P-09a): the connection cap of `semantics.max_connections`, the
//! profile's byte and command budget, and `[THROTTLED]`. A provider that sees more connections
//! than it allows refuses them or locks the account, so the cap is counted on the server.

use std::sync::Arc;
use std::time::Duration;

use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::{FlagChanges, MailSemantics};
use hyperbox_core::contract::source::{Action, MailSource};
use hyperbox_imap::{ImapLimits, ImapSource, Rate};
use tokio::time::{Instant, timeout};

use crate::imap::{PLAIN, World, sync_all};
use hyperbox_conformance::servers::message;

const MESSAGES: u32 = 12;

fn semantics(max_connections: u8) -> MailSemantics {
    MailSemantics {
        max_connections,
        ..MailSemantics::folders()
    }
}

const NO_LIMITS: ImapLimits = ImapLimits {
    bytes: None,
    commands: None,
};

async fn world(capabilities: &[&str]) -> World {
    let world = World::new(capabilities).await;
    {
        let mut s = world.imap.lock();
        for i in 1..=MESSAGES {
            let raw = message(&format!("{i}@example.com"), &format!("message {i}"));
            s.append("INBOX", &raw, "11-Nov-2026 10:00:00 +0000", &[]);
        }
    }
    world
}

fn body(uid: u32) -> String {
    format!("INBOX/101:{}", (uid - 1) % MESSAGES + 1)
}

/// Everything that can want a connection at once: the sync, a person's bodies, downloads
/// ahead of need, an action and LIST. Returns how many of the 11 calls worked: a test may
/// drop connections; the cap is what is checked.
async fn load(source: &ImapSource) -> usize {
    let action = Action::SetFlags {
        remote_id: body(1),
        changes: FlagChanges {
            seen: Some(true),
            starred: None,
            answered: None,
        },
    };
    let ok = tokio::join!(
        async { source.sync(None, 5).await.is_ok() },
        async { source.body(&body(1)).await.is_ok() },
        async { source.body(&body(2)).await.is_ok() },
        async { source.body(&body(3)).await.is_ok() },
        async { source.body(&body(4)).await.is_ok() },
        async { source.prefetch_body(&body(5)).await.is_ok() },
        async { source.prefetch_body(&body(6)).await.is_ok() },
        async { source.try_prefetch_body(&body(7)).await.is_ok() },
        async { source.try_prefetch_body(&body(8)).await.is_ok() },
        async { source.apply(&action).await.is_ok() },
        async { source.folders().await.is_ok() },
    );
    <[bool; 11]>::from(ok).into_iter().filter(|ok| *ok).count()
}

/// Watches INBOX and Archive (one IDLE per folder, contract v14c), started again whenever it
/// ends, as the engine does; returns once `idles` IDLE commands ran.
async fn watching(
    world: &World,
    source: &Arc<ImapSource>,
    idles: usize,
) -> Vec<tokio::task::JoinHandle<()>> {
    let source = source.clone();
    let tasks = vec![tokio::spawn(async move {
        let folders = ["INBOX".to_owned(), "Archive".to_owned()];
        loop {
            let _ = source.watch(&folders, &|_| {}).await;
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })];
    timeout(Duration::from_secs(5), async {
        while world.imap.lock().logged("IDLE").len() < idles {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("IDLE starts");
    tasks
}

/// Microsoft's 3: one command, one reader and one IDLE connection, all in use at once, and
/// never a fourth. Every part of the load still works: a second body shares the command
/// connection, and a second folder is polled when the cap has no IDLE room for it.
#[tokio::test]
async fn the_cap_is_never_passed_under_load() {
    // (cap, IDLE connections, connections in use: command, readers and IDLE)
    for (cap, idles, used) in [(2, 1, 2), (3, 1, 3), (4, 1, 4), (8, 2, 5)] {
        let world = world(&["UIDPLUS", "IDLE"]).await;
        let source = Arc::new(world.source().with_limits(&semantics(cap), NO_LIMITS));
        let watchers = watching(&world, &source, idles).await;
        for _ in 0..3 {
            assert_eq!(
                load(&source).await,
                11,
                "cap {cap}: every part of the load works"
            );
        }
        watchers.iter().for_each(|w| w.abort());
        let s = world.imap.lock();
        assert!(
            s.most_open <= usize::from(cap),
            "cap {cap}: {} connections",
            s.most_open
        );
        assert_eq!(
            s.most_open, used,
            "cap {cap}: the allowed connections are used"
        );
        assert_eq!(s.logged("IDLE").len(), idles, "cap {cap}");
    }
}

/// With room for the command connection only, every body shares it and the account polls:
/// `watch` answers at once.
#[tokio::test]
async fn a_cap_of_one_shares_the_command_connection_and_polls() {
    let world = world(&["UIDPLUS", "IDLE"]).await;
    let source = world.source().with_limits(&semantics(1), NO_LIMITS);
    let watch = timeout(
        Duration::from_secs(2),
        source.watch(&["INBOX".to_owned()], &|_| {}),
    )
    .await;
    assert!(matches!(watch, Ok(Ok(()))), "{watch:?}");
    assert_eq!(load(&source).await, 11);
    assert_eq!(world.imap.lock().most_open, 1);
    assert!(world.imap.lock().logged("IDLE").is_empty());
}

/// A server that drops connections mid-command (BYE on FETCH, STORE and IDLE): the account
/// signs in again, but never holds more than the cap at once.
#[tokio::test]
async fn a_server_that_drops_connections_never_gets_more_than_the_cap() {
    let world = world(&["UIDPLUS", "IDLE"]).await;
    let source = Arc::new(world.source().with_limits(&semantics(3), NO_LIMITS));
    let watchers = watching(&world, &source, 1).await;
    for round in 0..6 {
        {
            let mut s = world.imap.lock();
            s.fail_after("UID FETCH", round % 3, "* BYE dropped");
            s.fail_after("UID FETCH", 2, "* BYE dropped again");
            s.fail_next("UID STORE", "* BYE dropped");
            s.fail_next("IDLE", "* BYE dropped");
        }
        load(&source).await;
    }
    watchers.iter().for_each(|w| w.abort());
    let s = world.imap.lock();
    assert!(s.connections >= 10, "reconnects: {}", s.connections);
    assert!(s.most_open <= 3, "{} connections at once", s.most_open);
}

/// Long enough to see that a held runner sends nothing, short of the 60 s hold (whose length
/// the paused-clock tests in `src/limits.rs` check; a paused clock cannot run real sockets).
const WATCH: Duration = Duration::from_millis(1500);

/// `[THROTTLED]` on one connection: every runner of the account waits before its next
/// command, on its own connection too, and the error says when to try again.
/// `[UNAVAILABLE]` stays a busy code with no wait.
#[tokio::test]
async fn a_throttled_reply_holds_every_connection_of_the_account() {
    let world = world(PLAIN).await;
    let source = world.source().with_limits(&semantics(3), NO_LIMITS);
    source.folders().await.unwrap();

    world
        .imap
        .lock()
        .fail_next("UID FETCH", "NO [UNAVAILABLE] busy");
    let busy = source.body(&body(1)).await;
    assert!(
        matches!(
            busy,
            Err(Error::Server {
                retry_after: None,
                ..
            })
        ),
        "{busy:?}"
    );
    timeout(WATCH, source.folders())
        .await
        .expect("a busy code holds nothing")
        .unwrap();

    world
        .imap
        .lock()
        .fail_next("UID FETCH", "NO [THROTTLED] Request is throttled");
    let throttled = source.body(&body(1)).await;
    assert!(
        matches!(
            throttled,
            Err(Error::Server {
                retry_after: Some(60),
                ..
            })
        ),
        "{throttled:?}"
    );
    let before = world.imap.lock().log.len();
    let other = body(2);
    let held = tokio::join!(
        timeout(WATCH, source.folders()),
        timeout(WATCH, source.body(&other)),
        timeout(WATCH, source.sync(None, 5)),
    );
    assert!(held.0.is_err(), "the command connection went on");
    assert!(held.1.is_err(), "the reader went on");
    assert!(held.2.is_err(), "the sync went on");
    let sent = world.imap.lock().log[before..].to_vec();
    assert!(sent.is_empty(), "sent during the hold: {sent:?}");
}

/// A BYE with `[THROTTLED]` is a throttle, not a lost connection.
#[tokio::test]
async fn a_throttled_bye_holds_the_account_and_says_when_to_retry() {
    let world = world(PLAIN).await;
    let source = world.source().with_limits(&semantics(3), NO_LIMITS);
    source.folders().await.unwrap();
    world
        .imap
        .lock()
        .fail_next("LIST", "* BYE [THROTTLED] too many requests");
    let result = source.folders().await;
    assert!(
        matches!(
            result,
            Err(Error::Server {
                retry_after: Some(60),
                ..
            })
        ),
        "{result:?}"
    );
    // The new connection waits before its first command.
    assert!(timeout(WATCH, source.folders()).await.is_err());
    assert_eq!(world.imap.lock().logged("LIST").len(), 2);
}

/// A cold sync of an account with a small budget: in every stretch of time the server sends
/// no more bytes and takes no more commands than the budget allows (plus the one answer that
/// was already on its way when the debt began).
#[tokio::test]
async fn a_limited_account_stays_under_its_budget_on_a_cold_sync() {
    let bytes = Rate {
        per_second: 4_000,
        burst: 1_000,
    };
    let commands = Rate {
        per_second: 20,
        burst: 4,
    };
    let world = world(PLAIN).await;
    let traffic = ImapLimits {
        bytes: Some(bytes),
        commands: Some(commands),
    };
    let source = world.source().with_limits(&semantics(3), traffic);
    let start = Instant::now();
    let samples = std::sync::Mutex::new(vec![(Duration::ZERO, 0, 0)]);
    let sample = || {
        let s = world.imap.lock();
        samples
            .lock()
            .unwrap()
            .push((start.elapsed(), s.sent, s.log.len()));
    };
    let sampler = async {
        loop {
            tokio::time::sleep(Duration::from_millis(20)).await;
            sample();
        }
    };
    let sync = async {
        let (calls, _) = sync_all(&source, None, 4).await;
        sample();
        calls
    };
    let calls = tokio::select! {
        calls = sync => calls,
        () = sampler => unreachable!(),
    };
    let synced: usize = calls
        .iter()
        .map(|c| crate::imap::new_messages(c).len())
        .sum();
    assert_eq!(synced, MESSAGES as usize);
    let samples = samples.into_inner().unwrap();
    let (total, sent, logged) = *samples.last().unwrap();
    assert!(
        sent > 4 * bytes.burst as usize,
        "{sent} bytes: the test reaches the budget"
    );
    // The largest single answer: a FETCH of 4 headers.
    let answer = 4 * 400;
    for (i, &(t0, s0, c0)) in samples.iter().enumerate() {
        for &(t1, s1, c1) in &samples[i + 1..] {
            let seconds = (t1 - t0).as_secs_f64() + 0.02;
            let most_bytes = f64::from(bytes.burst) + f64::from(bytes.per_second) * seconds;
            assert!(
                (s1 - s0) as f64 <= most_bytes + answer as f64,
                "{} bytes in {seconds} s",
                s1 - s0
            );
            let most_commands =
                f64::from(commands.burst) + f64::from(commands.per_second) * seconds;
            assert!(
                (c1 - c0) as f64 <= most_commands + 1.0,
                "{} commands in {seconds} s",
                c1 - c0
            );
        }
    }
    let least =
        (sent as f64 - f64::from(bytes.burst) - answer as f64) / f64::from(bytes.per_second);
    assert!(
        total.as_secs_f64() >= least,
        "{logged} commands and {sent} bytes in {total:?}"
    );
}
