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
//! Also `message_ids` (UID to a fixed-size hash of the Message-ID, so a Message-ID search can
//! be answered from the cursor) and `ids_indexed` (every known UID of the mailbox was checked
//! for one); both are optional, so an older cursor still decodes and the version stays 1.
//! A cursor from the text-id draft stores the Message-ID itself: it is hashed on decode, and
//! the next save writes the hash. A saved index is a compact string (`c1:` plus base64);
//! an older cursor's JSON object of numbers, text ids, or null still decodes.
//! `id_after` is the last UID a backfill step tried, so a later step can pass UIDs that
//! did not answer. Those UIDs are listed in `id_defer` and skipped until a small rotating
//! retry (`id_retry`), so one mailbox of failures does not fill every later step.
//! An expunged UID, or one that now has a stored Message-ID, leaves that list. An empty
//! list clears `id_retry`.
//! `pending_deletes` and `pending_folders` are structural changes a search
//! learned and could not return; the next sync or folder open emits them.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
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
    /// Deletes a search (or a previous page) could not give the engine, with the Message
    /// that should gain the copy's folders.
    pub(crate) pending_deletes: Vec<PendingDelete>,
    /// Messages whose folder list changed and was not returned to the engine.
    pub(crate) pending_folders: Vec<Loc>,
    /// This process changed the index or a pending structural change. Not stored.
    pub(crate) dirty: bool,
}

/// A duplicate Message to delete once the engine can see a non-summary change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PendingDelete {
    pub(crate) remote_id: String,
    pub(crate) folder: u32,
    pub(crate) uid: u32,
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
    /// Hash of the Message-ID of a known copy, by UID. `None` means the UID was checked and
    /// has none (or is gone), so a partial backfill does not fetch it again. Absent means not
    /// checked yet. Lets a Message-ID search be answered from the cursor instead of the server.
    pub(crate) message_ids: BTreeMap<u32, Option<u64>>,
    /// True once every known UID of the mailbox has been checked for a Message-ID.
    /// A new mailbox starts true: it is empty, and each later copy records its id.
    /// An older cursor omits the field and decodes false, so it is backfilled once.
    pub(crate) ids_indexed: bool,
    /// The last UID a backfill step tried. The next step starts after it, so UIDs that
    /// did not answer do not sit at the front of every later step. 0 means start at the
    /// lowest UID. Omitted from older cursors.
    pub(crate) id_after: u32,
    /// UIDs whose Message-ID fetch did not answer. The main walk skips them. A later
    /// step retries a few, from `id_retry`, so the mailbox can still recover.
    /// An expunged UID, or one that now has a stored hash, is removed. An empty set
    /// clears `id_retry`.
    pub(crate) id_defer: BTreeSet<u32>,
    /// The last deferred UID a retry step probed. The next retry starts after it and
    /// wraps. Omitted from older cursors.
    pub(crate) id_retry: u32,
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
                message_ids: f.message_ids,
                ids_indexed: f.ids_indexed,
                id_after: f.id_after,
                id_defer: UidSet::parse(&f.id_defer)
                    .map(|set| set.iter().collect())
                    .unwrap_or_default(),
                id_retry: f.id_retry,
                known,
                aliases,
            });
        }
        Some(Self {
            folders,
            next_id: wire.next,
            window_days: wire.window_days,
            pending_deletes: wire.pending_deletes,
            pending_folders: wire
                .pending_folders
                .into_iter()
                .map(|[folder, uid]| Loc { folder, uid })
                .collect(),
            dirty: false,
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
                    message_ids: f.message_ids.clone(),
                    ids_indexed: f.ids_indexed,
                    id_after: f.id_after,
                    id_defer: f.id_defer.iter().copied().collect::<UidSet>().to_string(),
                    id_retry: f.id_retry,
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
            pending_deletes: self.pending_deletes.clone(),
            pending_folders: self
                .pending_folders
                .iter()
                .map(|loc| [loc.folder, loc.uid])
                .collect(),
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
    /// waits. The Message-ID index starts complete, because there is nothing to index;
    /// only a mailbox decoded from an older cursor needs a backfill.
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
            message_ids: BTreeMap::new(),
            ids_indexed: true,
            id_after: 0,
            id_defer: BTreeSet::new(),
            id_retry: 0,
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
    ///
    /// A copy learned after a merge can point at the temporary duplicate, which already
    /// points at the older Message. Follow that chain. A cycle stops after a few hops.
    pub(crate) fn canonical(&self, mut loc: Loc) -> Loc {
        for _ in 0..32 {
            match self.alias_target(loc) {
                Some(next) if next != loc => loc = next,
                _ => return loc,
            }
        }
        loc
    }

    /// The aliases of a Message, in cursor order.
    ///
    /// A copy that points at another alias of this Message is included. The temporary
    /// duplicate and a third copy learned later are one Message.
    pub(crate) fn aliases_of(&self, canonical: Loc) -> Vec<Loc> {
        let root = self.canonical(canonical);
        let locs: Vec<Loc> = self
            .folders
            .iter()
            .flat_map(|folder| {
                folder.aliases.keys().map(move |&uid| Loc {
                    folder: folder.id,
                    uid,
                })
            })
            .collect();
        locs.into_iter()
            .filter(|loc| *loc != root && self.canonical(*loc) == root)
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
        let canonical = self.canonical(canonical);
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
    ///
    /// The target is resolved first. A third copy learned after the temporary duplicate
    /// was merged must point at the older Message, not at that duplicate.
    pub(crate) fn add(&mut self, loc: Loc, flags: Flags, alias_of: Option<Loc>) {
        let alias_of = alias_of
            .map(|target| self.canonical(target))
            .filter(|target| *target != loc);
        if let Some(f) = self.folder_mut(loc.folder) {
            f.known.insert(loc.uid, flags);
            match alias_of {
                Some(target) => {
                    f.aliases.insert(loc.uid, target);
                }
                None => {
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
            f.message_ids.remove(&loc.uid);
            f.aliases.remove(&loc.uid);
            drop_deferred_uid(f, loc.uid);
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
        // The promoted copy takes over the Message-ID of the copy it replaces.
        // A checked-empty entry is not an id, so it does not block the one being promoted.
        let id = self
            .folder(old.folder)
            .and_then(|f| f.message_ids.get(&old.uid).copied())
            .flatten();
        if let Some(f) = self.folder_mut(alias.folder) {
            f.aliases.remove(&alias.uid);
            if let Some(id) = id
                && f.message_ids.get(&alias.uid).copied().flatten().is_none()
            {
                f.message_ids.insert(alias.uid, Some(id));
            }
        }
        if let Some(f) = self.folder_mut(old.folder) {
            f.message_ids.remove(&old.uid);
        }
    }

    /// The stored hash of the Message-ID, when this copy has one.
    #[cfg(test)]
    pub(crate) fn id_hash(&self, loc: Loc) -> Option<u64> {
        self.folder(loc.folder)?
            .message_ids
            .get(&loc.uid)
            .copied()
            .flatten()
    }

    /// Records the Message-ID of a copy. Ids that are not printable ASCII are not stored:
    /// the lookup never matches them, same as a `HEADER Message-ID` search.
    pub(crate) fn set_message_id(&mut self, loc: Loc, message_id: &str) {
        if !is_searchable_message_id(message_id) {
            return;
        }
        let hash = hash_message_id(message_id);
        let changed = {
            let Some(folder) = self.folder_mut(loc.folder) else {
                return;
            };
            let changed = if folder.message_ids.get(&loc.uid).copied().flatten() == Some(hash) {
                false
            } else {
                folder.message_ids.insert(loc.uid, Some(hash));
                true
            };
            // Already stored or just stored: either way the UID is no longer deferred.
            drop_deferred_uid(folder, loc.uid);
            changed
        };
        if changed {
            self.dirty = true;
        }
    }

    /// Marks a UID checked when it has no Message-ID, or it is gone. A later backfill skips it.
    /// An id already stored is left in place: a missing header is not proof the id is gone.
    pub(crate) fn mark_id_checked(&mut self, loc: Loc) {
        if let Some(f) = self.folder_mut(loc.folder) {
            f.message_ids.entry(loc.uid).or_insert(None);
        }
    }

    /// Drops a stored Message-ID after the UID was confirmed absent.
    ///
    /// The UID stays in `known` so the next scan of the mailbox still reports the delete.
    /// A folder that is still being indexed keeps a checked-empty entry, so the backfill
    /// does not fetch the UID again. An indexed folder just drops the entry.
    pub(crate) fn forget_message_id(&mut self, loc: Loc) {
        let indexed = self.folder(loc.folder).is_some_and(|f| f.ids_indexed);
        let Some(folder) = self.folder_mut(loc.folder) else {
            return;
        };
        let stored = folder.message_ids.get(&loc.uid).copied();
        if !matches!(stored, Some(Some(_))) {
            return;
        }
        if indexed {
            folder.message_ids.remove(&loc.uid);
        } else {
            folder.message_ids.insert(loc.uid, None);
        }
        self.dirty = true;
    }

    /// The first known copy of `message_id` in one mailbox, in UID order.
    ///
    /// Callers walk mailboxes in list order and keep the first hit, which is what the
    /// old server search did. An alias is a fine answer: [`State::canonical`] follows it.
    /// Sync builds one [`State::id_index`] per mailbox instead of calling this per id.
    #[cfg(test)]
    pub(crate) fn known_copy_in(&self, folder: u32, message_id: &str) -> Option<Loc> {
        if !is_searchable_message_id(message_id) {
            return None;
        }
        let hash = hash_message_id(message_id);
        self.id_index(folder)
            .get(&hash)
            .and_then(|locs| locs.first().copied())
    }

    /// Every known UID for each stored Message-ID hash, in UID order.
    ///
    /// One map per lookup, so a folder is scanned once instead of once per id. Callers
    /// that only need one copy take the first. An existence check tries every UID: the
    /// lowest can be gone while a later copy of the same id is still in the mailbox.
    pub(crate) fn id_index(&self, folder: u32) -> HashMap<u64, Vec<Loc>> {
        let Some(f) = self.folder(folder) else {
            return HashMap::new();
        };
        let mut index: HashMap<u64, Vec<Loc>> = HashMap::with_capacity(f.message_ids.len());
        for (&uid, id) in &f.message_ids {
            let Some(hash) = *id else { continue };
            if f.known.contains_key(&uid) {
                index
                    .entry(hash)
                    .or_default()
                    .push(Loc { folder: f.id, uid });
            }
        }
        index
    }

    /// Distinct Messages that already have this hash on a known copy.
    pub(crate) fn canonicals_with_id(&self, hash: u64) -> Vec<Loc> {
        let mut out = Vec::new();
        for folder in &self.folders {
            for (&uid, id) in &folder.message_ids {
                if *id != Some(hash) || !folder.known.contains_key(&uid) {
                    continue;
                }
                let canonical = self.canonical(Loc {
                    folder: folder.id,
                    uid,
                });
                if !out.contains(&canonical) {
                    out.push(canonical);
                }
            }
        }
        out
    }

    /// Makes every copy of `duplicate` an alias of `survivor`. `survivor` keeps its remote id.
    pub(crate) fn merge_into(&mut self, duplicate: Loc, survivor: Loc) {
        let survivor = self.canonical(survivor);
        let duplicate = self.canonical(duplicate);
        if duplicate == survivor || !self.is_known(duplicate) || !self.is_known(survivor) {
            return;
        }
        // A copy may point at the duplicate through another alias. Retarget those too,
        // or the chain still names the temporary Message.
        let retarget: Vec<Loc> = {
            let locs: Vec<Loc> = self
                .folders
                .iter()
                .flat_map(|folder| {
                    folder.aliases.keys().map(move |&uid| Loc {
                        folder: folder.id,
                        uid,
                    })
                })
                .collect();
            locs.into_iter()
                .filter(|loc| self.canonical(*loc) == duplicate)
                .collect()
        };
        for loc in retarget {
            if let Some(folder) = self.folder_mut(loc.folder) {
                folder.aliases.insert(loc.uid, survivor);
            }
        }
        if let Some(folder) = self.folder_mut(duplicate.folder) {
            folder.aliases.insert(duplicate.uid, survivor);
        }
        self.dirty = true;
    }

    /// Remembers a delete the caller cannot return yet, and a folder refresh for its survivor.
    ///
    /// The remote id that still names the survivor is not a delete. A later merge can make
    /// an id that was already stashed into that name; that stash is dropped.
    pub(crate) fn remember_delete(&mut self, remote_id: String, survivor: Loc) {
        let survivor = self.canonical(survivor);
        let survivor_id = self.remote_id(survivor);
        let dropped = self
            .pending_deletes
            .iter()
            .any(|pending| pending.remote_id == survivor_id);
        self.pending_deletes
            .retain(|pending| pending.remote_id != survivor_id);
        if dropped {
            self.dirty = true;
        }
        if remote_id == survivor_id {
            self.remember_folders(survivor);
            return;
        }
        if self
            .pending_deletes
            .iter()
            .any(|pending| pending.remote_id == remote_id)
        {
            self.remember_folders(survivor);
            return;
        }
        self.pending_deletes.push(PendingDelete {
            remote_id,
            folder: survivor.folder,
            uid: survivor.uid,
        });
        self.remember_folders(survivor);
    }

    /// Remembers that `loc`'s Message changed folders, when this call will not emit that.
    pub(crate) fn remember_folders(&mut self, loc: Loc) {
        let loc = self.canonical(loc);
        if !self.pending_folders.contains(&loc) {
            self.pending_folders.push(loc);
            self.dirty = true;
        }
    }

    /// Structural changes stashed by search. The caller emits them and drops the stash.
    pub(crate) fn take_pending(&mut self) -> (Vec<PendingDelete>, Vec<Loc>) {
        (
            std::mem::take(&mut self.pending_deletes),
            std::mem::take(&mut self.pending_folders),
        )
    }

    pub(crate) fn clear_pending(&mut self) {
        self.pending_deletes.clear();
        self.pending_folders.clear();
    }

    /// Up to `limit` known UIDs with no stored Message-ID, starting after `after` and
    /// wrapping to the front. Deferred UIDs are left for [`Self::next_deferred`].
    /// Empty once the mailbox is indexed or only deferred UIDs remain.
    pub(crate) fn next_unindexed(&self, folder: u32, after: u32, limit: usize) -> Vec<u32> {
        if limit == 0 {
            return Vec::new();
        }
        let Some(mailbox) = self.folder(folder) else {
            return Vec::new();
        };
        if mailbox.ids_indexed {
            return Vec::new();
        }
        let uids: Vec<u32> = mailbox
            .known
            .keys()
            .copied()
            .filter(|uid| !mailbox.message_ids.contains_key(uid) && !mailbox.id_defer.contains(uid))
            .collect();
        rotate_after(&uids, after, limit)
    }

    /// Records UIDs whose Message-ID fetch did not answer, so the next step can pass them.
    pub(crate) fn defer_ids(&mut self, folder: u32, uids: &[u32]) {
        let Some(folder) = self.folder_mut(folder) else {
            return;
        };
        folder.id_defer.extend(uids.iter().copied());
    }

    /// Drops deferred UIDs that have since been answered.
    pub(crate) fn forget_deferred(&mut self, folder: u32, uids: impl IntoIterator<Item = u32>) {
        let Some(folder) = self.folder_mut(folder) else {
            return;
        };
        for uid in uids {
            folder.id_defer.remove(&uid);
        }
    }

    /// Forgets every deferred UID. The mailbox answered a retry, so the rest use the normal walk.
    pub(crate) fn clear_deferred(&mut self, folder: u32) {
        if let Some(folder) = self.folder_mut(folder) {
            folder.id_defer.clear();
            folder.id_retry = 0;
        }
    }

    pub(crate) fn set_id_retry(&mut self, folder: u32, uid: u32) {
        if let Some(folder) = self.folder_mut(folder) {
            folder.id_retry = uid;
        }
    }

    /// Whether a retry still owes this mailbox a probe. Checked before this step defers new UIDs.
    pub(crate) fn has_deferred(&self, folder: u32) -> bool {
        self.folder(folder).is_some_and(|mailbox| {
            mailbox.id_defer.iter().any(|uid| {
                mailbox.known.contains_key(uid) && !mailbox.message_ids.contains_key(uid)
            })
        })
    }

    /// Up to `limit` deferred UIDs that are still unanswered, starting after `after` and wrapping.
    pub(crate) fn next_deferred(&self, folder: u32, after: u32, limit: usize) -> Vec<u32> {
        if limit == 0 {
            return Vec::new();
        }
        let Some(mailbox) = self.folder(folder) else {
            return Vec::new();
        };
        let uids: Vec<u32> = mailbox
            .id_defer
            .iter()
            .copied()
            .filter(|uid| mailbox.known.contains_key(uid) && !mailbox.message_ids.contains_key(uid))
            .collect();
        rotate_after(&uids, after, limit)
    }

    pub(crate) fn set_id_after(&mut self, folder: u32, uid: u32) {
        if let Some(folder) = self.folder_mut(folder) {
            folder.id_after = uid;
        }
    }

    /// Known UIDs of a mailbox that the index has no Message-ID for; empty once the
    /// mailbox is indexed, so the backfill runs once.
    pub(crate) fn unindexed_uids(&self, folder: u32) -> Vec<u32> {
        self.folder(folder).map_or_else(Vec::new, |f| {
            if f.ids_indexed {
                return Vec::new();
            }
            f.known
                .keys()
                .filter(|uid| !f.message_ids.contains_key(uid))
                .copied()
                .collect()
        })
    }

    /// Marks a mailbox indexed after its Message-IDs have been fetched.
    /// Checked-empty entries exist only so a partial backfill can resume; the flag covers them.
    pub(crate) fn mark_ids_indexed(&mut self, folder: u32) {
        if let Some(f) = self.folder_mut(folder) {
            f.ids_indexed = true;
            f.id_after = 0;
            f.id_retry = 0;
            f.id_defer.clear();
            f.message_ids.retain(|_, id| id.is_some());
        }
    }
}

/// Drops one UID from the defer list. The retry cursor exists only while that list does.
fn drop_deferred_uid(folder: &mut FolderState, uid: u32) {
    if folder.id_defer.remove(&uid) && folder.id_defer.is_empty() {
        folder.id_retry = 0;
    }
}

/// `uids` in UID order, starting at the first UID above `after`, then wrapping.
fn rotate_after(uids: &[u32], after: u32, limit: usize) -> Vec<u32> {
    if uids.is_empty() || limit == 0 {
        return Vec::new();
    }
    let start = uids.iter().position(|uid| *uid > after).unwrap_or(0);
    let mut ordered = Vec::with_capacity(limit.min(uids.len()));
    ordered.extend(uids.iter().skip(start).copied());
    ordered.extend(uids.iter().take(start).copied());
    ordered.truncate(limit);
    ordered
}

/// `HEADER Message-ID` search only accepts printable ASCII. Other ids stay unmatched.
pub(crate) fn is_searchable_message_id(id: &str) -> bool {
    id.bytes().all(|b| (0x20..0x7f).contains(&b))
}

/// First 8 bytes of SHA-256, big-endian. Fixed size, so a long Message-ID cannot grow the cursor.
pub(crate) fn hash_message_id(id: &str) -> u64 {
    let digest = ring::digest::digest(&ring::digest::SHA256, id.as_bytes());
    u64::from_be_bytes(
        digest.as_ref()[..8]
            .try_into()
            .expect("SHA-256 is 32 bytes"),
    )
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pending_deletes: Vec<PendingDelete>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pending_folders: Vec<[u32; 2]>,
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
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        serialize_with = "ser_message_ids",
        deserialize_with = "de_message_ids"
    )]
    message_ids: BTreeMap<u32, Option<u64>>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    ids_indexed: bool,
    #[serde(default, skip_serializing_if = "u32_is_zero")]
    id_after: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    id_defer: String,
    #[serde(default, skip_serializing_if = "u32_is_zero")]
    id_retry: u32,
    flags: BTreeMap<u8, String>,
    aliases: Vec<[u32; 3]>,
}

fn u32_is_zero(value: &u32) -> bool {
    *value == 0
}

/// Compact form: `c1:` plus base64 of UID deltas and hashes. An older cursor is a JSON
/// object (number, searchable Message-ID text, or null) and still decodes.
fn ser_message_ids<S>(ids: &BTreeMap<u32, Option<u64>>, serializer: S) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    serializer.serialize_str(&encode_message_ids(ids))
}

fn encode_message_ids(ids: &BTreeMap<u32, Option<u64>>) -> String {
    let mut raw = Vec::with_capacity(ids.len().saturating_mul(10));
    let mut prev = 0u32;
    for (&uid, id) in ids {
        push_varint(&mut raw, uid.wrapping_sub(prev));
        prev = uid;
        match id {
            None => raw.push(0),
            Some(hash) => {
                raw.push(1);
                raw.extend_from_slice(&hash.to_be_bytes());
            }
        }
    }
    format!("c1:{}", BASE64.encode(raw))
}

fn push_varint(out: &mut Vec<u8>, mut value: u32) {
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if value == 0 {
            break;
        }
    }
}

fn de_message_ids<'de, D>(deserializer: D) -> Result<BTreeMap<u32, Option<u64>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    match value {
        serde_json::Value::String(text) => {
            decode_message_ids(&text).map_err(serde::de::Error::custom)
        }
        serde_json::Value::Object(map) => Ok(decode_message_id_object(map)),
        _ => Ok(BTreeMap::new()),
    }
}

fn decode_message_id_object(
    map: serde_json::Map<String, serde_json::Value>,
) -> BTreeMap<u32, Option<u64>> {
    let mut out = BTreeMap::new();
    for (key, value) in map {
        let Ok(uid) = key.parse::<u32>() else {
            continue;
        };
        match value {
            serde_json::Value::Number(number) => {
                if let Some(hash) = number.as_u64() {
                    out.insert(uid, Some(hash));
                }
            }
            serde_json::Value::String(text) if is_searchable_message_id(&text) => {
                out.insert(uid, Some(hash_message_id(&text)));
            }
            serde_json::Value::Null => {
                out.insert(uid, None);
            }
            _ => {}
        }
    }
    out
}

fn decode_message_ids(text: &str) -> Result<BTreeMap<u32, Option<u64>>, String> {
    let Some(encoded) = text.strip_prefix("c1:") else {
        return Err("message id index is not c1".into());
    };
    let raw = BASE64
        .decode(encoded)
        .map_err(|_| "message id index is not base64".to_owned())?;
    let mut out = BTreeMap::new();
    let mut i = 0;
    let mut prev = 0u32;
    while i < raw.len() {
        let (delta, next) = take_varint(&raw, i)?;
        i = next;
        let uid = prev.wrapping_add(delta);
        prev = uid;
        let tag = *raw.get(i).ok_or("message id index ended early")?;
        i += 1;
        let id = match tag {
            0 => None,
            1 => {
                let bytes: [u8; 8] = raw
                    .get(i..i + 8)
                    .ok_or("message id index ended early")?
                    .try_into()
                    .map_err(|_| "message id index ended early".to_owned())?;
                i += 8;
                Some(u64::from_be_bytes(bytes))
            }
            _ => return Err("message id index has a bad tag".into()),
        };
        out.insert(uid, id);
    }
    Ok(out)
}

fn take_varint(raw: &[u8], mut i: usize) -> Result<(u32, usize), String> {
    let mut value = 0u32;
    let mut shift = 0;
    loop {
        let byte = *raw.get(i).ok_or("message id index ended early")?;
        i += 1;
        value |= u32::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok((value, i));
        }
        shift += 7;
        if shift > 28 {
            return Err("message id index has a bad uid".into());
        }
    }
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
        state.set_message_id(message, "m@example.com");
        state.set_message_id(
            Loc {
                folder: archive,
                uid: 305,
            },
            "m@example.com",
        );

        let cursor = state.encode();
        let back = State::decode(&cursor).unwrap();
        assert_eq!(back.encode(), cursor);
        assert!(cursor.0.starts_with(r#"{"v":1,"#), "{}", cursor.0);
        assert!(cursor.0.contains("\"ids_indexed\":true"), "{}", cursor.0);
        assert!(!cursor.0.contains("m@example.com"), "{}", cursor.0);
        assert_eq!(
            back.id_hash(message),
            Some(hash_message_id("m@example.com"))
        );
        assert!(back.folder(inbox).unwrap().ids_indexed);
        assert!(back.unindexed_uids(inbox).is_empty());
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
        state.set_message_id(old, "m@example.com");
        // remove() clears the Message-ID. promote() has to copy it first, which is
        // the order resolve_gone uses, or the survivor cannot be found later.
        state.promote(old, x);
        state.remove(old);
        assert!(!state.is_alias(x));
        assert_eq!(state.canonical(y), x);
        assert_eq!(state.aliases_of(x), [y]);
        assert_eq!(state.id_hash(x), Some(hash_message_id("m@example.com")));
        assert!(state.id_hash(old).is_none());
        assert_eq!(state.known_copy_in(b, "m@example.com"), Some(x));
        assert!(state.known_copy_in(a, "m@example.com").is_none());
    }

    #[test]
    fn a_third_copy_points_at_the_older_message_not_the_temporary_duplicate() {
        let mut state = State::default();
        let inbox = state.add_folder("INBOX", 101, 0, 202);
        let archive = state.add_folder("Archive", 102, 0, 2);
        let sent = state.add_folder("Sent", 103, 0, 2);
        let older = Loc {
            folder: inbox,
            uid: 201,
        };
        let temporary = Loc {
            folder: archive,
            uid: 1,
        };
        let third = Loc {
            folder: sent,
            uid: 1,
        };
        state.add(older, Flags::default(), None);
        state.add(temporary, Flags::default(), None);
        state.add(temporary, Flags::default(), Some(older));
        // Search resolved this copy before the older id was stored, so the target it
        // passes is still the temporary duplicate.
        state.add(third, Flags::default(), Some(temporary));
        assert_eq!(state.canonical(third), older);
        assert_eq!(state.paths(older), ["INBOX", "Archive", "Sent"]);
        state.remember_delete(state.remote_id(older), temporary);
        assert!(
            state
                .pending_deletes
                .iter()
                .all(|pending| pending.remote_id != state.remote_id(older)),
            "{:?}",
            state.pending_deletes
        );
        state.remember_delete(state.remote_id(temporary), older);
        assert_eq!(
            state
                .pending_deletes
                .iter()
                .map(|pending| pending.remote_id.as_str())
                .collect::<Vec<_>>(),
            ["Archive/102:1"]
        );
    }

    #[test]
    fn promote_keeps_an_id_the_alias_already_has() {
        let mut state = State::default();
        let a = state.add_folder("A", 1, 0, 1);
        let b = state.add_folder("B", 2, 0, 1);
        let old = Loc { folder: a, uid: 1 };
        let alias = Loc { folder: b, uid: 5 };
        state.add(old, Flags::default(), None);
        state.add(alias, Flags::default(), Some(old));
        state.set_message_id(old, "old@example.com");
        state.set_message_id(alias, "kept@example.com");
        state.promote(old, alias);
        state.remove(old);
        assert_eq!(
            state.id_hash(alias),
            Some(hash_message_id("kept@example.com"))
        );
        assert_eq!(state.known_copy_in(b, "kept@example.com"), Some(alias));
    }

    #[test]
    fn remove_drops_the_message_id() {
        let mut state = State::default();
        let folder = state.add_folder("INBOX", 1, 0, 1);
        let loc = Loc { folder, uid: 4 };
        state.add(loc, Flags::default(), None);
        state.set_message_id(loc, "m@example.com");
        state.remove(loc);
        assert!(state.id_hash(loc).is_none());
        assert!(!state.is_known(loc));
        assert!(state.known_copy_in(folder, "m@example.com").is_none());
    }

    #[test]
    fn a_new_folder_starts_indexed() {
        let mut state = State::default();
        let folder = state.add_folder("INBOX", 1, 0, 1);
        assert!(state.folder(folder).unwrap().ids_indexed);
        state.add(Loc { folder, uid: 3 }, Flags::default(), None);
        // No Message-ID was stored. The folder is still indexed, so it is not fetched again.
        assert!(state.unindexed_uids(folder).is_empty());
    }

    #[test]
    fn an_old_cursor_decodes_without_a_message_id_index() {
        let cursor = SyncCursor(
            r#"{"v":1,"next":2,"folders":[{"id":1,"path":"INBOX","uidvalidity":7,"modseq":0,"uidnext":42,"below":1,"flags":{"0":"41"},"aliases":[]}]}"#
                .into(),
        );
        let state = State::decode(&cursor).unwrap();
        let folder = state.by_path("INBOX").unwrap();
        assert!(!folder.ids_indexed);
        assert!(folder.message_ids.is_empty());
        assert!(folder.id_defer.is_empty());
        assert_eq!(folder.id_retry, 0);
        assert!(state.is_known(Loc {
            folder: folder.id,
            uid: 41
        }));
        assert_eq!(state.unindexed_uids(folder.id), vec![41]);
    }

    #[test]
    fn known_copy_in_is_per_folder_and_uid_order() {
        let mut state = State::default();
        let inbox = state.add_folder("INBOX", 1, 0, 1);
        let archive = state.add_folder("Archive", 2, 0, 1);
        let low = Loc {
            folder: inbox,
            uid: 2,
        };
        let high = Loc {
            folder: inbox,
            uid: 9,
        };
        let archived = Loc {
            folder: archive,
            uid: 1,
        };
        for loc in [high, low, archived] {
            state.add(loc, Flags::default(), None);
            state.set_message_id(loc, "m@example.com");
        }
        assert_eq!(state.known_copy_in(inbox, "m@example.com"), Some(low));
        assert_eq!(
            state.known_copy_in(archive, "m@example.com"),
            Some(archived)
        );
    }

    #[test]
    fn message_id_hash_is_the_sha256_prefix() {
        // First 8 bytes of SHA-256("m@example.com"), big-endian.
        assert_eq!(hash_message_id("m@example.com"), 5_232_839_321_474_662_727);
        assert_ne!(
            hash_message_id("m@example.com"),
            hash_message_id("other@example.com")
        );
        assert!(!is_searchable_message_id("caf\u{e9}@example.com"));
    }

    #[test]
    fn a_draft_cursor_with_text_ids_decodes_as_hashes() {
        let inbox = 1;
        let message = Loc {
            folder: inbox,
            uid: 41,
        };
        let draft = SyncCursor(
            r#"{"v":1,"next":2,"folders":[{"id":1,"path":"INBOX","uidvalidity":7,"modseq":0,"uidnext":42,"below":1,"flags":{"0":"41"},"aliases":[],"message_ids":{"41":"m@example.com"},"ids_indexed":true}]}"#
                .into(),
        );
        assert!(draft.0.contains("m@example.com"));
        let back = State::decode(&draft).unwrap();
        assert_eq!(
            back.id_hash(message),
            Some(hash_message_id("m@example.com"))
        );
        assert_eq!(back.known_copy_in(inbox, "m@example.com"), Some(message));
        assert!(back.folder(inbox).unwrap().ids_indexed);
        let again = back.encode();
        assert!(!again.0.contains("m@example.com"), "{}", again.0);
        assert_eq!(
            State::decode(&again).unwrap().id_hash(message),
            back.id_hash(message)
        );
    }

    #[test]
    fn an_older_number_index_decodes_and_keeps_every_uid() {
        let cursor = SyncCursor(
            r#"{"v":1,"next":2,"folders":[{"id":1,"path":"INBOX","uidvalidity":1,"modseq":0,"uidnext":3,"below":1,"flags":{"0":"1:2"},"aliases":[],"message_ids":{"1":5232839321474662727,"2":5232839321474662727},"ids_indexed":true}]}"#
                .into(),
        );
        let state = State::decode(&cursor).unwrap();
        let locs = state.id_index(1).remove(&hash_message_id("m@example.com"));
        assert_eq!(
            locs,
            Some(vec![Loc { folder: 1, uid: 1 }, Loc { folder: 1, uid: 2 },])
        );
        assert_eq!(
            state.known_copy_in(1, "m@example.com"),
            Some(Loc { folder: 1, uid: 1 })
        );
        let again = state.encode();
        assert!(!again.0.contains("\"message_ids\":{"), "{}", again.0);
        assert_eq!(
            State::decode(&again).unwrap().id_index(1),
            state.id_index(1)
        );
    }

    #[test]
    fn a_large_index_is_smaller_than_a_json_object() {
        let mut state = State::default();
        let folder = state.add_folder("INBOX", 1, 0, 1);
        {
            let mailbox = state.folder_mut(folder).unwrap();
            for uid in 1..=70_000 {
                mailbox.known.insert(uid, Flags::default());
                mailbox.message_ids.insert(uid, Some(u64::from(uid)));
            }
        }
        let cursor = state.encode();
        // A JSON object of 70,000 numbers is about 2 MB. The compact form stays under 1.3 MB.
        assert!(
            cursor.0.len() < 1_300_000,
            "cursor is {} bytes",
            cursor.0.len()
        );
        let back = State::decode(&cursor).unwrap();
        assert_eq!(back.folder(folder).unwrap().message_ids.len(), 70_000);
        assert_eq!(
            back.id_hash(Loc {
                folder,
                uid: 70_000
            }),
            Some(70_000)
        );
        assert_eq!(back.id_hash(Loc { folder, uid: 1 }), Some(1));
    }

    #[test]
    fn a_non_ascii_id_is_not_stored_or_matched() {
        let mut state = State::default();
        let folder = state.add_folder("INBOX", 1, 0, 1);
        let loc = Loc { folder, uid: 4 };
        state.add(loc, Flags::default(), None);
        state.set_message_id(loc, "caf\u{e9}@example.com");
        assert!(state.id_hash(loc).is_none());
        assert!(
            state
                .known_copy_in(folder, "caf\u{e9}@example.com")
                .is_none()
        );
    }

    #[test]
    fn a_checked_uid_with_no_id_is_skipped_until_the_folder_is_indexed() {
        let mut state = State::default();
        let folder = state.add_folder("INBOX", 1, 0, 1);
        state.folder_mut(folder).unwrap().ids_indexed = false;
        let kept = Loc { folder, uid: 4 };
        let none = Loc { folder, uid: 5 };
        state.add(kept, Flags::default(), None);
        state.add(none, Flags::default(), None);
        state.set_message_id(kept, "m@example.com");
        state.mark_id_checked(none);
        assert_eq!(state.unindexed_uids(folder), Vec::<u32>::new());
        let cursor = state.encode();
        assert!(cursor.0.contains("\"c1:"), "{}", cursor.0);
        let back = State::decode(&cursor).unwrap();
        assert_eq!(back.unindexed_uids(folder), Vec::<u32>::new());
        assert_eq!(back.id_hash(kept), Some(hash_message_id("m@example.com")));
        assert_eq!(
            back.folder(folder).unwrap().message_ids.get(&none.uid),
            Some(&None)
        );
        let mut done = back;
        done.mark_ids_indexed(folder);
        let saved = done.encode();
        let saved = State::decode(&saved).unwrap();
        assert_eq!(saved.id_hash(kept), Some(hash_message_id("m@example.com")));
        assert!(
            !saved
                .folder(folder)
                .unwrap()
                .message_ids
                .contains_key(&none.uid)
        );
        assert!(saved.unindexed_uids(folder).is_empty());
    }

    #[test]
    fn deferred_uids_are_skipped_until_a_later_retry_and_round_trip() {
        let mut state = State::default();
        let folder = state.add_folder("INBOX", 1, 0, 1);
        state.folder_mut(folder).unwrap().ids_indexed = false;
        for uid in 1..=5 {
            state.add(Loc { folder, uid }, Flags::default(), None);
        }
        state.defer_ids(folder, &[1, 2, 3, 4]);
        state.set_id_retry(folder, 2);
        assert_eq!(state.next_unindexed(folder, 0, 10), vec![5]);
        assert_eq!(state.next_deferred(folder, 0, 2), vec![1, 2]);
        assert_eq!(state.next_deferred(folder, 2, 2), vec![3, 4]);
        assert_eq!(state.next_deferred(folder, 4, 2), vec![1, 2]);
        let cursor = state.encode();
        assert!(cursor.0.starts_with(r#"{"v":1,"#), "{}", cursor.0);
        assert!(cursor.0.contains(r#""id_defer":"1:4""#), "{}", cursor.0);
        assert!(cursor.0.contains(r#""id_retry":2"#), "{}", cursor.0);
        let back = State::decode(&cursor).unwrap();
        assert_eq!(back.next_unindexed(folder, 0, 10), vec![5]);
        assert_eq!(back.next_deferred(folder, 2, 2), vec![3, 4]);
        assert_eq!(back.folder(folder).unwrap().id_retry, 2);
        assert_eq!(back.encode(), cursor);
    }

    #[test]
    fn expunged_and_learned_uids_leave_id_defer() {
        let mut state = State::default();
        let folder = state.add_folder("INBOX", 1, 0, 1);
        state.folder_mut(folder).unwrap().ids_indexed = false;
        for uid in 1..=5 {
            state.add(Loc { folder, uid }, Flags::default(), None);
        }
        state.defer_ids(folder, &[1, 2, 3, 4, 5]);
        state.set_id_retry(folder, 5);
        state.remove(Loc { folder, uid: 1 });
        state.remove(Loc { folder, uid: 2 });
        state.set_message_id(Loc { folder, uid: 3 }, "m@example.com");
        let mailbox = state.folder(folder).unwrap();
        assert_eq!(mailbox.id_defer, BTreeSet::from([4, 5]));
        assert_eq!(
            mailbox.id_retry, 5,
            "a partial prune reset the retry cursor"
        );
        assert!(state.id_hash(Loc { folder, uid: 3 }).is_some());
        assert!(!state.is_known(Loc { folder, uid: 1 }));
        assert_eq!(state.next_deferred(folder, 0, 10), vec![4, 5]);
        let encoded = state.encode();
        assert!(encoded.0.contains(r#""id_defer":"4:5""#), "{}", encoded.0);
        assert!(encoded.0.contains(r#""id_retry":5"#), "{}", encoded.0);
        let back = State::decode(&encoded).unwrap();
        assert_eq!(
            back.folder(folder).unwrap().id_defer,
            BTreeSet::from([4, 5])
        );

        // Learning the last deferred UIDs clears the retry cursor.
        state.set_message_id(Loc { folder, uid: 4 }, "n@example.com");
        state.set_message_id(Loc { folder, uid: 5 }, "o@example.com");
        assert!(state.folder(folder).unwrap().id_defer.is_empty());
        assert_eq!(state.folder(folder).unwrap().id_retry, 0);
        let encoded = state.encode();
        assert!(!encoded.0.contains("id_defer"), "{}", encoded.0);
        assert!(!encoded.0.contains("id_retry"), "{}", encoded.0);

        // The same hash, stored again, still leaves the defer list. Removing the
        // last deferred UID clears the retry cursor too.
        let mut state = State::default();
        let folder = state.add_folder("INBOX", 1, 0, 1);
        state.folder_mut(folder).unwrap().ids_indexed = false;
        for uid in 1..=2 {
            state.add(Loc { folder, uid }, Flags::default(), None);
        }
        state.set_message_id(Loc { folder, uid: 1 }, "same@example.com");
        state.defer_ids(folder, &[1, 2]);
        state.set_id_retry(folder, 2);
        state.set_message_id(Loc { folder, uid: 1 }, "same@example.com");
        assert_eq!(state.folder(folder).unwrap().id_defer, BTreeSet::from([2]));
        assert_eq!(state.folder(folder).unwrap().id_retry, 2);
        assert!(state.id_hash(Loc { folder, uid: 1 }).is_some());
        state.remove(Loc { folder, uid: 2 });
        assert!(state.folder(folder).unwrap().id_defer.is_empty());
        assert_eq!(state.folder(folder).unwrap().id_retry, 0);
        let encoded = state.encode();
        assert!(!encoded.0.contains("id_defer"), "{}", encoded.0);
        assert!(!encoded.0.contains("id_retry"), "{}", encoded.0);
    }

    #[test]
    fn refuses_other_text() {
        assert!(State::decode(&SyncCursor("full:123".into())).is_none());
        assert!(State::decode(&SyncCursor(r#"{"v":2,"next":0,"folders":[]}"#.into())).is_none());
    }
}
