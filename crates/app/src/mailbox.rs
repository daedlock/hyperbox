//! Mailboxes: what each one lists as a
//! query on the store, and the sidebar's list of an Account's Folders. Pure functions; the
//! bridge objects (`ThreadListModel`, `Mailboxes`) run them.

use hyperbox_core::contract::model::{Account, AccountId, Folder, FolderRole};
use hyperbox_core::contract::query::{Clause, FolderRef, Query, Term};
use serde::Serialize;

/// A mailbox the list can show, in one Account or in all of them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Mailbox {
    #[default]
    Inbox,
    Starred,
    Sent,
    Drafts,
    Archive,
    Spam,
    Trash,
    /// A Folder by its name (a Gmail label is a Folder, labels.md).
    Folder(String),
}

impl Mailbox {
    /// The mailbox of a sidebar key (`inbox`, `starred`, `sent`, `drafts`, `archive`, `spam`,
    /// `trash`), or of a Folder name when `folder` is not empty.
    pub fn parse(key: &str, folder: &str) -> Option<Self> {
        if !folder.is_empty() {
            return Some(Mailbox::Folder(folder.to_owned()));
        }
        Some(match key {
            "inbox" => Mailbox::Inbox,
            "starred" => Mailbox::Starred,
            "sent" => Mailbox::Sent,
            "drafts" => Mailbox::Drafts,
            "archive" => Mailbox::Archive,
            "spam" => Mailbox::Spam,
            "trash" => Mailbox::Trash,
            _ => return None,
        })
    }
}

/// The roles that put a Message somewhere other than the Archive. Gmail has no Archive label:
/// its Archive is the mail outside these (reading.md "Mailboxes").
const NOT_ARCHIVED: [FolderRole; 5] = [
    FolderRole::Inbox,
    FolderRole::Sent,
    FolderRole::Drafts,
    FolderRole::Trash,
    FolderRole::Spam,
];

fn clause(negated: bool, term: Term) -> Clause {
    Clause { negated, term }
}

fn role(negated: bool, role: FolderRole) -> Clause {
    clause(negated, Term::In(FolderRef::Role(role)))
}

/// What `mailbox` lists. With `account`, only that Account's mail; `folders` are its Folders
/// (to find its Archive). Starred leaves out Trash and Spam, as a search does.
pub fn query(mailbox: &Mailbox, account: Option<AccountId>, folders: &[Folder]) -> Query {
    let mut clauses = match mailbox {
        Mailbox::Inbox => vec![role(false, FolderRole::Inbox)],
        Mailbox::Starred => vec![
            clause(
                false,
                Term::Is(hyperbox_core::contract::query::State::Starred),
            ),
            role(true, FolderRole::Trash),
            role(true, FolderRole::Spam),
        ],
        Mailbox::Sent => vec![role(false, FolderRole::Sent)],
        Mailbox::Drafts => vec![role(false, FolderRole::Drafts)],
        Mailbox::Spam => vec![role(false, FolderRole::Spam)],
        Mailbox::Trash => vec![role(false, FolderRole::Trash)],
        Mailbox::Archive
            if account.is_some() && folders.iter().any(|f| f.role == Some(FolderRole::Archive)) =>
        {
            vec![role(false, FolderRole::Archive)]
        }
        Mailbox::Archive => NOT_ARCHIVED.iter().map(|r| role(true, *r)).collect(),
        Mailbox::Folder(name) => vec![clause(false, Term::In(FolderRef::Name(name.clone())))],
    };
    if let Some(account) = account {
        clauses.push(clause(false, Term::Account(account)));
    }
    Query { clauses }
}

/// How a sidebar row counts its mail (reading.md "Mailboxes"): unread for the Inbox and the
/// user's Folders, every thread for Drafts, nothing for the rest and for Gmail categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Counted {
    Unread,
    Total,
    None,
}

/// One row under an open Account in the sidebar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Row {
    /// `inbox`, `starred` … for a mailbox; empty for a Folder.
    pub key: &'static str,
    /// The Folder's full name for its query (`Work/Clients`); empty for a mailbox.
    pub folder: String,
    /// What the row shows: the last part of a Folder path (`Clients`).
    pub label: String,
    pub icon: &'static str,
    /// 0 at the top level; 1 for a sub-folder, and so on.
    pub depth: usize,
    pub counted: Counted,
}

/// The mailboxes every Account has, in sidebar order: key, label, icon, count.
pub const MAILBOXES: [(&str, &str, &str, Counted); 7] = [
    ("inbox", "Inbox", "inbox", Counted::Unread),
    ("starred", "Starred", "star", Counted::None),
    ("sent", "Sent", "send", Counted::None),
    ("drafts", "Drafts", "file", Counted::Total),
    ("archive", "Archive", "archive", Counted::None),
    ("spam", "Spam", "spam", Counted::None),
    ("trash", "Trash", "trash", Counted::None),
];

/// Gmail's inbox categories as the Gmail source lists them (label id, name), in Gmail's order.
/// They show as a group after Trash, with no count (owner decision).
const CATEGORIES: [&str; 4] = [
    "CATEGORY_PROMOTIONS",
    "CATEGORY_SOCIAL",
    "CATEGORY_UPDATES",
    "CATEGORY_FORUMS",
];

/// The sidebar rows of an Account: its mailboxes, its Gmail categories, then its own Folders
/// A–Z, each sub-folder under its parent (`/` separates the parts, as Gmail and most IMAP
/// servers do). Folders with a role are the mailboxes above (Important stays hidden).
pub fn rows(folders: &[Folder]) -> Vec<Row> {
    let mut rows: Vec<Row> = MAILBOXES
        .iter()
        .map(|&(key, label, icon, counted)| Row {
            key,
            folder: String::new(),
            label: label.into(),
            icon,
            depth: 0,
            counted,
        })
        .collect();
    for id in CATEGORIES {
        if let Some(f) = folders.iter().find(|f| f.remote_id == id) {
            rows.push(folder_row(f, 0, Counted::None));
        }
    }
    let mut own: Vec<&Folder> = folders
        .iter()
        .filter(|f| f.role.is_none() && !CATEGORIES.contains(&f.remote_id.as_str()))
        .collect();
    own.sort_by_cached_key(|f| f.name.split('/').map(str::to_lowercase).collect::<Vec<_>>());
    for f in own {
        let depth = f.name.matches('/').count();
        rows.push(folder_row(f, depth, Counted::Unread));
    }
    rows
}

fn folder_row(f: &Folder, depth: usize, counted: Counted) -> Row {
    Row {
        key: "",
        folder: f.name.clone(),
        label: f.name.rsplit('/').next().unwrap_or(&f.name).to_owned(),
        icon: "folder",
        depth,
        counted,
    }
}

/// The query that counts a row of `account`.
pub fn row_query(row: &Row, account: &Account, folders: &[Folder]) -> Query {
    let mailbox = Mailbox::parse(row.key, &row.folder).unwrap_or(Mailbox::Inbox);
    query(&mailbox, Some(account.id), folders)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyperbox_core::contract::model::FolderId;

    fn folder(id: i64, remote_id: &str, name: &str, role: Option<FolderRole>) -> Folder {
        Folder {
            id: FolderId(id),
            account: AccountId(1),
            remote_id: remote_id.into(),
            name: name.into(),
            role,
        }
    }

    #[test]
    fn archive_is_the_archive_folder_or_the_mail_outside_the_other_mailboxes() {
        let imap = [folder(1, "Archive", "Archive", Some(FolderRole::Archive))];
        assert_eq!(
            query(&Mailbox::Archive, Some(AccountId(1)), &imap),
            Query {
                clauses: vec![
                    role(false, FolderRole::Archive),
                    clause(false, Term::Account(AccountId(1)))
                ]
            }
        );
        let gmail = query(&Mailbox::Archive, Some(AccountId(1)), &[]);
        assert_eq!(gmail.clauses.len(), 6);
        assert!(gmail.clauses[..5].iter().all(|c| c.negated));
        // All accounts: no Account clause, and the same rule for every Account.
        assert_eq!(query(&Mailbox::Archive, None, &imap).clauses.len(), 5);
    }

    #[test]
    fn a_folder_lists_by_name_in_its_account() {
        let q = query(&Mailbox::Folder("Travel".into()), Some(AccountId(2)), &[]);
        assert_eq!(
            q.clauses,
            [
                clause(false, Term::In(FolderRef::Name("Travel".into()))),
                clause(false, Term::Account(AccountId(2)))
            ]
        );
        assert_eq!(
            Mailbox::parse("inbox", "Travel"),
            Some(Mailbox::Folder("Travel".into()))
        );
        assert_eq!(Mailbox::parse("outbox", ""), None);
    }

    /// Imported Folders nest as the other app showed them: each level of a path is a row, so two
    /// Folders named "2024" sit under different parents, not side by side with no parent.
    #[test]
    fn imported_folders_show_each_level_of_their_path() {
        use hyperbox_backends::local::{self, ImportItem, LocalMailbox};
        use hyperbox_core::contract::model::Flags;
        use hyperbox_core::contract::store::Store;
        let home = tempfile::tempdir().unwrap();
        let mut store = hyperbox_store::SqliteStore::in_memory().unwrap();
        let id = store.add_account(&local::account(1)).unwrap();
        store.set_folders(id, &local::first_folders()).unwrap();
        let items: Vec<ImportItem> = [
            (&["Local Folders", "Invoices", "2024"][..], None),
            (&["Archives", "2024"][..], None),
            (&["Local Folders", "Inbox"][..], Some(FolderRole::Inbox)),
        ]
        .into_iter()
        .enumerate()
        .map(|(n, (path, role))| ImportItem {
            folder: path.iter().map(|p| (*p).to_owned()).collect(),
            role,
            raw: format!("From: lina@example.com\r\nSubject: {n}\r\n\r\n{n}\r\n").into_bytes(),
            flags: Flags::default(),
        })
        .collect();
        local::prepare(&LocalMailbox::new(home.path()), id, &items)
            .unwrap()
            .save(&mut store)
            .unwrap();
        let shown: Vec<(String, usize)> = rows(&store.folders(id).unwrap())
            .into_iter()
            .filter(|r| r.key.is_empty())
            .map(|r| (r.label, r.depth))
            .collect();
        assert_eq!(
            shown,
            [
                ("Archives".to_owned(), 0),
                ("2024".to_owned(), 1),
                ("Local Folders".to_owned(), 0),
                ("Invoices".to_owned(), 1),
                ("2024".to_owned(), 2),
            ]
        );
    }

    #[test]
    fn rows_are_mailboxes_then_categories_then_folders_a_to_z_with_children() {
        let folders = [
            folder(1, "INBOX", "Inbox", Some(FolderRole::Inbox)),
            folder(2, "IMPORTANT", "Important", Some(FolderRole::Important)),
            folder(3, "Label_3", "travel", None),
            folder(4, "Label_4", "Travel/2026", None),
            folder(5, "CATEGORY_SOCIAL", "Social", None),
            folder(6, "Label_6", "Legal", None),
            folder(7, "CATEGORY_PROMOTIONS", "Promotions", None),
        ];
        let shown: Vec<(String, usize, Counted)> = rows(&folders)
            .into_iter()
            .map(|r| (r.label, r.depth, r.counted))
            .collect();
        let names: Vec<&str> = shown.iter().map(|(l, ..)| l.as_str()).collect();
        assert_eq!(
            names,
            [
                "Inbox",
                "Starred",
                "Sent",
                "Drafts",
                "Archive",
                "Spam",
                "Trash",
                "Promotions",
                "Social",
                "Legal",
                "travel",
                "2026"
            ]
        );
        assert_eq!(shown[7].2, Counted::None, "a category has no count");
        assert_eq!(shown[11].1, 1, "a sub-folder is one level in");
        assert_eq!(shown[3].2, Counted::Total, "Drafts counts every thread");
    }
}
