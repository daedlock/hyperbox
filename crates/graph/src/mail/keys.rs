//! Every message of the mailbox by its id, Message-ID and folder: the list the move of an IMAP
//! account to Graph pairs the stored messages with (HB-263). It asks for `id`,
//! `internetMessageId` and `parentFolderId` only, about 200 bytes a message where the sync's
//! headers are about 2 KB, so the move does not download the headers twice.
//!
//! The folders come from the folder list (`folders.rs`), one after the other. A page's link is
//! this module's own JSON: the folder ids, the folder at hand and Graph's next link in it. A
//! link this module did not make starts the list again, and a Graph link off the folder's
//! message list starts that folder again: a key given twice changes nothing for the caller. A folder deleted during the
//! list (404 `ErrorItemNotFound`) is passed over.

use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::GraphMail;
use crate::api::{self, Request};
use crate::error::{self, Asked, Result};

/// Messages per page: Graph's message list gives at most 1000.
const PAGE: &str = "1000";
const FIELDS: &str = "id,internetMessageId,parentFolderId";
const LINK_TAG: &str = "graph-keys1";

/// A message as the list gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageKey {
    pub remote_id: String,
    /// The Message-ID header without angle brackets; `None` when Graph has none that is one
    /// token.
    pub message_id: Option<String>,
    /// The id of its folder.
    pub folder: String,
}

/// One page; `next` is `None` after the last page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyPage {
    pub keys: Vec<MessageKey>,
    pub next: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Position {
    tag: String,
    folders: Vec<String>,
    at: usize,
    next: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    id: String,
    #[serde(default)]
    internet_message_id: Option<String>,
    #[serde(default)]
    parent_folder_id: Option<String>,
}

impl GraphMail {
    /// The page at `from` (`None`: the first page).
    pub async fn message_keys(&self, from: Option<&str>) -> Result<KeyPage> {
        self.key_page(from).await
    }

    async fn key_page(&self, from: Option<&str>) -> Result<KeyPage> {
        let mut at = match from.and_then(|link| serde_json::from_str::<Position>(link).ok()) {
            Some(at) if at.tag == LINK_TAG => at,
            _ => Position {
                tag: LINK_TAG.into(),
                folders: self
                    .list_folders()
                    .await?
                    .into_iter()
                    .map(|f| f.remote_id)
                    .collect(),
                at: 0,
                next: None,
            },
        };
        let mut keys = Vec::new();
        while let Some(folder) = at.folders.get(at.at).cloned() {
            let first = self.first_keys_link(&folder);
            let url = at
                .next
                .as_deref()
                .and_then(api::graph_link)
                .filter(|url| url.path().eq_ignore_ascii_case(first.path()))
                .unwrap_or(first);
            let answer = self.api().send(&Request::get(url, Asked::Read)).await?;
            if error::is_item_not_found(answer.status, &answer.body) {
                at.at += 1;
                at.next = None;
                continue;
            }
            if !answer.is_success() {
                return Err(self.api().failure(&answer, Asked::Read).await);
            }
            let body: Value =
                serde_json::from_slice(&answer.body).map_err(|_| error::unreadable())?;
            for item in body
                .get("value")
                .and_then(Value::as_array)
                .ok_or_else(error::unreadable)?
            {
                let item = Item::deserialize(item).map_err(|_| error::unreadable())?;
                keys.push(MessageKey {
                    message_id: item
                        .internet_message_id
                        .as_deref()
                        .map(super::message::message_id)
                        .and_then(|id| {
                            let inner = id.strip_prefix('<')?.strip_suffix('>')?;
                            Some(inner.to_owned())
                        }),
                    folder: item.parent_folder_id.unwrap_or_else(|| folder.clone()),
                    remote_id: item.id,
                });
            }
            match body.get("@odata.nextLink") {
                Some(link) => {
                    at.next = Some(link.as_str().ok_or_else(error::unreadable)?.to_owned());
                }
                None => {
                    at.at += 1;
                    at.next = None;
                }
            }
            break;
        }
        let next = (at.at < at.folders.len())
            .then(|| serde_json::to_string(&at).expect("the position is plain JSON"));
        Ok(KeyPage { keys, next })
    }

    fn first_keys_link(&self, folder: &str) -> Url {
        let mut url = self.api().url(&["me", "mailFolders", folder, "messages"]);
        url.query_pairs_mut()
            .append_pair("$select", FIELDS)
            .append_pair("$top", PAGE);
        url
    }
}
