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
            State {
                tag: CURSOR_TAG.into(),
                event,
                days,
                page: Some(0),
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
    let begin = state
        .days
        .map(|days| Utc::now().timestamp().saturating_sub(i64::from(days) * DAY));
    let (total, messages) = list(&account.api, None, page, size, begin, None).await?;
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
                continue;
            };
            let Ok(meta) = serde_json::from_value::<MessageMetadata>(message) else {
                continue;
            };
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
    let edge = Utc::now().timestamp().saturating_sub(i64::from(days) * DAY);
    let mut state = match from {
        Some(cursor) => {
            let state: Older = serde_json::from_str(&cursor.0).map_err(|_| expired())?;
            if state.tag != OLDER_TAG || state.before != edge {
                return Err(expired());
            }
            state
        }
        None => Older {
            tag: OLDER_TAG.into(),
            page: 0,
            before: edge,
        },
    };
    let size = u32::try_from(limit.clamp(1, MAX_PAGE as usize)).unwrap_or(MAX_PAGE);
    let (total, messages) = list(&account.api, None, state.page, size, None, Some(edge)).await?;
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
            &query(None, 0, 1, begin, None),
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
