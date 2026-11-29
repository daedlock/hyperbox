//! `MailSource::watch` (contract v14c): one IDLE connection per folder, in order, while the
//! connection cap has IDLE room (P-09a). The other folders are polled.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use hyperbox_core::contract::model::MailSemantics;
use hyperbox_core::contract::source::{MailSource, PushKind};
use hyperbox_imap::{ImapLimits, ImapSource};
use tokio::time::timeout;

use crate::imap::World;
use hyperbox_conformance::servers::message;

const NO_LIMITS: ImapLimits = ImapLimits {
    bytes: None,
    commands: None,
};

fn capped(world: &World, max_connections: u8) -> ImapSource {
    let semantics = MailSemantics {
        max_connections,
        ..MailSemantics::folders()
    };
    world.source().with_limits(&semantics, NO_LIMITS)
}

fn folders(names: &[&str]) -> Vec<String> {
    names.iter().map(|&n| n.to_owned()).collect()
}

/// Waits until the server logged `count` IDLE commands.
async fn idles(world: &World, count: usize) {
    timeout(Duration::from_secs(5), async {
        while world.imap.lock().logged("IDLE").len() < count {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("IDLE starts");
}

#[tokio::test]
async fn push_says_whether_the_cap_has_room_for_several_idle_connections() {
    let world = World::new(&["IDLE"]).await;
    for (cap, push) in [
        (1, PushKind::None),
        (3, PushKind::Idle { many: false }),
        (4, PushKind::Idle { many: false }),
        (8, PushKind::Idle { many: true }),
    ] {
        let capabilities = capped(&world, cap).connect().await.unwrap();
        assert_eq!(capabilities.push, push, "cap {cap}");
    }
    let plain = World::new(&[]).await;
    assert_eq!(
        capped(&plain, 8).connect().await.unwrap().push,
        PushKind::None
    );
}

/// Fastmail's 8 leaves 5 IDLE connections: the three folders get one each. Microsoft's 3
/// leaves one: the Inbox only, and the server never sees a second IDLE.
#[tokio::test]
async fn one_idle_per_folder_up_to_the_cap() {
    for (cap, watched) in [(8, 3), (3, 1)] {
        let world = World::new(&["IDLE"]).await;
        let source = Arc::new(capped(&world, cap));
        let watching = tokio::spawn({
            let source = source.clone();
            async move {
                let _ = source
                    .watch(&folders(&["INBOX", "Archive", "Sent"]), &|_| {})
                    .await;
            }
        });
        idles(&world, watched).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        let s = world.imap.lock();
        assert_eq!(s.logged("IDLE").len(), watched, "cap {cap}");
        let mut examined = s.logged("EXAMINE");
        examined.sort();
        let mut expected: Vec<String> = ["INBOX", "Archive", "Sent"][..watched]
            .iter()
            .map(|f| format!("EXAMINE {f}"))
            .collect();
        expected.sort();
        assert_eq!(examined, expected, "cap {cap}");
        assert_eq!(s.open, watched, "cap {cap}: one connection per IDLE");
        drop(s);
        watching.abort();
    }
}

/// A message that arrives in a watched folder names that folder, and only that one.
#[tokio::test]
async fn a_change_names_its_folder() {
    let world = World::new(&["IDLE"]).await;
    let source = Arc::new(capped(&world, 8));
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let watching = tokio::spawn({
        let (source, seen) = (source.clone(), seen.clone());
        async move {
            let report = |folder: &str| seen.lock().unwrap().push(folder.to_owned());
            let _ = source.watch(&folders(&["INBOX", "Archive"]), &report).await;
        }
    });
    idles(&world, 2).await;
    // Each IDLE reports once after its EXAMINE and once for the fake's first EXISTS.
    tokio::time::sleep(Duration::from_millis(100)).await;
    seen.lock().unwrap().clear();
    world.imap.lock().append(
        "Archive",
        &message("new@example.com", "into the archive"),
        "11-Nov-2026 10:00:00 +0000",
        &[],
    );
    timeout(Duration::from_secs(2), async {
        while seen.lock().unwrap().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the change is reported");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(*seen.lock().unwrap(), ["Archive"]);
    watching.abort();
}

/// A folder that cannot be opened is left; the Inbox goes on.
#[tokio::test]
async fn a_folder_that_cannot_be_watched_leaves_the_others() {
    let world = World::new(&["IDLE"]).await;
    let source = Arc::new(capped(&world, 8));
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let watching = tokio::spawn({
        let (source, seen) = (source.clone(), seen.clone());
        async move {
            let report = |folder: &str| seen.lock().unwrap().push(folder.to_owned());
            source.watch(&folders(&["INBOX", "Gone"]), &report).await
        }
    });
    idles(&world, 1).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    seen.lock().unwrap().clear();
    world.imap.lock().append(
        "INBOX",
        &message("new@example.com", "still watched"),
        "11-Nov-2026 10:00:00 +0000",
        &[],
    );
    timeout(Duration::from_secs(2), async {
        while seen.lock().unwrap().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the Inbox still reports");
    assert_eq!(*seen.lock().unwrap(), ["INBOX"]);
    assert!(!watching.is_finished());
    watching.abort();
}

/// Untrusted answers inside IDLE end the watch with an error or are ignored; never a panic.
#[tokio::test]
async fn untrusted_idle_answers_never_panic() {
    let world = World::new(&["IDLE"]).await;
    let source = capped(&world, 8);
    let alphabet = b"* 0123456789EXISTSFETCHBYEOK()[]{}\"\\\r\n+-~ ";
    let mut state: u64 = 0x2545_F491_4F6C_DD1D;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let watched = folders(&["INBOX", "Archive"]);
    for _ in 0..60 {
        let len = (next() % 80) as usize;
        let line: String = (0..len)
            .map(|_| alphabet[(next() % alphabet.len() as u64) as usize] as char)
            .collect();
        world.imap.lock().idle_noise = vec![line, "* 3 EXISTS".into()];
        let watch = source.watch(&watched, &|_| {});
        // Either the watch still runs or it ended with an error of its kind.
        if let Ok(result) = timeout(Duration::from_millis(50), watch).await {
            assert!(
                result.is_err(),
                "a watch ends only with an error: {result:?}"
            );
        }
    }
}
