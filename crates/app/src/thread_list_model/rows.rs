//! The rows of `ThreadListModel`: the roles, a row as the list shows it, the selection text
//! for QML, and the edits that turn one row order into another. No Qt model state lives here.

use std::collections::{HashMap, HashSet};

use cxx_qt_lib::{QString, QVariant};
use hyperbox_core::contract::model::{AccountId, ThreadId, ThreadRow};

use super::selection;
use crate::service::Service;
use crate::view;

/// Qt::UserRole: custom roles start here.
const USER_ROLE: i32 = 0x0100;

/// The roles, in order from Qt::UserRole. The names are ThreadRow's property names.
#[derive(Clone, Copy)]
pub(super) enum Role {
    ThreadId,
    From,
    Subject,
    Snippet,
    Date,
    Account,
    Count,
    Unread,
    Starred,
    Automated,
    Attachment,
    SenderEmail,
    AccountId,
    SearchGroup,
    Checked,
    Group,
    NoReply,
    Smime,
}

impl Role {
    pub(super) const ALL: [Role; 18] = [
        Role::ThreadId,
        Role::From,
        Role::Subject,
        Role::Snippet,
        Role::Date,
        Role::Account,
        Role::Count,
        Role::Unread,
        Role::Starred,
        Role::Automated,
        Role::Attachment,
        Role::SenderEmail,
        Role::AccountId,
        Role::SearchGroup,
        Role::Checked,
        Role::Group,
        Role::NoReply,
        Role::Smime,
    ];

    pub(super) fn id(self) -> i32 {
        USER_ROLE + self as i32
    }

    pub(super) fn from_id(id: i32) -> Option<Role> {
        usize::try_from(id - USER_ROLE)
            .ok()
            .and_then(|i| Self::ALL.get(i).copied())
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Role::SearchGroup => "searchGroup",
            Role::ThreadId => "threadId",
            Role::From => "from",
            Role::Subject => "subject",
            Role::Snippet => "snippet",
            Role::Date => "date",
            Role::Account => "account",
            Role::Count => "count",
            Role::Unread => "unread",
            Role::Starred => "starred",
            Role::Automated => "automated",
            Role::Attachment => "attachment",
            Role::SenderEmail => "senderEmail",
            Role::AccountId => "accountId",
            Role::Checked => "checked",
            Role::Group => "group",
            Role::NoReply => "noReply",
            Role::Smime => "smime",
        }
    }

    pub(super) fn value(self, row: &Row) -> QVariant {
        let thread = &row.thread;
        match self {
            // Ids and Unix times are far below 2^53, so a JS number holds them exactly.
            Role::SearchGroup => {
                QVariant::from(&QString::from(if row.server { "server" } else { "local" }))
            }
            Role::ThreadId => QVariant::from(&(thread.id.0 as f64)),
            Role::From => QVariant::from(&QString::from(row.from.as_str())),
            Role::Subject => QVariant::from(&QString::from(thread.subject.as_str())),
            Role::Snippet => QVariant::from(&QString::from(thread.snippet.as_str())),
            Role::Date => QVariant::from(&(thread.date as f64)),
            Role::Account => QVariant::from(&i32::from(row.tone)),
            Role::Count => QVariant::from(&i32::try_from(thread.count).unwrap_or(i32::MAX)),
            Role::Unread => QVariant::from(&thread.unread),
            Role::Starred => QVariant::from(&thread.starred),
            Role::Automated => QVariant::from(&thread.automated),
            Role::SenderEmail => QVariant::from(&QString::from(row.sender_email.as_str())),
            Role::AccountId => QVariant::from(&(thread.account.0 as f64)),
            Role::Attachment => QVariant::from(&thread.has_attachments),
            // The model knows the selection; `data()` answers it.
            Role::Checked => QVariant::from(&false),
            Role::Group => QVariant::from(&QString::from(row.group.as_str())),
            Role::Smime => QVariant::from(&QString::from(thread.smime.as_ref().map_or("", |s| {
                s.label(thread.senders.first().map_or("", |a| &a.email))
            }))),
            Role::NoReply => QVariant::from(&row.no_reply),
        }
    }
}

/// A row as the list shows it. The sender name and the Account color are worked out with the
/// read, off the GUI thread, so `data()` only reads.
#[derive(Clone, PartialEq)]
pub(super) struct Row {
    pub(super) server: bool,
    pub(super) thread: ThreadRow,
    pub(super) from: String,
    pub(super) sender_email: String,
    pub(super) tone: u8,
    /// The group key when the list is grouped (`display::arrange`), else empty.
    pub(super) group: String,
    /// A "Remind me if no reply" reminder fired for it: it shows "No reply yet".
    pub(super) no_reply: bool,
}

/// The rows of `threads`: the name each shows is its newest sender who is not the Account
/// itself, else "You".
pub(super) fn rows(s: &Service, threads: Vec<ThreadRow>) -> Vec<Row> {
    let accounts: HashMap<AccountId, (String, u8)> = s
        .accounts()
        .into_iter()
        .map(|a| (a.id, (a.address, a.tone)))
        .collect();
    threads
        .into_iter()
        .map(|thread| {
            let (own, tone) = accounts
                .get(&thread.account)
                .map_or((None, 1), |(address, tone)| (Some(address.as_str()), *tone));
            let sender = thread
                .senders
                .iter()
                .find(|a| own.is_none_or(|own| !a.email.eq_ignore_ascii_case(own)));
            let from = sender.map_or_else(|| "You".to_string(), view::display_name);
            let sender_email = sender
                .or_else(|| thread.senders.first())
                .map(|a| a.email.clone())
                .unwrap_or_default();
            Row {
                server: false,
                thread,
                from,
                sender_email,
                tone,
                group: String::new(),
                no_reply: false,
            }
        })
        .collect()
}

/// The selection for QML: `ids` in check order; `accounts`, each checked Account once; `unread`,
/// some checked Thread is unread; `starred`, every one has a star; `deck`, the last three checked,
/// newest first (`id`, `from`, `subject`, `tone`); `senders`, each name once, in list order.
pub(super) fn selection_text(rows: &[Row], selection: &selection::Selection) -> String {
    let by_id: HashMap<ThreadId, &Row> = rows.iter().map(|r| (r.thread.id, r)).collect();
    let checked: Vec<&Row> = selection
        .ids()
        .iter()
        .filter_map(|id| by_id.get(id).copied())
        .collect();
    let mut accounts = Vec::new();
    for r in &checked {
        if !accounts.contains(&r.thread.account.0) {
            accounts.push(r.thread.account.0);
        }
    }
    let mut senders: Vec<&str> = Vec::new();
    for r in rows.iter().filter(|r| selection.contains(r.thread.id)) {
        if !senders.contains(&r.from.as_str()) {
            senders.push(&r.from);
        }
    }
    let deck: Vec<_> = checked
        .iter()
        .rev()
        .take(3)
        .map(|r| {
            serde_json::json!({
                "id": r.thread.id.0,
                "from": r.from,
                "subject": r.thread.subject,
                "tone": r.tone,
            })
        })
        .collect();
    serde_json::json!({
        "ids": checked.iter().map(|r| r.thread.id.0).collect::<Vec<_>>(),
        "accounts": accounts,
        "unread": checked.iter().any(|r| r.thread.unread),
        "starred": !checked.is_empty() && checked.iter().all(|r| r.thread.starred),
        "deck": deck,
        "senders": senders,
    })
    .to_string()
}

/// One change of the row order, applied in turn (indexes are those before the change).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Edit {
    /// Rows `first..=last` are gone.
    Remove { first: usize, last: usize },
    /// The row at `from` moves to `to` (`to` < `from`).
    Move { from: usize, to: usize },
    /// `count` new rows from `new[at..]` go in at `at`.
    Insert { at: usize, count: usize },
}

/// The edits that turn the order `old` into `new` with few model changes: removals bottom up
/// (a run of neighbors at once), then a walk of `new` that moves a row up into place or inserts
/// a run of new ones. The common changes (new mail on top, a thread gone, a thread moved to the
/// top) cost O(n).
pub(super) fn edits(old: &[ThreadId], new: &[ThreadId]) -> Vec<Edit> {
    let mut out = Vec::new();
    let wanted: HashSet<ThreadId> = new.iter().copied().collect();
    let mut order: Vec<ThreadId> = old.to_vec();
    let mut i = order.len();
    while i > 0 {
        if wanted.contains(&order[i - 1]) {
            i -= 1;
            continue;
        }
        let last = i - 1;
        while i > 0 && !wanted.contains(&order[i - 1]) {
            i -= 1;
        }
        out.push(Edit::Remove { first: i, last });
        order.drain(i..=last);
    }
    let kept: HashSet<ThreadId> = order.iter().copied().collect();
    let mut i = 0;
    while i < new.len() {
        if !kept.contains(&new[i]) {
            let count = new[i..].iter().take_while(|id| !kept.contains(id)).count();
            out.push(Edit::Insert { at: i, count });
            order.splice(i..i, new[i..i + count].iter().copied());
            i += count;
            continue;
        }
        // Rows before `i` already match, so the row is at `i` or below it.
        if let Some(j) = order[i..]
            .iter()
            .position(|id| *id == new[i])
            .map(|k| k + i)
            && j != i
        {
            out.push(Edit::Move { from: j, to: i });
            let moved = order.remove(j);
            order.insert(i, moved);
        }
        i += 1;
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;

    fn ids(v: &[i64]) -> Vec<ThreadId> {
        v.iter().map(|&i| ThreadId(i)).collect()
    }

    /// Applies `edits` to `old` as the model does.
    fn run(old: &[ThreadId], new: &[ThreadId], edits: &[Edit]) -> Vec<ThreadId> {
        let mut order = old.to_vec();
        for edit in edits {
            match *edit {
                Edit::Remove { first, last } => {
                    order.drain(first..=last);
                }
                Edit::Move { from, to } => {
                    let moved = order.remove(from);
                    order.insert(to, moved);
                }
                Edit::Insert { at, count } => {
                    order.splice(at..at, new[at..at + count].iter().copied());
                }
            }
        }
        order
    }

    #[test]
    fn common_changes_are_one_edit() {
        let old = ids(&[5, 4, 3, 2, 1]);
        // New mail on top: one insert of the run.
        let new = ids(&[7, 6, 5, 4, 3, 2, 1]);
        assert_eq!(edits(&old, &new), [Edit::Insert { at: 0, count: 2 }]);
        // Two neighbors archived: one removal.
        let new = ids(&[5, 2, 1]);
        assert_eq!(edits(&old, &new), [Edit::Remove { first: 1, last: 2 }]);
        // A reply moves a thread to the top: one move.
        let new = ids(&[2, 5, 4, 3, 1]);
        assert_eq!(edits(&old, &new), [Edit::Move { from: 3, to: 0 }]);
        assert!(edits(&old, &old).is_empty());
    }

    #[test]
    fn any_change_ends_in_the_new_order() {
        // A small deterministic generator: every mix of removals, inserts and moves.
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = move |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        for _ in 0..2000 {
            let old: Vec<i64> = (0..next(12) as i64).collect();
            let mut new: Vec<i64> = old.iter().copied().filter(|_| next(4) != 0).collect();
            for _ in 0..next(4) {
                let at = next(new.len() as u64 + 1) as usize;
                new.insert(at, 100 + next(1000) as i64);
            }
            new.dedup();
            let unique: HashSet<i64> = new.iter().copied().collect();
            if unique.len() != new.len() {
                continue;
            }
            for _ in 0..next(3) {
                if new.len() > 1 {
                    let a = next(new.len() as u64) as usize;
                    let b = next(new.len() as u64) as usize;
                    new.swap(a, b);
                }
            }
            let (old, new) = (ids(&old), ids(&new));
            assert_eq!(
                run(&old, &new, &edits(&old, &new)),
                new,
                "{old:?} -> {new:?}"
            );
        }
    }
}
