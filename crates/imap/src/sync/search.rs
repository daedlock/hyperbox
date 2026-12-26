//! Interactive search uses read-only mailbox selection and the same IDs and header fetches as sync.
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashSet};

use hyperbox_core::contract::model::FolderRole;
use hyperbox_core::contract::query::{FolderRef, Query, State as MailState, Term};
use hyperbox_core::contract::source::{Change, RemoteFolder, SearchPage, SyncCursor};
use hyperbox_core::contract::{Error, Result};

use super::{
    Run, account_state, fetch_headers, join_copies, mailbox_unavailable, selected_headers,
};
use crate::cursor::Loc;
use crate::session::{Budget, Command, Session};
use crate::uidset::UidSet;

fn date(timestamp: i64) -> Result<String> {
    let date = time::OffsetDateTime::from_unix_timestamp(timestamp)
        .map_err(|_| Error::Invalid("Date outside the IMAP search range".into()))?;
    Ok(format!(
        "{}-{}-{:04}",
        date.day(),
        &date.month().to_string()[..3],
        date.year()
    ))
}

pub(crate) fn criteria(query: &Query, gmail: bool) -> Result<Command> {
    if gmail {
        let expression = hyperbox_core::gmail_search::gmail_query(query)?;
        // The mailbox selection limits visibility. Gmail's own query otherwise
        // excludes Spam/Trash even when the user explicitly searches those folders.
        return Ok(search_command(!expression.is_ascii())
            .raw("X-GM-RAW")
            .string(&format!("in:anywhere {expression}")));
    }
    let utf8 = query.clauses.iter().any(|c| match &c.term {
        Term::Text(v) | Term::TextPrefix(v) | Term::From(v) | Term::To(v) | Term::Subject(v) => {
            !v.is_ascii()
        }
        _ => false,
    });
    let mut keys = search_command(utf8);
    let mut positive_folder = None;
    for clause in &query.clauses {
        if let Term::In(folder) = &clause.term {
            if !clause.negated
                && positive_folder
                    .replace(folder)
                    .is_some_and(|other| other != folder)
            {
                return Err(Error::Rejected(
                    "Search in one folder at a time on IMAP.".into(),
                ));
            }
            continue;
        }
        if clause.negated {
            keys = keys.raw("NOT");
        }
        keys = match &clause.term {
            Term::Text(v) | Term::TextPrefix(v) => keys.raw("TEXT").string(v),
            Term::From(v) => keys.raw("FROM").string(v),
            Term::To(v) => keys.raw("OR TO").string(v).raw("CC").string(v),
            Term::Subject(v) => keys.raw("SUBJECT").string(v),
            Term::Is(MailState::Unread) => keys.raw("UNSEEN"),
            Term::Is(MailState::Starred) => keys.raw("FLAGGED"),
            Term::After(t) => keys.raw("SENTSINCE").raw(date(*t)?),
            Term::Before(t) => keys.raw("SENTBEFORE").raw(date(*t)?),
            Term::HasAttachment => {
                return Err(Error::Rejected(
                    "This IMAP server cannot search for attachments.".into(),
                ));
            }
            Term::Is(MailState::Automated) => {
                return Err(Error::Rejected(
                    "Automated mail can only be searched on this computer.".into(),
                ));
            }
            Term::Account(_) => {
                return Err(Error::Invalid(
                    "Select an account before searching its server.".into(),
                ));
            }
            Term::In(_) => unreachable!(),
        };
    }
    Ok(keys)
}

fn search_command(utf8: bool) -> Command {
    let command = Command::search();
    let command = if utf8 {
        command.raw("CHARSET UTF-8")
    } else {
        command
    };
    command.raw("UNDELETED")
}

fn matches(folder: &RemoteFolder, reference: &FolderRef) -> bool {
    match reference {
        FolderRef::Role(role) => folder.role == Some(*role),
        FolderRef::Name(name) => folder.name.eq_ignore_ascii_case(name),
    }
}

fn matches_folders(query: &Query, folders: &[RemoteFolder], paths: &[String]) -> bool {
    query.clauses.iter().all(|c| match &c.term {
        Term::In(r) => {
            folders
                .iter()
                .any(|f| matches(f, r) && paths.contains(&f.remote_id))
                != c.negated
        }
        _ => true,
    })
}

fn search_folders<'a>(
    folders: &'a [RemoteFolder],
    query: &Query,
    gmail: bool,
) -> Result<Vec<&'a RemoteFolder>> {
    if gmail {
        // All Mail contains every Gmail message except Spam and Trash. A hidden
        // All Mail needs the other visible labels as a fallback. X-GM-RAW
        // evaluates named, overlapping and virtual labels on the message itself.
        let has_all = folders.iter().any(|f| f.role == Some(FolderRole::All));
        let trash_or_spam = |folder: &RemoteFolder| {
            matches!(folder.role, Some(FolderRole::Trash | FolderRole::Spam))
        };
        let eligible = folders.iter().filter(|folder| {
            if trash_or_spam(folder) {
                return !query
                    .clauses
                    .iter()
                    .any(|c| c.negated && matches!(&c.term, Term::In(r) if matches(folder, r)));
            }
            !has_all || folder.role == Some(FolderRole::All)
        });
        return Ok(eligible.collect());
    }
    for clause in &query.clauses {
        if let Term::In(FolderRef::Role(role)) = &clause.term
            && !folders.iter().any(|f| f.role == Some(*role))
            && !(clause.negated && matches!(role, FolderRole::Spam | FolderRole::Trash))
        {
            return Err(Error::Rejected(
                "This IMAP account has no mailbox for that folder operator.".into(),
            ));
        }
    }
    Ok(folders
        .iter()
        .filter(|folder| {
            query.clauses.iter().all(|c| match &c.term {
                Term::In(reference) => matches(folder, reference) != c.negated,
                _ => true,
            })
        })
        .collect())
}

pub(crate) async fn run(
    session: &mut Session,
    query: &Query,
    limit: usize,
    cursor: Option<&SyncCursor>,
    stored: &dyn hyperbox_core::contract::source::StoredMessages,
) -> Result<SearchPage> {
    let limit = limit.min(200);
    let mut state = account_state(cursor)?;
    let folders = session.list().await?;
    let listed: Vec<_> = folders.iter().map(|f| f.remote_id.clone()).collect();
    let gmail = session.gmail();
    let may_have_known_copies = !gmail && state.folders.iter().any(|f| !f.known.is_empty());
    let mut hits = Vec::new();
    let mut more = false;
    let targets = search_folders(&folders, query, gmail)?;
    let single_mailbox = targets.len() == 1;
    let excluded_folders: Vec<_> = folders
        .iter()
        .filter(|f| {
            !gmail
                && query
                    .clauses
                    .iter()
                    .any(|c| c.negated && matches!(&c.term, Term::In(r) if matches(f,r)))
        })
        .collect();
    for folder in targets {
        let path = &folder.remote_id;
        let mailbox = session.examine(path).await?;
        if mailbox.exists == 0 {
            continue;
        }
        let mut uids = session.uid_search(criteria(query, gmail)?).await?;
        if uids.is_empty() {
            continue;
        }
        if uids.len() > limit {
            more = true;
            uids.select_nth_unstable_by(limit, |a, b| b.cmp(a));
            uids.truncate(limit);
        }
        let id = match state.by_path(path) {
            Some(f) if f.uidvalidity != mailbox.uidvalidity => {
                return Err(Error::CursorExpired(
                    "The searched mailbox has changed.".into(),
                ));
            }
            Some(f) => f.id,
            None => state.add_folder(
                path,
                mailbox.uidvalidity,
                mailbox.highest_modseq.unwrap_or(0),
                mailbox.uidnext,
            ),
        };
        let set: UidSet = uids.into_iter().collect();
        // Discover IDs before asking SQLite which headers to transfer. A Gmail
        // message may already be stored under the UID of an entirely different label.
        let items = if gmail {
            "(UID INTERNALDATE X-GM-MSGID)"
        } else if may_have_known_copies || !excluded_folders.is_empty() {
            "(UID FLAGS INTERNALDATE BODY.PEEK[HEADER.FIELDS (MESSAGE-ID)])"
        } else {
            "(UID INTERNALDATE)"
        };
        for fetched in session
            .uid_fetch(&set.to_string(), items, None, Budget::Listing)
            .await?
            .messages
        {
            let loc = Loc {
                folder: id,
                uid: fetched.uid,
            };
            let remote_id = if gmail {
                crate::gmail::remote_id(fetched.gmail_id.ok_or_else(crate::gmail::incomplete)?)
            } else {
                state.remote_id(state.canonical(loc))
            };
            hits.push((loc, fetched, remote_id));
        }
        // Retain just the current page across folders, including any Message-ID
        // needed to check excluded copies. No full headers have been requested.
        hits.sort_unstable_by_key(|(loc, meta, _)| {
            (Reverse(meta.internal_date), loc.folder, Reverse(loc.uid))
        });
        if hits.len() > limit {
            more = true;
            hits.truncate(limit);
        }
    }
    if hits.is_empty() {
        return Ok(SearchPage {
            more,
            ..Default::default()
        });
    }
    // Generic IMAP gives a copy in another folder a different UID. Resolve an
    // unfamiliar locator by Message-ID before looking up the durable header.
    let mut looked_for_copies = false;
    let mut new_aliases = BTreeMap::new();
    if may_have_known_copies {
        let candidate_ids: BTreeSet<_> = hits
            .iter()
            .filter(|(loc, _, _)| !state.is_known(*loc))
            .filter_map(|(_, meta, _)| {
                meta.header
                    .as_deref()
                    .and_then(hyperbox_mime::headers::message_id)
            })
            .collect();
        if !candidate_ids.is_empty() {
            let ids: Vec<_> = candidate_ids.iter().map(String::as_str).collect();
            // Search does not scan mailboxes for expunges, so every index hit is checked.
            let trusted = HashSet::new();
            let copies =
                super::find_known_copies(session, &mut state, &listed, &ids, &trusted).await?;
            looked_for_copies = true;
            for (loc, meta, remote_id) in &mut hits {
                if !state.is_known(*loc)
                    && let Some(id) = meta
                        .header
                        .as_deref()
                        .and_then(hyperbox_mime::headers::message_id)
                    && let Some(copy) = copies.get(&id)
                {
                    let canonical = state.canonical(*copy);
                    *remote_id = state.remote_id(canonical);
                    new_aliases.insert(*loc, canonical);
                }
            }
        }
    }
    let ids = hits.iter().map(|(_, _, id)| id.clone()).collect::<Vec<_>>();
    let known = stored.existing(&ids).await?;
    let mut headers = BTreeMap::new();
    let mut reusable = BTreeMap::new();
    let mut locs = Vec::with_capacity(hits.len());
    let mut missing = Vec::new();
    for (loc, meta, remote_id) in hits {
        locs.push(loc);
        if new_aliases.contains_key(&loc) {
            // This membership is new even when the canonical header is durable.
            // Keep the probe and refresh the canonical message after joining it.
            headers.insert(loc, meta);
        } else if known.contains(&remote_id) {
            reusable.insert(loc, (meta.internal_date, remote_id));
            headers.insert(loc, meta);
        } else {
            missing.push(loc);
        }
    }
    if !missing.is_empty() {
        if single_mailbox && !looked_for_copies {
            let set: UidSet = missing.iter().map(|loc| loc.uid).collect();
            for fetched in selected_headers(session, &set).await? {
                headers.insert(
                    Loc {
                        folder: missing[0].folder,
                        uid: fetched.uid,
                    },
                    fetched,
                );
            }
        } else {
            let (found, unreadable) = fetch_headers(session, &state, &missing).await?;
            if !unreadable.is_empty() {
                return Err(mailbox_unavailable());
            }
            headers.extend(found);
        }
    }

    // Generic IMAP tests a mailbox, not all the copies of a message. A matching
    // Inbox UID may also exist in an excluded folder that has never been synced.
    if !excluded_folders.is_empty() {
        let ids: BTreeSet<_> = headers
            .values()
            .filter_map(|h| {
                h.header
                    .as_deref()
                    .and_then(hyperbox_mime::headers::message_id)
            })
            .collect();
        if !ids.is_empty() {
            let ids: Vec<_> = ids.iter().map(String::as_str).collect();
            let mut excluded = BTreeSet::new();
            for f in excluded_folders {
                match super::copies_in(session, &f.remote_id, &ids).await? {
                    super::Copies::Found(copies) => {
                        for copy in copies {
                            excluded.insert(copy.message_id);
                        }
                    }
                    super::Copies::Unopened => return Err(mailbox_unavailable()),
                    super::Copies::Refused => {
                        return Err(Error::Rejected(
                            "This IMAP server cannot exclude folders by Message-ID.".into(),
                        ));
                    }
                }
            }
            headers.retain(|_, h| {
                !h.header
                    .as_deref()
                    .and_then(hyperbox_mime::headers::message_id)
                    .is_some_and(|id| excluded.contains(&id))
            });
        }
    }

    let mut run = Run::default();
    let mut new = Vec::new();
    let mut new_locs = Vec::new();
    let mut refreshed_flags = BTreeMap::new();
    let mut ranked_ids = Vec::new();
    for loc in locs {
        let Some(header) = headers.remove(&loc) else {
            continue;
        };
        if let Some(earlier) = new_aliases.get(&loc).copied() {
            let flags = header.flags.ok_or_else(|| Error::Server {
                message: "IMAP omitted the flags of a matched copy".into(),
                retry_after: None,
            })?;
            // `earlier` was resolved before this call recorded the older Message-ID.
            // Resolve it again so the third copy joins the older Message, not the
            // temporary duplicate that copy was merged into.
            let canonical = state.canonical(earlier);
            state.add(loc, flags, Some(canonical));
            super::record_message_id(&mut state, &mut run, loc, header.header.as_deref());
            new_locs.push(loc);
            let root = state.canonical(canonical);
            run.moved.insert(root);
            state.remember_folders(root);
            continue;
        }
        if let Some((date, id)) = reusable.remove(&loc) {
            if !gmail {
                super::record_message_id(&mut state, &mut run, loc, header.header.as_deref());
            }
            let canonical = state.canonical(loc);
            let remote_id = if gmail {
                id
            } else {
                state.remote_id(canonical)
            };
            if gmail || matches_folders(query, &folders, &state.paths(canonical)) {
                ranked_ids.push((date, remote_id));
            }
            // Revalidation checks membership only. Leave FLAGS, Gmail labels and
            // UID alias baselines for the account's regular change reconciliation.
            continue;
        }
        if state.is_known(loc) {
            if !gmail {
                super::record_message_id(&mut state, &mut run, loc, header.header.as_deref());
            }
            let canonical = state.canonical(loc);
            if !state.is_alias(loc)
                && let Some(flags) = header.flags
            {
                refreshed_flags.insert(state.remote_id(canonical), flags);
            }
            run.new.push((canonical, header));
        } else {
            new_locs.push(loc);
            new.push((loc, header));
        }
    }
    // No mailbox was scanned for expunges. Index hits are checked inside the join.
    let trusted = HashSet::new();
    join_copies(session, &mut state, &mut run, &listed, new, &trusted).await?;
    // A previously unseen alias of a cached message also matches. Return the canonical
    // summary so the row can be opened without creating a second stored message.
    let summarized: BTreeSet<_> = run.new.iter().map(|(loc, _)| *loc).collect();
    let missing: Vec<_> = run.moved.difference(&summarized).copied().collect();
    if !missing.is_empty() {
        let (added, unreadable) = fetch_headers(session, &state, &missing).await?;
        if !unreadable.is_empty() || added.len() != missing.len() {
            return Err(mailbox_unavailable());
        }
        for (canonical, header) in added {
            if let Some(flags) = header.flags {
                refreshed_flags.insert(state.remote_id(canonical), flags);
            }
            run.new.push((canonical, header));
        }
    }
    let mut seen = BTreeSet::new();
    let mut summaries: Vec<_> = run
        .into_changes(session, &state)
        .await?
        .into_iter()
        .filter_map(|c| {
            let Change::Summary(mut s) = c else {
                return None;
            };
            if let Some(flags) = refreshed_flags.get(&s.remote_id) {
                s.flags = *flags;
            }
            let folders_match = gmail || matches_folders(query, &folders, &s.folders);
            (folders_match && seen.insert(s.remote_id.clone())).then_some(s)
        })
        .collect();
    summaries.sort_by_key(|s| Reverse(s.received));
    ranked_ids.extend(summaries.iter().map(|s| (s.received, s.remote_id.clone())));
    ranked_ids.sort_by(|(da, a), (db, b)| db.cmp(da).then_with(|| a.cmp(b)));
    let mut emitted = HashSet::new();
    let remote_ids = ranked_ids
        .into_iter()
        .map(|(_, id)| id)
        .filter(|id| emitted.insert(id.clone()))
        .collect();
    // Only teach sync about copies the caller will actually store. A negative folder
    // clause can exclude an otherwise matching UID through another copy or Gmail label.
    let skipped: Vec<_> = new_locs
        .iter()
        .copied()
        .filter(|loc| !seen.contains(&state.remote_id(state.canonical(*loc))))
        .collect();
    let added = new_locs.len() > skipped.len();
    for loc in skipped {
        state.remove(loc);
    }
    // Search cannot return Deleted or Folders. A merge stays in the cursor until the
    // next sync or folder open emits it. Save that cursor even when no new row was added.
    // Pending entries already in the cursor are not a new change: returning them again
    // would replace the account cursor on a search that only revalidated a known copy.
    Ok(SearchPage {
        remote_ids,
        messages: summaries,
        more,
        identity_state: (added || state.dirty).then(|| state.encode()),
    })
}
