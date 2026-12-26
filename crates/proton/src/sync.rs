//! The read sync: the first sync pages the mailbox newest first; then Proton's event stream
//! gives changes. A deleted or moved message keeps its id.
//!
//! The cursor is JSON in [`SyncCursor`]:
//! - `{tag, event, days, page}`: `page` is `Some(n)` while the first sync reads page `n`;
//!   `None` means events since `event`.
//! - `older` and `folder_page` have their own small cursors.

use crate::model::message::{Message, MessageMetadata};
use chrono::Utc;
use hyperbox_core::contract::source::{Change, Changes, SyncCursor};
use hyperbox_core::contract::{Error, Result};
use hyperbox_net::Lane;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::api::Api;
use crate::auth::ProtonAccount;
use crate::error;
use crate::raw;

const CURSOR_TAG: &str = "proton-mail1";
const OLDER_TAG: &str = "proton-older1";
const FOLDER_TAG: &str = "proton-folder1";
/// The largest PageSize Proton takes.
const MAX_PAGE: u32 = 150;
const DAY: i64 = 86_400;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct State {
    tag: String,
    event: String,
    days: Option<u32>,
    page: Option<u32>,
    /// The start of the initial window, fixed for every page of one first sync.
    #[serde(default)]
    begin: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Older {
    tag: String,
    page: u32,
    before: i64,
}

#[derive(Debug, Serialize, Deserialize)]
struct FolderPage {
    tag: String,
    folder: String,
    page: u32,
}

fn expired() -> Error {
    Error::CursorExpired("this Proton mail cursor cannot be used: sync from the start".into())
}

fn cursor<T: Serialize>(value: &T) -> SyncCursor {
    SyncCursor(serde_json::to_string(value).expect("the cursor is plain JSON"))
}

pub(crate) async fn sync(
    account: &ProtonAccount,
    days: Option<u32>,
    since: Option<&SyncCursor>,
    limit: usize,
) -> Result<Changes> {
    let state = match since {
        Some(cursor) => {
            let state: State = serde_json::from_str(&cursor.0).map_err(|_| expired())?;
            if state.tag != CURSOR_TAG || state.days != days {
                return Err(expired());
            }
            state
        }
        None => {
            let latest = account
                .api
                .get_json("/core/v4/events/latest", &[], Lane::Sync)
                .await?;
            let event = latest
                .get("EventID")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
                .ok_or_else(error::unreadable)?
                .to_owned();
            let begin =
                days.map(|days| Utc::now().timestamp().saturating_sub(i64::from(days) * DAY));
            State {
                tag: CURSOR_TAG.into(),
                event,
                days,
                page: Some(0),
                begin,
            }
        }
    };
    match state.page {
        Some(page) => initial_page(account, state, page, limit).await,
        None => events(account, state).await,
    }
}

async fn initial_page(
    account: &ProtonAccount,
    mut state: State,
    page: u32,
    limit: usize,
) -> Result<Changes> {
    let size = u32::try_from(limit.clamp(1, MAX_PAGE as usize)).unwrap_or(MAX_PAGE);
    let begin = state.days.map(|days| {
        state
            .begin
            .unwrap_or_else(|| Utc::now().timestamp().saturating_sub(i64::from(days) * DAY))
    });
    let (total, messages) = list(
        &account.api,
        Some(crate::labels::ids::ALL_MAIL),
        page,
        size,
        begin,
        None,
    )
    .await?;
    let changes = messages
        .into_iter()
        .map(|meta| Change::Summary(raw::summary(&meta, false)))
        .collect::<Vec<_>>();
    let read = changes.len() as u32;
    let has_more = if total > 0 {
        (page + 1).saturating_mul(size) < total
    } else {
        read >= size
    };
    state.page = has_more.then_some(page + 1);
    Ok(Changes {
        changes,
        cursor: cursor(&state),
        // One more call processes changes since `event` after the last page.
        more: true,
    })
}

async fn events(account: &ProtonAccount, mut state: State) -> Result<Changes> {
    let value = account
        .api
        .get_json(&format!("/core/v4/events/{}", state.event), &[], Lane::Sync)
        .await?;
    if flag(&value, "Refresh") {
        return Err(expired());
    }
    if let Some(event) = value
        .get("EventID")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
    {
        state.event = event.to_owned();
    }
    let more = flag(&value, "More");
    let mut changes = Vec::new();
    let mut deleted = Vec::new();
    if let Some(events) = value.get("Messages").and_then(Value::as_array) {
        for event in events {
            let Some(id) = event.get("ID").and_then(Value::as_str) else {
                continue;
            };
            let action = event
                .get("Action")
                .and_then(Value::as_u64)
                .unwrap_or(u64::MAX);
            if action == 0 {
                deleted.push(id.to_owned());
                continue;
            }
            let Some(message) = event.get("Message").cloned() else {
                return Err(error::unreadable());
            };
            let meta: MessageMetadata =
                serde_json::from_value(message).map_err(|_| error::unreadable())?;
            match action {
                1 => {
                    let arrived = meta
                        .label_ids
                        .iter()
                        .any(|l| l == crate::labels::ids::INBOX);
                    changes.push(Change::Summary(raw::summary(&meta, arrived)));
                }
                2 | 3 => {
                    changes.push(Change::Flags {
                        remote_id: meta.id.clone(),
                        flags: crate::labels::flags(&meta),
                    });
                    changes.push(Change::Folders {
                        remote_id: meta.id.clone(),
                        folders: crate::labels::folders(&meta.label_ids),
                    });
                }
                _ => {}
            }
        }
    }
    for id in deleted {
        changes.push(Change::Deleted { remote_id: id });
    }
    Ok(Changes {
        changes,
        cursor: cursor(&state),
        more,
    })
}

pub(crate) async fn folder_page(
    account: &ProtonAccount,
    folder: &str,
    from: Option<&SyncCursor>,
    limit: usize,
) -> Result<Changes> {
    let mut state = match from {
        Some(cursor) => {
            let state: FolderPage = serde_json::from_str(&cursor.0).map_err(|_| expired())?;
            if state.tag != FOLDER_TAG || state.folder != folder {
                return Err(expired());
            }
            state
        }
        None => FolderPage {
            tag: FOLDER_TAG.into(),
            folder: folder.to_owned(),
            page: 0,
        },
    };
    let size = u32::try_from(limit.clamp(1, MAX_PAGE as usize)).unwrap_or(MAX_PAGE);
    let (total, messages) = list(&account.api, Some(folder), state.page, size, None, None).await?;
    let changes = messages
        .into_iter()
        .map(|meta| Change::Summary(raw::summary(&meta, false)))
        .collect::<Vec<_>>();
    let read = changes.len() as u32;
    let more = if total > 0 {
        (state.page + 1).saturating_mul(size) < total
    } else {
        read >= size
    };
    if more {
        state.page = state.page.saturating_add(1);
    }
    Ok(Changes {
        changes,
        cursor: cursor(&state),
        more,
    })
}

pub(crate) async fn older(
    account: &ProtonAccount,
    days: Option<u32>,
    from: Option<&SyncCursor>,
    limit: usize,
) -> Result<Changes> {
    let Some(days) = days else {
        return Ok(Changes {
            changes: Vec::new(),
            cursor: from.cloned().unwrap_or(SyncCursor(String::new())),
            more: false,
        });
    };
    let mut state = match from {
        Some(cursor) => {
            let state: Older = serde_json::from_str(&cursor.0).map_err(|_| expired())?;
            if state.tag != OLDER_TAG {
                return Err(expired());
            }
            state
        }
        None => Older {
            tag: OLDER_TAG.into(),
            page: 0,
            before: Utc::now().timestamp().saturating_sub(i64::from(days) * DAY),
        },
    };
    let edge = state.before;
    let size = u32::try_from(limit.clamp(1, MAX_PAGE as usize)).unwrap_or(MAX_PAGE);
    let (total, messages) = list(
        &account.api,
        Some(crate::labels::ids::ALL_MAIL),
        state.page,
        size,
        None,
        Some(edge),
    )
    .await?;
    let changes = messages
        .into_iter()
        .map(|meta| Change::Summary(raw::summary(&meta, false)))
        .collect::<Vec<_>>();
    let read = changes.len() as u32;
    let more = if total > 0 {
        (state.page + 1).saturating_mul(size) < total
    } else {
        read >= size
    };
    if more {
        state.page = state.page.saturating_add(1);
    }
    Ok(Changes {
        changes,
        cursor: cursor(&state),
        more,
    })
}

pub(crate) async fn total(account: &ProtonAccount, days: Option<u32>) -> Result<Option<u64>> {
    let begin = days.map(|days| Utc::now().timestamp().saturating_sub(i64::from(days) * DAY));
    let value = account
        .api
        .get_json(
            "/mail/v4/messages",
            &query(Some(crate::labels::ids::ALL_MAIL), 0, 1, begin, None),
            Lane::Sync,
        )
        .await?;
    Ok(value.get("Total").and_then(Value::as_u64))
}

pub(crate) async fn recheck(account: &ProtonAccount, ids: &[String]) -> Result<Vec<Change>> {
    let mut changes = Vec::new();
    for id in ids {
        match account
            .api
            .get_json(&format!("/mail/v4/messages/{id}"), &[], Lane::Sync)
            .await
        {
            Ok(value) => {
                let Some(message) = value.get("Message").cloned() else {
                    continue;
                };
                let Ok(msg) = serde_json::from_value::<Message>(message) else {
                    continue;
                };
                changes.push(Change::Flags {
                    remote_id: id.clone(),
                    flags: crate::labels::flags(&msg.meta),
                });
                changes.push(Change::Folders {
                    remote_id: id.clone(),
                    folders: crate::labels::folders(&msg.meta.label_ids),
                });
            }
            Err(Error::NotFound(_)) => changes.push(Change::Deleted {
                remote_id: id.clone(),
            }),
            Err(e) => return Err(e),
        }
    }
    Ok(changes)
}

async fn list(
    api: &Api,
    label: Option<&str>,
    page: u32,
    size: u32,
    begin: Option<i64>,
    end: Option<i64>,
) -> Result<(u32, Vec<MessageMetadata>)> {
    let value = api
        .get_json(
            "/mail/v4/messages",
            &query(label, page, size, begin, end),
            Lane::Sync,
        )
        .await?;
    let total = value.get("Total").and_then(Value::as_u64).unwrap_or(0) as u32;
    let messages: Vec<MessageMetadata> = serde_json::from_value(
        value
            .get("Messages")
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new())),
    )
    .map_err(|_| error::unreadable())?;
    Ok((total, messages))
}

fn query(
    label: Option<&str>,
    page: u32,
    size: u32,
    begin: Option<i64>,
    end: Option<i64>,
) -> Vec<(&'static str, String)> {
    let mut q = vec![
        ("Sort", "Time".to_owned()),
        ("Desc", "1".to_owned()),
        ("Page", page.to_string()),
        ("PageSize", size.to_string()),
    ];
    if let Some(label) = label {
        q.push(("LabelID", label.to_owned()));
    }
    if let Some(begin) = begin {
        q.push(("Begin", begin.to_string()));
    }
    if let Some(end) = end {
        q.push(("End", end.to_string()));
    }
    q
}

fn flag(value: &Value, key: &str) -> bool {
    match value.get(key) {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0) != 0,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{Api, DEFAULT_BASE_URL};
    use crate::auth::ProtonSecret;
    use crate::crypto::keys::KeyStore;
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn meta(id: &str) -> Value {
        serde_json::json!({
            "ID": id,
            "ConversationID": format!("conv-{id}"),
            "Subject": "Hello",
            "Unread": 1,
            "Sender": { "Name": "Ada", "Address": "ada@example.com" },
            "ToList": [{ "Name": "Me", "Address": "me@example.com" }],
            "Time": 1_700_000_000,
            "Size": 42,
            "AddressID": "addr-1",
            "LabelIDs": ["0", "5"],
            "ExternalID": format!("<{id}@example.com>"),
            "Flags": 0
        })
    }

    async fn account(server: &MockServer) -> ProtonAccount {
        let secret = ProtonSecret::new(
            DEFAULT_BASE_URL,
            "uid".into(),
            "access".into(),
            "refresh".into(),
            String::new(),
        );
        let api = Api::new(
            secret,
            None,
            Some(reqwest::Url::parse(&server.uri()).unwrap()),
        )
        .unwrap();
        ProtonAccount {
            api,
            keys: KeyStore { addresses: vec![] },
            email: "me@example.com".into(),
            addresses: vec!["me@example.com".into()],
        }
    }

    #[tokio::test]
    async fn first_sync_pages_then_follows_events() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/core/v4/events/latest"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "Code": 1000, "EventID": "evt1"
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/mail/v4/messages"))
            .and(query_param("LabelID", "5"))
            .and(query_param("Page", "0"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "Code": 1000,
                "Total": 1,
                "Messages": [meta("m1")]
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/core/v4/events/evt1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "Code": 1000,
                "EventID": "evt2",
                "More": 0,
                "Refresh": 0,
                "Messages": [
                    { "ID": "m1", "Action": 3, "Message": {
                        "ID": "m1", "ConversationID": "conv-m1", "Subject": "Hello",
                        "Unread": 0, "Sender": { "Name": "Ada", "Address": "ada@example.com" },
                        "Time": 1_700_000_000, "Size": 42, "AddressID": "addr-1",
                        "LabelIDs": ["5", "6"], "Flags": 0
                    } },
                    { "ID": "m2", "Action": 0 }
                ]
            })))
            .mount(&server)
            .await;

        let account = account(&server).await;
        let first = sync(&account, None, None, 50).await.unwrap();
        assert_eq!(first.changes.len(), 1);
        assert!(first.more);
        match &first.changes[0] {
            Change::Summary(summary) => {
                assert_eq!(summary.remote_id, "m1");
                assert_eq!(summary.folders, ["0", "5"]);
                assert_eq!(summary.provider_thread.as_deref(), Some("conv-m1"));
                assert!(!summary.flags.seen);
            }
            other => panic!("expected summary, got {other:?}"),
        }
        let next = sync(&account, None, Some(&first.cursor), 50).await.unwrap();
        assert!(!next.more);
        assert!(
            next.changes
                .iter()
                .any(|c| matches!(c, Change::Deleted { remote_id } if remote_id == "m2"))
        );
        assert!(next.changes.iter().any(|c| matches!(
            c,
            Change::Folders { remote_id, folders }
                if remote_id == "m1" && folders.iter().map(String::as_str).eq(["5", "6"])
        )));
    }

    #[tokio::test]
    async fn folder_page_returns_a_summary_page() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/mail/v4/messages"))
            .and(query_param("LabelID", "0"))
            .and(query_param("Page", "0"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "Code": 1000,
                "Total": 1,
                "Messages": [meta("m1")]
            })))
            .mount(&server)
            .await;
        let account = account(&server).await;
        let page = folder_page(&account, "0", None, 50).await.unwrap();
        assert_eq!(page.changes.len(), 1);
        assert!(!page.more);
    }

    #[tokio::test]
    async fn an_api_error_code_becomes_a_rejected_error() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/core/v4/events/latest"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "Code": 8000, "Error": "bad"
            })))
            .mount(&server)
            .await;
        let account = account(&server).await;
        let err = sync(&account, None, None, 50).await.unwrap_err();
        assert!(matches!(err, Error::Rejected(_)), "{err:?}");
    }

    #[tokio::test]
    async fn older_mail_keeps_the_first_page_cutoff() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/mail/v4/messages"))
            .and(query_param("LabelID", "5"))
            .and(query_param("Page", "1"))
            .and(query_param("End", "1600000000"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "Code": 1000,
                "Total": 3,
                "Messages": [meta("older1")]
            })))
            .mount(&server)
            .await;
        let account = account(&server).await;
        let cursor = SyncCursor(
            serde_json::json!({
                "tag": OLDER_TAG, "page": 1, "before": 1_600_000_000i64
            })
            .to_string(),
        );
        let page = older(&account, Some(7), Some(&cursor), 1).await.unwrap();
        assert_eq!(page.changes.len(), 1);
        let next: Value = serde_json::from_str(&page.cursor.0).unwrap();
        assert_eq!(next["before"], 1_600_000_000i64);
    }

    #[tokio::test]
    async fn initial_sync_keeps_the_first_page_begin() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/mail/v4/messages"))
            .and(query_param("LabelID", "5"))
            .and(query_param("Page", "1"))
            .and(query_param("Begin", "1600000000"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "Code": 1000,
                "Total": 1,
                "Messages": [meta("m1")]
            })))
            .mount(&server)
            .await;
        let account = account(&server).await;
        let cursor = SyncCursor(
            serde_json::json!({
                "tag": CURSOR_TAG, "event": "evt1", "days": 7, "page": 1,
                "begin": 1_600_000_000i64
            })
            .to_string(),
        );
        let page = sync(&account, Some(7), Some(&cursor), 50).await.unwrap();
        assert_eq!(page.changes.len(), 1);
    }

    #[tokio::test]
    async fn an_unreadable_event_does_not_return_a_new_cursor() {
        for event in [
            serde_json::json!({"ID": "m1", "Action": 1, "Message": "not an object"}),
            serde_json::json!({"ID": "m1", "Action": 1}),
        ] {
            let server = MockServer::start().await;
            Mock::given(method("GET"))
                .and(path("/core/v4/events/evt1"))
                .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "Code": 1000,
                    "EventID": "evt2",
                    "More": 0,
                    "Refresh": 0,
                    "Messages": [event]
                })))
                .mount(&server)
                .await;
            let account = account(&server).await;
            let cursor = SyncCursor(
                serde_json::json!({
                    "tag": CURSOR_TAG, "event": "evt1", "days": null, "page": null
                })
                .to_string(),
            );
            let err = sync(&account, None, Some(&cursor), 50).await.unwrap_err();
            assert!(matches!(err, Error::Server { .. }), "{err:?}");
        }
    }
}
