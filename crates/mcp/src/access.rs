//! Agent access (CONTEXT.md): the actions an Agent may do in each Account, and in the Accounts
//! added later. "Search and read" (mail) and "See events" (calendar) are each group's base: with
//! the base off, the other actions of that group are off in that Account, whatever was stored.

use std::collections::{BTreeMap, BTreeSet};

use hyperbox_core::contract::model::AccountId;
use serde::{Deserialize, Serialize};

/// One box of the access table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    /// Search and read.
    Read,
    /// Mark read and star.
    Flags,
    /// Archive and move.
    Move,
    /// Delete (to the trash).
    Trash,
    /// Write drafts.
    Draft,
    /// Send (asks the person first).
    Send,
    /// See events and free times.
    See,
    /// Add events.
    Add,
    /// Change events (asks the person first when the event has guests).
    Change,
    /// Delete events (asks the person first when the event has guests).
    Delete,
    /// Answer invitations (asks the person first).
    Answer,
    /// Invite people (asks the person first).
    Invite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Mail,
    Calendar,
}

impl Action {
    pub const MAIL: [Action; 6] = [
        Action::Read,
        Action::Flags,
        Action::Move,
        Action::Trash,
        Action::Draft,
        Action::Send,
    ];
    pub const CALENDAR: [Action; 6] = [
        Action::See,
        Action::Add,
        Action::Change,
        Action::Delete,
        Action::Answer,
        Action::Invite,
    ];

    pub fn all() -> impl Iterator<Item = Action> {
        Self::MAIL.into_iter().chain(Self::CALENDAR)
    }

    pub fn group(self) -> Group {
        if Self::MAIL.contains(&self) {
            Group::Mail
        } else {
            Group::Calendar
        }
    }

    /// The group's base action: without it, the group's other actions are off.
    pub fn base(self) -> Action {
        match self.group() {
            Group::Mail => Action::Read,
            Group::Calendar => Action::See,
        }
    }

    /// The box's label in Settings › AI, for errors that name it.
    pub fn label(self) -> &'static str {
        match self {
            Action::Read => "Search and read",
            Action::Flags => "Mark read and star",
            Action::Move => "Archive and move",
            Action::Trash => "Delete",
            Action::Draft => "Write drafts",
            Action::Send => "Send",
            Action::See => "See events and free times",
            Action::Add => "Add events",
            Action::Change => "Change events",
            Action::Delete => "Delete events",
            Action::Answer => "Answer invitations",
            Action::Invite => "Invite people",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Action::Read => "read",
            Action::Flags => "flags",
            Action::Move => "move",
            Action::Trash => "trash",
            Action::Draft => "draft",
            Action::Send => "send",
            Action::See => "see",
            Action::Add => "add",
            Action::Change => "change",
            Action::Delete => "delete",
            Action::Answer => "answer",
            Action::Invite => "invite",
        }
    }

    pub fn parse(key: &str) -> Option<Action> {
        Action::all().find(|a| a.key() == key)
    }
}

pub type Actions = BTreeSet<Action>;

/// The base rule: an action whose group base is off is off.
pub fn effective(actions: &Actions) -> Actions {
    actions
        .iter()
        .copied()
        .filter(|a| actions.contains(&a.base()))
        .collect()
}

/// A choice in the Preset list. It sets the Accounts the person has now, never Later.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Preset {
    /// Search and read mail, see events. A new Agent starts with it.
    Read,
    /// Also mark, archive, move and write drafts.
    Organize,
    /// Every action; anything sent to others asks the person first.
    All,
}

impl Preset {
    pub fn actions(self) -> Actions {
        match self {
            Preset::Read => [Action::Read, Action::See].into(),
            Preset::Organize => [
                Action::Read,
                Action::Flags,
                Action::Move,
                Action::Draft,
                Action::See,
            ]
            .into(),
            Preset::All => Action::all().collect(),
        }
    }

    pub const ALL: [Preset; 3] = [Preset::Read, Preset::Organize, Preset::All];
}

/// An Account as the access table sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Column {
    pub account: AccountId,
    /// Without a calendar the Account's calendar boxes do not apply.
    pub calendar: bool,
}

impl Column {
    fn applies(self, action: Action) -> bool {
        self.calendar || action.group() == Group::Mail
    }
}

/// What one Agent may do.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Access {
    /// Each Account's boxes, by Account id. An Account that is not here has none.
    pub accounts: BTreeMap<i64, Actions>,
    /// What an Account gets when it is added.
    pub later: Actions,
}

impl Access {
    /// A new Agent: Read only in every Account, Later empty.
    pub fn new(columns: &[Column]) -> Self {
        let mut access = Access::default();
        access.set_preset(Preset::Read, columns);
        access
    }

    /// Whether the Agent may do `action` in `account`.
    pub fn allows(&self, account: AccountId, action: Action) -> bool {
        self.accounts
            .get(&account.0)
            .is_some_and(|actions| actions.contains(&action) && actions.contains(&action.base()))
    }

    /// The Accounts in which the Agent may do `action`.
    pub fn accounts_for(&self, action: Action) -> Vec<AccountId> {
        self.accounts
            .keys()
            .map(|&id| AccountId(id))
            .filter(|&id| self.allows(id, action))
            .collect()
    }

    /// Whether any Account allows any of `actions`.
    pub fn any(&self, actions: &[Action]) -> bool {
        self.accounts
            .keys()
            .any(|&id| actions.iter().any(|&a| self.allows(AccountId(id), a)))
    }

    /// Sets the Accounts the person has now; Later stays.
    pub fn set_preset(&mut self, preset: Preset, columns: &[Column]) {
        for column in columns {
            let actions = preset
                .actions()
                .into_iter()
                .filter(|&a| column.applies(a))
                .collect();
            self.accounts.insert(column.account.0, actions);
        }
    }

    /// The preset that the Accounts the person has now match, if any.
    pub fn preset(&self, columns: &[Column]) -> Option<Preset> {
        Preset::ALL.into_iter().find(|preset| {
            columns.iter().all(|column| {
                let want: Actions = preset
                    .actions()
                    .into_iter()
                    .filter(|&a| column.applies(a))
                    .collect();
                let have: Actions = self
                    .accounts
                    .get(&column.account.0)
                    .map(effective)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|&a| column.applies(a))
                    .collect();
                want == have
            })
        })
    }

    /// An Account was added: it gets Later's boxes.
    pub fn account_added(&mut self, account: AccountId) {
        self.accounts
            .entry(account.0)
            .or_insert_with(|| self.later.clone());
    }

    /// Drops the boxes of Accounts that no longer exist.
    pub fn keep_only(&mut self, accounts: &[AccountId]) {
        self.accounts
            .retain(|id, _| accounts.iter().any(|a| a.0 == *id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn columns() -> Vec<Column> {
        vec![
            Column {
                account: AccountId(1),
                calendar: true,
            },
            Column {
                account: AccountId(2),
                calendar: false,
            },
        ]
    }

    #[test]
    fn a_new_agent_reads_only_and_later_is_empty() {
        let access = Access::new(&columns());
        assert!(access.allows(AccountId(1), Action::Read));
        assert!(access.allows(AccountId(1), Action::See));
        assert!(!access.allows(AccountId(1), Action::Flags));
        assert!(!access.allows(AccountId(2), Action::See), "no calendar");
        assert!(access.later.is_empty());
        assert_eq!(access.preset(&columns()), Some(Preset::Read));
    }

    #[test]
    fn without_the_base_the_group_is_off() {
        let mut access = Access::new(&columns());
        access.set_preset(Preset::All, &columns());
        access.accounts.get_mut(&1).unwrap().remove(&Action::Read);
        assert!(!access.allows(AccountId(1), Action::Trash));
        assert!(!access.allows(AccountId(1), Action::Draft));
        assert!(
            access.allows(AccountId(1), Action::Add),
            "the calendar keeps its base"
        );
        assert_eq!(access.preset(&columns()), None);
    }

    #[test]
    fn a_preset_sets_the_accounts_now_and_never_later() {
        let mut access = Access::new(&columns());
        access.later.insert(Action::Read);
        access.set_preset(Preset::Organize, &columns());
        assert_eq!(access.later, [Action::Read].into());
        assert!(access.allows(AccountId(2), Action::Move));
        assert!(!access.allows(AccountId(2), Action::Trash));
        assert_eq!(access.preset(&columns()), Some(Preset::Organize));
    }

    #[test]
    fn an_added_account_gets_later() {
        let mut access = Access::new(&columns());
        access.later = [Action::Read, Action::Flags].into();
        access.account_added(AccountId(3));
        assert!(access.allows(AccountId(3), Action::Flags));
        access.keep_only(&[AccountId(1)]);
        assert!(!access.allows(AccountId(3), Action::Read));
    }
}
