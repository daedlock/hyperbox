//! Actions as changes to a Message's state: merged in the queue, and put on top of the server
//! state that a sync brings while they are not sent yet.

use std::collections::HashMap;

use hyperbox_core::contract::model::{FlagChanges, Flags, FolderId};
use hyperbox_core::contract::source::Action;

/// `flags` with `changes` done.
pub fn with_changes(mut flags: Flags, changes: FlagChanges) -> Flags {
    for (flag, change) in [
        (&mut flags.seen, changes.seen),
        (&mut flags.starred, changes.starred),
        (&mut flags.answered, changes.answered),
    ] {
        if let Some(on) = change {
            *flag = on;
        }
    }
    flags
}

/// Two flag changes as one: the later one wins for each flag it sets.
pub fn merge_changes(first: FlagChanges, then: FlagChanges) -> FlagChanges {
    FlagChanges {
        seen: then.seen.or(first.seen),
        starred: then.starred.or(first.starred),
        answered: then.answered.or(first.answered),
    }
}

/// Two moves as one. A Folder added and then removed (or the other way) cancels out: a move
/// only adds a Folder the Message is not in, and only removes one it is in.
pub fn merge_moves(
    (mut add, mut remove): (Vec<String>, Vec<String>),
    (then_add, then_remove): (Vec<String>, Vec<String>),
) -> (Vec<String>, Vec<String>) {
    for f in then_remove {
        match add.iter().position(|a| *a == f) {
            Some(i) => drop(add.remove(i)),
            None if !remove.contains(&f) => remove.push(f),
            None => {}
        }
    }
    for f in then_add {
        match remove.iter().position(|r| *r == f) {
            Some(i) => drop(remove.remove(i)),
            None if !add.contains(&f) => add.push(f),
            None => {}
        }
    }
    (add, remove)
}

/// The flags after the actions, in order.
pub fn flags_after(flags: Flags, actions: &[Action]) -> Flags {
    actions.iter().fold(flags, |flags, action| match action {
        Action::SetFlags { changes, .. } => with_changes(flags, *changes),
        _ => flags,
    })
}

/// The Folders after the actions, in order. `ids` maps Folder remote ids to local ids;
/// trash puts the Message in the Trash Folder only (in none when there is none).
pub fn folders_after(
    folders: Vec<FolderId>,
    actions: &[Action],
    ids: &HashMap<String, FolderId>,
    trash: Option<FolderId>,
) -> Vec<FolderId> {
    actions
        .iter()
        .fold(folders, |mut folders, action| match action {
            Action::Move { add, remove, .. } => {
                let local = |names: &[String]| -> Vec<FolderId> {
                    names.iter().filter_map(|n| ids.get(n).copied()).collect()
                };
                let remove = local(remove);
                folders.retain(|f| !remove.contains(f));
                for f in local(add) {
                    if !folders.contains(&f) {
                        folders.push(f);
                    }
                }
                folders
            }
            Action::Trash { .. } => trash.into_iter().collect(),
            Action::SetFlags { .. } => folders,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn moves_merge_to_the_net_change() {
        let archive = (v(&[]), v(&["INBOX"]));
        assert_eq!(
            merge_moves(archive.clone(), (v(&["Travel"]), v(&[]))),
            (v(&["Travel"]), v(&["INBOX"]))
        );
        assert_eq!(
            merge_moves(archive, (v(&["INBOX"]), v(&[]))),
            (v(&[]), v(&[])),
            "archive, then back to the Inbox: nothing to send"
        );
        assert_eq!(
            merge_moves(
                (v(&["Archive"]), v(&["INBOX"])),
                (v(&["Travel"]), v(&["Archive"]))
            ),
            (v(&["Travel"]), v(&["INBOX"]))
        );
    }

    #[test]
    fn the_later_flag_change_wins() {
        let a = FlagChanges {
            seen: Some(true),
            starred: Some(true),
            answered: None,
        };
        let b = FlagChanges {
            starred: Some(false),
            ..FlagChanges::default()
        };
        assert_eq!(
            merge_changes(a, b),
            FlagChanges {
                seen: Some(true),
                starred: Some(false),
                answered: None
            }
        );
    }
}
