//! Gmail labels as Hyperbox Folders and Flags.
//!
//! - System labels with a role are Folders: INBOX, SENT, DRAFT, TRASH, SPAM, STARRED, IMPORTANT.
//! - Promotions, Social, Updates and Forums are Folders with no role.
//! - User labels are Folders, by their name ("Travel", "Work/Clients").
//! - UNREAD and STARRED and DRAFT are also Flags. CHAT, UNREAD and other system
//!   labels are not Folders.
//!
//! Gmail has no "answered" state, so `Flags::answered` is always false from Gmail.

use hyperbox_core::contract::model::{Flags, FolderRole};
use hyperbox_core::contract::source::RemoteFolder;

use crate::wire::Label;

pub const INBOX: &str = "INBOX";
pub const UNREAD: &str = "UNREAD";
pub const STARRED: &str = "STARRED";
pub const DRAFT: &str = "DRAFT";

/// The role and the name people see, for the system labels that are Folders.
const SYSTEM_FOLDERS: &[(&str, FolderRole, &str)] = &[
    (INBOX, FolderRole::Inbox, "Inbox"),
    ("SENT", FolderRole::Sent, "Sent"),
    (DRAFT, FolderRole::Drafts, "Drafts"),
    ("TRASH", FolderRole::Trash, "Trash"),
    ("SPAM", FolderRole::Spam, "Spam"),
    (STARRED, FolderRole::Starred, "Starred"),
    ("IMPORTANT", FolderRole::Important, "Important"),
];

fn system_folder(id: &str) -> Option<(FolderRole, &'static str)> {
    SYSTEM_FOLDERS
        .iter()
        .find(|(label, ..)| *label == id)
        .map(|&(_, role, name)| (role, name))
}

fn category(id: &str) -> Option<&'static str> {
    match id {
        "CATEGORY_PROMOTIONS" => Some("Promotions"),
        "CATEGORY_SOCIAL" => Some("Social"),
        "CATEGORY_UPDATES" => Some("Updates"),
        "CATEGORY_FORUMS" => Some("Forums"),
        _ => None,
    }
}

/// System label ids are upper case (`INBOX`, `CATEGORY_SOCIAL`); user label ids are not
/// (`Label_12`).
fn is_system_id(id: &str) -> bool {
    id.bytes()
        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

/// The label is a Folder. Message label lists have ids only, so this works on the id; it
/// agrees with [`folder`] for every label Gmail lists.
pub fn is_folder(id: &str) -> bool {
    system_folder(id).is_some() || category(id).is_some() || !is_system_id(id)
}

/// A label from `labels.list` as a Folder, or `None` when it is not one.
pub fn folder(label: &Label) -> Option<RemoteFolder> {
    if let Some((role, name)) = system_folder(&label.id) {
        return Some(RemoteFolder {
            remote_id: label.id.clone(),
            name: name.to_owned(),
            role: Some(role),
        });
    }
    if let Some(name) = category(&label.id) {
        return Some(RemoteFolder {
            remote_id: label.id.clone(),
            name: name.into(),
            role: None,
        });
    }
    let user = match label.kind.as_deref() {
        Some(kind) => kind == "user",
        None => !is_system_id(&label.id),
    };
    user.then(|| RemoteFolder {
        remote_id: label.id.clone(),
        name: label.name.clone(),
        role: None,
    })
}

/// The Folders among a Message's labels, in Gmail's order.
pub fn folders(label_ids: &[String]) -> Vec<String> {
    label_ids
        .iter()
        .filter(|id| is_folder(id))
        .cloned()
        .collect()
}

pub fn flags(label_ids: &[String]) -> Flags {
    let has = |label: &str| label_ids.iter().any(|id| id == label);
    Flags {
        seen: !has(UNREAD),
        starred: has(STARRED),
        answered: false,
        draft: has(DRAFT),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(id: &str, name: &str, kind: &str) -> Label {
        Label {
            id: id.into(),
            name: name.into(),
            kind: Some(kind.into()),
        }
    }

    #[test]
    fn system_labels_with_roles_are_folders() {
        let f = folder(&label("DRAFT", "DRAFT", "system")).unwrap();
        assert_eq!(f.name, "Drafts");
        assert_eq!(f.role, Some(FolderRole::Drafts));
        for id in ["UNREAD", "CHAT", "CATEGORY_PERSONAL"] {
            assert_eq!(folder(&label(id, id, "system")), None, "{id}");
            assert!(!is_folder(id), "{id}");
        }
    }

    #[test]
    fn user_labels_are_folders_by_name() {
        let f = folder(&label("Label_7", "Work/Clients", "user")).unwrap();
        assert_eq!(f.remote_id, "Label_7");
        assert_eq!(f.name, "Work/Clients");
        assert_eq!(f.role, None);
        assert!(is_folder("Label_7"));
    }

    #[test]
    fn flags_and_folders_from_labels() {
        let ids: Vec<String> = ["UNREAD", "INBOX", "STARRED", "CATEGORY_UPDATES", "Label_3"]
            .map(String::from)
            .into();
        assert_eq!(
            folders(&ids),
            ["INBOX", "STARRED", "CATEGORY_UPDATES", "Label_3"]
        );
        assert_eq!(
            flags(&ids),
            Flags {
                seen: false,
                starred: true,
                answered: false,
                draft: false
            }
        );
        assert!(flags(&["DRAFT".to_string()]).draft);
        assert!(flags(&[]).seen);
    }
}
