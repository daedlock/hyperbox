//! First sync (`messages.list` pages, newest first, without bodies), later syncs
//! (`history.list`), and the pages of older mail (contract v8).

use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

use futures_util::stream::{self, StreamExt, TryStreamExt};
use hyperbox_core::contract::query::Query;
use hyperbox_core::contract::source::{Change, Changes, SearchPage, SyncCursor};
use hyperbox_core::contract::{Error, Result};
use hyperbox_net::Lane;

use crate::cursor::{Cursor, FolderQueue, LabelPage};
use crate::http::Api;
use crate::summary::{HEADERS, summary};
use crate::wire::{HistoryList, LabelList, Message, MessageList, Profile};
use crate::{decode, labels};

/// `messages.get` calls in flight at once. Gmail allows about 50 per second per user.
const CONCURRENT_GETS: usize = 8;
/// The largest `maxResults` that `messages.list` and `history.list` take.
const MAX_PAGE: usize = 500;
/// Messages on the first page of a first sync. A Message without its body costs 20 quota units
/// and the limiter spends 80 a second, so the first rows show after about 4 s.
const FIRST_PAGE: usize = 20;
/// Messages per later page: 50 × 20 + 5 units, a page saved about every 12.5 s.
const FULL_PAGE: usize = 50;
const DAY: i64 = 24 * 60 * 60;

/// Finish a legacy unbounded checkpoint using its exact original query.
pub async fn resume_full(
    api: &Api,
    history_id: String,
    page: String,
    limit: usize,
) -> Result<Changes> {
    let list = list(
        api,
        Lane::Sync,
        None,
        None,
        Some(&page),
        limit.min(FULL_PAGE),
    )
    .await?;
    let changes = summaries(
        api,
        Lane::Sync,
        list.messages.into_iter().map(|m| m.id).collect(),
    )
    .await?;
    let (cursor, more) = match list.next_page_token {
        Some(page) => (Cursor::Full { history_id, page }, true),
        None => (
            Cursor::History {
                days: None,
                history_id,
                page: None,
            },
            false,
        ),
    };
    Ok(Changes {
        changes,
        cursor: cursor.to_sync(),
        more,
    })
}

/// Preserve a history anchor from a legacy installation while adding the missing window.
pub async fn start(
    api: &Api,
    days: Option<u32>,
    anchor: Option<String>,
    limit: usize,
) -> Result<Changes> {
    let label_first = anchor.is_none();
    let history = match anchor {
        Some(history) => history,
        None => history_start(api).await?,
    };
    discover(
        api,
        days,
        days.map(window_edge),
        history,
        None,
        label_first,
        limit,
    )
    .await
}

pub async fn discover(
    api: &Api,
    days: Option<u32>,
    after: Option<i64>,
    history_id: String,
    all_token: Option<String>,
    label_turn: bool,
    limit: usize,
) -> Result<Changes> {
    let list: LabelList = api.get(&["labels"], &[]).await?;
    let mut labels: Vec<_> = list
        .labels
        .iter()
        .filter_map(labels::folder)
        .map(|f| f.remote_id)
        .collect();
    // The newest Inbox page appears immediately. Rotate every discovered label afterwards.
    labels.sort_by_key(|id| match id.as_str() {
        labels::INBOX => 0,
        "SENT" => 1,
        labels::DRAFT => 2,
        _ => 3,
    });
    let queue = FolderQueue {
        history_id,
        days,
        after,
        label_turn,
        all_token,
        recent: Default::default(),
        labels: labels
            .into_iter()
            .map(|id| LabelPage { id, token: None })
            .collect(),
    };
    next(api, queue, limit).await
}

fn window_edge(days: u32) -> i64 {
    (now() - i64::from(days) * DAY).max(0)
}

/// One fair, resumable background turn. Alternate label pages with the complete mailbox
/// so busy/overlapping labels can never block archive coverage. Once the complete scan
/// is done, remaining label pages are already covered. Gmail metadata carries *all* labels.
pub async fn next(api: &Api, mut queue: FolderQueue, limit: usize) -> Result<Changes> {
    let q = queue.after.map(|edge| format!("after:{edge}"));
    let folder = if queue.label_turn {
        queue.labels.pop_front()
    } else {
        None
    };
    let (id, token) = match &folder {
        Some(f) => (Some(f.id.as_str()), f.token.as_deref()),
        None => (None, queue.all_token.as_deref()),
    };
    let size = if token.is_none() {
        FIRST_PAGE
    } else {
        FULL_PAGE
    };
    let page = match list(api, Lane::Sync, q.as_deref(), id, token, limit.min(size)).await {
        Ok(page) => page,
        // A label was removed, or its accelerator token lapsed. The complete stream
        // covers those messages using current memberships. Failure of that stream propagates.
        Err(Error::NotFound(_) | Error::Rejected(_) | Error::CursorExpired(_))
            if folder.is_some() =>
        {
            MessageList::default()
        }
        Err(e) => return Err(e),
    };
    let done = folder.is_none() && page.next_page_token.is_none();
    queue.label_turn = folder.is_none();
    if let Some(mut f) = folder {
        if page.next_page_token.is_some() {
            f.token = page.next_page_token;
            queue.labels.push_back(f);
        }
    } else {
        queue.all_token = page.next_page_token;
    }

    // Bound the checkpoint independently of mailbox size. Near-overlapping pages are
    // fetched once, even after restarting; the store upserts distant duplicates by Gmail ID.
    let mut seen: HashSet<_> = queue.recent.iter().cloned().collect();
    let ids: Vec<_> = page
        .messages
        .into_iter()
        .map(|m| m.id)
        .filter(|id| seen.insert(id.clone()))
        .collect();
    let changes = summaries(api, Lane::Sync, ids).await?;
    for change in &changes {
        if let Change::Summary(m) = change {
            queue.recent.push_back(m.remote_id.clone());
        }
    }
    while queue.recent.len() > FULL_PAGE * 4 {
        queue.recent.pop_front();
    }
    let cursor = if done {
        Cursor::History {
            days: queue.days,
            history_id: queue.history_id,
            page: None,
        }
    } else {
        Cursor::Folders(queue)
    };
    Ok(Changes {
        changes,
        cursor: cursor.to_sync(),
        more: !done,
    })
}

/// Where history starts after a first sync: read before its first page, so no change made
/// during the first sync is lost.
async fn history_start(api: &Api) -> Result<String> {
    Ok(api.get::<Profile>(&["profile"], &[]).await?.history_id)
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// One page of history after `history_id`.
pub async fn history(
    api: &Api,
    days: Option<u32>,
    history_id: String,
    page: Option<String>,
    limit: usize,
) -> Result<Changes> {
    let max = page_size(limit);
    let mut query = vec![
        ("startHistoryId", history_id.as_str()),
        ("maxResults", max.as_str()),
    ];
    if let Some(page) = &page {
        query.push(("pageToken", page.as_str()));
    }
    let list: HistoryList = api.get(&["history"], &query).await.map_err(|e| match e {
        Error::NotFound(_) => Error::CursorExpired(format!(
            "Gmail has no history from {history_id} any more: start a full sync"
        )),
        e => e,
    })?;

    let changes = resolve(api, pending(&list)).await?;
    let (cursor, more) = match list.next_page_token {
        Some(page) => (
            Cursor::History {
                days,
                history_id,
                page: Some(page),
            },
            true,
        ),
        None => (
            Cursor::History {
                days,
                history_id: list.history_id.unwrap_or(history_id),
                page: None,
            },
            false,
        ),
    };
    Ok(Changes {
        changes,
        cursor: cursor.to_sync(),
        more,
    })
}

/// One page of the mail older than the window (contract v8): `before:<seconds>`, newest first,
/// without bodies. `from` is the `before` time and page token of an `older` cursor; `None`
/// starts at the window's edge now.
pub async fn older(
    api: &Api,
    window: u32,
    from: Option<(String, Option<String>)>,
    limit: usize,
) -> Result<Changes> {
    let (before, page) = from.unwrap_or_else(|| (window_edge(window).to_string(), None));
    let q = format!("before:{before}");
    let list = list(
        api,
        Lane::Sync,
        Some(&q),
        None,
        page.as_deref(),
        limit.min(FULL_PAGE),
    )
    .await?;
    let changes = summaries(
        api,
        Lane::Sync,
        list.messages.into_iter().map(|m| m.id).collect(),
    )
    .await?;
    let more = list.next_page_token.is_some();
    let cursor = Cursor::Older {
        before,
        page: list.next_page_token,
    };
    Ok(Changes {
        changes,
        cursor: cursor.to_sync(),
        more,
    })
}

/// About how many Messages a full sync brings: Google's estimate for the window (5 units), or
/// the mailbox total from the profile (1 unit).
pub async fn total(api: &Api, window: Option<u32>) -> Result<Option<u64>> {
    match window {
        Some(days) => {
            let q = format!("after:{}", window_edge(days));
            Ok(list(api, Lane::Sync, Some(&q), None, None, 1)
                .await?
                .result_size_estimate)
        }
        None => Ok(api.get::<Profile>(&["profile"], &[]).await?.messages_total),
    }
}

/// The whole message, using the reader's quota lane only for an explicit request.
pub async fn body(api: &Api, remote_id: &str, lane: Lane) -> Result<Vec<u8>> {
    let message: Message = api
        .get_in(lane, &["messages", remote_id], &[("format", "raw")])
        .await?;
    raw_bytes(remote_id, message)
}

/// The whole message for a download ahead of need: `None`, with nothing sent, while the sync
/// lane has no units for it (HB-150). A body that waited for units would hold its claim, and a
/// person who opens it would wait behind a long first sync.
pub async fn try_body(api: &Api, remote_id: &str) -> Result<Option<Vec<u8>>> {
    let message: Option<Message> = api
        .try_get_in(Lane::Sync, &["messages", remote_id], &[("format", "raw")])
        .await?;
    message.map(|m| raw_bytes(remote_id, m)).transpose()
}

fn raw_bytes(remote_id: &str, message: Message) -> Result<Vec<u8>> {
    let raw = message
        .raw
        .ok_or_else(|| Error::Parse(format!("Gmail sent message {remote_id} without its bytes")))?;
    decode(&raw).map_err(|e| Error::Parse(format!("message {remote_id}: {e}")))
}

/// The selected label gets its own foreground quota priority, query and continuation.
pub async fn folder_page(
    api: &Api,
    folder: &str,
    from: Option<&SyncCursor>,
    limit: usize,
) -> Result<Changes> {
    let page = match from {
        Some(cursor) => {
            let (owner, token): (String, String) = serde_json::from_str(&cursor.0)
                .map_err(|_| Error::CursorExpired("invalid Gmail folder cursor".into()))?;
            if owner != folder || token.is_empty() {
                return Err(Error::CursorExpired(
                    "invalid Gmail folder continuation".into(),
                ));
            }
            Some(token)
        }
        None => None,
    };
    let size = limit.min(if page.is_some() {
        FULL_PAGE
    } else {
        FIRST_PAGE
    });
    let (q, label) = match folder {
        crate::ARCHIVE_VIEW => (
            Some("-in:inbox -in:sent -in:draft -in:trash -in:spam"),
            None,
        ),
        labels::STARRED => (Some("-in:trash -in:spam"), Some(folder)),
        _ => (None, Some(folder)),
    };
    let messages = list(api, Lane::Now, q, label, page.as_deref(), size).await?;
    let changes = summaries(
        api,
        Lane::Now,
        messages.messages.into_iter().map(|m| m.id).collect(),
    )
    .await?;
    let more = messages.next_page_token.is_some();
    let cursor = match messages.next_page_token {
        Some(token) => {
            serde_json::to_string(&(folder, token)).map_err(|e| Error::Parse(e.to_string()))?
        }
        None => String::new(),
    };
    Ok(Changes {
        changes,
        cursor: SyncCursor(cursor),
        more,
    })
}

/// A user search reads message headers through the same foreground lane as opening a folder.
pub async fn search(
    api: &Api,
    query: &Query,
    limit: usize,
    stored: &dyn hyperbox_core::contract::source::StoredMessages,
) -> Result<SearchPage> {
    let q = hyperbox_core::gmail_search::gmail_query(query)?;
    if limit == 0 || q.is_empty() {
        return Ok(SearchPage::default());
    }
    let limit = limit.min(MAX_PAGE);
    let page = list(api, Lane::Now, Some(&q), None, None, limit).await?;
    let mut seen = HashSet::new();
    let more = page.next_page_token.is_some();
    let mut remote_ids: Vec<_> = page
        .messages
        .into_iter()
        .map(|m| m.id)
        .filter(|id| seen.insert(id.clone()))
        .take(limit)
        .collect();
    let known = stored.existing(&remote_ids).await?;
    let missing = remote_ids
        .iter()
        .filter(|id| !known.contains(*id))
        .cloned()
        .collect();
    let messages: Vec<_> = metadata(api, Lane::Now, missing)
        .await?
        .into_iter()
        .flatten()
        .map(summary)
        .collect();
    // A message may have disappeared between list and get.
    let fetched: HashSet<_> = messages.iter().map(|m| m.remote_id.as_str()).collect();
    remote_ids.retain(|id| known.contains(id) || fetched.contains(id.as_str()));
    Ok(SearchPage {
        remote_ids,
        messages,
        more,
        identity_state: None,
    })
}

/// One newest-first page. Gmail omits spam and trash by default, including on a label query.
async fn list(
    api: &Api,
    lane: Lane,
    q: Option<&str>,
    label: Option<&str>,
    page: Option<&str>,
    limit: usize,
) -> Result<MessageList> {
    let max = page_size(limit);
    let mut query = vec![("maxResults", max.as_str()), ("includeSpamTrash", "true")];
    query.extend(q.map(|q| ("q", q)));
    query.extend(label.map(|label| ("labelIds", label)));
    query.extend(page.map(|page| ("pageToken", page)));
    api.get_in(lane, &["messages"], &query).await
}

async fn metadata(api: &Api, lane: Lane, ids: Vec<String>) -> Result<Vec<Option<Message>>> {
    let mut query = vec![("format", "metadata")];
    query.extend(HEADERS.iter().map(|&h| ("metadataHeaders", h)));
    let query = &query;
    get_all(ids, |id| async move {
        gone_is_none(api.get_in(lane, &["messages", &id], query).await)
    })
    .await
}

async fn summaries(api: &Api, lane: Lane, ids: Vec<String>) -> Result<Vec<Change>> {
    Ok(metadata(api, lane, ids)
        .await?
        .into_iter()
        .flatten()
        .map(|m| Change::Summary(summary(m)))
        .collect())
}

fn page_size(limit: usize) -> String {
    limit.clamp(1, MAX_PAGE).to_string()
}

/// What one page of history means for each Message, after all its records.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Pending {
    /// New: fetch its headers and labels.
    New,
    /// Its labels now.
    Labels(Vec<String>),
    /// Its labels changed, but the record did not give them: fetch them.
    Refresh,
    Deleted,
}

/// Folds the records in order into one [`Pending`] per Message, in the order Messages first
/// appear. A Message added and then deleted in the same page is only `Deleted`.
fn pending(list: &HistoryList) -> Vec<(String, Pending)> {
    let mut fold = Fold::default();
    for record in &list.history {
        for added in &record.messages_added {
            fold.update(&added.message.id, |now| match now {
                Some(Pending::Deleted) => Pending::Deleted,
                _ => Pending::New,
            });
        }
        for changed in record.labels_added.iter().chain(&record.labels_removed) {
            let labels = &changed.message.label_ids;
            fold.update(&changed.message.id, |now| match now {
                Some(p @ (Pending::New | Pending::Deleted)) => p.clone(),
                _ => labels.clone().map_or(Pending::Refresh, Pending::Labels),
            });
        }
        for deleted in &record.messages_deleted {
            fold.update(&deleted.message.id, |_| Pending::Deleted);
        }
    }
    fold.order
}

#[derive(Default)]
struct Fold {
    order: Vec<(String, Pending)>,
    index: HashMap<String, usize>,
}

impl Fold {
    fn update(&mut self, id: &str, next: impl FnOnce(Option<&Pending>) -> Pending) {
        match self.index.get(id) {
            Some(&i) => self.order[i].1 = next(Some(&self.order[i].1)),
            None => {
                self.index.insert(id.to_owned(), self.order.len());
                self.order.push((id.to_owned(), next(None)));
            }
        }
    }
}

/// Fetches what [`pending`] needs and gives the [`Change`]s, in the same order.
async fn resolve(api: &Api, pending: Vec<(String, Pending)>) -> Result<Vec<Change>> {
    let ids_of = |kind: &Pending| {
        pending
            .iter()
            .filter(|(_, p)| p == kind)
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>()
    };
    let new_ids = ids_of(&Pending::New);
    let refresh_ids = ids_of(&Pending::Refresh);
    let new_messages = metadata(api, Lane::Sync, new_ids.clone()).await?;
    let mut new: HashMap<String, Option<Message>> = new_ids.into_iter().zip(new_messages).collect();
    let refreshed_labels = get_labels_all(api, Lane::Sync, refresh_ids.clone()).await?;
    let mut refreshed: HashMap<String, Option<Vec<String>>> =
        refresh_ids.into_iter().zip(refreshed_labels).collect();

    let mut changes = Vec::with_capacity(pending.len());
    for (remote_id, p) in pending {
        // `None` after a fetch: the Message was deleted after the record.
        let labels = match p {
            Pending::New => match new.remove(&remote_id).flatten() {
                Some(message) => {
                    let mut arrived = summary(message);
                    arrived.arrived = true;
                    changes.push(Change::Summary(arrived));
                    continue;
                }
                None => None,
            },
            Pending::Labels(labels) => Some(labels),
            Pending::Refresh => refreshed.remove(&remote_id).flatten(),
            Pending::Deleted => None,
        };
        match labels {
            Some(labels) => {
                changes.push(Change::Flags {
                    remote_id: remote_id.clone(),
                    flags: labels::flags(&labels),
                });
                changes.push(Change::Folders {
                    remote_id,
                    folders: labels::folders(&labels),
                });
            }
            None => changes.push(Change::Deleted { remote_id }),
        }
    }
    Ok(changes)
}

pub async fn recheck_members(api: &Api, ids: &[String]) -> Result<Vec<Change>> {
    let states = get_labels_all(api, Lane::Now, ids.to_vec()).await?;
    let mut changes = Vec::new();
    for (id, labels) in ids.iter().zip(states) {
        match labels {
            Some(labels) => {
                changes.push(Change::Flags {
                    remote_id: id.clone(),
                    flags: labels::flags(&labels),
                });
                changes.push(Change::Folders {
                    remote_id: id.clone(),
                    folders: labels::folders(&labels),
                });
            }
            None => changes.push(Change::Deleted {
                remote_id: id.clone(),
            }),
        }
    }
    Ok(changes)
}

/// `messages.get format=minimal` (labels only) for each id. `None` for a Message that is gone.
async fn get_labels_all(
    api: &Api,
    lane: Lane,
    ids: Vec<String>,
) -> Result<Vec<Option<Vec<String>>>> {
    get_all(ids, |id| async move {
        let message: Option<Message> = gone_is_none(
            api.get_in(lane, &["messages", &id], &[("format", "minimal")])
                .await,
        )?;
        Ok(message.map(|m| m.label_ids.unwrap_or_default()))
    })
    .await
}

async fn get_all<T, F, Fut>(ids: Vec<String>, get: F) -> Result<Vec<T>>
where
    F: Fn(String) -> Fut,
    Fut: Future<Output = Result<T>>,
{
    // `try_collect` stops at the first error, so one 401 does not start every other request.
    stream::iter(ids)
        .map(get)
        .buffered(CONCURRENT_GETS)
        .try_collect()
        .await
}

fn gone_is_none<T>(result: Result<T>) -> Result<Option<T>> {
    match result {
        Ok(v) => Ok(Some(v)),
        Err(Error::NotFound(_)) => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(json: &str) -> HistoryList {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn records_fold_into_one_pending_per_message() {
        let page = list(
            r#"{"historyId":"90","history":[
              {"id":"81","messagesAdded":[{"message":{"id":"a","labelIds":["INBOX"]}}]},
              {"id":"82","labelsRemoved":[{"message":{"id":"a","labelIds":[]}},
                                          {"message":{"id":"b","labelIds":["INBOX"]}}],
                         "labelsAdded":[{"message":{"id":"c"}}]},
              {"id":"83","messagesAdded":[{"message":{"id":"d"}}]},
              {"id":"84","messagesDeleted":[{"message":{"id":"d"}}],
                         "labelsAdded":[{"message":{"id":"b","labelIds":["INBOX","STARRED"]}}]}
            ]}"#,
        );
        assert_eq!(
            pending(&page),
            [
                ("a".into(), Pending::New),
                // In one record, labelsAdded comes before labelsRemoved.
                ("c".into(), Pending::Refresh),
                (
                    "b".into(),
                    Pending::Labels(vec!["INBOX".into(), "STARRED".into()])
                ),
                ("d".into(), Pending::Deleted),
            ]
        );
    }
}
