//! Kept connections: a connection that waited in its slot may be dead when it is used again
//! (the network changed, the laptop slept, the server let it go). A person's open must not
//! wait for the read limit on it.

use std::time::Duration;

use hyperbox_conformance::servers::message;
use hyperbox_core::contract::source::MailSource;
use tokio::time::{Instant, timeout};

use crate::connect::FakeClock;
use crate::imap::{PLAIN, World};

/// The laptop slept for an hour, and its kept reader connection never answers again. The
/// monotonic clock stood still in the suspend, so only the wall clock shows that the
/// connection was quiet. Its NOOP check gives up in seconds, and the body comes on a new
/// connection, well inside the reader's 30 s budget (the read limit is 120 s).
#[tokio::test]
async fn a_connection_dead_after_a_suspend_is_replaced_in_seconds() {
    let world = World::new(PLAIN).await;
    world.imap.lock().append(
        "INBOX",
        &message("1@example.com", "first"),
        "11-Nov-2026 10:00:00 +0000",
        &[],
    );
    let clock = FakeClock::new();
    let source = world.source().with_clock(clock.clone());
    source.body("INBOX/101:1").await.unwrap();
    let connections = world.imap.lock().connections;

    clock.set(FakeClock::START + 3600);
    // The next command on any connection gets no answer while `_silence` lives.
    let (_silence, hold) = tokio::sync::oneshot::channel();
    world.imap.lock().pause = Some((String::new(), hold));
    let started = Instant::now();
    let body = timeout(Duration::from_secs(20), source.body("INBOX/101:1"))
        .await
        .expect("the open does not wait for the dead connection");
    assert!(body.is_ok(), "{body:?}");
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(world.imap.lock().connections, connections + 1);
}
