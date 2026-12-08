//! Agent access (CONTEXT.md): the actions an Agent may do in each Account, and in the Accounts
//! added later. "Search and read" (mail) and "See events" (calendar) are each group's base: with
//! the base off, the other actions of that group are off in that Account, whatever was stored.
//! The Hyperbox group holds the settings that are not an Account's: one box each, no base.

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
    /// Change signatures.
    Signatures,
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
    /// Appearance and themes (the Hyperbox group).
    Appearance,
    /// Compose, mail list and snippets (the Hyperbox group).
    Compose,
    /// Privacy and notifications (the Hyperbox group). No preset turns it on.
    Privacy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Mail,
    Calendar,
    /// Settings that are not an Account's.
    Hyperbox,
}

impl Action {
    pub const MAIL: [Action; 7] = [
        Action::Read,
        Action::Flags,
        Action::Move,
        Action::Trash,
        Action::Draft,
        Action::Signatures,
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

    pub const HYPERBOX: [Action; 3] = [Action::Appearance, Action::Compose, Action::Privacy];

    /// The actions of each Account (the Mail and Calendar groups).
    pub fn all() -> impl Iterator<Item = Action> {
        Self::MAIL.into_iter().chain(Self::CALENDAR)
    }

    pub fn group(self) -> Group {
        if Self::MAIL.contains(&self) {
            Group::Mail
        } else if Self::HYPERBOX.contains(&self) {
            Group::Hyperbox
        } else {
            Group::Calendar
        }
    }

    /// The group's base action: without it, the group's other actions are off. The Hyperbox
    /// group has none: each box is its own base.
    pub fn base(self) -> Action {
        match self.group() {
            Group::Mail => Action::Read,
            Group::Calendar => Action::See,
            Group::Hyperbox => self,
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
            Action::Signatures => "Change signatures",
            Action::Send => "Send",
            Action::See => "See events and free times",
            Action::Add => "Add events",
            Action::Change => "Change events",
            Action::Delete => "Delete events",
            Action::Answer => "Answer invitations",
            Action::Invite => "Invite people",
            Action::Appearance => "Appearance and themes",
            Action::Compose => "Compose, mail list and snippets",
            Action::Privacy => "Privacy and notifications",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Action::Read => "read",
            Action::Flags => "flags",
            Action::Move => "move",
            Action::Trash => "trash",
            Action::Draft => "draft",
            Action::Signatures => "signatures",
            Action::Send => "send",
            Action::See => "see",
            Action::Add => "add",
            Action::Change => "change",
            Action::Delete => "delete",
            Action::Answer => "answer",
            Action::Invite => "invite",
            Action::Appearance => "appearance",
            Action::Compose => "compose",
            Action::Privacy => "privacy",
        }
    }

    pub fn parse(key: &str) -> Option<Action> {
        Action::all().chain(Self::HYPERBOX).find(|a| a.key() == key)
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
    /// Every action; anything sent to others asks the person first. In the Hyperbox group it
    /// turns on every box but Privacy and notifications: the person ticks that one alone.
    All,
}

impl Preset {
    /// The boxes it sets in each Account.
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

    /// The boxes it sets in the Hyperbox group.
    pub fn hyperbox(self) -> Actions {
        match self {
            Preset::Read | Preset::Organize => Actions::new(),
            Preset::All => [Action::Appearance, Action::Compose].into(),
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
    /// An Account that cannot send (the mail on this computer) gets no box to write drafts,
    /// change signatures or send.
    pub sends: bool,
}

impl Column {
    fn applies(self, action: Action) -> bool {
        match action.group() {
            Group::Mail if matches!(action, Action::Draft | Action::Signatures | Action::Send) => {
                self.sends
            }
            Group::Mail => true,
            Group::Calendar => self.calendar,
            Group::Hyperbox => false,
        }
    }
}

/// What one Agent may do.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Access {
    /// Each Account's boxes, by Account id. An Account that is not here has none.
    pub accounts: BTreeMap<i64, Actions>,
    /// What an Account gets when it is added.
    pub later: Actions,
    /// The Hyperbox group's boxes. Access stored before the group existed has none.
    #[serde(default)]
    pub hyperbox: Actions,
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
        action.group() != Group::Hyperbox
            && self.accounts.get(&account.0).is_some_and(|actions| {
                actions.contains(&action) && actions.contains(&action.base())
            })
    }

    /// Whether the Hyperbox group's box `action` is on.
    pub fn allows_hyperbox(&self, action: Action) -> bool {
        action.group() == Group::Hyperbox && self.hyperbox.contains(&action)
    }

    /// The Accounts in which the Agent may do `action`.
    pub fn accounts_for(&self, action: Action) -> Vec<AccountId> {
        self.accounts
            .keys()
            .map(|&id| AccountId(id))
            .filter(|&id| self.allows(id, action))
            .collect()
    }

    /// Whether any Account (or the Hyperbox group) allows any of `actions`.
    pub fn any(&self, actions: &[Action]) -> bool {
        actions.iter().any(|&a| self.allows_hyperbox(a))
            || self
                .accounts
                .keys()
                .any(|&id| actions.iter().any(|&a| self.allows(AccountId(id), a)))
    }

    /// Sets the Accounts the person has now and the Hyperbox group; Later stays.
    pub fn set_preset(&mut self, preset: Preset, columns: &[Column]) {
        self.hyperbox = preset.hyperbox();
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
            preset.hyperbox() == self.hyperbox
                && columns.iter().all(|column| {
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
                sends: true,
            },
            Column {
                account: AccountId(2),
                calendar: false,
                sends: true,
            },
        ]
    }

    /// The mail on this computer cannot send: no preset gives it drafts, signatures or Send.
    #[test]
    fn an_account_that_cannot_send_gets_no_writing_boxes() {
        let mut columns = columns();
        columns.push(Column {
            account: AccountId(3),
            calendar: false,
            sends: false,
        });
        let mut access = Access::new(&columns);
        access.set_preset(Preset::All, &columns);
        for action in [Action::Read, Action::Flags, Action::Move, Action::Trash] {
            assert!(access.allows(AccountId(3), action), "{action:?}");
        }
        for action in [Action::Draft, Action::Signatures, Action::Send] {
            assert!(!access.allows(AccountId(3), action), "{action:?}");
            assert!(access.allows(AccountId(1), action), "{action:?}");
        }
        assert_eq!(access.preset(&columns), Some(Preset::All));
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

    #[test]
    fn no_preset_turns_on_privacy_and_presets_set_the_hyperbox_group() {
        let mut access = Access::new(&columns());
        assert!(
            access.hyperbox.is_empty(),
            "a new agent has no Hyperbox box"
        );
        access.later = [Action::Read].into();
        access.set_preset(Preset::All, &columns());
        assert!(access.allows(AccountId(1), Action::Signatures));
        assert!(access.allows(AccountId(2), Action::Signatures));
        assert!(access.allows_hyperbox(Action::Appearance));
        assert!(access.allows_hyperbox(Action::Compose));
        for preset in Preset::ALL {
            assert!(!preset.hyperbox().contains(&Action::Privacy), "{preset:?}");
            assert!(!preset.actions().contains(&Action::Privacy), "{preset:?}");
        }
        assert!(!access.allows_hyperbox(Action::Privacy));
        assert_eq!(access.preset(&columns()), Some(Preset::All));
        // The person ticks Privacy alone: the access is then their own choice.
        access.hyperbox.insert(Action::Privacy);
        assert_eq!(access.preset(&columns()), None);
        for preset in [Preset::Read, Preset::Organize] {
            access.set_preset(preset, &columns());
            assert!(access.hyperbox.is_empty(), "{preset:?}");
            assert!(
                !access.allows(AccountId(1), Action::Signatures),
                "{preset:?}"
            );
            assert_eq!(access.preset(&columns()), Some(preset));
        }
        assert_eq!(access.later, [Action::Read].into(), "Later never changes");
    }

    #[test]
    fn signatures_need_read_and_hyperbox_boxes_are_not_per_account() {
        let mut access = Access::default();
        access.accounts.insert(1, [Action::Signatures].into());
        assert!(!access.allows(AccountId(1), Action::Signatures));
        access
            .accounts
            .insert(1, [Action::Read, Action::Signatures].into());
        assert!(access.allows(AccountId(1), Action::Signatures));
        access
            .accounts
            .insert(2, [Action::Read, Action::Appearance].into());
        assert!(
            !access.allows(AccountId(2), Action::Appearance),
            "a Hyperbox box stored in an account allows nothing"
        );
        assert!(!access.any(&[Action::Appearance]));
        access.hyperbox.insert(Action::Appearance);
        assert!(access.any(&[Action::Appearance]));
        assert!(!access.any(&[Action::Privacy]));
    }

    #[test]
    fn access_stored_before_the_new_boxes_loads_with_them_off() {
        let old = r#"{"accounts":{"1":["read","flags","move","trash","draft","send","see","add"],"2":["read"]},"later":["read","draft"]}"#;
        let access: Access = serde_json::from_str(old).unwrap();
        assert!(access.hyperbox.is_empty());
        for id in [1, 2] {
            assert!(!access.allows(AccountId(id), Action::Signatures));
        }
        assert!(!access.later.contains(&Action::Signatures));
        for action in Action::HYPERBOX {
            assert!(!access.allows_hyperbox(action), "{action:?}");
        }
        assert!(
            access.allows(AccountId(1), Action::Draft),
            "the old boxes stay"
        );
        let round: Access = serde_json::from_str(&serde_json::to_string(&access).unwrap()).unwrap();
        assert_eq!(round, access);
    }
}
