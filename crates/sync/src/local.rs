//! Per-message actions are journaled before the corresponding mail-store write.

use hyperbox_core::archive;
use hyperbox_core::contract::model::{
    Account, AccountId, ArchiveMode, FlagChanges, Folder, FolderId, FolderRole, MailBackend,
    MessageId, MessageMeta, ThreadId,
};
use hyperbox_core::contract::source::Action;
use hyperbox_core::contract::store::Store;
use hyperbox_core::contract::{Error, Result};

use crate::db::State;
use crate::delta;
use crate::edits::Projection;

pub fn set_flags(s: &mut State, id: MessageId, changes: FlagChanges) -> Result<Changed> {
    let meta = message(s.store.as_ref(), id)?;
    let flags = delta::with_changes(meta.flags, changes);
    let action = Action::SetFlags {
        remote_id: meta.remote_id.clone(),
        changes,
    };
    let State { store, queue } = s;
    queue.edit(store.as_mut(), &meta, action, Projection::Flags(flags))?;
    Ok(Changed::all(meta.account))
}

/// Takes the Thread's Messages that are in the Inbox out of it; the others (a Sent copy) stay
/// as they are. `ArchiveMode::RemoveInbox` (Gmail) removes the INBOX label.
/// `ArchiveMode::MoveToArchive` moves to the Folder the person chose, else to the Folder with
/// the Archive role, else to a Folder named "Archive", else to the Folder with the `All` role
/// (`[Gmail]/All Mail`). Without one, or when the chosen Folder left the server, it is
/// `Rejected` before any change: an IMAP Message cannot be in no mailbox, and mail never moves
/// to a Folder the person did not choose.
///
/// The `All` Folder is always in the action's `add`, also for a Message that is in it already:
/// the source counts a copy in a virtual mailbox as no copy, so the Inbox copy must move there.
pub fn archive(s: &mut State, thread: ThreadId) -> Result<Changed> {
    let t = load(s.store.as_ref(), thread)?;
    let Some(inbox) = t.role(FolderRole::Inbox) else {
        return Ok(Changed::all(t.account.id));
    };
    let archive = match t.account.semantics.archive {
        ArchiveMode::RemoveInbox => None,
        ArchiveMode::MoveToArchive => {
            let target = t.archive_target();
            Some(
                target
                    .folder()
                    .ok_or_else(|| Error::Rejected(target.problem().unwrap_or_default().into()))?,
            )
        }
    };
    let add: Vec<&Folder> = archive.into_iter().collect();
    let always = archive.is_some_and(|f| f.role == Some(FolderRole::All));
    let in_inbox = t.messages.iter().filter(|m| m.folders.contains(&inbox.id));
    folder_change(s, &t, in_inbox, &add, &[inbox], always)
}

/// Undoes [`archive`] (Undo of "Send and archive"). With an Archive Folder, its Messages move
/// back to the Inbox. Without one (Gmail's labels, or `All` as the archive), the Messages that
/// are not in Sent get the Inbox again: archive took the Inbox from those.
pub fn unarchive(s: &mut State, thread: ThreadId) -> Result<Changed> {
    let t = load(s.store.as_ref(), thread)?;
    let inbox = t
        .role(FolderRole::Inbox)
        .ok_or_else(|| Error::Rejected("This account has no Inbox folder.".into()))?;
    let archive = match t.account.semantics.archive {
        ArchiveMode::RemoveInbox => None,
        ArchiveMode::MoveToArchive => t
            .archive_target()
            .folder()
            .filter(|f| f.role != Some(FolderRole::All)),
    };
    let sent = t.role(FolderRole::Sent).map(|f| f.id);
    let back = t.messages.iter().filter(|m| match archive {
        Some(a) => m.folders.contains(&a.id),
        None => sent.is_none_or(|id| !m.folders.contains(&id)),
    });
    let remove: Vec<&Folder> = archive.into_iter().collect();
    folder_change(s, &t, back, &[inbox], &remove, false)
}

/// Adds and removes Folders on every Message of the Thread. Without labels (IMAP folders) a
/// Message must stay in a mailbox: a change that leaves one in none is `Rejected` before any
/// change. On Graph a Message is in exactly one Folder, so only the Messages in a removed
/// Folder move, as Outlook does; the others (a reply in Sent) stay where they are.
pub fn move_to(
    s: &mut State,
    thread: ThreadId,
    add: &[FolderId],
    remove: &[FolderId],
) -> Result<Changed> {
    let t = load(s.store.as_ref(), thread)?;
    let find = |ids: &[FolderId]| -> Result<Vec<Folder>> {
        ids.iter()
            .map(|id| {
                t.folders
                    .iter()
                    .find(|f| f.id == *id)
                    .cloned()
                    .ok_or_else(|| Error::Invalid("The folder is not in this account.".into()))
            })
            .collect()
    };
    let (add, remove) = (find(add)?, find(remove)?);
    let add: Vec<&Folder> = add.iter().collect();
    let remove: Vec<&Folder> = remove.iter().collect();
    let one_folder = t.account.mail.backend == MailBackend::Graph;
    let messages = t
        .messages
        .iter()
        .filter(|m| !one_folder || remove.iter().any(|f| m.folders.contains(&f.id)));
    folder_change(s, &t, messages, &add, &remove, false)
}

/// To the trash: locally the Message is only in the Trash Folder (in no Folder when the Account
/// has none); the server decides when it is gone.
pub fn trash(s: &mut State, thread: ThreadId) -> Result<Changed> {
    let t = load(s.store.as_ref(), thread)?;
    let folders: Vec<FolderId> = t
        .role(FolderRole::Trash)
        .map(|f| f.id)
        .into_iter()
        .collect();
    let steps = t
        .messages
        .iter()
        .map(|m| {
            let action = Action::Trash {
                remote_id: m.remote_id.clone(),
            };
            (m, folders.clone(), action)
        })
        .collect();
    apply(s, t.account.id, steps)
}

/// Undoes [`trash`]: each Message goes back to exactly its own Folders in `messages` (all of one
/// Account). A Message that left the trash since stays where it is, and one that is gone is left
/// out; when all are gone it is `NotFound`.
pub fn restore(s: &mut State, messages: &[(MessageId, Vec<FolderId>)]) -> Result<Changed> {
    let store = s.store.as_ref();
    let mut found = Vec::new();
    for (id, folders) in messages {
        match message(store, *id) {
            Ok(meta) => found.push((meta, folders)),
            Err(Error::NotFound(_)) => {}
            Err(e) => return Err(e),
        }
    }
    let Some((first, _)) = found.first() else {
        return Err(Error::NotFound("The deleted messages are gone.".into()));
    };
    let account = account(store, first.account)?;
    let all = store.folders(account.id)?;
    let trash = all.iter().find(|f| f.role == Some(FolderRole::Trash));
    let in_trash = |m: &MessageMeta| match trash {
        Some(t) => m.folders.contains(&t.id),
        None => m.folders.is_empty(),
    };
    let mut steps = Vec::new();
    for (meta, folders) in found.iter().filter(|(m, _)| in_trash(m)) {
        let back: Vec<&Folder> = all.iter().filter(|f| folders.contains(&f.id)).collect();
        let labels = account.semantics.labels;
        let mut add: Vec<&Folder> = back
            .iter()
            .copied()
            .filter(|f| !server_fills(f, labels))
            .collect();
        if add.is_empty() && !labels {
            // Only in a virtual mailbox: the server still needs a target.
            add.clone_from(&back);
        }
        if add.is_empty() && !labels {
            return Err(Error::Rejected(
                "The folder of the deleted message is gone. Move the message from Trash.".into(),
            ));
        }
        let action = Action::Move {
            remote_id: meta.remote_id.clone(),
            add: add.iter().map(|f| f.remote_id.clone()).collect(),
            remove: trash.iter().map(|f| f.remote_id.clone()).collect(),
        };
        steps.push((meta, back.iter().map(|f| f.id).collect(), action));
    }
    apply(s, account.id, steps)
}

/// Folders that the server fills itself, so a move must not name them: Gmail's Sent, Drafts and
/// All Mail labels, and the virtual mailboxes of an IMAP server.
fn server_fills(folder: &Folder, labels: bool) -> bool {
    match folder.role {
        Some(FolderRole::All) => true,
        Some(FolderRole::Sent | FolderRole::Drafts) => labels,
        Some(FolderRole::Starred | FolderRole::Important) => !labels,
        _ => false,
    }
}

/// With `add_always`, the action names every `add` Folder, also one the Message is in already.
fn folder_change<'a>(
    s: &mut State,
    t: &ThreadFacts,
    messages: impl Iterator<Item = &'a MessageMeta>,
    add: &[&Folder],
    remove: &[&Folder],
    add_always: bool,
) -> Result<Changed> {
    let mut steps = Vec::new();
    for m in messages {
        let added: Vec<&Folder> = add
            .iter()
            .copied()
            .filter(|f| !m.folders.contains(&f.id))
            .collect();
        let removed: Vec<&Folder> = remove
            .iter()
            .copied()
            .filter(|f| m.folders.contains(&f.id))
            .collect();
        if added.is_empty() && removed.is_empty() {
            continue;
        }
        let mut folders: Vec<FolderId> = m
            .folders
            .iter()
            .copied()
            .filter(|id| !removed.iter().any(|f| f.id == *id))
            .collect();
        folders.extend(added.iter().map(|f| f.id));
        if folders.is_empty() && !t.account.semantics.labels {
            return Err(Error::Rejected(
                "An IMAP message must stay in a folder. Choose a folder to move it to.".into(),
            ));
        }
        let remote = |list: &[&Folder]| list.iter().map(|f| f.remote_id.clone()).collect();
        let action = Action::Move {
            remote_id: m.remote_id.clone(),
            add: remote(if add_always { add } else { &added }),
            remove: remote(&removed),
        };
        steps.push((m, folders, action));
    }
    apply(s, t.account.id, steps)
}

/// A local action that changed the store: its Account, and the error that stopped it after
/// some Messages (those keep their change and their job).
pub struct Changed {
    pub account: AccountId,
    pub error: Option<Error>,
}

impl Changed {
    fn all(account: AccountId) -> Self {
        Self {
            account,
            error: None,
        }
    }
}

/// For each Message in turn: queues its action and sets its Folders. A failure at the first
/// Message is an error; a later one is a part-way [`Changed`].
fn apply(
    s: &mut State,
    account: AccountId,
    steps: Vec<(&MessageMeta, Vec<FolderId>, Action)>,
) -> Result<Changed> {
    let State { store, queue } = s;
    for (i, (meta, folders, action)) in steps.into_iter().enumerate() {
        let done = queue.edit(store.as_mut(), meta, action, Projection::Folders(folders));
        match done {
            Ok(()) => {}
            Err(e) if i == 0 => return Err(e),
            Err(e) => {
                return Ok(Changed {
                    account,
                    error: Some(e),
                });
            }
        }
    }
    Ok(Changed::all(account))
}

/// A Thread's Messages, with their Account and its Folders.
struct ThreadFacts {
    account: Account,
    folders: Vec<Folder>,
    messages: Vec<MessageMeta>,
}

impl ThreadFacts {
    fn role(&self, role: FolderRole) -> Option<&Folder> {
        self.folders.iter().find(|f| f.role == Some(role))
    }

    /// Where archive moves to: the Folder the person chose, else the Archive role, else a
    /// Folder named "Archive", else `All` (`hyperbox_core::archive`).
    fn archive_target(&self) -> archive::Target<'_> {
        archive::target(&self.account.settings, &self.folders)
    }
}

fn load(store: &dyn Store, thread: ThreadId) -> Result<ThreadFacts> {
    let messages: Vec<MessageMeta> = store.thread(thread)?.into_iter().map(|(m, _)| m).collect();
    let first = messages
        .first()
        .ok_or_else(|| Error::NotFound(format!("thread {}", thread.0)))?;
    let account = account(store, first.account)?;
    let folders = store.folders(account.id)?;
    Ok(ThreadFacts {
        account,
        folders,
        messages,
    })
}

pub fn account(store: &dyn Store, id: AccountId) -> Result<Account> {
    store
        .accounts()?
        .into_iter()
        .find(|a| a.id == id)
        .ok_or_else(|| Error::NotFound(format!("account {}", id.0)))
}

pub fn message(store: &dyn Store, id: MessageId) -> Result<MessageMeta> {
    store.message(id).map(|(_, meta, _)| meta)
}
