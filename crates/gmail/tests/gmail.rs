//! `GmailSource` against a local fake Gmail API (wiremock). The JSON follows the shapes of the
//! Gmail REST API v1. No network, no real tokens.

use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD};
use hyperbox_conformance::gmail::{FakeToken, TOKEN, fake_gmail};
use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::{FlagChanges, Flags, FolderRole};
use hyperbox_core::contract::source::{
    Action, Applied, Change, MailSource, MailSubmission, RemoteFolder, RemoteSummary, SentCopy,
    SyncCursor,
};
use hyperbox_gmail::GmailSource;
use serde_json::{Value, json};
use wiremock::matchers::{
    body_json, header, method, path, path_regex, query_param, query_param_is_missing,
};
use wiremock::{Mock, MockServer, ResponseTemplate};

const API: &str = "/gmail/v1/users/me";

async fn mount_labels(server: &MockServer, ids: &[&str]) {
    let labels: Vec<_> = ids.iter().map(|id| json!({"id":id,"name":id})).collect();
    get("labels")
        .respond_with(ok(json!({"labels":labels})))
        .expect(1)
        .mount(server)
        .await;
}

/// A GET of `users/me/<rest>` that must carry the token.
fn get(rest: &str) -> wiremock::MockBuilder {
    Mock::given(method("GET"))
        .and(path(format!("{API}/{rest}")))
        .and(header("authorization", format!("Bearer {TOKEN}").as_str()))
}

fn post(rest: &str) -> wiremock::MockBuilder {
    Mock::given(method("POST"))
        .and(path(format!("{API}/{rest}")))
        .and(header("authorization", format!("Bearer {TOKEN}").as_str()))
}

fn ok(body: Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(body)
}

fn google_error(code: u16, reason: &str) -> ResponseTemplate {
    ResponseTemplate::new(code).set_body_json(json!({
        "error": {
            "code": code,
            "message": format!("fake {reason}"),
            "errors": [{"domain": "global", "reason": reason, "message": "fake"}],
        }
    }))
}

/// A `messages.get format=raw` answer. Gmail pads base64url on some messages and not on others.
fn raw_message(id: &str, thread: &str, labels: &[&str], raw: &str, padded: bool) -> Value {
    let raw = if padded {
        URL_SAFE.encode(raw)
    } else {
        URL_SAFE_NO_PAD.encode(raw)
    };
    json!({
        "id": id,
        "threadId": thread,
        "labelIds": labels,
        "snippet": "fake",
        "historyId": "999",
        "internalDate": "1762851600000",
        "sizeEstimate": raw.len(),
        "raw": raw,
    })
}

/// A `messages.get format=metadata` answer: the top headers, no body.
fn metadata(id: &str, thread: &str, labels: &[&str], subject: &str) -> Value {
    json!({
        "id": id,
        "threadId": thread,
        "labelIds": labels,
        "snippet": format!("about {subject} &amp; more"),
        "historyId": "999",
        "internalDate": "1762851600000",
        "sizeEstimate": 4096,
        "payload": {
            "mimeType": "multipart/alternative",
            "headers": [
                {"name": "From", "value": "Lina Haddad <lina@example.com>"},
                {"name": "Subject", "value": subject},
            ],
        },
    })
}

async fn mount_metadata(server: &MockServer, id: &str, body: Value) {
    get(&format!("messages/{id}"))
        .and(query_param("format", "metadata"))
        .and(query_param("metadataHeaders", "Message-ID"))
        .and(query_param("metadataHeaders", "List-Unsubscribe"))
        .respond_with(ok(body))
        .expect(1)
        .mount(server)
        .await;
}

async fn mount_raw(server: &MockServer, id: &str, body: Value) {
    get(&format!("messages/{id}"))
        .and(query_param("format", "raw"))
        .respond_with(ok(body))
        .expect(1)
        .mount(server)
        .await;
}

fn flags(seen: bool, starred: bool) -> Flags {
    Flags {
        seen,
        starred,
        answered: false,
        draft: false,
    }
}

fn cursor(text: &str) -> SyncCursor {
    SyncCursor(text.into())
}

#[tokio::test]
async fn folders_are_labels_with_roles() {
    let (server, gmail) = fake_gmail().await;
    get("labels")
        .respond_with(ok(json!({"labels": [
            {"id": "INBOX", "name": "INBOX", "type": "system"},
            {"id": "SENT", "name": "SENT", "type": "system"},
            {"id": "DRAFT", "name": "DRAFT", "type": "system"},
            {"id": "TRASH", "name": "TRASH", "type": "system"},
            {"id": "SPAM", "name": "SPAM", "type": "system"},
            {"id": "STARRED", "name": "STARRED", "type": "system"},
            {"id": "IMPORTANT", "name": "IMPORTANT", "type": "system"},
            {"id": "UNREAD", "name": "UNREAD", "type": "system"},
            {"id": "CHAT", "name": "CHAT", "type": "system"},
            {"id": "CATEGORY_SOCIAL", "name": "CATEGORY_SOCIAL", "type": "system"},
            {"id": "CATEGORY_PROMOTIONS", "name": "CATEGORY_PROMOTIONS", "type": "system"},
            {"id": "Label_1", "name": "Travel", "type": "user",
             "messageListVisibility": "show", "labelListVisibility": "labelShow"},
            {"id": "Label_2", "name": "Work/Clients", "type": "user"},
        ]})))
        .expect(1)
        .mount(&server)
        .await;

    let folders = gmail.folders().await.unwrap();

    let folder = |id: &str, name: &str, role| RemoteFolder {
        remote_id: id.into(),
        name: name.into(),
        role,
    };
    assert_eq!(
        folders,
        [
            folder("INBOX", "Inbox", Some(FolderRole::Inbox)),
            folder("SENT", "Sent", Some(FolderRole::Sent)),
            folder("DRAFT", "Drafts", Some(FolderRole::Drafts)),
            folder("TRASH", "Trash", Some(FolderRole::Trash)),
            folder("SPAM", "Spam", Some(FolderRole::Spam)),
            folder("STARRED", "Starred", Some(FolderRole::Starred)),
            folder("IMPORTANT", "Important", Some(FolderRole::Important)),
            folder("CATEGORY_SOCIAL", "Social", None),
            folder("CATEGORY_PROMOTIONS", "Promotions", None),
            folder("Label_1", "Travel", None),
            folder("Label_2", "Work/Clients", None),
        ]
    );
}

#[tokio::test]
async fn first_sync_pages_newest_first_then_hands_over_to_history() {
    let (server, gmail) = fake_gmail().await;
    mount_labels(&server, &[]).await;
    get("profile")
        .respond_with(ok(json!({
            "emailAddress": "someone@example.com",
            "messagesTotal": 3,
            "threadsTotal": 2,
            "historyId": "1000",
        })))
        .expect(1)
        .mount(&server)
        .await;
    get("messages")
        .and(query_param("maxResults", "2"))
        .and(query_param("includeSpamTrash", "true"))
        .and(query_param_is_missing("pageToken"))
        .respond_with(ok(json!({
            "messages": [{"id": "m3", "threadId": "t2"}, {"id": "m2", "threadId": "t1"}],
            "nextPageToken": "page-2",
            "resultSizeEstimate": 4,
        })))
        .expect(1)
        .mount(&server)
        .await;
    get("messages")
        .and(query_param("pageToken", "page-2"))
        .respond_with(ok(json!({
            "messages": [{"id": "m1", "threadId": "t1"}, {"id": "gone", "threadId": "t1"}],
            "resultSizeEstimate": 4,
        })))
        .expect(1)
        .mount(&server)
        .await;
    mount_metadata(
        &server,
        "m3",
        metadata(
            "m3",
            "t2",
            &["UNREAD", "INBOX", "CATEGORY_UPDATES"],
            "three",
        ),
    )
    .await;
    mount_metadata(
        &server,
        "m2",
        metadata("m2", "t1", &["INBOX", "STARRED", "Label_1"], "two"),
    )
    .await;
    mount_metadata(&server, "m1", metadata("m1", "t1", &["SENT"], "one")).await;
    get("messages/gone")
        .respond_with(google_error(404, "notFound"))
        .expect(1)
        .mount(&server)
        .await;

    let first = gmail.sync(None, 2).await.unwrap();

    assert!(first.cursor.0.starts_with("folders3:"));
    assert!(first.more);
    let ids: Vec<_> = first.changes.iter().map(summary_id).collect();
    assert_eq!(ids, ["m3", "m2"], "newest first, in list order");
    assert_eq!(
        first.changes[0],
        Change::Summary(RemoteSummary {
            arrived: false,
            remote_id: "m3".into(),
            provider_thread: Some("t2".into()),
            folders: vec!["INBOX".into(), "CATEGORY_UPDATES".into()],
            flags: flags(false, false),
            received: Some(1_762_851_600),
            headers: b"From: Lina Haddad <lina@example.com>\r\nSubject: three\r\n\r\n".to_vec(),
            snippet: "about three & more".into(),
            size: 4096,
        })
    );
    let Change::Summary(m2) = &first.changes[1] else {
        unreachable!()
    };
    assert_eq!(m2.folders, ["INBOX", "STARRED", "Label_1"]);
    assert_eq!(m2.flags, flags(true, true));

    let second = gmail.sync(Some(&first.cursor), 2).await.unwrap();

    // The Message that went away between the list and the get is skipped.
    let ids: Vec<_> = second.changes.iter().map(summary_id).collect();
    assert_eq!(ids, ["m1"]);
    assert_eq!(second.cursor, cursor("history:1000"));
    assert!(!second.more);
    // No body was downloaded: no `format=raw` and no `format=full`.
    let bodies = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| {
            r.url
                .query()
                .is_some_and(|q| q.contains("format=raw") || q.contains("format=full"))
        })
        .count();
    assert_eq!(bodies, 0);
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

/// The `q` of every `messages.list` the server got, with its `labelIds` and page token.
async fn lists(server: &MockServer) -> Vec<(String, String, String)> {
    server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path() == format!("{API}/messages"))
        .map(|r| {
            let get = |key: &str| {
                r.url
                    .query_pairs()
                    .find(|(k, _)| k == key)
                    .map(|(_, v)| v.into_owned())
                    .unwrap_or_default()
            };
            assert_eq!(
                get("includeSpamTrash"),
                "true",
                "mailbox pages include spam and trash"
            );
            (get("q"), get("labelIds"), get("pageToken"))
        })
        .collect()
}

#[tokio::test]
async fn folder_turns_resume_between_global_pages_and_keep_all_memberships() {
    let (server, _) = fake_gmail().await;
    get("profile")
        .respond_with(ok(json!({"historyId":"1000"})))
        .expect(1)
        .mount(&server)
        .await;
    mount_labels(
        &server,
        &[
            "TRASH",
            "SPAM",
            "INBOX",
            "DRAFT",
            "SENT",
            "Label_quiet",
            "Label_gone",
            "CATEGORY_SOCIAL",
            "UNREAD",
        ],
    )
    .await;

    // A very busy Inbox masks the other folders in chronological order. Several
    // messages overlap labels; the archive has no label at all.
    let mut mail: Vec<_> = (0..22).map(|i| (format!("i{i}"), vec!["INBOX"])).collect();
    mail.extend([
        ("sent".into(), vec!["SENT", "Label_quiet"]),
        ("draft".into(), vec!["DRAFT"]),
        ("trash".into(), vec!["TRASH"]),
        ("spam".into(), vec!["SPAM"]),
        ("social".into(), vec!["CATEGORY_SOCIAL", "Label_quiet"]),
        ("archive".into(), vec![]),
    ]);
    for (id, labels) in &mail {
        mount_metadata(&server, id, metadata(id, id, labels, id)).await;
    }
    let listing = mail.clone();
    get("messages")
        .respond_with(move |req: &wiremock::Request| {
            let query = |key: &str| {
                req.url
                    .query_pairs()
                    .find(|(k, _)| k == key)
                    .map(|(_, v)| v.into_owned())
            };
            let folder = query("labelIds");
            if folder.as_deref() == Some("Label_gone") {
                return google_error(404, "notFound");
            }
            let offset: usize = query("pageToken").map_or(0, |p| p.parse().unwrap());
            let size: usize = query("maxResults").unwrap().parse().unwrap();
            let matching: Vec<_> = listing
                .iter()
                .filter(|(_, ls)| folder.as_deref().is_none_or(|id| ls.contains(&id)))
                .collect();
            let chunk: Vec<_> = matching
                .iter()
                .skip(offset)
                .take(size)
                .map(|(id, _)| json!({"id":id}))
                .collect();
            let mut answer = json!({"messages":chunk});
            if offset + size < matching.len() {
                answer["nextPageToken"] = json!((offset + size).to_string());
            }
            ok(answer)
        })
        .mount(&server)
        .await;

    let mut since = None;
    let mut received = Vec::new();
    loop {
        // Drop the provider between pages, as if the background sync was interrupted.
        let gmail = GmailSource::new(FakeToken::new(TOKEN), &server.uri())
            .unwrap()
            .with_window(14);
        let page = gmail.sync(since.as_ref(), 2).await.unwrap();
        assert!(page.changes.len() <= 2);
        for c in page.changes {
            let Change::Summary(m) = c else {
                panic!("expected headers")
            };
            let labels = &mail.iter().find(|(id, _)| id == &m.remote_id).unwrap().1;
            assert_eq!(&m.folders, labels);
            received.push(m.remote_id);
        }
        since = Some(page.cursor);
        if !page.more {
            break;
        }
    }
    assert_eq!(received.len(), mail.len());
    for id in ["sent", "draft", "trash", "spam", "social"] {
        assert!(
            received.iter().position(|v| v == id).unwrap()
                < received.iter().position(|v| v == "i21").unwrap()
        );
    }
    assert!(received.contains(&"archive".to_owned()));
    assert_eq!(since, Some(cursor("history2:14:1000")));
    let pages = lists(&server).await;
    let turns: Vec<_> = pages
        .iter()
        .filter(|(_, label, _)| !label.is_empty())
        .map(|(_, label, _)| label.as_str())
        .collect();
    assert!(turns.starts_with(&[
        "INBOX",
        "SENT",
        "DRAFT",
        "TRASH",
        "SPAM",
        "Label_quiet",
        "Label_gone",
        "CATEGORY_SOCIAL",
        "INBOX"
    ]));
    assert!(
        pages
            .iter()
            .any(|(_, label, token)| label == "INBOX" && token == "2")
    );
    let after: i64 = pages[0].0.strip_prefix("after:").unwrap().parse().unwrap();
    assert!((after - (now() - 14 * 86_400)).abs() <= 5);
    assert!(pages.iter().all(|(q, _, _)| q == &pages[0].0));
    assert!(pages.len() <= 2 * mail.len().div_ceil(2));
}

#[tokio::test]
async fn old_window_history_backfills_from_its_original_anchor() {
    let (server, gmail) = fake_gmail().await;
    let gmail = gmail.with_window(14);
    mount_labels(&server, &["INBOX"]).await;
    get("messages")
        .and(query_param_is_missing("labelIds"))
        .respond_with(ok(json!({"messages":[{"id":"spam"}]})))
        .expect(1)
        .mount(&server)
        .await;
    mount_metadata(
        &server,
        "spam",
        metadata("spam", "t", &["SPAM"], "old spam"),
    )
    .await;
    get("history")
        .and(query_param("startHistoryId", "700"))
        .and(query_param_is_missing("pageToken"))
        .respond_with(ok(
            json!({"historyId":"800","history":[{"messagesAdded":[{"message":{"id":"draft"}}]}]}),
        ))
        .expect(1)
        .mount(&server)
        .await;
    mount_metadata(
        &server,
        "draft",
        metadata("draft", "t", &["DRAFT"], "new draft"),
    )
    .await;
    let backfill = gmail
        .sync(Some(&cursor("history:700:old-next-page")), 10)
        .await
        .unwrap();
    assert_eq!(summary_id(&backfill.changes[0]), "spam");
    let delta = gmail.sync(Some(&backfill.cursor), 10).await.unwrap();
    assert_eq!(summary_id(&delta.changes[0]), "draft");
    assert_eq!(delta.cursor, cursor("history2:14:800"));
    assert_eq!(lists(&server).await.len(), 1);
    assert!(matches!(
        gmail.sync(Some(&cursor("full:700:p")), 5).await,
        Err(Error::CursorExpired(_))
    ));
}

#[tokio::test]
async fn a_failed_global_page_retries_the_same_checkpoint_before_history_can_start() {
    let (server, gmail) = fake_gmail().await;
    let gmail = gmail.with_window(14);
    get("profile")
        .respond_with(ok(json!({"historyId":"20"})))
        .expect(1)
        .mount(&server)
        .await;
    mount_labels(&server, &["INBOX"]).await;
    get("messages")
        .and(query_param("labelIds", "INBOX"))
        .respond_with(ok(json!({"messages":[{"id":"i"}]})))
        .expect(1)
        .mount(&server)
        .await;
    mount_metadata(&server, "i", metadata("i", "t", &["INBOX"], "inbox")).await;
    get("messages")
        .and(query_param_is_missing("labelIds"))
        .respond_with(ok(json!({"messages":[{"id":"i"},{"id":"a"}]})))
        .expect(2)
        .mount(&server)
        .await;
    get("messages/a")
        .respond_with(google_error(503, "backendError"))
        .up_to_n_times(1)
        .expect(1)
        .mount(&server)
        .await;
    mount_metadata(&server, "a", metadata("a", "t", &[], "archive")).await;

    let first = gmail.sync(None, 5).await.unwrap();
    assert!(first.more);
    assert!(matches!(
        gmail.sync(Some(&first.cursor), 5).await,
        Err(Error::Server { .. })
    ));
    let retry = gmail.sync(Some(&first.cursor), 5).await.unwrap();
    assert_eq!(
        retry.changes.iter().map(summary_id).collect::<Vec<_>>(),
        ["a"]
    );
    assert_eq!(retry.cursor, cursor("history2:14:20"));
    assert!(!retry.more);
}

#[tokio::test]
async fn interrupted_legacy_window_retains_its_anchor_and_only_a_compatible_page_token() {
    for (old, page, fixed_edge) in [
        ("window:700:1000:inbox:incompatible", None, false),
        ("window:700:1000:rest:incompatible", None, false),
        ("window2:14:700:1000:compatible", Some("compatible"), true),
    ] {
        let (server, gmail) = fake_gmail().await;
        let gmail = gmail.with_window(14);
        mount_labels(&server, &["INBOX"]).await;
        let request = get("messages").and(query_param_is_missing("labelIds"));
        let request = match page {
            Some(page) => request.and(query_param("pageToken", page)),
            None => request.and(query_param_is_missing("pageToken")),
        };
        request
            .respond_with(ok(json!({})))
            .expect(1)
            .mount(&server)
            .await;
        let last = gmail.sync(Some(&cursor(old)), 20).await.unwrap();
        assert!(!last.more);
        assert_eq!(last.cursor, cursor("history2:14:700"));
        let requests = lists(&server).await;
        assert!(requests[0].0.starts_with("after:"));
        assert_eq!(requests[0].0 == "after:1000", fixed_edge);
    }
}

#[tokio::test]
async fn the_open_folder_uses_independent_undated_foreground_pages() {
    let (server, gmail) = fake_gmail().await;
    let gmail = gmail.with_window(14);
    get("messages")
        .and(query_param("labelIds", "TRASH"))
        .and(query_param_is_missing("q"))
        .and(query_param_is_missing("pageToken"))
        .and(query_param("maxResults", "5"))
        .respond_with(ok(
            json!({"messages":[{"id":"recent"}],"nextPageToken":"page:2"}),
        ))
        .expect(1)
        .mount(&server)
        .await;
    get("messages")
        .and(query_param("labelIds", "TRASH"))
        .and(query_param_is_missing("q"))
        .and(query_param("pageToken", "page:2"))
        .and(query_param("maxResults", "50"))
        .respond_with(ok(json!({"messages":[{"id":"older"}]})))
        .expect(1)
        .mount(&server)
        .await;
    for id in ["recent", "older"] {
        mount_metadata(&server, id, metadata(id, id, &["TRASH"], id)).await;
    }
    let first = gmail.folder_page("TRASH", None, 5).await.unwrap();
    assert!(first.more);
    assert_eq!(summary_id(&first.changes[0]), "recent");
    assert!(matches!(
        gmail.folder_page("SPAM", Some(&first.cursor), 50).await,
        Err(Error::CursorExpired(_))
    ));
    let last = gmail
        .folder_page("TRASH", Some(&first.cursor), 200)
        .await
        .unwrap();
    assert_eq!(summary_id(&last.changes[0]), "older");
    assert!(!last.more);
    get("messages")
        .and(query_param_is_missing("labelIds"))
        .and(query_param(
            "q",
            "-in:inbox -in:sent -in:draft -in:trash -in:spam",
        ))
        .respond_with(ok(json!({})))
        .expect(1)
        .mount(&server)
        .await;
    assert!(
        !gmail
            .folder_page(hyperbox_gmail::ARCHIVE_VIEW, None, 10)
            .await
            .unwrap()
            .more
    );
    assert_eq!(lists(&server).await.len(), 3);
}

#[tokio::test]
async fn sync_total_is_the_estimate_for_the_window_or_the_mailbox_total() {
    let (server, gmail) = fake_gmail().await;
    get("messages")
        .and(query_param("maxResults", "1"))
        .respond_with(ok(
            json!({"messages": [{"id": "a"}], "resultSizeEstimate": 1234}),
        ))
        .expect(1)
        .mount(&server)
        .await;
    get("profile")
        .respond_with(ok(json!({"historyId": "1", "messagesTotal": 98765})))
        .expect(1)
        .mount(&server)
        .await;

    assert_eq!(gmail.sync_total().await.unwrap(), Some(98765));
    let gmail = gmail.with_window(14);
    assert_eq!(gmail.sync_total().await.unwrap(), Some(1234));
    let after: i64 = lists(&server).await[0]
        .0
        .strip_prefix("after:")
        .unwrap()
        .parse()
        .unwrap();
    assert!((after - (now() - 14 * 86_400)).abs() <= 5, "{after}");
}

#[tokio::test]
async fn older_pages_go_back_from_the_window_edge() {
    let (server, gmail) = fake_gmail().await;
    let gmail = gmail.with_window(30);
    let edge = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
        - 30 * 24 * 60 * 60;
    get("messages")
        .and(query_param_is_missing("pageToken"))
        .respond_with(ok(
            json!({"messages": [{"id": "o1"}], "nextPageToken": "op2"}),
        ))
        .expect(1)
        .mount(&server)
        .await;
    get("messages")
        .and(query_param("pageToken", "op2"))
        .respond_with(ok(json!({"messages": [{"id": "o2"}]})))
        .expect(1)
        .mount(&server)
        .await;
    mount_metadata(&server, "o1", metadata("o1", "t9", &["INBOX"], "old one")).await;
    mount_metadata(&server, "o2", metadata("o2", "t9", &["TRASH"], "old two")).await;

    let first = gmail.older(None, 10).await.unwrap();
    let second = gmail.older(Some(&first.cursor), 10).await.unwrap();

    let lists: Vec<_> = lists(&server)
        .await
        .into_iter()
        .map(|(q, _, _)| q)
        .collect();
    let before: i64 = lists[0].strip_prefix("before:").unwrap().parse().unwrap();
    assert!((before - edge).abs() <= 5, "{before} vs {edge}");
    assert_eq!(lists[0], lists[1], "the same query with the page token");
    assert_eq!(
        first.changes.iter().map(summary_id).collect::<Vec<_>>(),
        ["o1"]
    );
    assert!(first.more);
    assert_eq!(
        second.changes.iter().map(summary_id).collect::<Vec<_>>(),
        ["o2"]
    );
    assert!(!second.more);
    // Cursors of the other kind ask the engine to start again.
    for (call, text) in [("older", "history:5"), ("sync", "older:5:p")] {
        let c = cursor(text);
        let err = match call {
            "older" => gmail.older(Some(&c), 10).await.unwrap_err(),
            _ => gmail.sync(Some(&c), 10).await.unwrap_err(),
        };
        assert!(
            matches!(err, Error::CursorExpired(_)),
            "{call} {text}: {err:?}"
        );
    }
}

#[tokio::test]
async fn without_a_window_there_is_no_older_mail() {
    let (server, gmail) = fake_gmail().await;
    let page = gmail.older(None, 10).await.unwrap();
    assert!(page.changes.is_empty() && !page.more);
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn body_is_the_raw_message_and_a_gone_message_is_not_found() {
    let (server, gmail) = fake_gmail().await;
    let raw = "From: lina@example.com\r\nSubject: hi\r\n\r\nThe whole body.";
    mount_raw(
        &server,
        "m1",
        raw_message("m1", "t1", &["INBOX"], raw, false),
    )
    .await;
    get("messages/gone")
        .respond_with(google_error(404, "notFound"))
        .mount(&server)
        .await;

    assert_eq!(gmail.body("m1").await.unwrap(), raw.as_bytes());
    assert!(matches!(
        gmail.body("gone").await.unwrap_err(),
        Error::NotFound(_)
    ));
}

fn summary_id(change: &Change) -> &str {
    match change {
        Change::Summary(m) => &m.remote_id,
        other => panic!("not a summary: {other:?}"),
    }
}

#[tokio::test]
async fn history_becomes_changes() {
    let (server, gmail) = fake_gmail().await;
    get("history")
        .and(query_param("startHistoryId", "1000"))
        .and(query_param("maxResults", "100"))
        .and(query_param_is_missing("pageToken"))
        .respond_with(ok(json!({
            "history": [
                {"id": "1001", "messages": [{"id": "n1", "threadId": "t5"}],
                 "messagesAdded": [{"message": {"id": "n1", "threadId": "t5",
                                                "labelIds": ["UNREAD", "INBOX"]}}]},
                {"id": "1002", "messages": [{"id": "m1", "threadId": "t1"}],
                 "labelsAdded": [{"message": {"id": "m1", "threadId": "t1",
                                              "labelIds": ["INBOX", "STARRED"]},
                                  "labelIds": ["STARRED"]}]},
                {"id": "1003", "messages": [{"id": "m2", "threadId": "t1"}],
                 "labelsRemoved": [{"message": {"id": "m2", "threadId": "t1"},
                                    "labelIds": ["INBOX"]}]},
                {"id": "1004", "messagesAdded": [{"message": {"id": "x", "threadId": "t6"}}]},
                {"id": "1005", "messagesDeleted": [{"message": {"id": "x", "threadId": "t6"}}]},
                {"id": "1006", "messagesDeleted": [{"message": {"id": "m0", "threadId": "t0"}}]},
                {"id": "1007", "messagesAdded": [{"message": {"id": "n2", "threadId": "t7"}}]},
            ],
            "nextPageToken": "hist-2",
            "historyId": "1010",
        })))
        .expect(1)
        .mount(&server)
        .await;
    get("history")
        .and(query_param("startHistoryId", "1000"))
        .and(query_param("pageToken", "hist-2"))
        .respond_with(ok(json!({"historyId": "1010"})))
        .expect(1)
        .mount(&server)
        .await;
    mount_metadata(
        &server,
        "n1",
        metadata("n1", "t5", &["UNREAD", "INBOX"], "new"),
    )
    .await;
    // labelsRemoved without the label list: fetched with format=minimal.
    get("messages/m2")
        .and(query_param("format", "minimal"))
        .respond_with(ok(
            json!({"id": "m2", "threadId": "t1", "labelIds": ["Label_1"]}),
        ))
        .expect(1)
        .mount(&server)
        .await;
    // Added and deleted in the same page: never fetched.
    get("messages/x")
        .respond_with(ok(json!({})))
        .expect(0)
        .mount(&server)
        .await;
    // Added, then gone before the get.
    get("messages/n2")
        .respond_with(google_error(404, "notFound"))
        .expect(1)
        .mount(&server)
        .await;

    let page = gmail
        .sync(Some(&cursor("history:1000")), 100)
        .await
        .unwrap();

    let Change::Summary(n1) = &page.changes[0] else {
        panic!("{:?}", page.changes[0])
    };
    assert!(
        n1.arrived,
        "messagesAdded proves delivery since the history checkpoint"
    );
    assert_eq!(n1.remote_id, "n1");
    assert_eq!(n1.flags, flags(false, false));
    assert_eq!(
        page.changes[1..],
        [
            Change::Flags {
                remote_id: "m1".into(),
                flags: flags(true, true)
            },
            Change::Folders {
                remote_id: "m1".into(),
                folders: vec!["INBOX".into(), "STARRED".into()]
            },
            Change::Flags {
                remote_id: "m2".into(),
                flags: flags(true, false)
            },
            Change::Folders {
                remote_id: "m2".into(),
                folders: vec!["Label_1".into()]
            },
            Change::Deleted {
                remote_id: "x".into()
            },
            Change::Deleted {
                remote_id: "m0".into()
            },
            Change::Deleted {
                remote_id: "n2".into()
            },
        ]
    );
    assert_eq!(page.cursor, cursor("history:1000:hist-2"));
    assert!(page.more);

    let last = gmail.sync(Some(&page.cursor), 100).await.unwrap();

    assert!(last.changes.is_empty());
    assert_eq!(last.cursor, cursor("history:1010"));
    assert!(!last.more);
}

#[tokio::test]
async fn too_old_history_is_an_expired_cursor() {
    let (server, gmail) = fake_gmail().await;
    get("history")
        .respond_with(google_error(404, "notFound"))
        .expect(1)
        .mount(&server)
        .await;

    let err = gmail
        .sync(Some(&cursor("history:5")), 50)
        .await
        .unwrap_err();

    let Error::CursorExpired(message) = err else {
        panic!("{err:?}")
    };
    assert!(message.contains("full sync"), "{message}");
    // A cursor that is not a Gmail cursor gives the same answer, without a request.
    let err = gmail.sync(Some(&cursor("7:12")), 50).await.unwrap_err();
    assert!(matches!(err, Error::CursorExpired(_)), "{err:?}");
}

#[tokio::test]
async fn a_rejected_page_token_is_an_expired_cursor() {
    let (server, gmail) = fake_gmail().await;
    for rest in ["messages", "history"] {
        get(rest)
            .and(query_param("pageToken", "stale"))
            .respond_with(google_error(400, "invalidArgument"))
            .expect(1)
            .mount(&server)
            .await;
    }

    for text in ["full:1000:stale", "history:1000:stale"] {
        let err = gmail.sync(Some(&cursor(text)), 50).await.unwrap_err();
        assert!(matches!(err, Error::CursorExpired(_)), "{text}: {err:?}");
    }
}

#[tokio::test]
async fn an_auth_failure_stops_the_message_fetches() {
    let (server, gmail) = fake_gmail().await;
    let ids: Vec<Value> = (0..40).map(|n| json!({"id": format!("m{n}")})).collect();
    get("messages")
        .and(query_param("pageToken", "p"))
        .respond_with(ok(json!({"messages": ids})))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path_regex(r"^/gmail/v1/users/me/messages/m\d+$"))
        .respond_with(google_error(401, "authError"))
        .mount(&server)
        .await;

    let err = gmail
        .sync(Some(&cursor("full:1000:p")), 40)
        .await
        .unwrap_err();

    assert!(matches!(err, Error::Auth(_)), "{err:?}");
    let gets = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path().starts_with(&format!("{API}/messages/")))
        .count();
    // At most 8 in flight, each tried twice (one retry after a 401).
    assert!(gets <= 16, "{gets} message requests after a 401");
}

/// A fake Gmail and a source whose token is `stale` until invalidated, then `fresh`.
async fn rotating_gmail() -> (MockServer, GmailSource, Arc<FakeToken>) {
    let server = MockServer::start().await;
    let token = FakeToken::rotating(&["stale", "fresh"]);
    let source = GmailSource::new(token.clone(), &server.uri()).unwrap();
    (server, source, token)
}

#[tokio::test]
async fn a_refused_token_is_invalidated_and_the_request_retried_once() {
    let (server, gmail, token) = rotating_gmail().await;
    Mock::given(path(format!("{API}/labels")))
        .and(header("authorization", "Bearer stale"))
        .respond_with(google_error(401, "authError"))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path(format!("{API}/labels")))
        .and(header("authorization", "Bearer fresh"))
        .respond_with(ok(json!({"labels": [{"id": "INBOX", "name": "INBOX"}]})))
        .expect(1)
        .mount(&server)
        .await;

    let folders = gmail.folders().await.unwrap();

    assert_eq!(folders.len(), 1);
    assert_eq!(server.received_requests().await.unwrap().len(), 2);
    assert_eq!(token.invalidated(), ["stale"]);
}

#[tokio::test]
async fn a_second_refusal_is_auth() {
    let (server, gmail, token) = rotating_gmail().await;
    Mock::given(path(format!("{API}/messages/send")))
        .respond_with(google_error(401, "authError"))
        .expect(2)
        .mount(&server)
        .await;

    let err = gmail.send(b"Subject: x\r\n\r\n", None).await.unwrap_err();

    assert!(matches!(err, Error::Auth(_)), "{err:?}");
    // Both refused tokens are dropped, so the next request asks for a new one.
    assert_eq!(token.invalidated(), ["stale", "fresh"]);
}

#[tokio::test]
async fn apply_modifies_and_trashes() {
    let (server, gmail) = fake_gmail().await;
    let answer = ok(json!({"id": "m1", "threadId": "t1", "labelIds": ["INBOX"]}));
    post("messages/m1/modify")
        .and(body_json(
            json!({"addLabelIds": ["STARRED"], "removeLabelIds": ["UNREAD"]}),
        ))
        .respond_with(answer.clone())
        .expect(1)
        .mount(&server)
        .await;
    post("messages/m1/modify")
        .and(body_json(
            json!({"addLabelIds": ["Label_1"], "removeLabelIds": ["INBOX"]}),
        ))
        .respond_with(answer.clone())
        .expect(1)
        .mount(&server)
        .await;
    post("messages/m1/trash")
        .and(header("content-length", "0"))
        .respond_with(answer)
        .expect(1)
        .mount(&server)
        .await;

    let remote_id = String::from("m1");
    gmail
        .apply(&Action::SetFlags {
            remote_id: remote_id.clone(),
            changes: FlagChanges {
                seen: Some(true),
                starred: Some(true),
                answered: Some(true),
            },
        })
        .await
        .unwrap();
    // Only `answered` changed: Gmail has no such label, so no request.
    gmail
        .apply(&Action::SetFlags {
            remote_id: remote_id.clone(),
            changes: FlagChanges {
                answered: Some(true),
                ..FlagChanges::default()
            },
        })
        .await
        .unwrap();
    // Gmail ids survive a move: the engine never holds a Gmail Message.
    let moved = gmail
        .apply(&Action::Move {
            remote_id: remote_id.clone(),
            add: vec!["Label_1".into()],
            remove: vec!["INBOX".into()],
        })
        .await
        .unwrap();
    assert_eq!(moved, Applied::Unchanged);
    // Nothing to change: no request.
    gmail
        .apply(&Action::Move {
            remote_id: remote_id.clone(),
            add: vec![],
            remove: vec![],
        })
        .await
        .unwrap();
    gmail.apply(&Action::Trash { remote_id }).await.unwrap();

    assert_eq!(server.received_requests().await.unwrap().len(), 3);
}

#[tokio::test]
async fn append_inserts_with_folder_and_flag_labels() {
    let (server, gmail) = fake_gmail().await;
    let raw = "Subject: copy\r\nDate: Wed, 11 Nov 2026 10:00:00 +0000\r\n\r\nHi";
    post("messages")
        .and(query_param("internalDateSource", "dateHeader"))
        .and(body_json(json!({
            "raw": URL_SAFE.encode(raw),
            "labelIds": ["Label_1", "UNREAD", "STARRED"],
        })))
        .respond_with(ok(
            json!({"id": "c1", "threadId": "t1", "labelIds": ["Label_1", "UNREAD", "STARRED"]}),
        ))
        .expect(1)
        .mount(&server)
        .await;
    post("messages")
        .and(query_param("internalDateSource", "dateHeader"))
        .and(body_json(
            json!({"raw": URL_SAFE.encode(raw), "labelIds": ["SENT"]}),
        ))
        .respond_with(ok(
            json!({"id": "c2", "threadId": "t2", "labelIds": ["SENT"]}),
        ))
        .expect(1)
        .mount(&server)
        .await;
    post("messages")
        .and(body_json(
            json!({"raw": URL_SAFE.encode(raw), "labelIds": ["Label_404"]}),
        ))
        .respond_with(google_error(400, "invalidArgument"))
        .expect(1)
        .mount(&server)
        .await;

    let unread_starred = Flags {
        seen: false,
        starred: true,
        answered: true,
        draft: false,
    };
    gmail
        .append("Label_1", raw.as_bytes(), unread_starred)
        .await
        .unwrap();
    gmail
        .append("SENT", raw.as_bytes(), flags(true, false))
        .await
        .unwrap();
    let err = gmail
        .append("Label_404", raw.as_bytes(), flags(true, false))
        .await
        .unwrap_err();

    assert!(matches!(err, Error::Rejected(_)), "{err:?}");
}

#[tokio::test]
async fn send_posts_raw_base64url() {
    let (server, gmail) = fake_gmail().await;
    // Bytes whose base64 has `+` and `/` in the standard alphabet.
    let raw = b"To: a@example.com\r\nSubject: ??>>\r\n\r\n\xfb\xff";
    post("messages/send")
        .and(body_json(json!({"raw": URL_SAFE.encode(raw)})))
        .respond_with(ok(
            json!({"id": "s1", "threadId": "t1", "labelIds": ["SENT"]}),
        ))
        .expect(1)
        .mount(&server)
        .await;
    post("messages/send")
        .and(body_json(
            json!({"raw": URL_SAFE.encode(raw), "threadId": "t9"}),
        ))
        .respond_with(ok(
            json!({"id": "s2", "threadId": "t9", "labelIds": ["SENT"]}),
        ))
        .expect(1)
        .mount(&server)
        .await;

    let new = gmail.send(raw, None).await.unwrap();
    let reply = gmail.send(raw, Some("t9")).await.unwrap();

    assert_eq!(new, SentCopy::ServerKept(Some("s1".into())));
    assert_eq!(reply, SentCopy::ServerKept(Some("s2".into())));
}

#[tokio::test]
async fn send_requires_review_if_gmail_may_have_accepted_it() {
    for response in [
        google_error(503, "backendError"),
        ResponseTemplate::new(302).insert_header("location", "/unexpected"),
        ResponseTemplate::new(200).set_body_string("{"),
        ok(json!({"id":""})),
    ] {
        let (server, gmail) = fake_gmail().await;
        post("messages/send")
            .respond_with(response)
            .expect(1)
            .mount(&server)
            .await;
        assert_eq!(
            gmail.send(b"Subject: test\r\n\r\n", None).await,
            Err(Error::SendUnconfirmed)
        );
    }
    let (server, gmail) = fake_gmail().await;
    post("messages/send")
        .respond_with(google_error(429, "rateLimitExceeded"))
        .expect(1)
        .mount(&server)
        .await;
    assert!(matches!(
        gmail.send(b"Subject: test\r\n\r\n", None).await,
        Err(Error::Server { .. })
    ));
}

#[tokio::test]
async fn a_disconnect_after_gmail_receives_the_post_is_unconfirmed() {
    use std::io::{BufRead, BufReader, Read};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let receiver = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream);
        let mut request = String::new();
        reader.read_line(&mut request).unwrap();
        assert!(request.starts_with("POST /gmail/v1/users/me/messages/send "));
        let mut len = None;
        for line in reader.by_ref().lines() {
            let line = line.unwrap();
            if line.is_empty() {
                break;
            }
            if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                len = Some(value.trim().parse::<usize>().unwrap());
            }
        }
        let mut body = vec![0; len.unwrap()];
        reader.read_exact(&mut body).unwrap();
        assert!(serde_json::from_slice::<serde_json::Value>(&body).unwrap()["raw"].is_string());
    });
    let gmail = GmailSource::new(FakeToken::new(TOKEN), &base).unwrap();
    assert_eq!(
        gmail.send(b"Subject: test\r\n\r\n", None).await,
        Err(Error::SendUnconfirmed)
    );
    receiver.join().unwrap();
    assert!(matches!(
        gmail.send(b"Subject: test\r\n\r\n", None).await,
        Err(Error::Offline(_))
    ));
}

#[tokio::test]
async fn attachment_maps_part_path_to_attachment_id() {
    let (server, gmail) = fake_gmail().await;
    get("messages/m1")
        .and(query_param("format", "full"))
        .respond_with(ok(json!({
            "id": "m1",
            "threadId": "t1",
            "labelIds": ["INBOX"],
            "payload": {
                "partId": "",
                "mimeType": "multipart/mixed",
                "filename": "",
                "headers": [{"name": "Subject", "value": "files"}],
                "body": {"size": 0},
                "parts": [
                    {"partId": "0", "mimeType": "multipart/alternative", "filename": "",
                     "body": {"size": 0},
                     "parts": [
                        {"partId": "0.0", "mimeType": "text/plain", "filename": "",
                         "body": {"size": 2, "data": "SGk="}},
                        {"partId": "0.1", "mimeType": "text/html", "filename": "",
                         "body": {"size": 9, "data": "PGI-SGk8L2I-"}}
                     ]},
                    {"partId": "1", "mimeType": "application/pdf", "filename": "a.pdf",
                     "body": {"attachmentId": "ANGjdJ-1_x", "size": 3}},
                    {"partId": "2", "mimeType": "message/rfc822", "filename": "fwd.eml",
                     "body": {"attachmentId": "ANGjdJ-eml", "size": 24},
                     "parts": [
                        {"partId": "2.0", "mimeType": "text/plain", "filename": "",
                         "body": {"size": 2, "data": "SGk"}}
                     ]}
                ]
            }
        })))
        .mount(&server)
        .await;
    get("messages/m1/attachments/ANGjdJ-1_x")
        .respond_with(ok(json!({"size": 3, "data": "UERG"})))
        .expect(1)
        .mount(&server)
        .await;
    let eml = "Subject: fwd\r\n\r\nHi";
    get("messages/m1/attachments/ANGjdJ-eml")
        .respond_with(ok(json!({"size": eml.len(), "data": URL_SAFE.encode(eml)})))
        .expect(1)
        .mount(&server)
        .await;

    assert_eq!(gmail.attachment("m1", "2").await.unwrap(), b"PDF");
    assert_eq!(gmail.attachment("m1", "1.1").await.unwrap(), b"Hi");
    assert_eq!(gmail.attachment("m1", "1.2").await.unwrap(), b"<b>Hi</b>");
    // An attached message is one attachment, with children in Gmail's tree.
    assert_eq!(gmail.attachment("m1", "3").await.unwrap(), eml.as_bytes());
    // Its inner part follows the IMAP section rule.
    assert_eq!(gmail.attachment("m1", "3.1").await.unwrap(), b"Hi");
    for part in ["4", "1", "2.1", "x"] {
        let err = gmail.attachment("m1", part).await.unwrap_err();
        assert!(matches!(err, Error::NotFound(_)), "{part}: {err:?}");
    }
}

/// What an error must be.
type Expect = Box<dyn Fn(&Error) -> bool>;

#[tokio::test]
async fn http_errors_map_to_contract_errors() {
    let other = MockServer::start().await;
    let auth = |e: &Error| matches!(e, Error::Auth(_));
    let rejected = |e: &Error| matches!(e, Error::Rejected(_));
    let server_after = |s: Option<u64>| move |e: &Error| matches!(e, Error::Server { retry_after, .. } if *retry_after == s);
    let cases: Vec<(&str, ResponseTemplate, Expect)> = vec![
        ("401", google_error(401, "authError"), Box::new(auth)),
        (
            "403 scope",
            google_error(403, "insufficientPermissions"),
            Box::new(auth),
        ),
        (
            "403 rate",
            google_error(403, "userRateLimitExceeded").insert_header("retry-after", "12"),
            Box::new(server_after(Some(12))),
        ),
        (
            "429",
            google_error(429, "rateLimitExceeded").insert_header("retry-after", "30"),
            Box::new(server_after(Some(30))),
        ),
        (
            "503",
            ResponseTemplate::new(503),
            Box::new(server_after(None)),
        ),
        (
            "400",
            google_error(400, "invalidArgument"),
            Box::new(rejected),
        ),
        ("409", google_error(409, "conflict"), Box::new(rejected)),
        (
            "302 (not followed)",
            ResponseTemplate::new(302).insert_header("location", other.uri().as_str()),
            Box::new(rejected),
        ),
        (
            "bad json",
            ResponseTemplate::new(200).set_body_string("<html>"),
            Box::new(server_after(None)),
        ),
    ];
    for (case, response, expected) in cases {
        let (server, gmail) = fake_gmail().await;
        get("labels").respond_with(response).mount(&server).await;
        let err = gmail.folders().await.unwrap_err();
        assert!(expected(&err), "{case}: {err:?}");
        assert!(!err.to_string().contains(&server.uri()), "{case}: {err}");
    }
}

#[tokio::test]
async fn no_server_is_offline() {
    // A port that was free a moment ago: the connection is refused, on this machine only.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let gmail = GmailSource::new(FakeToken::new(TOKEN), &url).unwrap();

    let err = gmail.folders().await.unwrap_err();

    assert!(matches!(err, Error::Offline(_)), "{err:?}");
    assert!(err.is_transient());
    // No URL (it holds message ids) in the text.
    assert!(!err.to_string().contains("/gmail/v1"), "{err}");
}

#[tokio::test]
async fn token_errors_pass_through_without_a_request() {
    let server = MockServer::start().await;
    let token = FakeToken::failing(Error::Auth("refresh token revoked".into()));
    let gmail = GmailSource::new(token, &server.uri()).unwrap();

    let err = gmail.folders().await.unwrap_err();

    assert_eq!(err, Error::Auth("refresh token revoked".into()));
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn address_is_the_profile_address() {
    let (server, gmail) = fake_gmail().await;
    get("profile")
        .respond_with(ok(json!({
            "emailAddress": " someone@example.com ",
            "historyId": "1000",
        })))
        .expect(1)
        .mount(&server)
        .await;

    assert_eq!(gmail.address().await.unwrap(), "someone@example.com");
}

#[tokio::test]
async fn a_profile_without_an_address_is_a_server_error() {
    let (server, gmail) = fake_gmail().await;
    get("profile")
        .respond_with(ok(json!({ "historyId": "1000" })))
        .mount(&server)
        .await;

    let err = gmail.address().await.unwrap_err();
    assert!(matches!(err, Error::Server { .. }), "{err:?}");
}

#[test]
fn a_bad_base_url_is_invalid() {
    let token = FakeToken::new(TOKEN);
    for url in ["not a url", "mailto:someone@example.com"] {
        let err = GmailSource::new(token.clone(), url).err().unwrap();
        assert!(matches!(err, Error::Invalid(_)), "{url}: {err:?}");
    }
}

#[tokio::test]
async fn rechecking_the_cached_folder_head_confirms_relabels_and_deletions() {
    let (server, source) = fake_gmail().await;
    get("messages/moved")
        .and(query_param("format", "minimal"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"id":"moved","labelIds":["SPAM","UNREAD"]})),
        )
        .expect(1)
        .mount(&server)
        .await;
    get("messages/gone")
        .and(query_param("format", "minimal"))
        .respond_with(ResponseTemplate::new(404))
        .expect(1)
        .mount(&server)
        .await;
    let changes = source
        .recheck_members(&["moved".into(), "gone".into()])
        .await
        .unwrap();
    assert!(changes.contains(&Change::Folders {
        remote_id: "moved".into(),
        folders: vec!["SPAM".into()]
    }));
    assert!(changes.contains(&Change::Deleted {
        remote_id: "gone".into()
    }));
}

#[tokio::test]
async fn server_search_translates_the_query_and_only_fetches_matching_headers() {
    use hyperbox_core::contract::query::{Query, Term, parse};

    let (server, source) = fake_gmail().await;
    // Unsupported clauses and literals must not send a wider query.
    assert!(matches!(
        source
            .search(
                &parse("is:automated").unwrap(),
                2,
                None,
                &std::collections::HashSet::new()
            )
            .await,
        Err(Error::Invalid(_))
    ));
    let unsafe_value = Query::default().and(Term::From("a\" OR in:anywhere".into()));
    assert!(matches!(
        source
            .search(&unsafe_value, 2, None, &std::collections::HashSet::new())
            .await,
        Err(Error::Invalid(_))
    ));

    let query = parse(
        r#"subject:"gate change" to:lee -to:smith unfamiliar:word -in:trash after:2026-01-01"#,
    )
    .unwrap();
    get("messages")
        .and(query_param("q", r#"subject:"gate change" {to:"lee" cc:"lee"} -to:"smith" -cc:"smith" "unfamiliar:word" -in:trash after:1767225600"#))
        .and(query_param("includeSpamTrash", "true"))
        .and(query_param("maxResults", "2"))
        .respond_with(ok(json!({
            "messages": [{"id":"m2"}, {"id":"m2"}, {"id":"m1"}, {"id":"m0"}],
            "nextPageToken": "not-a-sync-cursor"
        })))
        .expect(1)
        .mount(&server)
        .await;
    mount_metadata(
        &server,
        "m2",
        metadata("m2", "t2", &["INBOX"], "Gate change"),
    )
    .await;
    get("messages/m1")
        .and(query_param("format", "metadata"))
        .respond_with(ResponseTemplate::new(404))
        .expect(1)
        .mount(&server)
        .await;

    let page = source
        .search(
            &query,
            2,
            Some(&SyncCursor("unrelated".into())),
            &std::collections::HashSet::new(),
        )
        .await
        .unwrap();
    assert!(page.identity_state.is_none());
    assert!(page.more);
    let hits = page.messages;
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].remote_id, "m2");
    assert_eq!(hits[0].provider_thread.as_deref(), Some("t2"));
    assert_eq!(hits[0].folders, ["INBOX"]);
    assert!(String::from_utf8_lossy(&hits[0].headers).contains("Gate change"));
    assert_eq!(server.received_requests().await.unwrap().len(), 3);
    assert_eq!(page.remote_ids, ["m2"]);
    let known: std::collections::HashSet<_> = page.remote_ids.into_iter().collect();
    get("messages")
        .and(query_param("maxResults", "1"))
        .respond_with(ok(json!({"messages": [{"id":"m2"}]})))
        .expect(1)
        .mount(&server)
        .await;
    let refreshed = source.search(&query, 1, None, &known).await.unwrap();
    assert_eq!(refreshed.remote_ids, ["m2"]);
    assert!(refreshed.messages.is_empty());
    assert!(refreshed.identity_state.is_none());
    assert_eq!(server.received_requests().await.unwrap().len(), 4);

    get("messages")
        .and(query_param("maxResults", "3"))
        .respond_with(ok(json!({"messages":[{"id":"m3"},{"id":"m2"}]})))
        .expect(1)
        .mount(&server)
        .await;
    mount_metadata(&server, "m3", metadata("m3", "t3", &["SENT"], "new match")).await;
    let expanded = source.search(&query, 3, None, &known).await.unwrap();
    assert_eq!(expanded.remote_ids, ["m3", "m2"]);
    assert_eq!(expanded.messages.len(), 1);
    assert_eq!(expanded.messages[0].remote_id, "m3");
    // messages.list and one messages.get for the newly matched ID.
    assert_eq!(server.received_requests().await.unwrap().len(), 6);
}

#[tokio::test]
async fn draft_mirroring_targets_the_verified_draft_resource_and_reuses_a_saved_revision() {
    use hyperbox_core::contract::source::DraftMirror;
    let (server, gmail) = fake_gmail().await;
    let mut draft = DraftMirror::new("01234567-89ab-4cde-8fab-0123456789ab", 2, [3; 32]).unwrap();
    draft.confirmed = Some((1, "immutable-1".into()));
    let id = draft.message_id();
    let q = format!(
        "rfc822msgid:{id} OR rfc822msgid:{}",
        draft.previous().message_id()
    );
    get("drafts")
        .and(query_param("q", q))
        .respond_with(ok(json!({"drafts":[{"id":"owned"},{"id":"other"}]})))
        .expect(3)
        .mount(&server)
        .await;
    let entry = |resource: &str, id: &str, revision| {
        json!({
            "id": resource, "message": {"id": format!("immutable-{revision}"), "labelIds": ["DRAFT"], "payload": {"headers":[
                {"name":"Message-ID","value": format!("<{id}>")},
                {"name":DraftMirror::REVISION_HEADER,"value":format!("{revision}")}]}}
        })
    };
    get("drafts/other")
        .and(query_param("format", "metadata"))
        .respond_with(ok(entry("other", &format!("foreign-{id}"), 1)))
        .expect(3)
        .mount(&server)
        .await;
    get("drafts/owned")
        .and(query_param("format", "metadata"))
        .respond_with(ok(entry("owned", id, 1)))
        .up_to_n_times(1)
        .expect(1)
        .mount(&server)
        .await;
    get("drafts/owned")
        .and(query_param("format", "metadata"))
        .respond_with(ok(entry("owned", id, 2)))
        .expect(2)
        .mount(&server)
        .await;
    let bytes = b"new draft";
    Mock::given(method("PUT"))
        .and(path(format!("{API}/drafts/owned")))
        .and(body_json(
            json!({"message":{"raw": URL_SAFE.encode(bytes)}}),
        ))
        .respond_with(ok(json!({"id":"owned","message":{"id":"immutable-2"}})))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(path(format!("{API}/drafts/owned")))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    gmail.mirror_draft(&draft, Some(bytes)).await.unwrap();
    draft.confirmed = Some((2, "immutable-2".into()));
    gmail.mirror_draft(&draft, Some(bytes)).await.unwrap();
    gmail.mirror_draft(&draft, None).await.unwrap();
}

#[tokio::test]
async fn draft_retry_finds_a_signed_unindexed_create_after_the_ack_was_lost() {
    use hyperbox_core::contract::source::DraftMirror;
    let (server, gmail) = fake_gmail().await;
    let mut draft = DraftMirror::new("01234567-89ab-4cde-8fab-0123456789ab", 1, [7; 32]).unwrap();
    draft.attempted = true;
    let id = draft.message_id();
    let header = DraftMirror::REVISION_HEADER;
    let signed = draft.sign(format!("Message-ID: <{id}>\r\n{header}: 1\r\n\r\nHello").as_bytes());
    let q = format!(
        "rfc822msgid:{id} OR rfc822msgid:{}",
        draft.previous().message_id()
    );
    get("drafts")
        .and(query_param("q", q))
        .respond_with(ok(json!({})))
        .expect(1)
        .mount(&server)
        .await;
    get("drafts")
        .and(query_param_is_missing("q"))
        .respond_with(ok(json!({"drafts":[{"id":"original"}]})))
        .expect(1)
        .mount(&server)
        .await;
    get("drafts/original").and(query_param("format","metadata")).respond_with(ok(json!({"id":"original","message":{"id":"message1","labelIds":["DRAFT"],"payload":{"headers":[{"name":"Message-ID","value":format!("<{id}>")},{"name":header,"value":"1"}]}}}))).expect(1).mount(&server).await;
    get("messages/message1")
        .and(query_param("format", "raw"))
        .respond_with(ok(json!({"id":"message1","raw":URL_SAFE.encode(&signed)})))
        .expect(1)
        .mount(&server)
        .await;
    assert_eq!(
        gmail
            .mirror_draft(&draft, Some(&signed))
            .await
            .unwrap()
            .as_deref(),
        Some("message1")
    );
}

/// A draft resource saved before the rename (2026-11-28) is saved again in place with the new
/// names: it keeps its id, nothing is deleted, and a save whose answer was lost makes no
/// second draft.
#[tokio::test]
async fn draft_of_the_old_name_is_saved_again_in_its_resource() {
    use hyperbox_core::contract::source::DraftMirror;
    let (server, gmail) = fake_gmail().await;
    let mut draft = DraftMirror::new("01234567-89ab-4cde-8fab-0123456789ab", 1, [3; 32]).unwrap();
    draft.attempted = true;
    let old = draft.previous();
    let signed = |d: &DraftMirror| {
        let raw = format!(
            "Message-ID: <{}>\r\n{}: 1\r\n\r\nHello",
            d.message_id(),
            d.revision_header()
        );
        d.sign(raw.as_bytes())
    };
    let entry = |d: &DraftMirror, message: &str| {
        json!({"id": "saved", "message": {"id": message, "labelIds": ["DRAFT"], "payload": {"headers": [
            {"name": "Message-ID", "value": format!("<{}>", d.message_id())},
            {"name": d.revision_header(), "value": "1"}]}}})
    };
    let q = format!(
        "rfc822msgid:{} OR rfc822msgid:{}",
        draft.message_id(),
        old.message_id()
    );
    get("drafts")
        .and(query_param("q", q))
        .respond_with(ok(json!({"drafts": [{"id": "saved"}]})))
        .expect(2)
        .mount(&server)
        .await;
    // The first look sees the copy of the old name; the second the saved one.
    get("drafts/saved")
        .and(query_param("format", "metadata"))
        .respond_with(ok(entry(&old, "old-1")))
        .up_to_n_times(1)
        .expect(1)
        .mount(&server)
        .await;
    get("drafts/saved")
        .and(query_param("format", "metadata"))
        .respond_with(ok(entry(&draft, "new-1")))
        .expect(1)
        .mount(&server)
        .await;
    for (d, message) in [(&old, "old-1"), (&draft, "new-1")] {
        get(&format!("messages/{message}"))
            .and(query_param("format", "raw"))
            .respond_with(ok(
                json!({"id": message, "raw": URL_SAFE.encode(signed(d))}),
            ))
            .expect(1)
            .mount(&server)
            .await;
    }
    let bytes = signed(&draft);
    // The save reaches Gmail, and its answer is lost.
    Mock::given(method("PUT"))
        .and(path(format!("{API}/drafts/saved")))
        .and(body_json(
            json!({"message": {"raw": URL_SAFE.encode(&bytes)}}),
        ))
        .respond_with(ResponseTemplate::new(503))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(500))
        .expect(0)
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .respond_with(ResponseTemplate::new(204))
        .expect(0)
        .mount(&server)
        .await;
    assert!(gmail.mirror_draft(&draft, Some(&bytes)).await.is_err());
    let saved = gmail.mirror_draft(&draft, Some(&bytes)).await.unwrap();
    assert_eq!(saved.as_deref(), Some("new-1"));
}
