//! `GraphMail::message_keys` (HB-263) on the fake Graph mail service: every message by its
//! id, Message-ID and folder, page by page; a cut list goes on from its saved link; a folder
//! deleted during the list; a link this crate did not make; Message-IDs that are not one token.
use std::collections::BTreeSet;

use hyperbox_conformance::gmail::FakeToken;
use hyperbox_conformance::graph_mail::{CLIENTS, FakeGraphMail, INBOX, PROJECTS, SENT, TOKEN};
use hyperbox_core::contract::Error;
use hyperbox_graph::{GraphMail, KeyPage, MailboxLimit, MessageKey};
use serde_json::json;

fn source(fake: &FakeGraphMail) -> GraphMail {
    GraphMail::routed(FakeToken::new(TOKEN), &fake.uri(), &MailboxLimit::new()).unwrap()
}

fn seed(fake: &FakeGraphMail, folder: &str, prefix: &str, count: usize) {
    for n in 0..count {
        fake.deliver(
            folder,
            &format!("{prefix}{n:04}"),
            "Gate",
            "2026-11-09T09:00:00Z",
        );
    }
}

/// Every page from `from` to the end.
async fn all(mail: &GraphMail, mut from: Option<String>) -> Vec<MessageKey> {
    let mut keys = Vec::new();
    for _ in 0..100 {
        let KeyPage { keys: page, next } = mail.message_keys(from.as_deref()).await.unwrap();
        keys.extend(page);
        if next.is_none() {
            return keys;
        }
        from = next;
    }
    panic!("the list never ended");
}

fn ids(keys: &[MessageKey]) -> BTreeSet<String> {
    keys.iter().map(|k| k.remote_id.clone()).collect()
}

#[tokio::test]
async fn the_list_gives_every_message_with_its_message_id_and_folder() {
    let fake = FakeGraphMail::start().await;
    seed(&fake, INBOX, "in", 1_005);
    seed(&fake, SENT, "se", 2);
    seed(&fake, CLIENTS, "cl", 1);
    let mail = source(&fake);
    let keys = all(&mail, None).await;
    assert_eq!(keys.len(), 1_008, "no message twice");
    assert_eq!(ids(&keys).len(), 1_008);
    assert!(keys.contains(&MessageKey {
        remote_id: "cl0000".into(),
        message_id: Some("cl0000@example.com".into()),
        folder: CLIENTS.into(),
    }));
    // Only the three fields: no headers are downloaded twice.
    let lists: Vec<_> = fake
        .take_seen()
        .into_iter()
        .filter(|s| s.path.ends_with("/messages"))
        .collect();
    assert!(lists.iter().all(
        |s| s.query.contains("id%2CinternetMessageId%2CparentFolderId")
            || s.query.contains("id,internetMessageId,parentFolderId")
    ));
    // The Inbox has two pages.
    assert_eq!(lists.iter().filter(|s| s.path.contains(INBOX)).count(), 2);
}

#[tokio::test]
async fn a_cut_list_goes_on_from_its_saved_link() {
    let fake = FakeGraphMail::start().await;
    seed(&fake, INBOX, "in", 1_500);
    seed(&fake, PROJECTS, "pr", 3);
    let mail = source(&fake);
    let first = mail.message_keys(None).await.unwrap();
    assert_eq!(first.keys.len(), 1_000);
    let saved = first.next.unwrap();
    fake.fault(503, None, None);
    let err = mail.message_keys(Some(&saved)).await.unwrap_err();
    assert!(matches!(err, Error::Server { .. }), "{err:?}");
    // A new process with the saved link.
    let rest = all(&source(&fake), Some(saved)).await;
    let mut every = first.keys;
    every.extend(rest);
    assert_eq!(every.len(), 1_503);
    assert_eq!(ids(&every).len(), 1_503);
}

#[tokio::test]
async fn a_folder_deleted_during_the_list_is_passed_over() {
    let fake = FakeGraphMail::start().await;
    seed(&fake, INBOX, "in", 1);
    seed(&fake, PROJECTS, "pr", 2);
    seed(&fake, SENT, "se", 2);
    let mail = source(&fake);
    let first = mail.message_keys(None).await.unwrap();
    fake.delete_folder(PROJECTS);
    let rest = all(&mail, first.next).await;
    let mut every = first.keys;
    every.extend(rest);
    assert!(every.iter().all(|k| k.folder != PROJECTS));
    assert!(ids(&every).contains("se0001"));
}

#[tokio::test]
async fn a_link_this_crate_did_not_make_starts_again_and_never_leaves_graph() {
    let fake = FakeGraphMail::start().await;
    seed(&fake, INBOX, "in", 2);
    let mail = source(&fake);
    let start = all(&mail, None).await;
    assert_eq!(all(&mail, Some("not a link".into())).await, start);
    let foreign = json!({
        "tag": "graph-keys1",
        "folders": [INBOX],
        "at": 0,
        "next": "https://evil.example.com/v1.0/me/mailFolders/f-inbox/messages?$skip=1",
    })
    .to_string();
    // A Graph link off the folder's message list (another API on Graph's host).
    let off_list = json!({
        "tag": "graph-keys1",
        "folders": [INBOX],
        "at": 0,
        "next": "https://graph.microsoft.com/v1.0/me/messages?$skip=1",
    })
    .to_string();
    for link in [foreign, off_list] {
        fake.take_seen();
        let keys = all(&mail, Some(link)).await;
        assert_eq!(ids(&keys), ids(&start), "the folder starts again");
        assert!(fake.take_seen().iter().all(|s| !s.query.contains("skip")));
    }
}

#[tokio::test]
async fn a_message_id_that_is_not_one_token_is_none() {
    let fake = FakeGraphMail::start().await;
    seed(&fake, INBOX, "in", 3);
    {
        let mut state = fake.state();
        state.messages.get_mut("in0000").unwrap().json["internetMessageId"] =
            json!("<a@b>\r\nX-Evil: 3");
        state.messages.get_mut("in0001").unwrap().json["internetMessageId"] = json!(null);
    }
    let keys = all(&source(&fake), None).await;
    let by_id = |id: &str| {
        keys.iter()
            .find(|k| k.remote_id == id)
            .unwrap()
            .message_id
            .clone()
    };
    assert_eq!(by_id("in0000"), None);
    assert_eq!(by_id("in0001"), None);
    assert_eq!(by_id("in0002"), Some("in0002@example.com".into()));
}
