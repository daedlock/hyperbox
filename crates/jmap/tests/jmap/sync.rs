//! The read sync, bodies and attachments against the fake (P-23b).

use std::collections::{BTreeMap, BTreeSet};

use hyperbox_conformance::jmap::{EmailChange, EmailKind, FakeJmap, Fault, email, raw};
use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::Flags;
use hyperbox_core::contract::source::{Change, Changes, MailSource, Priority, SyncCursor};
use hyperbox_jmap::Jmap;
use serde_json::{Value, json};

use super::client;

/// The account as the store would keep it: each Email's folders and flags.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Model(BTreeMap<String, (BTreeSet<String>, Flags)>);

impl Model {
    /// Applies `changes`, and gives the ids that came as a `Summary`.
    fn apply(&mut self, changes: &[Change]) -> Vec<String> {
        let mut summaries = Vec::new();
        for change in changes {
            match change {
                Change::Summary(s) => {
                    summaries.push(s.remote_id.clone());
                    let folders = s.folders.iter().cloned().collect();
                    self.0.insert(s.remote_id.clone(), (folders, s.flags));
                }
                Change::Flags { remote_id, flags } => {
                    if let Some(e) = self.0.get_mut(remote_id) {
                        e.1 = *flags;
                    }
                }
                Change::Folders { remote_id, folders } => {
                    if let Some(e) = self.0.get_mut(remote_id) {
                        e.0 = folders.iter().cloned().collect();
                    }
                }
                Change::Deleted { remote_id } => {
                    self.0.remove(remote_id);
                }
                Change::New(_) => panic!("a JMAP sync gives no whole message"),
            }
        }
        summaries
    }

    /// The fake's Emails.
    fn of(fake: &FakeJmap) -> Self {
        let mut model = Self::default();
        for e in &fake.state().emails {
            let folders = e["mailboxIds"]
                .as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect();
            let has = |k: &str| e["keywords"][k] == true;
            let flags = Flags {
                seen: has("$seen"),
                starred: has("$flagged"),
                answered: has("$answered"),
                draft: has("$draft"),
            };
            model
                .0
                .insert(e["id"].as_str().unwrap().into(), (folders, flags));
        }
        model
    }
}

/// `n` Emails in the Inbox, `e1` the oldest, one minute apart.
fn seed(fake: &FakeJmap, n: usize) {
    for i in 1..=n {
        fake.add_email(email(
            &format!("e{i}"),
            "mb-inbox",
            &format!("2026-11-20T08:{i:02}:00Z"),
        ));
    }
}

/// Syncs until `more` is false: the model, every Summary id in order, the last cursor.
async fn sync_all(
    jmap: &Jmap,
    since: Option<SyncCursor>,
    limit: usize,
    model: &mut Model,
) -> (Vec<String>, SyncCursor) {
    let mut cursor = since;
    let mut ids = Vec::new();
    for _ in 0..100 {
        let page = jmap.sync(cursor.as_ref(), limit).await.unwrap();
        ids.extend(model.apply(&page.changes));
        cursor = Some(page.cursor);
        if !page.more {
            return (ids, cursor.unwrap());
        }
    }
    panic!("the sync never ended");
}

#[tokio::test]
async fn a_first_sync_reads_the_state_first_then_headers_newest_first() {
    let fake = FakeJmap::start().await;
    seed(&fake, 5);
    fake.update_email("e2", |e| {
        e["keywords"] = json!({ "$seen": true, "$flagged": true })
    });
    let jmap = client(&fake);
    let mut model = Model::default();

    let first = jmap.sync(None, 2).await.unwrap();
    let Change::Summary(s) = &first.changes[0] else {
        panic!("{first:?}")
    };
    assert_eq!(s.remote_id, "e5");
    assert!(!s.arrived);
    assert_eq!(s.folders, ["mb-inbox"]);
    assert_eq!(s.provider_thread.as_deref(), Some("t-e5"));
    assert_eq!(s.snippet, "Text of e5");
    assert_eq!(s.size, 120);
    assert_eq!(
        s.headers,
        b"From: Sam <sam@example.com>\r\nSubject: Mail e5\r\nMessage-ID: <e5@example.com>\r\n\r\n"
    );
    assert!(first.more);
    // The state is read before the first query.
    let calls = fake.calls();
    assert_eq!(calls[0][0][0], "Email/get");
    assert_eq!(calls[0][0][1]["ids"], json!([]));
    assert_eq!(calls[1][0][0], "Email/query");

    let mut ids = model.apply(&first.changes);
    let (rest, _) = sync_all(&jmap, Some(first.cursor), 2, &mut model).await;
    ids.extend(rest);
    assert_eq!(ids, ["e5", "e4", "e3", "e2", "e1"]);
    assert_eq!(model, Model::of(&fake));
    assert!(model.0["e2"].1.seen && model.0["e2"].1.starred);
}

#[tokio::test]
async fn a_second_sync_gives_adds_flags_moves_and_deletes() {
    let fake = FakeJmap::start().await;
    seed(&fake, 4);
    let jmap = client(&fake);
    let mut model = Model::default();
    let (_, cursor) = sync_all(&jmap, None, 10, &mut model).await;

    fake.add_email(email("e5", "mb-inbox", "2026-11-20T09:00:00Z"));
    fake.add_email(email("e6", "mb-sent", "2026-11-20T09:01:00Z"));
    fake.update_email("e1", |e| e["keywords"] = json!({ "$seen": true }));
    fake.update_email("e2", |e| e["mailboxIds"] = json!({ "mb-archive": true }));
    fake.destroy_email("e3");

    let page = jmap.sync(Some(&cursor), 50).await.unwrap();
    assert!(!page.more);
    let arrived: Vec<(&str, bool)> = page
        .changes
        .iter()
        .filter_map(|c| match c {
            Change::Summary(s) => Some((s.remote_id.as_str(), s.arrived)),
            _ => None,
        })
        .collect();
    assert_eq!(arrived, [("e5", true), ("e6", false)]);
    assert!(page.changes.contains(&Change::Folders {
        remote_id: "e2".into(),
        folders: vec!["mb-archive".into()],
    }));
    assert!(page.changes.contains(&Change::Deleted {
        remote_id: "e3".into()
    }));
    model.apply(&page.changes);
    assert_eq!(model, Model::of(&fake));

    // Nothing new: no change, the same state.
    let again = jmap.sync(Some(&page.cursor), 50).await.unwrap();
    assert!(again.changes.is_empty() && !again.more);
}

#[tokio::test]
async fn a_destroyed_id_that_the_server_still_has_is_not_deleted() {
    let fake = FakeJmap::start().await;
    seed(&fake, 2);
    let jmap = client(&fake);
    let mut model = Model::default();
    let (_, cursor) = sync_all(&jmap, None, 10, &mut model).await;
    // A server that names a live Email as destroyed.
    {
        let mut state = fake.state();
        state.email_state += 1;
        let at = state.email_state;
        state.email_log.push((
            at,
            EmailChange {
                kind: EmailKind::Destroyed,
                id: "e1".into(),
            },
        ));
    }
    let page = jmap.sync(Some(&cursor), 50).await.unwrap();
    assert!(
        !page
            .changes
            .iter()
            .any(|c| matches!(c, Change::Deleted { .. })),
        "{page:?}"
    );
    model.apply(&page.changes);
    assert_eq!(model, Model::of(&fake));
}

#[tokio::test]
async fn changes_page_by_max_changes() {
    let fake = FakeJmap::start().await;
    seed(&fake, 1);
    let jmap = client(&fake);
    let mut model = Model::default();
    let (_, cursor) = sync_all(&jmap, None, 10, &mut model).await;
    for i in 2..=6 {
        fake.add_email(email(&format!("e{i}"), "mb-inbox", "2026-11-20T09:00:00Z"));
    }
    let page = jmap.sync(Some(&cursor), 2).await.unwrap();
    assert!(page.more);
    assert_eq!(page.changes.len(), 2);
    let (ids, _) = sync_all(&jmap, Some(page.cursor), 2, &mut model).await;
    assert_eq!(ids, ["e4", "e5", "e6"]);
}

#[tokio::test]
async fn an_expired_cursor_or_a_gone_anchor_is_cursor_expired_and_a_full_sync_works() {
    let fake = FakeJmap::start().await;
    seed(&fake, 3);
    let jmap = client(&fake);
    let mut model = Model::default();
    let (_, cursor) = sync_all(&jmap, None, 10, &mut model).await;
    fake.add_email(email("e4", "mb-inbox", "2026-11-20T09:00:00Z"));
    fake.state().forgot_before = 4;
    assert!(matches!(
        jmap.sync(Some(&cursor), 10).await,
        Err(Error::CursorExpired(_))
    ));
    let mut fresh = Model::default();
    sync_all(&jmap, None, 10, &mut fresh).await;
    assert_eq!(fresh, Model::of(&fake));

    // The last id of a saved first-sync page is gone.
    let page = jmap.sync(None, 2).await.unwrap();
    fake.destroy_email("e3");
    assert!(matches!(
        jmap.sync(Some(&page.cursor), 2).await,
        Err(Error::CursorExpired(_))
    ));
}

#[tokio::test]
async fn a_query_limit_that_the_server_clamps_still_pages_every_email() {
    let fake = FakeJmap::start().await;
    seed(&fake, 4);
    fake.state().max_query = Some(1);
    let jmap = client(&fake);
    let mut model = Model::default();
    let (ids, _) = sync_all(&jmap, None, 3, &mut model).await;
    assert_eq!(ids, ["e4", "e3", "e2", "e1"]);
}

/// The worst interrupted case: a first sync cut mid-way, mail that arrives, moves and goes
/// while it waits, and a restart in a new client from the saved cursor. No Email is lost,
/// none comes twice as a Summary, and the model is the server's.
#[tokio::test]
async fn an_interrupted_first_sync_restarts_without_loss_or_doubles() {
    let fake = FakeJmap::start().await;
    seed(&fake, 7);
    let mut model = Model::default();
    let jmap = client(&fake);
    let page = jmap.sync(None, 2).await.unwrap();
    let mut ids = model.apply(&page.changes);
    let saved = page.cursor;
    let at_save = model.clone();

    // The next page is cut: the cursor is not saved.
    fake.state().faults.push_back(Fault {
        status: 503,
        retry_after: None,
        body: json!({}),
    });
    assert!(matches!(
        jmap.sync(Some(&saved), 2).await,
        Err(Error::Server { .. })
    ));
    drop(jmap);

    fake.add_email(email("e8", "mb-inbox", "2026-11-20T09:00:00Z"));
    fake.destroy_email("e7");
    fake.update_email("e2", |e| e["mailboxIds"] = json!({ "mb-travel": true }));
    fake.destroy_email("e1");

    let jmap = client(&fake);
    let (rest, cursor) = sync_all(&jmap, Some(saved.clone()), 2, &mut model).await;
    ids.extend(rest);
    assert_eq!(model, Model::of(&fake));
    let unique: BTreeSet<&String> = ids.iter().collect();
    assert_eq!(unique.len(), ids.len(), "{ids:?}");

    // A second restart from the same saved cursor gives the same end state.
    let mut again = at_save;
    sync_all(&jmap, Some(saved), 2, &mut again).await;
    assert_eq!(again, Model::of(&fake));
    assert!(!jmap.sync(Some(&cursor), 2).await.unwrap().more);
}

#[tokio::test]
async fn a_window_syncs_recent_mail_and_older_pages_the_rest() {
    let fake = FakeJmap::start().await;
    let now = jiff::Timestamp::now().as_second();
    let at = |days_ago: i64| {
        jiff::Timestamp::from_second(now - days_ago * 86_400)
            .unwrap()
            .to_string()
    };
    for (id, days) in [
        ("old3", 90),
        ("old2", 60),
        ("old1", 40),
        ("new2", 5),
        ("new1", 1),
    ] {
        fake.add_email(email(id, "mb-inbox", &at(days)));
    }
    let jmap = client(&fake).with_window(30);
    assert_eq!(jmap.sync_window(), Some(30));
    assert_eq!(jmap.sync_total().await.unwrap(), Some(2));
    let mut model = Model::default();
    let (ids, _) = sync_all(&jmap, None, 10, &mut model).await;
    assert_eq!(ids, ["new1", "new2"]);

    let mut older = Vec::new();
    let mut from = None;
    loop {
        let page: Changes = jmap.older(from.as_ref(), 2).await.unwrap();
        older.extend(model.apply(&page.changes));
        from = Some(page.cursor);
        if !page.more {
            break;
        }
    }
    assert_eq!(older, ["old1", "old2", "old3"]);
    // A cursor made without the window is expired.
    let plain = client(&fake);
    let (_, cursor) = sync_all(&plain, None, 10, &mut Model::default()).await;
    assert!(matches!(
        jmap.sync(Some(&cursor), 10).await,
        Err(Error::CursorExpired(_))
    ));
}

#[tokio::test]
async fn a_body_is_the_raw_message_and_an_attachment_is_cut_from_it() {
    let fake = FakeJmap::start().await;
    seed(&fake, 1);
    let jmap = client(&fake);
    assert_eq!(jmap.body("e1").await.unwrap(), raw("e1"));
    let gets = fake.calls().len();
    assert_eq!(jmap.attachment("e1", "2").await.unwrap(), b"file of e1");
    // The attachment came from the message read last: no new request.
    assert_eq!(fake.calls().len(), gets);
    assert!(matches!(
        jmap.attachment("e1", "9").await,
        Err(Error::NotFound(_))
    ));
    for gone in ["e9", "../e1"] {
        assert!(
            matches!(jmap.body(gone).await, Err(Error::NotFound(_))),
            "{gone}"
        );
    }
}

#[tokio::test]
async fn a_hostile_blob_is_refused() {
    let fake = FakeJmap::start().await;
    seed(&fake, 2);
    let jmap = client(&fake);
    // Larger than the cap: the read stops, and the same request is not tried again.
    fake.state()
        .blobs
        .insert("b-e1".into(), vec![b'a'; (64 << 20) + 1]);
    assert!(matches!(jmap.body("e1").await, Err(Error::Rejected(_))));
    // A blob that the server does not give is not a gone message.
    fake.state().blobs.remove("b-e2");
    assert!(matches!(jmap.body("e2").await, Err(Error::Server { .. })));
    // A redirect to another host is not followed: the token stays here.
    fake.state().download_redirect = Some("https://evil.example/steal".into());
    assert!(matches!(jmap.body("e2").await, Err(Error::Rejected(_))));
    // A blob id that is not a JMAP id never reaches a URL.
    fake.update_email("e2", |e| e["blobId"] = json!("../../evil"));
    fake.state().download_redirect = None;
    assert!(matches!(jmap.body("e2").await, Err(Error::Server { .. })));
}

#[tokio::test]
async fn hostile_email_answers_are_errors_not_panics() {
    let fake = FakeJmap::start().await;
    seed(&fake, 1);
    let jmap = client(&fake);
    for bad in [
        json!({ "id": "e1" }),
        json!({ "id": "e1", "mailboxIds": {} }),
        json!({ "id": "e1/x", "mailboxIds": { "mb-inbox": true } }),
        json!(null),
        Value::String("e1".into()),
    ] {
        fake.state().emails = vec![bad.clone()];
        assert!(
            matches!(jmap.sync(None, 10).await, Err(Error::Server { .. })),
            "{bad}"
        );
    }
}

#[tokio::test]
async fn interactive_body_jumps_ahead_of_sync_and_background_attachment_waits_behind_it() {
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    let fake = FakeJmap::start().await;
    seed(&fake, 2);
    let jmap = client(&fake);
    // Warm the session and spend the initial 10-request burst (1 session + 9 folder calls).
    for _ in 0..9 {
        jmap.folders().await.unwrap();
    }

    let start = Instant::now();
    let sync = async {
        jmap.folders().await.unwrap();
        start.elapsed()
    };
    let interactive = async {
        tokio::time::sleep(Duration::from_millis(20)).await;
        let bytes = jmap.body("e1").await.unwrap();
        assert_eq!(bytes, raw("e1"));
        start.elapsed()
    };
    let reported = Arc::new(Mutex::new(Vec::new()));
    let progress = {
        let reported = Arc::clone(&reported);
        move |got, total| {
            reported.lock().unwrap().push((got, total));
        }
    };
    let background = async {
        tokio::time::sleep(Duration::from_millis(20)).await;
        let bytes = jmap
            .fetch_attachment("e2", "2", Priority::Background, &progress)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(bytes, b"file of e2");
        start.elapsed()
    };

    let (sync_at, interactive_at, background_at) = tokio::join!(sync, interactive, background);
    assert!(
        interactive_at < sync_at,
        "interactive body ({interactive_at:?}) should finish before waiting sync ({sync_at:?})"
    );
    assert!(
        background_at > sync_at,
        "background attachment ({background_at:?}) should wait behind sync ({sync_at:?})"
    );
    let len = b"file of e2".len() as u64;
    assert_eq!(*reported.lock().unwrap(), vec![(len, len)]);
}
