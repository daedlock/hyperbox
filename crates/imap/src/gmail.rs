//! Gmail's X-GM-EXT-1 identities and labels. A mailbox UID is only a locator.
use hyperbox_core::contract::model::FolderRole;
use hyperbox_core::contract::source::{Change, RemoteFolder};
use hyperbox_core::contract::{Error, Result};

use crate::session::{Budget, Command, Fetched, Session};

pub(crate) fn remote_id(id: u64) -> String {
    format!("gm:{id}")
}

pub(crate) fn id(remote: &str) -> Option<u64> {
    remote.strip_prefix("gm:")?.parse().ok()
}

fn system_label(role: FolderRole) -> Option<&'static str> {
    Some(match role {
        FolderRole::Inbox => "\\Inbox",
        FolderRole::Spam => "\\Spam",
        FolderRole::Trash => "\\Trash",
        FolderRole::Starred => "\\Starred",
        FolderRole::Important => "\\Important",
        FolderRole::Drafts => "\\Draft",
        FolderRole::Sent => "\\Sent",
        FolderRole::All | FolderRole::Archive => return None,
    })
}

pub(crate) fn memberships(
    folders: &[RemoteFolder],
    home: &str,
    message: &Fetched,
) -> Result<Vec<String>> {
    let labels = message.gmail_labels.as_ref().ok_or_else(incomplete)?;
    let has = |name: &str| labels.iter().any(|l| l.eq_ignore_ascii_case(name));
    let hidden_from_all = has("\\Trash")
        || has("\\Spam")
        || folders.iter().any(|f| {
            f.remote_id == home && matches!(f.role, Some(FolderRole::Trash | FolderRole::Spam))
        });
    Ok(folders
        .iter()
        .filter(|f| {
            f.remote_id == home
                || match f.role {
                    Some(FolderRole::All) => !hidden_from_all,
                    Some(FolderRole::Drafts) => {
                        has("\\Draft") || has("\\Drafts") || message.flags.is_some_and(|f| f.draft)
                    }
                    Some(FolderRole::Starred) => {
                        has("\\Starred") || message.flags.is_some_and(|f| f.starred)
                    }
                    role => role
                        .and_then(system_label)
                        .map_or_else(|| labels.contains(&f.remote_id), has),
                }
        })
        .map(|f| f.remote_id.clone())
        .collect())
}

pub(crate) fn incomplete() -> Error {
    Error::Server {
        message: "Gmail returned incomplete message metadata".into(),
        retry_after: None,
    }
}

/// SEARCH uses the account-wide ID even after archive, a move or a UIDVALIDITY change.
pub(crate) async fn locate(
    session: &mut Session,
    id: u64,
    write: bool,
) -> Result<Option<(String, u32)>> {
    let mut folders = session.gmail_folders().await?.to_vec();
    let mut refreshed = false;
    loop {
        folders.sort_by_key(|f| match f.role {
            Some(FolderRole::All) => 0,
            Some(FolderRole::Trash | FolderRole::Spam) => 1,
            _ => 2,
        });
        let mut refused = false;
        for folder in folders {
            let path = folder.remote_id;
            let opened = if write {
                session.select(&path).await
            } else {
                session.examine(&path).await
            };
            match opened {
                Err(Error::Rejected(_)) if session.usable() => {
                    refused = true;
                    continue;
                }
                other => {
                    other?;
                }
            }
            let hits = session
                .uid_search(Command::search().raw(format!("X-GM-MSGID {id}")))
                .await?;
            if let Some(&uid) = hits.first() {
                return Ok(Some((path, uid)));
            }
        }
        // A kept reader session can outlive its folder list. Gmail can expose a
        // message only in a new label when All Mail is hidden from IMAP.
        if !refreshed {
            let previous = session.gmail_folders().await?.to_vec();
            folders = session.list().await?;
            if folders != previous {
                refreshed = true;
                continue;
            }
        }
        if refused {
            return Err(Error::Server {
                message: "A Gmail mailbox could not be searched".into(),
                retry_after: None,
            });
        }
        return Ok(None);
    }
}

/// Reconcile a vanished mailbox UID or a rejected action against the current server labels.
pub(crate) async fn recheck(session: &mut Session, id: u64) -> Result<Vec<Change>> {
    let remote = remote_id(id);
    let Some((path, uid)) = locate(session, id, false).await? else {
        // A Gmail user can hide All Mail, Spam or Trash from IMAP. A message
        // leaving the last visible folder can still exist in one of those stores.
        let folders = session.gmail_folders().await?;
        let complete = [FolderRole::All, FolderRole::Spam, FolderRole::Trash]
            .iter()
            .all(|role| folders.iter().any(|f| f.role == Some(*role)));
        return Ok(vec![if complete {
            Change::Deleted { remote_id: remote }
        } else {
            Change::Folders {
                remote_id: remote,
                folders: Vec::new(),
            }
        }]);
    };
    let answer = session
        .uid_fetch(
            &uid.to_string(),
            "(UID FLAGS X-GM-MSGID X-GM-LABELS)",
            None,
            Budget::Listing,
        )
        .await?;
    let message = answer
        .messages
        .iter()
        .find(|m| m.gmail_id == Some(id))
        .ok_or_else(incomplete)?;
    let flags = message.flags.ok_or_else(incomplete)?;
    let folders = memberships(session.gmail_folders().await?, &path, message)?;
    Ok(vec![
        Change::Flags {
            remote_id: remote.clone(),
            flags,
        },
        Change::Folders {
            remote_id: remote,
            folders,
        },
    ])
}

/// All Mail is implicit. Gmail archives by removing the inbox label.
pub(crate) async fn move_labels(
    session: &mut Session,
    id: u64,
    add: &[String],
    remove: &[String],
) -> Result<()> {
    let folders = session.gmail_folders().await?;
    let labels = |paths: &[String], skip: &[String]| -> Result<Vec<String>> {
        let mut labels = Vec::new();
        for path in paths.iter().filter(|p| !skip.contains(p)) {
            let folder = folders
                .iter()
                .find(|f| f.remote_id == *path)
                .ok_or_else(|| Error::Rejected("The Gmail label no longer exists".into()))?;
            if folder.role == Some(FolderRole::All) {
                continue;
            }
            let label = folder.role.and_then(system_label).unwrap_or(path);
            if !labels.iter().any(|l| l == label) {
                labels.push(label.to_owned());
            }
        }
        Ok(labels)
    };
    let adding = labels(add, remove)?;
    let removing = labels(remove, add)?;
    for (change, names) in [("+X-GM-LABELS", adding), ("-X-GM-LABELS", removing)] {
        if names.is_empty() {
            continue;
        }
        // Moving to Trash or Spam can remove the UID from the selected mailbox.
        let (_, uid) = locate(session, id, true)
            .await?
            .ok_or_else(|| Error::NotFound("The Gmail message is gone".into()))?;
        session.store_labels(uid, change, &names).await?;
    }
    Ok(())
}
