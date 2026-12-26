//! Proton labels and system folders as Hyperbox Folders and Flags.
//!
//! Proton keeps system folders, user folders and labels in one label list. System labels have
//! fixed numeric ids (`0` Inbox, `3` Trash, ...); every message also carries `5` (All Mail).
//! A Message can be in several user labels, so Proton has label semantics like Gmail.

use crate::model::message::MessageMetadata;
use hyperbox_core::contract::model::{Flags, FolderRole};

/// System label ids (Proton's wire values).
pub mod ids {
    pub const INBOX: &str = "0";
    pub const ALL_DRAFTS: &str = "1";
    pub const ALL_SENT: &str = "2";
    pub const TRASH: &str = "3";
    pub const SPAM: &str = "4";
    pub const ALL_MAIL: &str = "5";
    pub const ARCHIVE: &str = "6";
    pub const SENT: &str = "7";
    pub const DRAFTS: &str = "8";
    pub const OUTBOX: &str = "9";
    pub const STARRED: &str = "10";
    pub const SCHEDULED: &str = "12";
    pub const ALMOST_ALL: &str = "15";
    pub const SNOOZED: &str = "16";
}

/// The role and the name people see for a system folder id.
pub(crate) fn system(id: &str) -> Option<(FolderRole, &'static str)> {
    Some(match id {
        ids::INBOX => (FolderRole::Inbox, "Inbox"),
        ids::TRASH => (FolderRole::Trash, "Trash"),
        ids::SPAM => (FolderRole::Spam, "Spam"),
        ids::ALL_MAIL => (FolderRole::All, "All Mail"),
        ids::ARCHIVE => (FolderRole::Archive, "Archive"),
        ids::SENT => (FolderRole::Sent, "Sent"),
        ids::DRAFTS => (FolderRole::Drafts, "Drafts"),
        ids::STARRED => (FolderRole::Starred, "Starred"),
        _ => return None,
    })
}

/// A label id that is a Folder for Hyperbox: the system folders with a role, and every user
/// label or folder. `All Drafts`, `All Sent`, `Outbox`, `Scheduled`, `Almost All Mail` and
/// `Snoozed` are computed views, not Folders.
pub fn is_folder(id: &str) -> bool {
    system(id).is_some()
        || !matches!(
            id,
            ids::ALL_DRAFTS
                | ids::ALL_SENT
                | ids::OUTBOX
                | ids::SCHEDULED
                | ids::ALMOST_ALL
                | ids::SNOOZED
        )
}

/// The Folders a Message is in, in Proton's order.
pub fn folders(label_ids: &[String]) -> Vec<String> {
    label_ids
        .iter()
        .filter(|id| is_folder(id))
        .cloned()
        .collect()
}

/// The Hyperbox flags of a Proton Message.
pub fn flags(meta: &MessageMetadata) -> Flags {
    let has = |id: &str| meta.label_ids.iter().any(|label| label == id);
    Flags {
        seen: meta.unread == 0,
        starred: has(ids::STARRED),
        // Proton has no single answered flag that Hyperbox syncs back; report none.
        answered: false,
        draft: has(ids::DRAFTS) || has(ids::ALL_DRAFTS),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_folders_have_roles_and_views_do_not() {
        assert_eq!(system(ids::INBOX), Some((FolderRole::Inbox, "Inbox")));
        assert_eq!(system(ids::TRASH), Some((FolderRole::Trash, "Trash")));
        assert_eq!(system(ids::ALL_MAIL), Some((FolderRole::All, "All Mail")));
        for view in [ids::ALL_DRAFTS, ids::ALL_SENT, ids::OUTBOX, ids::SCHEDULED] {
            assert!(!is_folder(view), "{view}");
        }
        assert!(is_folder("Label_7"));
    }

    #[test]
    fn flags_come_from_labels_and_unread() {
        let meta = MessageMetadata {
            unread: 1,
            label_ids: vec![ids::INBOX.into(), ids::STARRED.into()],
            ..Default::default()
        };
        let flags = flags(&meta);
        assert!(!flags.seen && flags.starred && !flags.draft);
    }
}
