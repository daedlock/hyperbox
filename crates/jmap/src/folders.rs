//! The folder list: `Mailbox/query` for the ids, page by page, then `Mailbox/get` in chunks
//! of `maxObjectsInGet` (RFC 8621 §2).
//!
//! A mailbox list that changed between two query pages (a new `queryState`) is `Server`: a
//! later try reads it whole. A missing folder would look like a deleted one to the engine.

use std::collections::HashSet;

use hyperbox_core::contract::model::FolderRole;
use hyperbox_core::contract::source::RemoteFolder;
use hyperbox_core::contract::{Error, Result};
use hyperbox_core::folder_names;
use serde::Deserialize;
use serde_json::json;

use crate::api::{Api, Call};
use crate::error;
use crate::session::is_id;

/// More folders than this is not a mailbox this crate lists.
const MAX_FOLDERS: usize = 10_000;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Query {
    query_state: String,
    ids: Vec<String>,
}

#[derive(Deserialize)]
struct Got {
    list: Vec<Mailbox>,
}

#[derive(Deserialize)]
struct Mailbox {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    role: Option<String>,
    #[serde(default, rename = "parentId")]
    parent_id: Option<String>,
}

pub(crate) async fn folders(api: &Api) -> Result<Vec<RemoteFolder>> {
    let session = api.session().await?;
    let account = session.account.clone();
    let page = session.limits.objects;

    let mut ids: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    let mut state: Option<String> = None;
    loop {
        let call = Call {
            name: "Mailbox/query",
            args: json!({ "accountId": account, "position": ids.len(), "limit": page }),
        };
        let answer = api.call(&[call]).await?.remove(0);
        let query: Query = serde_json::from_value(answer).map_err(|_| error::unreadable())?;
        if state.get_or_insert_with(|| query.query_state.clone()) != &query.query_state {
            return Err(changed());
        }
        let got = query.ids.len();
        for id in query.ids {
            if !is_id(&id) {
                return Err(error::unreadable());
            }
            if seen.insert(id.clone()) {
                ids.push(id);
            }
        }
        if ids.len() > MAX_FOLDERS {
            return Err(Error::Rejected(
                "this account has more folders than this app lists".into(),
            ));
        }
        if got < page {
            break;
        }
    }

    let calls: Vec<Call> = ids
        .chunks(page)
        .map(|chunk| Call {
            name: "Mailbox/get",
            args: json!({
                "accountId": account,
                "ids": chunk,
                "properties": ["id", "name", "role", "parentId"],
            }),
        })
        .collect();
    let mut roles = HashSet::new();
    let mut top = HashSet::new();
    let mut folders = Vec::with_capacity(ids.len());
    for answer in api.call(&calls).await? {
        let got: Got = serde_json::from_value(answer).map_err(|_| error::unreadable())?;
        for mailbox in got.list {
            if !seen.contains(&mailbox.id) {
                return Err(error::unreadable());
            }
            // Two folders with one role: the first keeps it.
            let role = mailbox
                .role
                .as_deref()
                .and_then(role)
                .filter(|role| roles.insert(*role));
            if mailbox.parent_id.is_none() {
                top.insert(mailbox.id.clone());
            }
            folders.push(RemoteFolder {
                name: mailbox.name.unwrap_or_default(),
                remote_id: mailbox.id,
                role,
            });
        }
    }
    // A server that gives a mailbox no role (a self-hosted one, a folder made by hand): names
    // give the roles that no mailbox has; a localized one only at the top level.
    folder_names::assign_roles(&mut folders, |f| top.contains(&f.remote_id));
    Ok(folders)
}

/// A JMAP mailbox role (the IANA "IMAP Mailbox Name Attributes" registry, lowercase).
fn role(role: &str) -> Option<FolderRole> {
    Some(match role.to_ascii_lowercase().as_str() {
        "inbox" => FolderRole::Inbox,
        "sent" => FolderRole::Sent,
        "drafts" => FolderRole::Drafts,
        "archive" => FolderRole::Archive,
        "trash" => FolderRole::Trash,
        "junk" => FolderRole::Spam,
        "all" => FolderRole::All,
        "flagged" => FolderRole::Starred,
        "important" => FolderRole::Important,
        _ => return None,
    })
}

fn changed() -> Error {
    Error::Server {
        message: "the folder list changed while this app read it".into(),
        retry_after: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_map_from_the_registry_names() {
        for (name, want) in [
            ("inbox", FolderRole::Inbox),
            ("Sent", FolderRole::Sent),
            ("drafts", FolderRole::Drafts),
            ("archive", FolderRole::Archive),
            ("trash", FolderRole::Trash),
            ("junk", FolderRole::Spam),
            ("all", FolderRole::All),
            ("flagged", FolderRole::Starred),
            ("important", FolderRole::Important),
        ] {
            assert_eq!(role(name), Some(want), "{name}");
        }
        for name in ["", "spam", "subscribed", "inbox "] {
            assert_eq!(role(name), None, "{name}");
        }
    }
}
