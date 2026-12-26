//! `MailSource::sync` for IMAP. A first sync and a later one run the same steps; the cursor
//! (module `cursor`) says what is known.
//!
//! 1. LIST. A mailbox that is gone loses its copies.
//! 2. Each mailbox is examined. A changed UIDVALIDITY is [`Error::CursorExpired`]. A mailbox
//!    whose HIGHESTMODSEQ, UIDNEXT and message count did not change is skipped. For the UIDs
//!    at or above `below` the source finds changed flags, gone UIDs and new UIDs:
//!    QRESYNC: `UID FETCH below:* (UID FLAGS) (CHANGEDSINCE m VANISHED)`;
//!    CONDSTORE: the same without VANISHED, and `UID SEARCH UID below:*` for gone and new UIDs;
//!    else: `UID FETCH below:* (UID FLAGS)` and a diff with the known UIDs and flags.
//!    Under `below`, a window of the newest waiting UIDs is read with INTERNALDATE and size.
//! 3. Gone copies: a gone alias changes its Message's Folders; a gone Message with an alias
//!    left becomes `Deleted` plus `New` for the alias, which then names the Message.
//!    When that promoted copy is merged into an older Message on the same page, it is not
//!    announced again: announcing it would put the deleted row back.
//! 4. The newest waiting messages across all mailboxes (by INTERNALDATE) are fetched: at most
//!    `limit` sets of headers, flags, sizes and dates.
//! 5. Copies of them that the source already knows are found by Message-ID from the cursor
//!    (each mailbox maps UID to a hash of the Message-ID). An older cursor is backfilled in
//!    steps of at most [`ID_STEP_UIDS`] UIDs per `sync` call, by fetching
//!    `HEADER.FIELDS (MESSAGE-ID)`. Folder open and search do not run that backfill.
//!    A new copy is saved immediately. While the index is unfinished, that copy can be its
//!    own Message until a later backfill, folder open, or search learns the same id on an
//!    older copy and merges the two. The older Message keeps its remote id; the temporary
//!    one is deleted. A pending delete whose remote id is the one that still names that
//!    Message is dropped, including when search learned a third copy against the temporary
//!    duplicate. If that survivor is expunged on the page that emits the pending delete,
//!    the promoted copy keeps the remote id and the stashed delete is dropped.
//!    A copy with no Message-ID, or one that is not printable ASCII, stays
//!    its own Message. A step that stores no ids does not ask for another immediate page.
//!    A mailbox whose fetch does not answer yields the rest of the step. The failed UIDs
//!    still spend the shared step budget, and a short run of refusals stops the per-UID
//!    retry, so one mailbox cannot ask for every UID in every folder. Those UIDs are
//!    retried a few at a time later, so one stuck mailbox does not block the others.
//!    The copy seen first in list order names the Message when both are new; the others are
//!    aliases. A hit in a mailbox this call did not scan is checked (EXAMINE, UIDVALIDITY,
//!    then every indexed UID). A missing UID is not a copy, and its Message-ID is dropped
//!    from the index so a new copy is not merged into a message that is already gone.
//!
//! A NO from the server during a sync is [`Error::Server`]: the next sync tries again, and one
//! bad answer does not stop the Account.

pub(crate) mod search;

use std::collections::{BTreeMap, BTreeSet, HashSet};

use hyperbox_core::contract::source::{Change, Changes, RemoteSummary, StoredMessages, SyncCursor};
use hyperbox_core::contract::{Error, Result};

use crate::cursor::{FolderState, Loc, State, hash_message_id, is_searchable_message_id};
use crate::gmail;
use crate::limits::SearchForm;
use crate::session::{Budget, Command, Fetched, Mailbox, Session};
use crate::uidset::UidSet;
use hyperbox_mime::headers;

/// Message-IDs per UID SEARCH. Chaining `n` HEADER terms with `n - 1` ORs sends `2n - 1`
/// sub-queries; 16 stays at 31, under GoDaddy/Titan IMAP's limit of 32.
const SEARCH_BATCH: usize = 16;
/// UIDs in one Message-ID header FETCH while filling an older cursor.
const ID_FETCH_BATCH: usize = 200;
/// UIDs one `sync` call tries to index, across mailboxes, before it returns.
/// The call does not list the account again between those fetches. A later call continues.
const ID_STEP_UIDS: usize = 200;
/// Deferred UIDs retried on a later sync, per mailbox. Small on purpose: a mailbox of
/// failures must not repeat a full [`ID_STEP_UIDS`] fetch on every poll.
const ID_RETRY_UIDS: usize = 16;
/// After the first batch, stop the step once this much time has passed.
const ID_STEP_TIME: std::time::Duration = std::time::Duration::from_millis(1500);
/// Consecutive tagged NO answers to a Message-ID fetch after which this step stops
/// asking for one UID at a time. The batch itself counts. An answer resets the run,
/// so one bad UID is still fetched alone when the messages around it succeed.
const ID_ALONE_REFUSALS: usize = 4;
/// Room a failed batch leaves when it would otherwise take the rest of the step.
/// The next mailbox can still be asked. The last UID of room is spent, so the walk ends.
const ID_FAIL_RESERVE: usize = 1;
/// Without CONDSTORE, a mailbox whose STATUS did not change is still opened after this many
/// seconds: a server can answer STATUS from a stale cache, and a flag changed elsewhere
/// shows in no STATUS item.
const FULL_CHECK_SECS: u64 = 15 * 60;
/// `full`: a person asked to refresh, so no mailbox is skipped after STATUS (contract v14c).
pub(crate) async fn sync(
    session: &mut Session,
    since: Option<&SyncCursor>,
    limit: usize,
    window_days: Option<u32>,
    now: u64,
    full: bool,
) -> Result<Changes> {
    run_sync(session, since, limit, window_days, now, full)
        .await
        .map_err(|e| match e {
            Error::Rejected(message) => Error::Server {
                message,
                retry_after: None,
            },
            other => other,
        })
}

async fn run_sync(
    session: &mut Session,
    since: Option<&SyncCursor>,
    limit: usize,
    window_days: Option<u32>,
    now: u64,
    full: bool,
) -> Result<Changes> {
    let mut state = account_state(since)?;
    let boundaries = delivery_boundaries(&state);
    if state.window_days.is_some() && window_days != state.window_days {
        // A wider setting can add messages among known UID ranges. Revisit those
        // ranges and keep existing identities, flag baselines and pending aliases.
        for folder in &mut state.folders {
            folder.below = folder.uidnext.max(1);
        }
    }
    state.window_days = window_days;
    let window_since = window_days.map(|days| {
        let day = i64::try_from(now)
            .ok()
            .and_then(|secs| time::OffsetDateTime::from_unix_timestamp(secs).ok())
            .unwrap_or(time::OffsetDateTime::UNIX_EPOCH)
            .date()
            .saturating_sub(time::Duration::days(i64::from(days)));
        Since {
            date: format!(
                "{}-{}-{}",
                day.day(),
                &day.month().to_string()[..3],
                day.year().max(1)
            ),
            // Allow up to UTC+14 so a fallback INTERNALDATE check never drops mail on the
            // cutoff day in a positive timezone.
            min_date: day
                .midnight()
                .assume_utc()
                .unix_timestamp()
                .saturating_sub(14 * 3600),
        }
    });
    let limit = limit.max(1);
    let mut run = Run::default();
    // Search can learn a merge and cannot return Deleted or Folders. Emit those now.
    absorb_pending(&mut state, &mut run);
    let listed: Vec<String> = session
        .list()
        .await?
        .into_iter()
        .map(|f| f.remote_id)
        .collect();

    let mut gone = Vec::new();
    for folder in state.folders.iter().filter(|f| !listed.contains(&f.path)) {
        gone.push(folder.id);
        let id = folder.id;
        run.vanished
            .extend(folder.known.keys().map(|&uid| Loc { folder: id, uid }));
    }

    // Each discovered folder has one durable window boundary. After fetching the
    // newest heads, drain one folder's window in discovery order, like Geary's
    // FullFolderSync queue. A restart therefore resumes without opening every
    // other pending folder. Once all windows finish, reconcile the full list.
    let active_folder = window_days.and_then(|_| {
        state
            .folders
            .iter()
            .find(|f| f.below > 1 && listed.contains(&f.path))
            .map(|f| f.id)
    });
    let mut deferred = false;
    let mut trusted = HashSet::new();
    let mut scans = Vec::with_capacity(listed.len());
    for path in &listed {
        let prior = state.by_path(path).map(|f| f.id);
        if active_folder.is_some() && active_folder != prior {
            deferred = true;
            continue;
        }
        if let Some(scan) = scan(
            session,
            &mut state,
            &mut run,
            path,
            limit,
            window_since.as_ref(),
            now,
            full,
        )
        .await?
        {
            if let Some(old) = prior.filter(|&id| id != scan.id) {
                gone.push(old);
            }
            trusted.insert(scan.id);
            scans.push(scan);
        } else if prior.is_some() {
            // Losing access to a known mailbox isn't evidence its messages are gone.
            return Err(mailbox_unavailable());
        }
    }

    let vanished = std::mem::take(&mut run.vanished);
    let promoted = resolve_gone(&mut state, &mut run, &vanished, true);
    for id in &gone {
        trusted.remove(id);
    }
    for id in gone {
        state.remove_folder(id);
    }

    // Index hits in a mailbox this call scanned are current. A hit elsewhere is checked
    // before it is joined. The backfill also walks mailboxes a window has not scanned yet.
    let backfill = backfill_indexed_ids(session, &mut state, &mut run, &listed, &trusted).await?;

    let picks = pick(&scans, limit.saturating_sub(promoted.len()));
    let picked_locs: Vec<Loc> = picks
        .iter()
        .map(|&(s, i)| Loc {
            folder: scans[s].id,
            uid: scans[s].candidates[i].uid,
        })
        .collect();
    save_promoted(session, &mut state, &mut run, promoted).await?;
    let (mut headers, unread) = fetch_headers(session, &state, &picked_locs).await?;

    run.record_arrivals(&state, &boundaries, &picked_locs);
    let picked: Vec<(Loc, Fetched)> = picked_locs
        .iter()
        .filter_map(|loc| headers.remove(loc).map(|f| (*loc, f)))
        .collect();
    join_copies(session, &mut state, &mut run, &listed, picked, &trusted).await?;

    let mut checkpoint_more = false;
    for (s, scan) in scans.iter().enumerate() {
        // A mailbox the server would not open for the fetch keeps its marks.
        let taken = if unread.contains(&scan.id) {
            0
        } else {
            taken_prefix(s, scan, &picks)
        };
        checkpoint_more |= advance(&mut state, scan, taken);
    }
    // `checked` changes every refresh second. It is not progress, and a stuck id is not
    // a reason to finish while mail is still waiting or to ask for another page that
    // would only rewrite that timestamp.
    let mut more = deferred || checkpoint_more || (backfill.settled && backfill.pending);
    if !deferred && !checkpoint_more && !backfill.settled {
        more = false;
    }

    // This page returns the structural changes, including ones search had stashed.
    state.clear_pending();
    let cursor = state.encode();
    if more && since == Some(&cursor) {
        return Err(Error::Server {
            message: "IMAP sync did not advance the mailbox checkpoint".into(),
            retry_after: None,
        });
    }
    Ok(Changes {
        changes: run.into_changes(session, &state).await?,
        cursor,
        more,
    })
}

fn account_state(cursor: Option<&SyncCursor>) -> Result<State> {
    match cursor {
        Some(cursor) => State::decode(cursor)
            .ok_or_else(|| Error::CursorExpired("this is not an IMAP account cursor".into())),
        None => Ok(State::default()),
    }
}

/// A foreground page remembers its exclusive upper UID separately from the account's
/// mailbox marks. Opening refreshes the head, and scrolling steps past cached copies.
pub(crate) async fn folder_page(
    session: &mut Session,
    path: &str,
    from: Option<&SyncCursor>,
    limit: usize,
    account: Option<&SyncCursor>,
    stored: &dyn StoredMessages,
) -> Result<(Changes, Option<SyncCursor>)> {
    let mut state = account_state(account)?;
    let boundaries = delivery_boundaries(&state);
    let mailbox = session.examine(path).await?;
    let mut run = Run::default();
    absorb_pending(&mut state, &mut run);
    if let Some(folder) = state.by_path(path) {
        let id = folder.id;
        let replaced = folder.uidvalidity != mailbox.uidvalidity;
        if replaced && from.is_some() {
            return Err(Error::CursorExpired("the mailbox changed".into()));
        }
        // Reconcile cached copies on open. A count alone can hide a deletion followed
        // by an arrival. A changed generation invalidates every previous UID.
        if from.is_none() && !folder.known.is_empty() {
            let known: UidSet = folder.known.keys().copied().collect();
            let present: BTreeSet<_> = if replaced {
                BTreeSet::new()
            } else {
                session.uid_present(&known.to_string()).await?
            };
            let gone = known
                .iter()
                .filter(|uid| !present.contains(uid))
                .map(|uid| Loc { folder: id, uid })
                .collect();
            let promoted = resolve_gone(&mut state, &mut run, &gone, true);
            if !promoted.is_empty() {
                save_promoted(session, &mut state, &mut run, promoted).await?;
                // Even a surviving copy can vanish during promotion. Restore the selection.
                if session.examine(path).await?.uidvalidity != mailbox.uidvalidity {
                    return Err(Error::CursorExpired(
                        "the mailbox changed during refresh".into(),
                    ));
                }
            }
        }
        if replaced {
            state.remove_folder(id);
        }
    }
    let id = match state.by_path(path) {
        Some(folder) => folder.id,
        None => state.add_folder(
            path,
            mailbox.uidvalidity,
            mailbox.highest_modseq.unwrap_or(0),
            mailbox.uidnext,
        ),
    };
    let mut high = match from {
        Some(cursor) => {
            let (name, validity, high): (String, u32, u32) = serde_json::from_str(&cursor.0)
                .map_err(|_| Error::CursorExpired("invalid folder page".into()))?;
            if name != path || validity != mailbox.uidvalidity {
                return Err(Error::CursorExpired(
                    "the folder page belongs to another mailbox".into(),
                ));
            }
            high
        }
        None if mailbox.uidnext > 0 => mailbox.uidnext - 1,
        None => u32::MAX,
    };
    let limit = limit.clamp(1, 200);
    let mut span = (limit as u32 * 2).max(64);
    let mut next = Vec::new();
    while high > 0 && mailbox.exists > 0 && next.len() <= limit {
        let low = high.saturating_sub(span - 1).max(1);
        let mut found: Vec<u32> = session
            .uid_present(&format!("{low}:{high}"))
            .await?
            .into_iter()
            .collect();
        found.retain(|uid| {
            (low..=high).contains(uid)
                && (from.is_none()
                    || !state.is_known(Loc {
                        folder: id,
                        uid: *uid,
                    }))
        });
        found.sort_unstable_by(|a, b| b.cmp(a));
        found.dedup();
        next.extend(found.into_iter().take(limit + 1 - next.len()));
        high = low - 1;
        span = span.saturating_mul(2);
    }
    let more = next.len() > limit;
    next.truncate(limit);
    let high = next.last().copied().unwrap_or(1).saturating_sub(1);
    let locs: Vec<_> = next
        .into_iter()
        .map(|uid| Loc { folder: id, uid })
        .collect();
    let (locs, mut changes) =
        refresh_cached_head(session, &mut state, &mut run, id, locs, stored).await?;
    if from.is_none() {
        run.record_arrivals(&state, &boundaries, &locs);
    }
    let (mut headers, unread) = fetch_headers(session, &state, &locs).await?;
    if !unread.is_empty() {
        return Err(mailbox_unavailable());
    }
    let mut picked = Vec::new();
    let mut refreshed = BTreeSet::new();
    for loc in locs {
        let Some(fetched) = headers.remove(&loc) else {
            continue;
        };
        if session.gmail() {
            // A previously unverified UID or Gmail identity must use the ID from full
            // metadata. Recheck the old account-wide ID before retiring its store row.
            let old = state
                .folder(id)
                .and_then(|folder| folder.gmail_ids.get(&loc.uid));
            if let Some(&old) = old
                && Some(old) != fetched.gmail_id
            {
                run.deleted.push(gmail::remote_id(old));
            }
            picked.push((loc, fetched));
        } else if state.is_known(loc) {
            if let Some(flags) = fetched.flags {
                state.set_flags(loc, flags);
            }
            // A full header, not the flag-only refresh, can be the first time this copy's
            // Message-ID is known. Merge a temporary duplicate into the older Message.
            record_message_id(&mut state, &mut run, loc, fetched.header.as_deref());
            let canonical = state.canonical(loc);
            if refreshed.insert(canonical) {
                run.new.push((canonical, fetched));
            }
        } else {
            picked.push((loc, fetched));
        }
    }
    let listed: Vec<_> = state
        .folders
        .iter()
        .map(|folder| folder.path.clone())
        .collect();
    // The open folder was reconciled above. Every other mailbox was not, so a hit there
    // is checked against the server before it is joined.
    let mut trusted = HashSet::new();
    if from.is_none() {
        trusted.insert(id);
    }
    join_copies(session, &mut state, &mut run, &listed, picked, &trusted).await?;
    let cursor = SyncCursor(
        serde_json::to_string(&(path, mailbox.uidvalidity, high))
            .expect("a mailbox page is plain data"),
    );
    changes.extend(run.into_changes(session, &state).await?);
    state.clear_pending();
    Ok((
        Changes {
            changes,
            cursor,
            more,
        },
        Some(state.encode()),
    ))
}

/// Search stashes deletes and folder changes it cannot return. Put them on this page.
///
/// A stashed remote id that now names a live Message is not deleted. Search can record
/// that id while a third copy still points at the temporary duplicate, and promotion can
/// make a deleted id the Message's name before the next sync.
fn absorb_pending(state: &mut State, run: &mut Run) {
    let (deletes, folders) = state.take_pending();
    for pending in deletes {
        if let Some(live) = live_canonical(state, &pending.remote_id) {
            run.moved.insert(live);
            continue;
        }
        if !run.deleted.iter().any(|id| id == &pending.remote_id) {
            run.deleted.push(pending.remote_id);
        }
        let survivor = state.canonical(Loc {
            folder: pending.folder,
            uid: pending.uid,
        });
        if state.is_known(survivor) && !state.is_alias(survivor) {
            run.moved.insert(survivor);
        }
    }
    for loc in folders {
        let loc = state.canonical(loc);
        if state.is_known(loc) && !state.is_alias(loc) {
            run.moved.insert(loc);
        }
    }
}

/// The known copy whose remote id is `remote_id`, when that copy names its Message.
fn live_canonical(state: &State, remote_id: &str) -> Option<Loc> {
    let locs: Vec<Loc> = state
        .folders
        .iter()
        .flat_map(|folder| {
            folder.known.keys().map(move |&uid| Loc {
                folder: folder.id,
                uid,
            })
        })
        .collect();
    locs.into_iter()
        .find(|loc| !state.is_alias(*loc) && state.remote_id(*loc) == remote_id)
}

/// The mailbox is selected at this generation. Reuse headers only when both the cursor and
/// the local store agree on identity. Flag and label changes still come from the server.
async fn refresh_cached_head(
    session: &mut Session,
    state: &mut State,
    run: &mut Run,
    folder: u32,
    mut locs: Vec<Loc>,
    stored: &dyn StoredMessages,
) -> Result<(Vec<Loc>, Vec<Change>)> {
    let gmail = session.gmail();
    let mut candidates = BTreeMap::new();
    for &loc in &locs {
        let canonical = state.canonical(loc);
        if state.is_known(loc) && state.is_known(canonical) {
            let remote = state.remote_id(canonical);
            if !gmail || crate::gmail::id(&remote).is_some() {
                candidates.insert(loc.uid, remote);
            }
        }
    }
    if candidates.is_empty() {
        return Ok((locs, Vec::new()));
    }
    let ids = candidates.values().cloned().collect::<Vec<_>>();
    let present = stored.existing(&ids).await?;
    candidates.retain(|_, id| present.contains(id));
    if candidates.is_empty() {
        return Ok((locs, Vec::new()));
    }
    let set: UidSet = candidates.keys().copied().collect();
    let fields = if gmail {
        "(UID FLAGS X-GM-MSGID X-GM-LABELS)"
    } else {
        "(UID FLAGS)"
    };
    let answer = session
        .uid_fetch(&set.to_string(), fields, None, Budget::Listing)
        .await?;
    let folders = if gmail {
        session.gmail_folders().await?.to_vec()
    } else {
        Vec::new()
    };
    let mut reused = BTreeSet::new();
    let mut changes = Vec::new();
    for fetched in answer.messages {
        let Some(id) = candidates.get(&fetched.uid) else {
            continue;
        };
        let Some(flags) = fetched.flags else { continue };
        let loc = Loc {
            folder,
            uid: fetched.uid,
        };
        if gmail {
            if fetched.gmail_id != crate::gmail::id(id) || fetched.gmail_labels.is_none() {
                continue;
            }
            let home = &state.folder(folder).expect("selected mailbox").path;
            changes.push(Change::Folders {
                remote_id: id.clone(),
                folders: gmail::memberships(&folders, home, &fetched)?,
            });
            changes.push(Change::Flags {
                remote_id: id.clone(),
                flags,
            });
        } else {
            // Generic flags belong to each copy. Only the canonical copy sets the displayed flags.
            let canonical = state.canonical(loc);
            run.moved.insert(canonical);
            if loc == canonical {
                run.flagged.insert(canonical);
            }
        }
        state.set_flags(loc, flags);
        reused.insert(loc);
    }
    locs.retain(|loc| !reused.contains(loc));
    Ok((locs, changes))
}

/// UIDNEXT from the previous checkpoint. A replaced mailbox has a new local folder ID,
/// so its existing messages cannot become arrivals when its UIDVALIDITY changes.
fn delivery_boundaries(state: &State) -> BTreeMap<u32, u32> {
    state
        .folders
        .iter()
        .filter(|f| f.uidnext > 0)
        .map(|f| (f.id, f.uidnext))
        .collect()
}

/// What one call found, before it becomes [`Change`]s.
#[derive(Default)]
struct Run {
    /// Copies that are gone from the server.
    vanished: BTreeSet<Loc>,
    arrivals: Vec<Loc>,
    /// Messages whose flags changed.
    flagged: BTreeSet<Loc>,
    /// Messages whose set of Folders changed.
    moved: BTreeSet<Loc>,
    deleted: Vec<String>,
    new: Vec<(Loc, Fetched)>,
}

impl Run {
    fn record_arrivals(&mut self, state: &State, boundaries: &BTreeMap<u32, u32>, locs: &[Loc]) {
        self.arrivals.extend(locs.iter().copied().filter(|loc| {
            boundaries
                .get(&loc.folder)
                .is_some_and(|next| loc.uid >= *next)
                && !state.is_known(*loc)
        }));
    }

    async fn into_changes(self, session: &mut Session, state: &State) -> Result<Vec<Change>> {
        let gmail_folders = if session.gmail() {
            session.gmail_folders().await?.to_vec()
        } else {
            Vec::new()
        };
        let new: HashSet<Loc> = self.new.iter().map(|(loc, _)| *loc).collect();
        let current =
            |loc: &Loc| state.is_known(*loc) && !state.is_alias(*loc) && !new.contains(loc);
        let mut changes = Vec::new();
        let arrivals: HashSet<_> = self
            .arrivals
            .iter()
            .filter(|loc| state.is_known(**loc))
            .map(|loc| state.remote_id(state.canonical(*loc)))
            .collect();
        let mut summarized = HashSet::new();
        let mut gone = BTreeSet::new();
        let deleted_ids: HashSet<&str> = self.deleted.iter().map(String::as_str).collect();
        for remote_id in &self.deleted {
            if let Some(id) = gmail::id(remote_id) {
                gone.insert(id);
            } else {
                changes.push(Change::Deleted {
                    remote_id: remote_id.clone(),
                });
            }
        }
        for (loc, fetched) in self.new {
            // An alias is not its own Message. A remote id this page already deleted
            // must not be announced again: that Summary puts the row back.
            if !session.gmail()
                && (state.is_alias(loc) || deleted_ids.contains(state.remote_id(loc).as_str()))
            {
                continue;
            }
            let remote_id = state.remote_id(loc);
            let folders = if session.gmail()
                && let Some(id) = fetched.gmail_id
            {
                gone.remove(&id);
                if !summarized.insert(id) {
                    continue;
                }
                gmail::memberships(
                    &gmail_folders,
                    &state.folder(loc.folder).expect("known location").path,
                    &fetched,
                )?
            } else {
                state.paths(loc)
            };
            changes.push(Change::Summary(RemoteSummary {
                arrived: arrivals.contains(&remote_id),
                remote_id,
                provider_thread: fetched
                    .gmail_thread
                    .filter(|_| session.gmail())
                    .map(|id| id.to_string()),
                folders,
                flags: state.flags(loc).unwrap_or_default(),
                received: fetched.internal_date,
                headers: fetched.header.unwrap_or_default(),
                snippet: String::new(),
                size: fetched.size.map_or(0, u64::from),
            }));
        }
        for loc in self.flagged.iter().filter(|l| current(l)) {
            changes.push(Change::Flags {
                remote_id: state.remote_id(*loc),
                flags: state.flags(*loc).unwrap_or_default(),
            });
        }
        for loc in self.moved.iter().filter(|l| current(l)) {
            changes.push(Change::Folders {
                remote_id: state.remote_id(*loc),
                folders: state.paths(*loc),
            });
        }
        // A vanished UID may only mean Gmail removed one label. Confirm the account-wide
        // message before removing its row (and its cached body) from the store.
        for id in gone {
            changes.extend(gmail::recheck(session, id).await?);
        }
        Ok(changes)
    }
}

/// One mailbox's part of the call.
struct Scan {
    id: u32,
    mailbox: Mailbox,
    /// Messages to report, UID descending: new ones at or above `below` first, then the
    /// waiting ones under it.
    candidates: Vec<Candidate>,
    /// How many candidates are new ones at or above `below`.
    above: usize,
    /// The lowest UID the window under `below` covered, when it was read.
    window_low: Option<u32>,
    /// The time of a full diff without CONDSTORE; `None` after a STATUS skip or with
    /// CONDSTORE.
    checked: Option<u64>,
}

struct Candidate {
    uid: u32,
    date: i64,
}

struct Since {
    date: String,
    min_date: i64,
}

// One scan step of one folder: grouping these into a struct would only rename them.
#[allow(clippy::too_many_arguments)]
async fn scan(
    session: &mut Session,
    state: &mut State,
    run: &mut Run,
    path: &str,
    limit: usize,
    since: Option<&Since>,
    now: u64,
    full: bool,
) -> Result<Option<Scan>> {
    // Without CONDSTORE (`DeltaKind::FullDiff`) only a full diff finds changes, so STATUS goes
    // first. The same UIDVALIDITY, UIDNEXT and MESSAGES as at the end of the last complete scan
    // mean that no message came or went: the mailbox is not opened. A stale STATUS or a flag
    // changed elsewhere waits at most `FULL_CHECK_SECS`, or until a person's refresh (`full`);
    // the open folder has its own refresh (`folder_page`). When STATUS cannot tell (the selected mailbox gets none, see
    // `Session::status`), the EXAMINE answer is checked the same way.
    let full_diff = !session.condstore();
    let mut check_examine = false;
    if full_diff
        && !full
        && let Some(f) = state.by_path(path)
        && f.below == 1
        && f.checked
            .and_then(|checked| now.checked_sub(checked))
            .is_some_and(|age| age < FULL_CHECK_SECS)
    {
        match session.status(path).await? {
            Some(status) => {
                if let Some(scan) = unchanged(f, status) {
                    return Ok(Some(scan));
                }
            }
            None => check_examine = true,
        }
    }
    let Some(mailbox) = examine(session, path).await? else {
        return Ok(None);
    };
    let id = match state.by_path(path) {
        // Windowed full syncs cannot sweep stale generations outside the date window.
        // Retire their known UIDs explicitly and scan the replacement as a new mailbox.
        Some(f) if f.uidvalidity != mailbox.uidvalidity && since.is_some() => {
            run.vanished
                .extend(f.known.keys().map(|&uid| Loc { folder: f.id, uid }));
            state.add_folder(
                path,
                mailbox.uidvalidity,
                mailbox.highest_modseq.unwrap_or(0),
                mailbox.uidnext,
            )
        }
        Some(f) if f.uidvalidity != mailbox.uidvalidity => {
            return Err(Error::CursorExpired(format!(
                "the UIDVALIDITY of {path} changed"
            )));
        }
        Some(f) => f.id,
        None => state.add_folder(
            path,
            mailbox.uidvalidity,
            mailbox.highest_modseq.unwrap_or(0),
            mailbox.uidnext,
        ),
    };
    let folder = state.folder(id).expect("added above");
    if check_examine && let Some(scan) = unchanged(folder, mailbox) {
        return Ok(Some(scan));
    }
    let below = folder.below;
    let modseq = folder.modseq;
    let loc = |uid| Loc { folder: id, uid };
    let checked = full_diff.then_some(now);
    let empty = |window_low| Scan {
        id,
        mailbox,
        candidates: Vec::new(),
        above: 0,
        window_low,
        checked,
    };

    // Nothing changed: with QRESYNC every change (an expunge too) raises HIGHESTMODSEQ;
    // with CONDSTORE alone, an expunge shows only in the message count.
    let same_modseq = modseq > 0 && mailbox.highest_modseq == Some(modseq);
    let same_count =
        mailbox.uidnext == folder.uidnext && mailbox.exists as usize == folder.known.len();
    if below == 1 && same_modseq && (session.qresync() || same_count) {
        return Ok(Some(empty(None)));
    }

    if mailbox.exists == 0 {
        run.vanished
            .extend(folder.known.keys().map(|&uid| loc(uid)));
        return Ok(Some(empty((below > 1).then_some(1))));
    }

    // At or above `below`: changed flags, gone UIDs and new UIDs.
    let known: Vec<u32> = folder.known.keys().copied().collect();
    let lower = if since.is_some() && below == 1 {
        folder.uidnext.max(1)
    } else {
        below
    };
    // A foreground page can know copies below the background frontier. Keep tracking
    // their flags and expunges without enumerating every ancient UID in the folder.
    let older_known: UidSet = folder.known.range(..lower).map(|(&uid, _)| uid).collect();
    let region = if older_known.is_empty() {
        format!("{lower}:*")
    } else {
        format!("{older_known},{lower}:*")
    };
    let (changed, present) = match mailbox.highest_modseq {
        // No UID can be at or above `below` (a mailbox seen for the first time).
        _ if known.is_empty() && mailbox.uidnext != 0 && mailbox.uidnext <= lower => {
            (Vec::new(), Some(BTreeSet::new()))
        }
        Some(_) if modseq > 0 && session.qresync() => {
            let modifiers = format!("(CHANGEDSINCE {modseq} VANISHED)");
            let answer = session
                .uid_fetch(&region, "(UID FLAGS)", Some(&modifiers), Budget::Listing)
                .await?;
            run.vanished
                .extend(answer.vanished.iter().map(|&uid| loc(uid)));
            // The line that could not be read can name a new message or gone ones.
            let present = match answer.incomplete {
                true => Some(session.uid_present(&region).await?),
                false => None,
            };
            (answer.messages, present)
        }
        Some(_) if modseq > 0 => {
            let modifiers = format!("(CHANGEDSINCE {modseq})");
            let answer = session
                .uid_fetch(&region, "(UID FLAGS)", Some(&modifiers), Budget::Listing)
                .await?;
            let present = session.uid_present(&region).await?;
            (answer.messages, Some(present))
        }
        _ => {
            let answer = session.uid_list(&region, "(UID FLAGS)").await?;
            let present = answer.messages.iter().map(|f| f.uid).collect();
            (answer.messages, Some(present))
        }
    };
    let mut new_above: BTreeSet<u32> = BTreeSet::new();
    if let Some(present) = &present {
        let gone = known.iter().filter(|uid| !present.contains(uid));
        run.vanished.extend(gone.map(|&uid| loc(uid)));
        new_above.extend(present.iter().filter(|uid| !state.is_known(loc(**uid))));
    }
    for fetched in &changed {
        let here = loc(fetched.uid);
        let Some(flags) = fetched.flags else {
            // The parser took the line without its flags: it still names a new message.
            if !state.is_known(here) {
                new_above.insert(fetched.uid);
            }
            continue;
        };
        match state.flags(here) {
            Some(old) if old != flags => {
                state.set_flags(here, flags);
                if !state.is_alias(here) {
                    run.flagged.insert(here);
                }
            }
            Some(_) => {}
            None => {
                new_above.insert(fetched.uid);
            }
        }
    }
    new_above.retain(|uid| *uid >= lower && !run.vanished.contains(&loc(*uid)));

    let mut candidates = dated(session, &new_above.iter().copied().collect()).await?;
    let above = candidates.len();

    // Under `below`: the newest waiting UIDs, at least `limit` of them when there are.
    let mut window_low = None;
    if below > 1 {
        let high = below - 1;
        let searched = match since {
            Some(since) => window_search(session, high, &since.date).await?,
            None => None,
        };
        if let Some(mut waiting) = searched {
            waiting.retain(|&uid| uid <= high && !state.is_known(loc(uid)));
            waiting.sort_unstable_by(|a, b| b.cmp(a));
            waiting.dedup();
            window_low = Some(if waiting.len() > limit {
                waiting[limit - 1]
            } else {
                1
            });
            waiting.truncate(limit);
            candidates.extend(dated(session, &waiting.into_iter().collect()).await?);
        } else {
            // When `window_days` is set and the server refused `UID SEARCH SINCE` with `BAD`,
            // this fallback reads INTERNALDATE across the folder until `limit` messages within
            // the cutoff are found or UID 1 is reached.
            let min_date = since.map(|s| s.min_date);
            let mut hi = high;
            let mut span = u32::try_from(limit.saturating_mul(2))
                .unwrap_or(u32::MAX)
                .max(64);
            let mut waiting = Vec::new();
            loop {
                let lo = hi.saturating_sub(span - 1).max(1);
                let answer = session
                    .uid_list(&format!("{lo}:{hi}"), "(UID INTERNALDATE RFC822.SIZE)")
                    .await?;
                let present: HashSet<u32> = answer.messages.iter().map(|f| f.uid).collect();
                let folder = state.folder(id).expect("added above");
                // Copies under `below` are known only as aliases found by Message-ID.
                let gone = folder
                    .known
                    .range(lo..=hi)
                    .filter(|(uid, _)| !present.contains(uid));
                run.vanished.extend(gone.map(|(&uid, _)| loc(uid)));
                waiting.extend(
                    answer
                        .messages
                        .iter()
                        .filter(|f| {
                            !folder.known.contains_key(&f.uid)
                                && min_date.is_none_or(|cutoff| {
                                    f.internal_date.is_none_or(|d| d >= cutoff)
                                })
                        })
                        .map(candidate),
                );
                window_low = Some(lo);
                if waiting.len() >= limit || lo == 1 {
                    break;
                }
                hi = lo - 1;
                span = span.saturating_mul(2);
            }
            waiting.sort_by_key(|c| std::cmp::Reverse(c.uid));
            candidates.extend(waiting);
        }
    }

    Ok(Some(Scan {
        id,
        mailbox,
        candidates,
        above,
        window_low,
        checked,
    }))
}

/// A window search under `high`: tries `UID 1:high SINCE <date>`, falls back to `SINCE <date>`
/// alone when the server refuses the `UID` key with `BAD`, and returns `None` when the server
/// refuses `SINCE` with `BAD` too so the caller falls back to `UID FETCH`.
async fn window_search(
    session: &mut Session,
    high: u32,
    since_date: &str,
) -> Result<Option<Vec<u32>>> {
    if session.search_refused(SearchForm::Since) {
        return Ok(None);
    }
    let mut tried_uid = false;
    if !session.search_refused(SearchForm::Uid) {
        tried_uid = true;
        let search = Command::search().raw(format!("UID 1:{high} SINCE {since_date}"));
        if let Some(uids) = session.try_uid_search(search).await? {
            return Ok(Some(uids));
        }
    }
    let search = Command::search().raw(format!("SINCE {since_date}"));
    match session.try_uid_search(search).await? {
        Some(uids) => {
            if tried_uid {
                log::info!(
                    "IMAP: the server refused UID SEARCH UID ... SINCE; searching with SINCE alone"
                );
                session.set_search_refused(SearchForm::Uid);
            }
            Ok(Some(uids))
        }
        None => {
            log::info!("IMAP: the server refused UID SEARCH SINCE; falling back to UID FETCH");
            session.set_search_refused(SearchForm::Since);
            Ok(None)
        }
    }
}

/// A skip without a diff when `now` (STATUS or EXAMINE) shows the same UIDVALIDITY, UIDNEXT
/// and MESSAGES as the end of the last complete scan, and no other HIGHESTMODSEQ.
fn unchanged(f: &FolderState, now: Mailbox) -> Option<Scan> {
    (f.exists == Some(now.exists)
        && now.uidvalidity == f.uidvalidity
        && now.uidnext == f.uidnext
        && now.highest_modseq.is_none_or(|m| m == f.modseq))
    .then(|| Scan {
        id: f.id,
        mailbox: Mailbox {
            highest_modseq: (f.modseq > 0).then_some(f.modseq),
            ..now
        },
        candidates: Vec::new(),
        above: 0,
        window_low: None,
        checked: None,
    })
}

fn candidate(f: &Fetched) -> Candidate {
    Candidate {
        uid: f.uid,
        date: f.internal_date.unwrap_or(0),
    }
}

/// EXAMINE, or `None` when the server refuses this mailbox (some list mailboxes of other
/// namespaces that cannot be opened). Such a mailbox keeps its state and is tried again. An
/// answer too large ends the sync: its connection gives no more answers.
async fn examine(session: &mut Session, path: &str) -> Result<Option<Mailbox>> {
    match session.examine(path).await {
        Ok(mailbox) => Ok(Some(mailbox)),
        Err(Error::Rejected(_)) if session.usable() => Ok(None),
        Err(e) => Err(e),
    }
}

/// The INTERNALDATE and size of new UIDs, UID descending. UIDs that are gone meanwhile are
/// dropped.
async fn dated(session: &mut Session, uids: &UidSet) -> Result<Vec<Candidate>> {
    if uids.is_empty() {
        return Ok(Vec::new());
    }
    let answer = session
        .uid_list(&uids.to_string(), "(UID INTERNALDATE RFC822.SIZE)")
        .await?;
    let mut candidates: Vec<Candidate> = answer.messages.iter().map(candidate).collect();
    candidates.sort_by_key(|c| std::cmp::Reverse(c.uid));
    Ok(candidates)
}

/// Applies gone copies to the state. A gone alias changes its Message's Folders; a gone
/// Message is `Deleted` (when `report`) and its first alias that is left names it. Returns those
/// aliases, to report as `New`.
fn resolve_gone(state: &mut State, run: &mut Run, gone: &BTreeSet<Loc>, report: bool) -> Vec<Loc> {
    let mut promoted = Vec::new();
    for &loc in gone {
        if !state.is_known(loc) {
            continue;
        }
        if state.is_alias(loc) {
            run.moved.insert(state.canonical(loc));
            state.remove(loc);
            continue;
        }
        if report {
            run.deleted.push(state.remote_id(loc));
        }
        let survivor = state
            .aliases_of(loc)
            .into_iter()
            .find(|a| !gone.contains(a));
        if let Some(alias) = survivor {
            // promote() copies the Message-ID onto the alias before remove() drops it.
            state.promote(loc, alias);
            promoted.push(alias);
        }
        state.remove(loc);
    }
    promoted
}

/// The newest candidates across mailboxes by INTERNALDATE, as (scan, candidate) pairs, at most
/// `count` messages. Each mailbox gives a prefix
/// of its list, so `below` can move down in order.
fn pick(scans: &[Scan], count: usize) -> Vec<(usize, usize)> {
    let mut heads = vec![0; scans.len()];
    let mut picks = Vec::new();
    while picks.len() < count {
        let next = scans
            .iter()
            .enumerate()
            .filter(|(s, scan)| heads[*s] < scan.candidates.len())
            .max_by(|(a, x), (b, y)| {
                let (dx, dy) = (x.candidates[heads[*a]].date, y.candidates[heads[*b]].date);
                // Equal dates: the earlier mailbox first.
                dx.cmp(&dy).then(b.cmp(a))
            })
            .map(|(s, _)| s);
        let Some(s) = next else { break };
        picks.push((s, heads[s]));
        heads[s] += 1;
    }
    picks
}

/// Fetches headers, flags, dates and sizes, grouped by mailbox. Also returns the mailboxes that the server
/// refused to open.
async fn fetch_headers(
    session: &mut Session,
    state: &State,
    wanted: &[Loc],
) -> Result<(BTreeMap<Loc, Fetched>, HashSet<u32>)> {
    let mut by_folder: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for loc in wanted {
        by_folder.entry(loc.folder).or_default().push(loc.uid);
    }
    let mut headers = BTreeMap::new();
    let mut unread = HashSet::new();
    for (id, uids) in by_folder {
        let Some(folder) = state.folder(id) else {
            continue;
        };
        let mailbox = examine(session, &folder.path).await?;
        if mailbox.is_some_and(|m| m.uidvalidity != folder.uidvalidity) {
            return Err(Error::CursorExpired(
                "the mailbox changed during fetch".into(),
            ));
        }
        if mailbox.is_none() {
            unread.insert(id);
            continue;
        }
        let set: UidSet = uids.into_iter().collect();
        for fetched in selected_headers(session, &set).await? {
            headers.insert(
                Loc {
                    folder: id,
                    uid: fetched.uid,
                },
                fetched,
            );
        }
    }
    Ok((headers, unread))
}

/// Headers from the current read-only selection. Never fetch a body or set Seen.
async fn selected_headers(session: &mut Session, set: &UidSet) -> Result<Vec<Fetched>> {
    let gmail = session.gmail();
    let items = if gmail {
        "(UID FLAGS INTERNALDATE RFC822.SIZE X-GM-MSGID X-GM-THRID X-GM-LABELS BODY.PEEK[HEADER])"
    } else {
        "(UID FLAGS INTERNALDATE RFC822.SIZE BODY.PEEK[HEADER])"
    };
    let answer = session.uid_list(&set.to_string(), items).await?;
    let mut headers = Vec::with_capacity(answer.messages.len());
    for message in answer.messages {
        let message = match message.header {
            None if answer.incomplete => item_by_item(session, message.uid, gmail).await?,
            _ => message,
        };
        if message.header.is_some() {
            headers.push(message);
        }
    }
    if gmail
        && headers
            .iter()
            .any(|m| m.gmail_id.is_none() || m.gmail_thread.is_none() || m.gmail_labels.is_none())
    {
        return Err(gmail::incomplete());
    }
    Ok(headers)
}

/// The metadata of a message whose line could not be read: only the item that the parser does
/// not take stays unknown.
async fn item_by_item(session: &mut Session, uid: u32, gmail: bool) -> Result<Fetched> {
    let mut message = Fetched {
        uid,
        ..Fetched::default()
    };
    let all = [
        "(UID BODY.PEEK[HEADER])",
        "(UID FLAGS)",
        "(UID INTERNALDATE)",
        "(UID RFC822.SIZE)",
        "(UID X-GM-MSGID X-GM-THRID X-GM-LABELS)",
    ];
    for items in &all[..if gmail { 5 } else { 4 }] {
        let answer = session
            .uid_fetch(&uid.to_string(), items, None, Budget::Listing)
            .await?;
        for part in answer.messages {
            message.header = message.header.or(part.header);
            message.flags = message.flags.or(part.flags);
            message.internal_date = message.internal_date.or(part.internal_date);
            message.size = message.size.or(part.size);
            message.gmail_id = message.gmail_id.or(part.gmail_id);
            message.gmail_thread = message.gmail_thread.or(part.gmail_thread);
            message.gmail_labels = message.gmail_labels.or(part.gmail_labels);
        }
    }
    Ok(message)
}

/// An expunged canonical copy can have several aliases. Try each surviving copy
/// in order and keep the old store state if the server cannot open one to verify it.
async fn save_promoted(
    session: &mut Session,
    state: &mut State,
    run: &mut Run,
    mut promoted: Vec<Loc>,
) -> Result<()> {
    while !promoted.is_empty() {
        let (mut headers, unread) = fetch_headers(session, state, &promoted).await?;
        if !unread.is_empty() {
            return Err(mailbox_unavailable());
        }
        let mut missing = BTreeSet::new();
        for loc in promoted {
            if let Some(fetched) = headers.remove(&loc) {
                if let Some(flags) = fetched.flags {
                    state.set_flags(loc, flags);
                }
                if !session.gmail() {
                    record_message_id(state, run, loc, fetched.header.as_deref());
                    // The backfill may already have merged this promoted copy into the
                    // older Message. It is an alias now. Pushing it would announce the
                    // remote id `merge_learned_id` just deleted.
                    if state.is_alias(loc) {
                        run.moved.insert(state.canonical(loc));
                        continue;
                    }
                    // Search stashed a delete of this remote id while the copy was still
                    // the temporary duplicate. The survivor is gone on this page, so this
                    // copy now names the Message. Keeping the delete drops the only row:
                    // `into_changes` would skip the Summary that replaces it.
                    let remote_id = state.remote_id(loc);
                    run.deleted.retain(|id| id != &remote_id);
                }
                run.new.push((loc, fetched));
            } else {
                missing.insert(loc);
            }
        }
        promoted = resolve_gone(state, run, &missing, false);
    }
    Ok(())
}

fn mailbox_unavailable() -> Error {
    Error::Server {
        message: "the mailbox could not be opened for headers".into(),
        retry_after: None,
    }
}

/// Records the picked messages and joins copies with one Message-ID into one Message.
///
/// A copy that matches nothing yet is saved as its own Message. A later id on an older
/// copy merges that temporary Message away ([`merge_learned_id`]).
async fn join_copies(
    session: &mut Session,
    state: &mut State,
    run: &mut Run,
    listed: &[String],
    picked: Vec<(Loc, Fetched)>,
    trusted: &HashSet<u32>,
) -> Result<()> {
    if session.gmail() {
        for (loc, fetched) in picked {
            let id = fetched.gmail_id.ok_or_else(gmail::incomplete)?;
            state.add(loc, fetched.flags.unwrap_or_default(), None);
            state
                .folder_mut(loc.folder)
                .expect("known location")
                .gmail_ids
                .insert(loc.uid, id);
            run.new.push((loc, fetched));
        }
        return Ok(());
    }
    let mut by_id: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, (_, fetched)) in picked.iter().enumerate() {
        if let Some(id) = fetched.header.as_deref().and_then(headers::message_id) {
            by_id.entry(id).or_default().push(i);
        }
    }
    let ids: Vec<&str> = by_id.keys().map(String::as_str).collect();
    let found = find_known_copies(session, state, listed, &ids, trusted).await?;

    let mut alias_of: BTreeMap<usize, Loc> = BTreeMap::new();
    for (id, members) in &by_id {
        let existing = found.get(id).map(|loc| state.canonical(*loc));
        let canonical = existing.unwrap_or(picked[members[0]].0);
        let first_alias = usize::from(existing.is_none());
        for &m in &members[first_alias..] {
            alias_of.insert(m, canonical);
        }
    }
    for (i, (loc, fetched)) in picked.into_iter().enumerate() {
        let flags = fetched.flags.unwrap_or_default();
        match alias_of.get(&i) {
            Some(&canonical) => {
                state.add(loc, flags, Some(canonical));
                record_message_id(state, run, loc, fetched.header.as_deref());
                run.moved.insert(state.canonical(canonical));
                state.remember_folders(canonical);
            }
            None => {
                state.add(loc, flags, None);
                record_message_id(state, run, loc, fetched.header.as_deref());
                run.new.push((loc, fetched));
            }
        }
    }
    Ok(())
}

/// True when a listed mailbox still has a known UID with no stored Message-ID.
fn folders_need_index(state: &State, listed: &[String]) -> bool {
    listed.iter().any(|path| {
        state
            .by_path(path)
            .is_some_and(|folder| !state.unindexed_uids(folder.id).is_empty())
    })
}

/// Leading saved candidates of one mailbox. [`advance`] must not move the checkpoint
/// past a candidate this page did not fetch.
fn taken_prefix(scan_index: usize, scan: &Scan, picks: &[(usize, usize)]) -> usize {
    let mut taken = 0;
    for (index, _) in scan.candidates.iter().enumerate() {
        let picked = picks
            .iter()
            .any(|&(which, at)| which == scan_index && at == index);
        if !picked {
            break;
        }
        taken += 1;
    }
    taken
}

/// A copy the source already knows for each Message-ID that has one.
///
/// Only mailboxes with known copies are considered. The cursor maps each known UID to a hash
/// of its Message-ID. This reads that map; it does not backfill and it does not
/// `UID SEARCH HEADER Message-ID` (that search ran on every sync page). User actions still
/// use [`copies_in`]. A Message-ID that is not printable ASCII is skipped, as
/// [`copies_selected`] does, so those copies stay apart.
///
/// `trusted` is the mailboxes this call already scanned. A hit in any other mailbox is
/// checked with [`verify_hits`]: the index only says the copy existed at the last scan.
/// A UID that check finds gone loses its stored Message-ID before any new copy is
/// recorded, so [`merge_learned_id`] cannot attach the new copy to it. The UID stays
/// known until a scan of that mailbox reports the delete.
async fn find_known_copies(
    session: &mut Session,
    state: &mut State,
    listed: &[String],
    ids: &[&str],
    trusted: &HashSet<u32>,
) -> Result<BTreeMap<String, Loc>> {
    let mut found: BTreeMap<String, Loc> = BTreeMap::new();
    if ids.is_empty() {
        return Ok(found);
    }
    for path in listed {
        let wanted: Vec<&str> = ids
            .iter()
            .copied()
            .filter(|id| is_searchable_message_id(id) && !found.contains_key(*id))
            .collect();
        if wanted.is_empty() {
            break;
        }
        let (folder_id, uidvalidity) = {
            let Some(folder) = state.by_path(path).filter(|f| !f.known.is_empty()) else {
                continue;
            };
            (folder.id, folder.uidvalidity)
        };
        let index = state.id_index(folder_id);
        if index.is_empty() {
            continue;
        }
        let mut hits = Vec::new();
        for id in wanted {
            if let Some(locs) = index.get(&hash_message_id(id)) {
                // UID order. verify_hits drops the ones that are gone; the first that
                // remains is the copy we join.
                for loc in locs {
                    hits.push((id.to_owned(), *loc));
                }
            }
        }
        if hits.is_empty() {
            continue;
        }
        let (hits, gone) = if trusted.contains(&folder_id) {
            (hits, Vec::new())
        } else {
            verify_hits(session, path, uidvalidity, hits).await?
        };
        for loc in gone {
            state.forget_message_id(loc);
        }
        for (message_id, loc) in hits {
            found.entry(message_id).or_insert(loc);
        }
    }
    Ok(found)
}

/// EXAMINE, compare UIDVALIDITY, then ask which of these UIDs are still present.
/// A missing UID is not a copy. A mailbox that will not open is not a copy either.
/// A new UIDVALIDITY expires the cursor, as a scan of that mailbox would.
async fn verify_hits(
    session: &mut Session,
    path: &str,
    uidvalidity: u32,
    hits: Vec<(String, Loc)>,
) -> Result<(Vec<(String, Loc)>, Vec<Loc>)> {
    let Some(mailbox) = examine(session, path).await? else {
        // Not opened, so these UIDs are not copies this call. Leave the index: a
        // refusal is not proof that the copies are gone.
        return Ok((Vec::new(), Vec::new()));
    };
    if mailbox.uidvalidity != uidvalidity {
        return Err(Error::CursorExpired(
            "the mailbox changed during copy lookup".into(),
        ));
    }
    let set: UidSet = hits.iter().map(|(_, loc)| loc.uid).collect();
    let present = session.uid_present(&set.to_string()).await?;
    let mut kept = Vec::new();
    let mut gone = Vec::new();
    for (message_id, loc) in hits {
        if present.contains(&loc.uid) {
            kept.push((message_id, loc));
        } else if !gone.contains(&loc) {
            gone.push(loc);
        }
    }
    Ok((kept, gone))
}

/// Records the Message-ID of a copy whose header was fetched. A header with none stays out
/// of the map until the mailbox is indexed. Learning an id that another Message already
/// has merges the temporary Message into this copy's Message.
fn record_message_id(state: &mut State, run: &mut Run, loc: Loc, header: Option<&[u8]>) {
    let Some(id) = header.and_then(headers::message_id) else {
        return;
    };
    if !is_searchable_message_id(&id) {
        return;
    }
    state.set_message_id(loc, &id);
    merge_learned_id(state, run, loc, hash_message_id(&id));
}

/// The Message that owns `loc` keeps its remote id. Other Messages that already stored
/// this hash become aliases, and each of those remote ids is deleted.
///
/// The contract has no way to move a queued action onto the surviving remote id. The
/// delete does not drop or fail the job: it stays on the temporary remote id, and that
/// UID is still on the server, so a later star or archive can still be sent there.
fn merge_learned_id(state: &mut State, run: &mut Run, loc: Loc, hash: u64) {
    let survivor = state.canonical(loc);
    let mut duplicates = Vec::new();
    for canonical in state.canonicals_with_id(hash) {
        let canonical = state.canonical(canonical);
        if canonical != survivor && !duplicates.contains(&canonical) {
            duplicates.push(canonical);
        }
    }
    if duplicates.is_empty() {
        return;
    }
    let fresh: HashSet<Loc> = run.new.iter().map(|(message, _)| *message).collect();
    for duplicate in duplicates {
        let remote_id = state.remote_id(duplicate);
        // The loc being recorded can sit on a temporary duplicate that already
        // aliases the older Message. Do not delete the remote id that names it.
        if remote_id == state.remote_id(survivor) {
            continue;
        }
        state.merge_into(duplicate, survivor);
        if state.canonical(duplicate) != survivor || remote_id == state.remote_id(survivor) {
            continue;
        }
        if fresh.contains(&duplicate) {
            // The store never had this row. Do not announce it and then delete it.
            run.new.retain(|(message, _)| *message != duplicate);
        } else if !run.deleted.iter().any(|id| id == &remote_id) {
            run.deleted.push(remote_id.clone());
            state.remember_delete(remote_id, survivor);
        }
        run.moved.insert(survivor);
        state.remember_folders(survivor);
    }
}

/// What one backfill step did. `settled` means an id was stored or a gone UID was closed.
/// `pending` means a listed mailbox still has a UID to index.
struct Backfill {
    settled: bool,
    pending: bool,
}

/// One backfill step: up to [`ID_STEP_UIDS`] UIDs, in batches of [`ID_FETCH_BATCH`].
///
/// Mailboxes this call scanned come first. Mailboxes a window left for later come after
/// them, in the same step, so their ids are stored without another full scan between batches.
/// A mailbox that refuses EXAMINE is left unindexed and the step continues. A batch that
/// stores nothing defers those UIDs, spends them from the shared budget, and yields the
/// mailbox. One UID of room is kept so the next mailbox is still asked; the deferred set
/// is skipped on the next call, which is what leaves that mailbox a full step later.
/// A later call retries at most [`ID_RETRY_UIDS`] of them. A step that stores
/// no ids does not ask for another immediate page. Gmail does not use this index.
/// Folder open and search do not call this.
async fn backfill_indexed_ids(
    session: &mut Session,
    state: &mut State,
    run: &mut Run,
    listed: &[String],
    trusted: &HashSet<u32>,
) -> Result<Backfill> {
    if session.gmail() {
        return Ok(Backfill {
            settled: false,
            pending: false,
        });
    }
    let mut budget = StepBudget {
        tried: 0,
        started: std::time::Instant::now(),
        settled: false,
        attempted: false,
        refusals: 0,
    };
    let mut order = Vec::with_capacity(listed.len());
    for path in listed {
        if state
            .by_path(path)
            .is_some_and(|folder| trusted.contains(&folder.id))
        {
            order.push(path.as_str());
        }
    }
    for path in listed {
        if !order.contains(&path.as_str()) {
            order.push(path.as_str());
        }
    }
    // Probe only UIDs that were already deferred. Failures found in this step wait
    // until the next call, or the same 200 UIDs would be fetched twice.
    let mut probe_later = Vec::new();
    for path in order {
        if budget.exhausted() {
            break;
        }
        let (folder_id, uidvalidity, indexed) = {
            let Some(folder) = state.by_path(path) else {
                continue;
            };
            (folder.id, folder.uidvalidity, folder.ids_indexed)
        };
        if indexed {
            continue;
        }
        if state.unindexed_uids(folder_id).is_empty() {
            state.mark_ids_indexed(folder_id);
            continue;
        }
        // A server that refuses the mailbox keeps its state and is tried next time.
        // Refusing does not mark the mailbox indexed.
        let Some(mailbox) = examine(session, path).await? else {
            continue;
        };
        if mailbox.uidvalidity != uidvalidity {
            return Err(Error::CursorExpired(
                "the mailbox changed during copy lookup".into(),
            ));
        }
        if state.has_deferred(folder_id) {
            probe_later.push(folder_id);
        }
        index_indexable(session, state, run, folder_id, &mut budget).await?;
        if state.unindexed_uids(folder_id).is_empty() {
            state.mark_ids_indexed(folder_id);
        }
    }
    for folder_id in probe_later {
        if budget.exhausted() {
            break;
        }
        probe_deferred(session, state, run, folder_id, &mut budget).await?;
        if state.unindexed_uids(folder_id).is_empty() {
            state.mark_ids_indexed(folder_id);
        }
    }
    Ok(Backfill {
        settled: budget.settled,
        pending: folders_need_index(state, listed),
    })
}

/// How far this backfill step has gone. `tried` counts every UID a batch asked about,
/// including a batch the server refused or left unsettled. `attempted` is set once any
/// batch was fetched, so the time limit applies even when no UID settled. The clock
/// starts at the backfill, and it is not checked until that first batch has run.
struct StepBudget {
    tried: usize,
    started: std::time::Instant,
    settled: bool,
    attempted: bool,
    /// Tagged NO answers to a Message-ID fetch, in a row, across every mailbox this step.
    refusals: usize,
}

impl StepBudget {
    fn exhausted(&self) -> bool {
        self.tried >= ID_STEP_UIDS || (self.attempted && self.started.elapsed() >= ID_STEP_TIME)
    }

    fn room(&self) -> usize {
        ID_STEP_UIDS.saturating_sub(self.tried)
    }

    /// Counts UIDs that were stored or otherwise settled, and the rest of their batch.
    fn spend_answered(&mut self, uids: usize) {
        self.tried += uids;
        self.attempted = true;
        self.settled = true;
    }

    /// Counts a batch that stored nothing. Leaves [`ID_FAIL_RESERVE`] when the batch
    /// would take the rest of the step, so the next mailbox still starts. A batch that
    /// fits spends every UID. The reserve itself is spent by the following mailbox.
    fn spend_failed(&mut self, failed: usize) {
        let room = self.room();
        let spend = if room <= ID_FAIL_RESERVE {
            failed.min(room)
        } else {
            failed.min(room - ID_FAIL_RESERVE)
        };
        self.tried += spend;
        self.attempted = true;
    }

    fn note_refusal(&mut self) {
        self.refusals += 1;
    }

    fn note_answer(&mut self) {
        self.refusals = 0;
    }

    fn alone_stopped(&self) -> bool {
        self.refusals >= ID_ALONE_REFUSALS
    }
}

/// Fetches Message-IDs for UIDs that are not deferred. A batch that stores nothing
/// defers those UIDs and stops this mailbox so a later one can use the step.
async fn index_indexable(
    session: &mut Session,
    state: &mut State,
    run: &mut Run,
    folder_id: u32,
    budget: &mut StepBudget,
) -> Result<()> {
    let mut after = state
        .folder(folder_id)
        .map(|folder| folder.id_after)
        .unwrap_or(0);
    let mut seen_this_folder = HashSet::new();
    loop {
        if budget.exhausted() {
            break;
        }
        let batch = state
            .next_unindexed(folder_id, after, ID_FETCH_BATCH.min(budget.room()))
            .into_iter()
            .filter(|uid| seen_this_folder.insert(*uid))
            .collect::<Vec<_>>();
        if batch.is_empty() {
            break;
        }
        let settled = backfill_message_ids(session, state, run, folder_id, &batch, budget).await?;
        let failed: Vec<u32> = batch
            .iter()
            .copied()
            .filter(|uid| !settled.contains(uid))
            .collect();
        if !failed.is_empty() {
            state.defer_ids(folder_id, &failed);
        }
        after = *batch.last().expect("the batch is not empty");
        state.set_id_after(folder_id, after);
        if settled.is_empty() {
            // This mailbox yielded. A later readable UID waits for the next call.
            // The failed UIDs still spend the shared budget. `spend_failed` keeps one
            // UID of room, and the deferral above is what gives the next mailbox a
            // full step on the following call.
            budget.spend_failed(batch.len());
            break;
        }
        budget.spend_answered(batch.len());
    }
    Ok(())
}

/// Retries a short slice of UIDs deferred on an earlier call. When the whole slice
/// answers, the rest of the mailbox is indexed with the budget still left.
async fn probe_deferred(
    session: &mut Session,
    state: &mut State,
    run: &mut Run,
    folder_id: u32,
    budget: &mut StepBudget,
) -> Result<()> {
    if budget.exhausted() {
        return Ok(());
    }
    let (path, uidvalidity, retry_after) = {
        let Some(folder) = state.folder(folder_id) else {
            return Ok(());
        };
        (folder.path.clone(), folder.uidvalidity, folder.id_retry)
    };
    let batch = state.next_deferred(folder_id, retry_after, ID_RETRY_UIDS.min(budget.room()));
    if batch.is_empty() {
        return Ok(());
    }
    // The main walk already examined this mailbox. Select it again: a later mailbox
    // in the same step may have changed the selection.
    let Some(mailbox) = examine(session, &path).await? else {
        return Ok(());
    };
    if mailbox.uidvalidity != uidvalidity {
        return Err(Error::CursorExpired(
            "the mailbox changed during copy lookup".into(),
        ));
    }
    let settled = backfill_message_ids(session, state, run, folder_id, &batch, budget).await?;
    let answered = settled.len() == batch.len();
    if settled.is_empty() {
        budget.spend_failed(batch.len());
    } else {
        budget.spend_answered(batch.len());
    }
    if answered {
        state.clear_deferred(folder_id);
        index_indexable(session, state, run, folder_id, budget).await?;
    } else {
        state.forget_deferred(folder_id, settled);
        if let Some(&last) = batch.last() {
            state.set_id_retry(folder_id, last);
        }
    }
    Ok(())
}

/// Fetches Message-IDs for `uids` and stores each one that was answered or confirmed gone.
///
/// A tagged NO while the connection is still usable is not an answer and does not fail
/// the sync. The UID is retried alone until [`ID_ALONE_REFUSALS`] refusals in a row,
/// counting the batch, and across every mailbox in the step. The rest stay pending.
/// An answer resets that run, so one bad or stuck UID is still fetched alone when the
/// others succeed. A line the parser could not read (`incomplete`) is not an answer,
/// and a complete FETCH that omits a UID is not proof that the UID is gone. A readable
/// line with a UID and no header item is not proof that the message has no Message-ID.
/// Those UIDs stay pending so a later copy can still join. A connection error still
/// fails the call.
async fn backfill_message_ids(
    session: &mut Session,
    state: &mut State,
    run: &mut Run,
    folder: u32,
    uids: &[u32],
    budget: &mut StepBudget,
) -> Result<BTreeSet<u32>> {
    if uids.is_empty() {
        return Ok(BTreeSet::new());
    }
    budget.attempted = true;
    let set: UidSet = uids.iter().copied().collect();
    let mut settled = BTreeSet::new();
    if let Some(answer) = message_id_fetch(session, &set.to_string()).await? {
        budget.note_answer();
        for fetched in &answer.messages {
            if uids.contains(&fetched.uid) && note_backfill_id(state, run, folder, fetched) {
                settled.insert(fetched.uid);
            }
        }
        if answer.incomplete {
            // The batch was cut off. Retry below only the UIDs that did not settle.
        }
    } else {
        budget.note_refusal();
    }
    for &uid in uids {
        if settled.contains(&uid) {
            continue;
        }
        if budget.alone_stopped() {
            break;
        }
        let Some(one) = message_id_fetch(session, &uid.to_string()).await? else {
            // NO for this UID. Leave it pending. Another refusal in a row may stop the rest.
            budget.note_refusal();
            continue;
        };
        budget.note_answer();
        if !one.incomplete
            && let Some(fetched) = one.messages.iter().find(|message| message.uid == uid)
            && note_backfill_id(state, run, folder, fetched)
        {
            settled.insert(uid);
            continue;
        }
        if one.incomplete {
            continue;
        }
        let present = session.uid_present(&uid.to_string()).await?;
        if !present.contains(&uid) {
            state.mark_id_checked(Loc { folder, uid });
            settled.insert(uid);
        }
    }
    Ok(settled)
}

/// The Message-ID header fetch. `None` is a NO while the connection still works.
async fn message_id_fetch(
    session: &mut Session,
    set: &str,
) -> Result<Option<crate::session::FetchAnswer>> {
    match session
        .uid_fetch(
            set,
            "(UID BODY.PEEK[HEADER.FIELDS (MESSAGE-ID)])",
            None,
            Budget::Listing,
        )
        .await
    {
        Ok(answer) => Ok(Some(answer)),
        Err(Error::Rejected(_)) if session.usable() => Ok(None),
        Err(error) => Err(error),
    }
}

/// Stores the id from a backfill FETCH. A missing header item is not an answer.
/// A present header with no searchable Message-ID is checked and not fetched again.
fn note_backfill_id(state: &mut State, run: &mut Run, folder: u32, fetched: &Fetched) -> bool {
    let loc = Loc {
        folder,
        uid: fetched.uid,
    };
    let Some(header) = fetched.header.as_deref() else {
        return false;
    };
    if let Some(id) = headers::message_id(header)
        && is_searchable_message_id(&id)
    {
        state.set_message_id(loc, &id);
        merge_learned_id(state, run, loc, hash_message_id(&id));
    } else {
        state.mark_id_checked(loc);
    }
    true
}

/// A message in one mailbox with a wanted Message-ID.
pub(crate) struct Copy {
    pub(crate) uid: u32,
    pub(crate) message_id: String,
}

/// Outcome of searching one mailbox for Message-ID copies.
pub(crate) enum Copies {
    /// The mailbox opened and the search finished.
    Found(Vec<Copy>),
    /// The server refused `EXAMINE` on this mailbox.
    Unopened,
    /// The server refused `UID SEARCH HEADER Message-ID` with `BAD`.
    Refused,
}

/// The messages in `path` with one of the Message-IDs. Keeps an unopenable mailbox apart from
/// a refused `UID SEARCH HEADER Message-ID`. A Message-ID that is not printable ASCII is not
/// searched: its copies stay apart.
pub(crate) async fn copies_in(session: &mut Session, path: &str, ids: &[&str]) -> Result<Copies> {
    if session.search_refused(SearchForm::Header) {
        return Ok(Copies::Refused);
    }
    if examine(session, path).await?.is_none() {
        return Ok(Copies::Unopened);
    }
    match copies_selected(session, ids).await? {
        Some(copies) => Ok(Copies::Found(copies)),
        None => Ok(Copies::Refused),
    }
}

async fn copies_selected(session: &mut Session, ids: &[&str]) -> Result<Option<Vec<Copy>>> {
    let ids: Vec<&str> = ids
        .iter()
        .copied()
        .filter(|id| is_searchable_message_id(id))
        .collect();
    if ids.is_empty() {
        return Ok(Some(Vec::new()));
    }
    if session.search_refused(SearchForm::Header) {
        return Ok(None);
    }
    let mut hits: Vec<u32> = Vec::new();
    for batch in ids.chunks(SEARCH_BATCH) {
        if batch.len() > 1 && !session.search_refused(SearchForm::Or) {
            if let Some(uids) = session.try_uid_search(message_id_search(batch)).await? {
                hits.extend(uids);
                continue;
            }
            log::info!(
                "IMAP: the server refused compound OR UID SEARCH; searching one Message-ID at a time"
            );
            session.set_search_refused(SearchForm::Or);
        }
        for &id in batch {
            match session.try_uid_search(message_id_search(&[id])).await? {
                Some(uids) => hits.extend(uids),
                None => {
                    log::info!(
                        "IMAP: the server refused UID SEARCH HEADER Message-ID; skipping cross-folder copy search"
                    );
                    session.set_search_refused(SearchForm::Header);
                    return Ok(None);
                }
            }
        }
    }
    if hits.is_empty() {
        return Ok(Some(Vec::new()));
    }
    let set: UidSet = hits.into_iter().collect();
    let answer = session
        .uid_fetch(
            &set.to_string(),
            "(UID BODY.PEEK[HEADER.FIELDS (MESSAGE-ID)])",
            None,
            Budget::Listing,
        )
        .await?;
    let copies = answer
        .messages
        .into_iter()
        .filter_map(|fetched| {
            // The search matches substrings; the header must match exactly.
            let message_id = fetched.header.as_deref().and_then(headers::message_id)?;
            ids.contains(&message_id.as_str()).then_some(Copy {
                uid: fetched.uid,
                message_id,
            })
        })
        .collect();
    Ok(Some(copies))
}

/// `UID SEARCH OR OR HEADER Message-ID "a" HEADER Message-ID "b" HEADER Message-ID "c"`.
fn message_id_search(ids: &[&str]) -> Command {
    let mut search = Command::search();
    for _ in 1..ids.len() {
        search = search.raw("OR");
    }
    for id in ids {
        search = search.raw("HEADER Message-ID").string(id);
    }
    search
}

/// Moves the mailbox's marks after the picks. Returns true when it has more to report.
fn advance(state: &mut State, scan: &Scan, taken: usize) -> bool {
    let Some(folder) = state.folder_mut(scan.id) else {
        return false;
    };
    let all_above = taken >= scan.above;
    // New UIDs left for later must come back from CHANGEDSINCE, so the marks stay.
    if all_above {
        folder.modseq = scan.mailbox.highest_modseq.unwrap_or(0);
        folder.uidnext = scan.mailbox.uidnext;
    }
    if let Some(low) = scan.window_low {
        let waiting = scan.candidates.len() - scan.above;
        let taken_waiting = taken.saturating_sub(scan.above);
        if taken_waiting == waiting {
            folder.below = low;
        } else if taken_waiting > 0 {
            folder.below = scan.candidates[scan.above + taken_waiting - 1].uid;
        }
    }
    let more = !all_above || folder.below > 1 || taken < scan.candidates.len();
    folder.exists = (!more).then_some(scan.mailbox.exists);
    if !more && scan.checked.is_some() {
        folder.checked = scan.checked;
    }
    more
}

#[cfg(test)]
mod tests {
    use hyperbox_core::contract::model::Flags;

    use super::*;

    /// `resolve_gone` removes the old copy, and `remove` clears its Message-ID. Promotion
    /// has to copy that id onto the alias first, or a later copy cannot find the survivor.
    #[test]
    fn resolve_gone_keeps_the_message_id_on_the_promoted_alias() {
        let mut state = State::default();
        let inbox = state.add_folder("INBOX", 1, 0, 1);
        let archive = state.add_folder("Archive", 2, 0, 1);
        let old = Loc {
            folder: inbox,
            uid: 1,
        };
        let alias = Loc {
            folder: archive,
            uid: 5,
        };
        state.add(old, Flags::default(), None);
        state.add(alias, Flags::default(), Some(old));
        state.set_message_id(old, "m@example.com");
        let mut run = Run::default();
        let promoted = resolve_gone(&mut state, &mut run, &BTreeSet::from([old]), true);
        assert_eq!(promoted, vec![alias]);
        assert_eq!(run.deleted, vec!["INBOX/1:1".to_owned()]);
        assert_eq!(state.id_hash(alias), Some(hash_message_id("m@example.com")));
        assert!(state.id_hash(old).is_none());
        assert!(!state.is_known(old));
        assert!(!state.is_alias(alias));
        assert_eq!(state.known_copy_in(archive, "m@example.com"), Some(alias));
    }

    fn fresh_budget() -> StepBudget {
        StepBudget {
            tried: 0,
            started: std::time::Instant::now(),
            settled: false,
            attempted: false,
            refusals: 0,
        }
    }

    #[test]
    fn a_failed_batch_that_fills_the_step_leaves_room_for_the_next_mailbox() {
        let mut budget = fresh_budget();
        budget.spend_failed(ID_STEP_UIDS);
        assert!(
            !budget.exhausted(),
            "one failed mailbox took the whole step"
        );
        assert_eq!(budget.room(), ID_FAIL_RESERVE);
        budget.spend_failed(ID_FAIL_RESERVE);
        assert!(budget.exhausted());
        assert!(budget.attempted);
    }

    #[test]
    fn a_short_failed_batch_counts_every_uid() {
        let mut budget = fresh_budget();
        budget.spend_failed(ID_RETRY_UIDS);
        assert_eq!(budget.tried, ID_RETRY_UIDS);
        assert!(budget.attempted);
        assert!(!budget.settled);
        assert!(!budget.exhausted());
    }

    #[test]
    fn the_time_limit_applies_after_a_failed_attempt_even_when_nothing_was_counted() {
        let mut waiting = fresh_budget();
        waiting.started = std::time::Instant::now()
            .checked_sub(ID_STEP_TIME + std::time::Duration::from_secs(1))
            .expect("the clock can go back one step");
        assert!(!waiting.exhausted(), "the first batch must still run");
        waiting.attempted = true;
        assert!(waiting.exhausted());
    }

    #[test]
    fn four_refusals_in_a_row_stop_the_per_uid_fallback_and_an_answer_resets_it() {
        let mut budget = fresh_budget();
        for _ in 0..ID_ALONE_REFUSALS - 1 {
            budget.note_refusal();
            assert!(!budget.alone_stopped());
        }
        budget.note_refusal();
        assert!(budget.alone_stopped());
        budget.note_answer();
        assert!(!budget.alone_stopped());
    }
}
