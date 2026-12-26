//! The mail actions on a Thread, without Qt: the UI's bridge objects and the agents' tools both
//! call these, so an action takes one path (the store first, then the sync engine's queue; offline
//! it waits in the queue). Each returns the steps that undo exactly what it changed.

use hyperbox_core::contract::model::{FlagChanges, FolderId, FolderRole, MessageId, ThreadId};
use hyperbox_core::contract::{Error, Result};
use hyperbox_sync::Engine;
use serde::{Deserialize, Serialize};

/// One step that undoes an action. A list of them runs newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Undo {
    /// Each Message's flags as they were.
    Flags {
        messages: Vec<(i64, bool, bool)>,
    },
    Archive {
        thread: i64,
    },
    Unarchive {
        thread: i64,
    },
    /// The Folders that a move took from or gave to the Thread's Messages.
    Folders {
        thread: i64,
        add: Vec<i64>,
        remove: Vec<i64>,
    },
    /// Out of the trash: each Message with the Folders it was in.
    Restore {
        messages: Vec<(i64, Vec<i64>)>,
    },
}

/// Stars the newest Message, or unstars every starred Message of the Thread.
pub async fn set_starred(engine: &Engine, thread: ThreadId, starred: bool) -> Result<Vec<Undo>> {
    let messages = engine.read(move |store| store.thread(thread)).await?;
    let targets: Vec<_> = if starred {
        messages.last().map(|(m, _)| m).into_iter().collect()
    } else {
        messages
            .iter()
            .map(|(m, _)| m)
            .filter(|m| m.flags.starred)
            .collect()
    };
    let before: Vec<(i64, bool, bool)> = targets
        .iter()
        .filter(|m| m.flags.starred != starred)
        .map(|m| (m.id.0, m.flags.seen, m.flags.starred))
        .collect();
    for (id, _, _) in &before {
        let changes = FlagChanges {
            starred: Some(starred),
            ..FlagChanges::default()
        };
        engine.set_flags(MessageId(*id), changes).await?;
    }
    Ok(flags_undo(before))
}

/// Unread: the newest Message; read: every Message of the Thread.
pub async fn set_unread(engine: &Engine, thread: ThreadId, unread: bool) -> Result<Vec<Undo>> {
    let messages = engine.read(move |store| store.thread(thread)).await?;
    let targets: Vec<_> = if unread {
        messages.last().map(|(m, _)| m).into_iter().collect()
    } else {
        messages
            .iter()
            .map(|(m, _)| m)
            .filter(|m| !m.flags.seen)
            .collect()
    };
    let before: Vec<(i64, bool, bool)> = targets
        .iter()
        .filter(|m| m.flags.seen == unread)
        .map(|m| (m.id.0, m.flags.seen, m.flags.starred))
        .collect();
    for (id, _, _) in &before {
        let changes = FlagChanges {
            seen: Some(!unread),
            ..FlagChanges::default()
        };
        engine.set_flags(MessageId(*id), changes).await?;
    }
    Ok(flags_undo(before))
}

fn flags_undo(before: Vec<(i64, bool, bool)>) -> Vec<Undo> {
    if before.is_empty() {
        Vec::new()
    } else {
        vec![Undo::Flags { messages: before }]
    }
}

pub async fn archive(engine: &Engine, thread: ThreadId) -> Result<Vec<Undo>> {
    engine.archive(thread).await?;
    Ok(vec![Undo::Unarchive { thread: thread.0 }])
}

pub async fn unarchive(engine: &Engine, thread: ThreadId) -> Result<Vec<Undo>> {
    engine.unarchive(thread).await?;
    Ok(vec![Undo::Archive { thread: thread.0 }])
}

/// Adds the Folders `add` to the Thread's Messages and takes `remove` away. The undo gives each
/// back only where the move changed it.
pub async fn move_to(
    engine: &Engine,
    thread: ThreadId,
    add: Vec<FolderId>,
    remove: Vec<FolderId>,
) -> Result<Vec<Undo>> {
    let before = folders_of(engine, thread).await?;
    let added: Vec<i64> = add
        .iter()
        .filter(|f| !before.iter().all(|m| m.contains(f)))
        .map(|f| f.0)
        .collect();
    let removed: Vec<i64> = remove
        .iter()
        .filter(|f| before.iter().any(|m| m.contains(f)))
        .map(|f| f.0)
        .collect();
    engine.move_to(thread, add, remove).await?;
    Ok(vec![Undo::Folders {
        thread: thread.0,
        add: removed,
        remove: added,
    }])
}

/// To the trash; the undo puts each Message back in the Folders it was in. A Message that was in
/// the trash before stays there.
pub async fn trash(engine: &Engine, thread: ThreadId) -> Result<Vec<Undo>> {
    let messages = engine
        .read(move |store| {
            let messages = store.thread(thread)?;
            let Some((first, _)) = messages.first() else {
                return Err(Error::NotFound("This thread is gone.".into()));
            };
            let trash = store
                .folders(first.account)?
                .into_iter()
                .find(|f| f.role == Some(FolderRole::Trash))
                .map(|f| f.id);
            Ok(messages
                .into_iter()
                .filter(|(m, _)| trash.is_none_or(|t| !m.folders.contains(&t)))
                .map(|(m, _)| (m.id.0, m.folders.iter().map(|f| f.0).collect()))
                .collect::<Vec<_>>())
        })
        .await?;
    engine.trash(thread).await?;
    Ok(if messages.is_empty() {
        Vec::new()
    } else {
        vec![Undo::Restore { messages }]
    })
}

/// Runs undo steps, newest first; stops at the first error.
pub async fn undo(engine: &Engine, steps: Vec<Undo>) -> Result<()> {
    for step in steps.into_iter().rev() {
        match step {
            Undo::Flags { messages } => {
                for (id, seen, starred) in messages {
                    let changes = FlagChanges {
                        seen: Some(seen),
                        starred: Some(starred),
                        ..FlagChanges::default()
                    };
                    engine.set_flags(MessageId(id), changes).await?;
                }
            }
            Undo::Archive { thread } => engine.archive(ThreadId(thread)).await?,
            Undo::Unarchive { thread } => engine.unarchive(ThreadId(thread)).await?,
            Undo::Folders {
                thread,
                add,
                remove,
            } => {
                engine
                    .move_to(
                        ThreadId(thread),
                        add.into_iter().map(FolderId).collect(),
                        remove.into_iter().map(FolderId).collect(),
                    )
                    .await?
            }
            Undo::Restore { messages } => {
                let messages = messages
                    .into_iter()
                    .map(|(id, folders)| {
                        let folders = folders.into_iter().map(FolderId).collect();
                        (MessageId(id), folders)
                    })
                    .collect();
                engine.restore(messages).await?;
            }
        }
    }
    Ok(())
}

/// Each Message's Folders.
async fn folders_of(engine: &Engine, thread: ThreadId) -> Result<Vec<Vec<FolderId>>> {
    engine
        .read(move |store| {
            Ok(store
                .thread(thread)?
                .into_iter()
                .map(|(m, _)| m.folders)
                .collect())
        })
        .await
}
