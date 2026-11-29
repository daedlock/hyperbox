//! What the source knows about the server between syncs, kept in the [`SyncCursor`] as JSON.
//!
//! ```json
//! {"v": 1, "next": 3, "folders": [
//!   {"id": 1, "path": "INBOX", "uidvalidity": 1700000000, "modseq": 120, "uidnext": 43,
//!    "below": 1, "flags": {"1": "1:40,42", "3": "41"}, "aliases": []},
//!   {"id": 2, "path": "Archive", "uidvalidity": 1700000001, "modseq": 0, "uidnext": 311,
//!    "below": 300, "flags": {"1": "300:310"}, "aliases": [[305, 1, 41]]}]}
//! ```
//!
//! Per mailbox: `uidvalidity` (a change makes the cursor expire), `modseq` (HIGHESTMODSEQ
//! already seen; 0 without CONDSTORE), `uidnext` (UIDNEXT at that point), `below` (UIDs under it are not synced yet; 1 when the
//! first sync of the mailbox is complete), `exists` (MESSAGES after the last complete scan, for
//! the STATUS check of a server without CONDSTORE), `checked` (Unix seconds of that scan, so the
//! check opens the mailbox at least every 15 minutes), `flags` (every known UID, grouped by a flag mask:
//! 1 seen, 2 starred, 4 answered, 8 draft), and `aliases`: `[uid, folder id, uid]` for a copy
//! of a Message whose `remote_id` is the copy in another place (docs/adr/0006 "IMAP copies").

use std::collections::BTreeMap;

use hyperbox_core::contract::model::Flags;
use hyperbox_core::contract::source::SyncCursor;
use serde::{Deserialize, Serialize};

use crate::uidset::UidSet;

const VERSION: u32 = 1;

/// One copy of a message: a mailbox (by its cursor id) and a UID in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Loc {
    pub(crate) folder: u32,
    pub(crate) uid: u32,
}

#[derive(Debug, Default)]
pub(crate) struct State {
    pub(crate) folders: Vec<FolderState>,
    next_id: u32,
    pub(crate) window_days: Option<u32>,
}

#[derive(Debug)]
pub(crate) struct FolderState {
    pub(crate) id: u32,
    pub(crate) path: String,
    pub(crate) uidvalidity: u32,
    pub(crate) modseq: u64,
    pub(crate) uidnext: u32,
    pub(crate) below: u32,
    /// MESSAGES at the end of the last complete scan of the mailbox; `None` until one ends.
    /// With UIDVALIDITY and UIDNEXT it lets a STATUS answer show that nothing came or went.
    pub(crate) exists: Option<u32>,
    /// When the last complete scan without CONDSTORE ended, in Unix seconds; `None` (an old
    /// cursor too) means a scan is due.
    pub(crate) checked: Option<u64>,
    /// Every copy the source has reported, Messages and aliases, with its own flags.
    pub(crate) known: BTreeMap<u32, Flags>,
    pub(crate) gmail_ids: BTreeMap<u32, u64>,
    /// Copies that belong to a Message whose `remote_id` is another copy.
    pub(crate) aliases: BTreeMap<u32, Loc>,
}

impl State {
    /// `None` when the text is not a cursor of this version.
    pub(crate) fn decode(cursor: &SyncCursor) -> Option<Self> {
        let wire: Wire = serde_json::from_str(&cursor.0).ok()?;
        if wire.v != VERSION {
            return None;
        }
        let mut folders = Vec::with_capacity(wire.folders.len());
        for f in wire.folders {
            let mut known = BTreeMap::new();
            for (mask, set) in &f.flags {
                let flags = from_mask(*mask);
                known.extend(UidSet::parse(set)?.iter().map(|uid| (uid, flags)));
            }
            let aliases = f
                .aliases
                .iter()
                .map(|&[uid, folder, canonical]| {
                    (
                        uid,
                        Loc {
                            folder,
                            uid: canonical,
                        },
                    )
                })
                .collect();
            folders.push(FolderState {
                id: f.id,
                path: f.path,
                uidvalidity: f.uidvalidity,
                modseq: f.modseq,
                uidnext: f.uidnext,
                below: f.below,
                exists: f.exists,
                checked: f.checked,
                gmail_ids: f.gmail_ids,
                known,
                aliases,
            });
        }
        Some(Self {
            folders,
            next_id: wire.next,
            window_days: wire.window_days,
        })
    }

    pub(crate) fn encode(&self) -> SyncCursor {
        let folders = self
            .folders
            .iter()
            .map(|f| {
                let mut groups: BTreeMap<u8, Vec<u32>> = BTreeMap::new();
                for (&uid, &flags) in &f.known {
                    groups.entry(mask(flags)).or_default().push(uid);
                }
                WireFolder {
                    id: f.id,
                    path: f.path.clone(),
                    uidvalidity: f.uidvalidity,
                    modseq: f.modseq,
                    uidnext: f.uidnext,
                    below: f.below,
                    exists: f.exists,
                    checked: f.checked,
                    gmail_ids: f.gmail_ids.clone(),
                    flags: groups
                        .into_iter()
                        .map(|(m, uids)| (m, uids.into_iter().collect::<UidSet>().to_string()))
                        .collect(),
                    aliases: f
                        .aliases
                        .iter()
                        .map(|(&uid, c)| [uid, c.folder, c.uid])
                        .collect(),
                }
            })
            .collect();
        let wire = Wire {
            v: VERSION,
            next: self.next_id,
            window_days: self.window_days,
            folders,
        };
        SyncCursor(serde_json::to_string(&wire).expect("the cursor is plain data"))
    }

    pub(crate) fn folder(&self, id: u32) -> Option<&FolderState> {
        self.folders.iter().find(|f| f.id == id)
    }

    pub(crate) fn folder_mut(&mut self, id: u32) -> Option<&mut FolderState> {
        self.folders.iter_mut().find(|f| f.id == id)
    }

    pub(crate) fn by_path(&self, path: &str) -> Option<&FolderState> {
        self.folders.iter().find(|f| f.path == path)
    }

    /// Starts tracking a mailbox. Nothing in it is known yet: every UID under its UIDNEXT
    /// waits.
    pub(crate) fn add_folder(
        &mut self,
        path: &str,
        uidvalidity: u32,
        modseq: u64,
        uidnext: u32,
    ) -> u32 {
        self.next_id += 1;
        self.folders.push(FolderState {
            id: self.next_id,
            path: path.to_owned(),
            uidvalidity,
            modseq,
            uidnext,
            below: if uidnext == 0 { u32::MAX } else { uidnext },
            exists: None,
            checked: None,
            known: BTreeMap::new(),
            gmail_ids: BTreeMap::new(),
            aliases: BTreeMap::new(),
        });
        self.next_id
    }

    pub(crate) fn remove_folder(&mut self, id: u32) {
        self.folders.retain(|f| f.id != id);
    }

    pub(crate) fn flags(&self, loc: Loc) -> Option<Flags> {
        self.folder(loc.folder)?.known.get(&loc.uid).copied()
    }

    pub(crate) fn is_known(&self, loc: Loc) -> bool {
        self.flags(loc).is_some()
    }

    fn alias_target(&self, loc: Loc) -> Option<Loc> {
        self.folder(loc.folder)?.aliases.get(&loc.uid).copied()
    }

    pub(crate) fn is_alias(&self, loc: Loc) -> bool {
        self.alias_target(loc).is_some()
    }

    /// The copy whose `remote_id` names the Message that `loc` belongs to.
    pub(crate) fn canonical(&self, loc: Loc) -> Loc {
        self.alias_target(loc).unwrap_or(loc)
    }

    /// The aliases of a Message, in cursor order.
    pub(crate) fn aliases_of(&self, canonical: Loc) -> Vec<Loc> {
        self.folders
            .iter()
            .flat_map(|f| {
                f.aliases
                    .iter()
                    .filter(move |(_, c)| **c == canonical)
                    .map(move |(&uid, _)| Loc { folder: f.id, uid })
            })
            .collect()
    }

    /// The contract's IMAP `remote_id` of a copy (see [`parse_remote_id`]).
    pub(crate) fn remote_id(&self, loc: Loc) -> String {
        if let Some(id) = self
            .folder(loc.folder)
            .and_then(|f| f.gmail_ids.get(&loc.uid))
        {
            return crate::gmail::remote_id(*id);
        }
        let (path, uidvalidity) = self
            .folder(loc.folder)
            .map_or(("", 0), |f| (f.path.as_str(), f.uidvalidity));
        remote_id_of(path, uidvalidity, loc.uid)
    }

    /// The mailboxes that hold the Message: its own, then those of its aliases.
    pub(crate) fn paths(&self, canonical: Loc) -> Vec<String> {
        let mut paths: Vec<String> = Vec::new();
        for loc in std::iter::once(canonical).chain(self.aliases_of(canonical)) {
            if let Some(f) = self.folder(loc.folder)
                && !paths.contains(&f.path)
            {
                paths.push(f.path.clone());
            }
        }
        paths
    }

    /// Records a copy; `alias_of` names the Message's own copy when this is an alias.
    pub(crate) fn add(&mut self, loc: Loc, flags: Flags, alias_of: Option<Loc>) {
        if let Some(f) = self.folder_mut(loc.folder) {
            f.known.insert(loc.uid, flags);
            match alias_of {
                Some(c) if c != loc => {
                    f.aliases.insert(loc.uid, c);
                }
                _ => {
                    f.aliases.remove(&loc.uid);
                }
            }
        }
    }

    pub(crate) fn set_flags(&mut self, loc: Loc, flags: Flags) {
        if let Some(f) = self.folder_mut(loc.folder) {
            f.known.insert(loc.uid, flags);
        }
    }

    pub(crate) fn remove(&mut self, loc: Loc) {
        if let Some(f) = self.folder_mut(loc.folder) {
            f.known.remove(&loc.uid);
            f.gmail_ids.remove(&loc.uid);
            f.aliases.remove(&loc.uid);
        }
    }

    /// Makes `alias` the Message's own copy in place of `old` (which is gone), and points the
    /// other aliases at it.
    pub(crate) fn promote(&mut self, old: Loc, alias: Loc) {
        for f in &mut self.folders {
            for target in f.aliases.values_mut() {
                if *target == old {
                    *target = alias;
                }
            }
        }
        if let Some(f) = self.folder_mut(alias.folder) {
            f.aliases.remove(&alias.uid);
        }
    }
}

/// The contract's IMAP `remote_id`: `"<mailbox>/<uidvalidity>:<uid>"`.
pub(crate) fn remote_id_of(path: &str, uidvalidity: u32, uid: u32) -> String {
    format!("{path}/{uidvalidity}:{uid}")
}

/// Reads a `remote_id`: `"<mailbox>/<uidvalidity>:<uid>"`. The mailbox is its path (the
/// Folder's `remote_id`), so an action can open it without the cursor; a path can hold `/`,
/// the numbers cannot, so the last `/` ends the path.
pub(crate) fn parse_remote_id(remote_id: &str) -> Option<(&str, u32, u32)> {
    let (path, numbers) = remote_id.rsplit_once('/')?;
    let (uidvalidity, uid) = numbers.split_once(':')?;
    Some((path, uidvalidity.parse().ok()?, uid.parse().ok()?))
}

fn mask(flags: Flags) -> u8 {
    u8::from(flags.seen)
        | u8::from(flags.starred) << 1
        | u8::from(flags.answered) << 2
        | u8::from(flags.draft) << 3
}

fn from_mask(mask: u8) -> Flags {
    Flags {
        seen: mask & 1 != 0,
        starred: mask & 2 != 0,
        answered: mask & 4 != 0,
        draft: mask & 8 != 0,
    }
}

#[derive(Serialize, Deserialize)]
struct Wire {
    v: u32,
    next: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    window_days: Option<u32>,
    folders: Vec<WireFolder>,
}

#[derive(Serialize, Deserialize)]
struct WireFolder {
    id: u32,
    path: String,
    uidvalidity: u32,
    modseq: u64,
    uidnext: u32,
    below: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    exists: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    checked: Option<u64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    gmail_ids: BTreeMap<u32, u64>,
    flags: BTreeMap<u8, String>,
    aliases: Vec<[u32; 3]>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_the_cursor_text() {
        let mut state = State::default();
        let inbox = state.add_folder("INBOX", 7, 120, 1);
        let archive = state.add_folder("Archive", 9, 0, 300);
        let seen = Flags {
            seen: true,
            ..Flags::default()
        };
        let message = Loc {
            folder: inbox,
            uid: 41,
        };
        state.add(
            Loc {
                folder: inbox,
                uid: 40,
            },
            seen,
            None,
        );
        state.add(message, Flags::default(), None);
        state.add(
            Loc {
                folder: archive,
                uid: 305,
            },
            seen,
            Some(message),
        );

        let cursor = state.encode();
        let back = State::decode(&cursor).unwrap();
        assert_eq!(back.encode(), cursor);
        assert_eq!(back.paths(message), ["INBOX", "Archive"]);
        assert_eq!(back.remote_id(message), "INBOX/7:41");
        assert_eq!(
            parse_remote_id("Work/Travel/7:41"),
            Some(("Work/Travel", 7, 41))
        );
        assert_eq!(parse_remote_id("7:41"), None);
        assert_eq!(parse_remote_id("INBOX/7:x"), None);
        assert_eq!(
            back.canonical(Loc {
                folder: archive,
                uid: 305
            }),
            message
        );
        assert_eq!(back.by_path("Archive").unwrap().below, 300);
        assert!(
            cursor.0.contains(r#""flags":{"0":"41","1":"40"}"#),
            "{}",
            cursor.0
        );
    }

    #[test]
    fn promotes_an_alias() {
        let mut state = State::default();
        let a = state.add_folder("A", 1, 0, 1);
        let b = state.add_folder("B", 2, 0, 1);
        let old = Loc { folder: a, uid: 1 };
        let (x, y) = (Loc { folder: b, uid: 5 }, Loc { folder: b, uid: 6 });
        state.add(old, Flags::default(), None);
        state.add(x, Flags::default(), Some(old));
        state.add(y, Flags::default(), Some(old));
        state.remove(old);
        state.promote(old, x);
        assert!(!state.is_alias(x));
        assert_eq!(state.canonical(y), x);
        assert_eq!(state.aliases_of(x), [y]);
    }

    #[test]
    fn refuses_other_text() {
        assert!(State::decode(&SyncCursor("full:123".into())).is_none());
        assert!(State::decode(&SyncCursor(r#"{"v":2,"next":0,"folders":[]}"#.into())).is_none());
    }
}
