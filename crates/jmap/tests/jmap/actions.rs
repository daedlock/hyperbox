//! Flags, moves and trash against the fake.

use hyperbox_conformance::jmap::{FakeJmap, email};
use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::FlagChanges;
use hyperbox_core::contract::source::{Action, Applied, Change, MailSource};
use serde_json::{Value, json};

use super::client;

async fn fake_with_mail() -> FakeJmap {
    let fake = FakeJmap::start().await;
    fake.add_email(email("e1", "mb-inbox", "2026-11-20T08:00:00Z"));
    fake
}

fn stored(fake: &FakeJmap, property: &str) -> Value {
    fake.state().emails[0][property].clone()
}

fn set_flags(seen: Option<bool>, starred: Option<bool>) -> Action {
    Action::SetFlags {
        remote_id: "e1".into(),
        changes: FlagChanges {
            seen,
            starred,
            answered: None,
        },
    }
}

#[tokio::test]
async fn flags_are_set_and_removed_and_the_sync_sees_them() {
    let fake = fake_with_mail().await;
    let jmap = client(&fake);
    let cursor = jmap.sync(None, 50).await.unwrap().cursor;

    let applied = jmap
        .apply(&set_flags(Some(true), Some(true)))
        .await
        .unwrap();
    assert_eq!(applied, Applied::Unchanged);
    assert_eq!(
        stored(&fake, "keywords"),
        json!({ "$seen": true, "$flagged": true })
    );
    let page = jmap.sync(Some(&cursor), 50).await.unwrap();
    let flags = page.changes.iter().find_map(|c| match c {
        Change::Flags { flags, .. } => Some(*flags),
        Change::Summary(s) => Some(s.flags),
        _ => None,
    });
    assert!(
        flags.is_some_and(|f| f.seen && f.starred),
        "{:?}",
        page.changes
    );

    // Removed with null: the strict fake refuses `false`.
    jmap.apply(&set_flags(None, Some(false))).await.unwrap();
    assert_eq!(stored(&fake, "keywords"), json!({ "$seen": true }));
}

#[tokio::test]
async fn a_move_patches_only_the_mailboxes_it_names() {
    let fake = fake_with_mail().await;
    // A label set in another client stays.
    fake.update_email("e1", |e| e["mailboxIds"]["mb-travel"] = json!(true));
    let archive = Action::Move {
        remote_id: "e1".into(),
        add: vec!["mb-archive".into()],
        remove: vec!["mb-inbox".into()],
    };
    client(&fake).apply(&archive).await.unwrap();
    assert_eq!(
        stored(&fake, "mailboxIds"),
        json!({ "mb-travel": true, "mb-archive": true })
    );
}

#[tokio::test]
async fn trash_leaves_the_email_in_the_trash_alone() {
    let fake = fake_with_mail().await;
    fake.update_email("e1", |e| e["mailboxIds"]["mb-travel"] = json!(true));
    let trash = Action::Trash {
        remote_id: "e1".into(),
    };
    client(&fake).apply(&trash).await.unwrap();
    assert_eq!(stored(&fake, "mailboxIds"), json!({ "mb-trash": true }));
    // Nothing is destroyed.
    assert_eq!(fake.state().emails.len(), 1);
}

#[tokio::test]
async fn a_change_sent_again_after_a_lost_answer_gives_the_same_email() {
    let fake = fake_with_mail().await;
    let jmap = client(&fake);
    let archive = Action::Move {
        remote_id: "e1".into(),
        add: vec!["mb-archive".into()],
        remove: vec!["mb-inbox".into()],
    };
    for action in [
        &archive,
        &archive,
        &set_flags(Some(true), None),
        &set_flags(Some(true), None),
    ] {
        assert_eq!(jmap.apply(action).await.unwrap(), Applied::Unchanged);
    }
    assert_eq!(stored(&fake, "mailboxIds"), json!({ "mb-archive": true }));
    assert_eq!(stored(&fake, "keywords"), json!({ "$seen": true }));
}

#[tokio::test]
async fn a_message_the_server_has_no_more_is_a_success() {
    let fake = fake_with_mail().await;
    fake.destroy_email("e1");
    let trash = Action::Trash {
        remote_id: "e1".into(),
    };
    assert_eq!(
        client(&fake).apply(&trash).await.unwrap(),
        Applied::Unchanged
    );
}

#[tokio::test]
async fn a_refused_change_is_rejected_and_never_retried() {
    let fake = fake_with_mail().await;
    // Out of every mailbox: the server refuses it.
    let out = Action::Move {
        remote_id: "e1".into(),
        add: vec![],
        remove: vec!["mb-inbox".into()],
    };
    let jmap = client(&fake);
    assert!(matches!(jmap.apply(&out).await, Err(Error::Rejected(_))));
    assert_eq!(fake.calls().len(), 1);
    // A bad id never reaches the server.
    let bad = Action::Trash {
        remote_id: "e1/x".into(),
    };
    assert!(matches!(jmap.apply(&bad).await, Err(Error::Invalid(_))));
    assert_eq!(stored(&fake, "mailboxIds"), json!({ "mb-inbox": true }));
}

#[tokio::test]
async fn trash_without_a_trash_folder_is_rejected() {
    let fake = fake_with_mail().await;
    fake.state().mailboxes.retain(|m| m["role"] != "trash");
    let trash = Action::Trash {
        remote_id: "e1".into(),
    };
    assert!(matches!(
        client(&fake).apply(&trash).await,
        Err(Error::Rejected(_))
    ));
}

#[tokio::test]
async fn destroy_removes_the_named_mail_and_one_that_is_gone_is_a_success() {
    let fake = fake_with_mail().await;
    fake.add_email(email("e2", "mb-inbox", "2026-11-20T09:00:00Z"));
    let jmap = client(&fake);
    jmap.destroy(&["e1".into(), "e9".into()]).await.unwrap();
    assert_eq!(fake.state().emails.len(), 1);
    assert_eq!(stored(&fake, "id"), json!("e2"));
    jmap.destroy(&["e1".into()]).await.unwrap();

    // Nothing to do, and a bad id, reach no server.
    let calls = fake.calls().len();
    jmap.destroy(&[]).await.unwrap();
    let bad = jmap.destroy(&["e2/x".into()]).await;
    assert!(matches!(bad, Err(Error::Invalid(_))));
    assert_eq!(fake.calls().len(), calls);
}
