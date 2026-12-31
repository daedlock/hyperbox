//! A scripted in-memory `MailSource` and fixture mail (example.com addresses only).
//! No network, no real accounts.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use hyperbox_core::contract::model::{Flags, FolderRole, Timestamp};
use hyperbox_core::contract::query::Query;
use hyperbox_core::contract::source::{
    Action, Applied, Change, Changes, DeltaKind, MailCapabilities, MailSource, MailSubmission,
    Priority, Progress, PushKind, RemoteFolder, RemoteMessage, RemoteSummary, SearchPage, SentCopy,
    SyncCursor,
};
use hyperbox_core::contract::{BoxFuture, Error, Result};
use hyperbox_core::groups::{one_by_one, split};
use tokio::time::Instant;

/// How the server names a Message after a move or trash. With `Copyuid` and `Unknown` the ids
/// are mailbox UIDs: a move or trash of a gone id is `Applied::Unknown`, as `hyperbox-imap`
/// answers it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Ids {
    /// The id stays, and `apply` says so (`Applied::Unchanged`).
    #[default]
    Stable,
    /// The id stays, but `apply` cannot tell (`Applied::Unknown`).
    Silent,
    /// IMAP with UIDPLUS: a new UID, and `apply` gives it (COPYUID, `Applied::Renamed`).
    Copyuid,
    /// IMAP without UIDPLUS: a new UID, and `apply` cannot tell it (`Applied::Unknown`).
    Unknown,
}

/// A Message as the fake server has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    pub raw: Vec<u8>,
    pub flags: Flags,
    pub folders: Vec<String>,
    pub thread: Option<String>,
}

/// What the fake server answers, and what it was asked.
#[derive(Default)]
pub struct Script {
    pub mirror_hold: Option<Arc<tokio::sync::Notify>>,
    /// Answers to `mirror_draft`, in order; `Ok` when none is left.
    pub mirror_answers: VecDeque<Result<()>>,
    /// `connect` says the server keeps no draft copies (JMAP), and `mirror_draft`
    /// refuses as the contract's default does.
    pub no_draft_mirror: bool,
    pub mirrored: Vec<(i64, Option<Vec<u8>>)>,
    /// The server's Messages by `remote_id`. `Fake::page` and `Fake::seed` fill it; `apply`
    /// changes it.
    pub server: BTreeMap<String, Remote>,
    pub ids: Ids,
    /// The server has labels (Gmail): a delete takes the whole Message, with its other labels.
    /// Else (IMAP, JMAP) a copy in another Folder stays.
    pub labels: bool,
    /// `connect` says the server can only diff (`DeltaKind::FullDiff`); else it has a history.
    pub full_diff: bool,
    /// Moves that gave a Message a new id: (old, new).
    pub renames: Vec<(String, String)>,
    next_uid: u32,
    /// `apply` waits this long before it acts (an action in flight).
    pub apply_delay: Option<Duration>,
    /// The server did a change (`apply`, or a request of a group), and its answer needs this long.
    pub answer_delay: Option<Duration>,
    /// One request changes many Messages (contract v26), and the server refuses it as a whole
    /// when it cannot change one of them. Each request is one `apply_all` in `calls`.
    pub groups: bool,
    /// The changes and the priority of each `apply_all`.
    pub group_sizes: Vec<(usize, Priority)>,
    /// The next `apply_all` gives only this many results (a bug in a source).
    pub short_answer: Option<usize>,
    /// `folders` panics (a bug in a source).
    pub panic_on_folders: bool,
    /// The next `apply` acts, then answers `Offline` (the answer was lost).
    pub lose_next_answer: bool,
    /// Answers to `sync` for one cursor, before `pages`.
    pub by_cursor: Vec<(SyncCursor, Changes)>,
    pub folders: Vec<RemoteFolder>,
    /// Answers to `sync`, in order. When none is left: no changes, the same cursor.
    pub pages: VecDeque<Result<Changes>>,
    /// While set, every call fails with this error (offline, sign-in expired).
    pub down: Option<Error>,
    /// `folders` waits this long before it answers.
    pub folders_delay: Option<Duration>,
    /// `sync` waits this long before it answers (a slow server).
    pub sync_delay: Option<Duration>,
    /// `send` takes the Message (it is in `sent`), then waits this long before it answers:
    /// a send in progress.
    pub send_delay: Option<Duration>,
    /// Answers to `apply`, `send` and `append`, in order; `Ok` when none is left (`send`:
    /// `send_keeps_copy` decides the Sent copy).
    pub apply_answers: VecDeque<Result<()>>,
    /// `apply` of an action on these Messages always fails with this error (a Message the
    /// server cannot change), after `apply_answers`.
    pub apply_errors: HashMap<String, Error>,
    pub send_answers: VecDeque<Result<SentCopy>>,
    pub append_answers: VecDeque<Result<()>>,
    /// Attachment bytes by `(remote_id, part)`.
    pub files: BTreeMap<(String, String), Vec<u8>>,
    /// `fetch_attachment` sends each file in four steps, this long apart.
    pub file_step: Duration,
    /// `fetch_attachment` fails with this after half of the file (offline mid-download).
    pub file_cut: Option<Error>,
    /// `fetch_attachment` never ends after half of the file (the app quits meanwhile).
    pub file_stall: bool,
    /// A background `fetch_attachment` finds the connection busy (IMAP).
    pub file_busy: bool,
    /// The priority of each `fetch_attachment` that started.
    pub file_priorities: Vec<Priority>,
    /// The server keeps the Sent copy and names it (Gmail); else the engine appends one (SMTP).
    pub send_keeps_copy: bool,

    /// Contract v8. The whole messages that `body` gives, by `remote_id` (`Fake::summaries`
    /// fills it). A Message that is not here is gone from the server.
    pub bodies: BTreeMap<String, Vec<u8>>,
    /// `body` waits this long before it answers.
    pub body_delay: Option<Duration>,
    /// Another command owns the background connection until this instant.
    pub prefetch_busy_until: Option<Instant>,
    /// While set, `body` fails with this error (and nothing else does).
    pub body_down: Option<Error>,
    /// `body` of these Messages always fails with this error.
    pub body_errors: HashMap<String, Error>,
    /// The `remote_id` of every `body` call, in order.
    pub body_ids: Vec<String>,
    /// Includes requests that a folder switch cancels before a response.
    pub body_started: Vec<String>,
    pub total: Option<u64>,
    pub window: Option<u32>,
    /// Answers to `older`, in order. When none is left: no older mail.
    pub older_pages: VecDeque<Result<Changes>>,
    pub older_cursors: Vec<Option<SyncCursor>>,
    pub search_page: Vec<RemoteSummary>,
    /// The query of each `search` call, in order.
    pub searches: Vec<Query>,
    pub search_headers: Vec<String>,
    pub folder_pages: VecDeque<Result<Changes>>,
    /// IDLE-style push (contract v14c): a notify per Folder that `watch` reports. Empty: no
    /// push.
    pub folder_push: HashMap<String, Arc<tokio::sync::Notify>>,
    /// The push watches several Folders at once (`PushKind::Idle { many }`); else the first.
    pub push_many: bool,
    /// The push is one stream for the account (`PushKind::EventSource`).
    pub push_stream: bool,
    /// The Folders of each `watch` call, in order.
    pub watched: Vec<Vec<String>>,
    /// How many times a person asked to refresh (`refresh`).
    pub refreshes: usize,
    pub rechecks: Vec<Vec<String>>,
    pub rechecked_changes: Vec<Change>,
    /// `recheck_members` fails with these errors first, in order.
    pub recheck_errors: VecDeque<Error>,
    pub recheck_delay: Option<Duration>,
    pub folder_reads: Vec<(String, Option<SyncCursor>)>,

    /// Every call: its name and tokio time.
    pub calls: Vec<(&'static str, Instant)>,
    pub sync_cursors: Vec<Option<SyncCursor>>,
    pub applied: Vec<Action>,
    pub sent: Vec<(Vec<u8>, Option<String>)>,
    pub appended: Vec<(String, Vec<u8>, Flags)>,
}

#[derive(Default)]
pub struct Fake(Mutex<Script>);

impl Fake {
    pub fn new(folders: Vec<RemoteFolder>) -> Arc<Self> {
        let fake = Self::default();
        fake.script().folders = folders;
        Arc::new(fake)
    }

    pub fn script(&self) -> MutexGuard<'_, Script> {
        self.0.lock().unwrap()
    }

    /// A sync answer; its changes also happen on the server.
    pub fn page(&self, changes: Vec<Change>, cursor: &str, more: bool) {
        self.seed(&changes);
        self.script().pages.push_back(Ok(Changes {
            changes,
            cursor: SyncCursor(cursor.into()),
            more,
            unopened: Vec::new(),
        }));
    }

    /// Changes on the server, without a sync answer.
    pub fn seed(&self, changes: &[Change]) {
        let mut s = self.script();
        for change in changes {
            match change {
                Change::New(m) => {
                    s.server.insert(
                        m.remote_id.clone(),
                        Remote {
                            raw: m.raw.clone(),
                            flags: m.flags,
                            folders: m.folders.clone(),
                            thread: m.provider_thread.clone(),
                        },
                    );
                }
                Change::Summary(m) => {
                    s.server.insert(
                        m.remote_id.clone(),
                        Remote {
                            raw: m.headers.clone(),
                            flags: m.flags,
                            folders: m.folders.clone(),
                            thread: m.provider_thread.clone(),
                        },
                    );
                }
                Change::Flags { remote_id, flags } => {
                    if let Some(m) = s.server.get_mut(remote_id) {
                        m.flags = *flags;
                    }
                }
                Change::Folders { remote_id, folders } => {
                    if let Some(m) = s.server.get_mut(remote_id) {
                        m.folders = folders.clone();
                    }
                }
                Change::Deleted { remote_id } => {
                    s.server.remove(remote_id);
                    s.bodies.remove(remote_id);
                }
            }
        }
    }

    /// Message `n` (remote id `m<n>`) in the Inbox without its body, received at `at`
    /// (Unix seconds; it has no Date header). Its whole message is ready for `body`.
    pub fn summary(&self, n: u32, at: Timestamp) -> Change {
        let whole = raw(n);
        let text = String::from_utf8(whole.clone()).unwrap();
        let (head, _) = text.split_once("\r\n\r\n").unwrap();
        let headers: String = head
            .split("\r\n")
            .filter(|line| !line.starts_with("Date:"))
            .map(|line| format!("{line}\r\n"))
            .collect();
        self.script().bodies.insert(format!("m{n}"), whole.clone());
        Change::Summary(RemoteSummary {
            arrived: false,
            remote_id: format!("m{n}"),
            provider_thread: None,
            folders: vec!["INBOX".into()],
            flags: Flags::default(),
            received: Some(at),
            headers: format!("{headers}\r\n").into_bytes(),
            snippet: format!("The gate moved to B{n}."),
            size: whole.len() as u64,
        })
    }

    /// The Message on the server.
    pub fn remote(&self, remote_id: &str) -> Option<Remote> {
        self.script().server.get(remote_id).cloned()
    }

    /// Every Message on the server with its Folders: `"m1: INBOX, Travel"`.
    pub fn listing(&self) -> Vec<String> {
        let server = &self.script().server;
        let mut rows: Vec<String> = server
            .iter()
            .map(|(id, m)| row(id, m.folders.iter().map(String::as_str)))
            .collect();
        rows.sort();
        rows
    }

    /// A sync answer that reports the renames so far: the old id deleted, the new one new.
    pub fn rename_page(&self, cursor: &str) {
        let changes = self.script().rename_changes();
        self.page(changes, cursor, false);
    }

    /// A full sync answer: every Message on the server as new.
    pub fn full_page(&self, cursor: &str) {
        let changes = self
            .script()
            .server
            .iter()
            .map(|(id, m)| {
                Change::New(RemoteMessage {
                    remote_id: id.clone(),
                    provider_thread: m.thread.clone(),
                    folders: m.folders.clone(),
                    flags: m.flags,
                    received: None,
                    raw: m.raw.clone(),
                })
            })
            .collect();
        self.page(changes, cursor, false);
    }

    pub fn calls(&self, name: &str) -> Vec<Instant> {
        self.script()
            .calls
            .iter()
            .filter(|(n, _)| *n == name)
            .map(|(_, t)| *t)
            .collect()
    }

    /// Every IMAP-style id on the server changes (a new UIDVALIDITY).
    pub fn renumber(&self) {
        let mut s = self.script();
        let old = std::mem::take(&mut s.server);
        for (id, m) in old {
            s.server.insert(format!("{id}-v2"), m);
        }
    }

    /// One request that does the changes of all these Messages, or of none.
    async fn request(&self, actions: &[Action]) -> Result<Vec<Applied>> {
        let delay = self.call("apply_all")?.apply_delay;
        if let Some(d) = delay {
            tokio::time::sleep(d).await;
        }
        let (applied, lost, delay) = {
            let mut s = self.script();
            s.apply_answers.pop_front().unwrap_or(Ok(()))?;
            let bad = actions.iter().find_map(|a| s.apply_errors.get(target(a)));
            if let Some(error) = bad {
                return Err(error.clone());
            }
            let mailbox_uids = matches!(s.ids, Ids::Copyuid | Ids::Unknown);
            let gone = |a: &Action| {
                let refused = match a {
                    Action::SetFlags { .. } => true,
                    Action::Move { .. } | Action::Trash { .. } => !mailbox_uids,
                    Action::Delete { .. } => false,
                };
                refused && !s.server.contains_key(target(a))
            };
            if actions.iter().any(gone) {
                return Err(Error::NotFound("no such message".into()));
            }
            let mut applied = Vec::with_capacity(actions.len());
            for action in actions {
                applied.push(s.act(action)?);
                s.applied.push(action.clone());
            }
            (
                applied,
                std::mem::take(&mut s.lose_next_answer),
                s.answer_delay,
            )
        };
        if let Some(d) = delay {
            tokio::time::sleep(d).await;
        }
        if lost {
            return Err(Error::Offline("connection lost".into()));
        }
        Ok(applied)
    }

    fn call(&self, name: &'static str) -> Result<MutexGuard<'_, Script>> {
        let mut s = self.script();
        s.calls.push((name, Instant::now()));
        match &s.down {
            Some(e) => Err(e.clone()),
            None => Ok(s),
        }
    }
}

impl Script {
    /// The renames so far as changes (old id deleted, new id new), as an IMAP server reports a
    /// move in its next sync.
    fn rename_changes(&mut self) -> Vec<Change> {
        std::mem::take(&mut self.renames)
            .into_iter()
            .flat_map(|(old, new)| {
                let moved = self.server.get(&new).cloned().map(|m| {
                    Change::New(RemoteMessage {
                        remote_id: new,
                        provider_thread: m.thread,
                        folders: m.folders,
                        flags: m.flags,
                        received: None,
                        raw: m.raw,
                    })
                });
                [Some(Change::Deleted { remote_id: old }), moved]
            })
            .flatten()
            .collect()
    }

    /// Does the action on the server Message, as an IMAP or Gmail server would.
    pub fn act(&mut self, action: &Action) -> Result<Applied> {
        let id = match action {
            Action::SetFlags { remote_id, .. }
            | Action::Move { remote_id, .. }
            | Action::Trash { remote_id } => remote_id.clone(),
            Action::Delete { remote_id } => return Ok(self.delete(remote_id)),
        };
        let mailbox_uids = matches!(self.ids, Ids::Copyuid | Ids::Unknown);
        let mut m = match self.server.remove(&id) {
            Some(m) => m,
            None if mailbox_uids && !matches!(action, Action::SetFlags { .. }) => {
                return Ok(Applied::Unknown);
            }
            None => return Err(Error::NotFound("no such message".into())),
        };
        match action {
            Action::SetFlags { changes, .. } => {
                for (flag, change) in [
                    (&mut m.flags.seen, changes.seen),
                    (&mut m.flags.starred, changes.starred),
                    (&mut m.flags.answered, changes.answered),
                ] {
                    if let Some(on) = change {
                        *flag = on;
                    }
                }
            }
            Action::Move { add, remove, .. } => {
                m.folders.retain(|f| !remove.contains(f));
                for f in add {
                    if !m.folders.contains(f) {
                        m.folders.push(f.clone());
                    }
                }
            }
            Action::Trash { .. } => {
                let trash = self
                    .folders
                    .iter()
                    .find(|f| f.role == Some(FolderRole::Trash));
                m.folders = trash.map(|f| f.remote_id.clone()).into_iter().collect();
            }
            Action::Delete { .. } => unreachable!("answered above"),
        }
        let renamed = !matches!(action, Action::SetFlags { .. })
            && matches!(self.ids, Ids::Copyuid | Ids::Unknown);
        let new_id = if renamed {
            self.next_uid += 1;
            format!("u{}", self.next_uid)
        } else {
            id.clone()
        };
        self.server.insert(new_id.clone(), m);
        if renamed {
            self.renames.push((id, new_id.clone()));
        }
        Ok(match self.ids {
            _ if matches!(action, Action::SetFlags { .. }) => Applied::Unchanged,
            Ids::Stable => Applied::Unchanged,
            Ids::Copyuid => Applied::Renamed(new_id),
            Ids::Silent | Ids::Unknown => Applied::Unknown,
        })
    }

    /// `Action::Delete`: only what is in the trash or in Spam now.
    fn delete(&mut self, id: &str) -> Applied {
        let bin = |f: &String| {
            self.folders.iter().any(|known| {
                known.remote_id == *f
                    && matches!(known.role, Some(FolderRole::Trash | FolderRole::Spam))
            })
        };
        let Some(mut m) = self.server.get(id).cloned() else {
            return match self.ids {
                Ids::Copyuid | Ids::Unknown => Applied::Unknown,
                Ids::Stable | Ids::Silent => Applied::Gone,
            };
        };
        if !m.folders.iter().any(bin) {
            return Applied::Unchanged;
        }
        m.folders.retain(|f| !bin(f));
        if self.labels || m.folders.is_empty() {
            self.server.remove(id);
            return Applied::Gone;
        }
        self.server.insert(id.to_string(), m);
        Applied::Unchanged
    }
}

impl MailSource for Fake {
    fn connect(&self) -> BoxFuture<'_, Result<MailCapabilities>> {
        let r = self.call("connect").map(|s| MailCapabilities {
            moves: true,
            object_ids: matches!(s.ids, Ids::Stable | Ids::Silent),
            delta: if s.full_diff {
                DeltaKind::FullDiff
            } else {
                DeltaKind::History
            },
            push: if !s.folder_push.is_empty() && s.push_stream {
                PushKind::EventSource
            } else if !s.folder_push.is_empty() {
                PushKind::Idle { many: s.push_many }
            } else {
                PushKind::None
            },
            server_search: true,
            draft_mirror: !s.no_draft_mirror,
            body_on_demand: true,
        });
        Box::pin(std::future::ready(r))
    }

    fn folders(&self) -> BoxFuture<'_, Result<Vec<RemoteFolder>>> {
        let r = self
            .call("folders")
            .map(|s| (s.folders.clone(), s.panic_on_folders, s.folders_delay));
        Box::pin(async move {
            let (folders, panic, delay) = r?;
            if let Some(d) = delay {
                tokio::time::sleep(d).await;
            }
            assert!(!panic, "the fake source fails on purpose");
            Ok(folders)
        })
    }

    fn search<'a>(
        &'a self,
        query: &'a Query,
        limit: usize,
        _cursor: Option<&'a SyncCursor>,
        stored: &'a dyn hyperbox_core::contract::source::StoredMessages,
    ) -> BoxFuture<'a, Result<SearchPage>> {
        Box::pin(async move {
            let (mut messages, more) = {
                let mut script = self.call("search")?;
                script.searches.push(query.clone());
                (
                    script
                        .search_page
                        .iter()
                        .take(limit)
                        .cloned()
                        .collect::<Vec<_>>(),
                    script.search_page.len() > limit,
                )
            };
            let remote_ids = messages
                .iter()
                .map(|m| m.remote_id.clone())
                .collect::<Vec<_>>();
            let known = stored.existing(&remote_ids).await?;
            messages.retain(|m| !known.contains(&m.remote_id));
            self.script()
                .search_headers
                .extend(messages.iter().map(|m| m.remote_id.clone()));
            Ok(SearchPage {
                remote_ids,
                messages,
                more,
                identity_state: None,
            })
        })
    }

    fn sync<'a>(
        &'a self,
        since: Option<&'a SyncCursor>,
        _limit: usize,
    ) -> BoxFuture<'a, Result<Changes>> {
        Box::pin(async move {
            let delay = self.script().sync_delay;
            if let Some(d) = delay {
                tokio::time::sleep(d).await;
            }
            let mut s = self.call("sync")?;
            s.sync_cursors.push(since.cloned());
            if let Some(i) = s.by_cursor.iter().position(|(c, _)| Some(c) == since) {
                return Ok(s.by_cursor.remove(i).1);
            }
            // With no scripted answer, the server reports its moves (and nothing else).
            s.pages.pop_front().unwrap_or_else(|| {
                Ok(Changes {
                    changes: s.rename_changes(),
                    cursor: since.cloned().unwrap_or(SyncCursor("empty".into())),
                    more: false,
                    unopened: Vec::new(),
                })
            })
        })
    }

    fn attachment<'a>(
        &'a self,
        remote_id: &'a str,
        part: &'a str,
    ) -> BoxFuture<'a, Result<Vec<u8>>> {
        let r = self.call("attachment").and_then(|s| {
            s.files
                .get(&(remote_id.to_string(), part.to_string()))
                .cloned()
                .ok_or_else(|| Error::NotFound("attachment".into()))
        });
        Box::pin(std::future::ready(r))
    }

    fn fetch_attachment<'a>(
        &'a self,
        remote_id: &'a str,
        part: &'a str,
        priority: Priority,
        progress: &'a Progress,
    ) -> BoxFuture<'a, Result<Option<Vec<u8>>>> {
        Box::pin(async move {
            let (bytes, step, cut, stall) = {
                let mut s = self.call("fetch_attachment")?;
                if s.file_busy && priority == Priority::Background {
                    return Ok(None);
                }
                s.file_priorities.push(priority);
                let bytes = s
                    .files
                    .get(&(remote_id.to_string(), part.to_string()))
                    .cloned()
                    .ok_or_else(|| Error::NotFound("attachment".into()))?;
                (bytes, s.file_step, s.file_cut.clone(), s.file_stall)
            };
            let total = bytes.len() as u64;
            for quarter in 1..=4u64 {
                tokio::time::sleep(step).await;
                progress(total * quarter / 4, total);
                if quarter == 2 {
                    if let Some(e) = cut {
                        return Err(e);
                    }
                    if stall {
                        std::future::pending::<()>().await;
                    }
                }
            }
            Ok(Some(bytes))
        })
    }

    fn body<'a>(&'a self, remote_id: &'a str) -> BoxFuture<'a, Result<Vec<u8>>> {
        Box::pin(async move {
            let delay = {
                let mut s = self.script();
                s.body_started.push(remote_id.to_owned());
                s.body_delay
            };
            if let Some(d) = delay {
                tokio::time::sleep(d).await;
            }
            let mut s = self.call("body")?;
            s.body_ids.push(remote_id.to_string());
            if let Some(e) = s.body_down.as_ref().or(s.body_errors.get(remote_id)) {
                return Err(e.clone());
            }
            s.bodies
                .get(remote_id)
                .cloned()
                .ok_or_else(|| Error::NotFound("no such message".into()))
        })
    }

    fn prefetch_body<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<Vec<u8>>> {
        Box::pin(async move {
            let busy_until = self.call("prefetch")?.prefetch_busy_until;
            if let Some(until) = busy_until {
                tokio::time::sleep_until(until).await;
            }
            self.body(id).await
        })
    }

    fn try_prefetch_body<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<Option<Vec<u8>>>> {
        Box::pin(async move {
            let busy_until = self.call("prefetch")?.prefetch_busy_until;
            if busy_until.is_some_and(|until| until > Instant::now()) {
                return Ok(None);
            }
            self.body(id).await.map(Some)
        })
    }

    fn sync_total(&self) -> BoxFuture<'_, Result<Option<u64>>> {
        let r = self.call("sync_total").map(|s| s.total);
        Box::pin(async move { r })
    }

    fn sync_window(&self) -> Option<u32> {
        self.script().window
    }

    fn recheck_members<'a>(&'a self, ids: &'a [String]) -> BoxFuture<'a, Result<Vec<Change>>> {
        Box::pin(async move {
            let delay = {
                let mut s = self.script();
                s.rechecks.push(ids.to_vec());
                s.recheck_delay
            };
            if let Some(delay) = delay {
                tokio::time::sleep(delay).await;
            }
            let mut s = self.script();
            match s.recheck_errors.pop_front() {
                Some(error) => Err(error),
                None => Ok(std::mem::take(&mut s.rechecked_changes)),
            }
        })
    }

    fn watch<'a>(
        &'a self,
        folders: &'a [String],
        changed: &'a (dyn Fn(&str) + Send + Sync),
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let pushes: Vec<(String, Arc<tokio::sync::Notify>)> = {
                let mut s = self.script();
                if s.folder_push.is_empty() {
                    return Ok(());
                }
                s.watched.push(folders.to_vec());
                let room = if s.push_many { folders.len() } else { 1 };
                (folders.iter().take(room))
                    .filter_map(|f| s.folder_push.get(f).map(|n| (f.clone(), n.clone())))
                    .collect()
            };
            loop {
                let mut waits: Vec<_> = pushes
                    .iter()
                    .map(|(folder, push)| (folder, Box::pin(push.notified())))
                    .collect();
                let folder = std::future::poll_fn(|cx| {
                    for (folder, wait) in &mut waits {
                        if wait.as_mut().poll(cx).is_ready() {
                            return std::task::Poll::Ready(*folder);
                        }
                    }
                    std::task::Poll::Pending
                })
                .await;
                changed(folder);
            }
        })
    }

    fn refresh(&self) {
        self.script().refreshes += 1;
    }

    fn folder_page<'a>(
        &'a self,
        folder: &'a str,
        from: Option<&'a SyncCursor>,
        _limit: usize,
    ) -> BoxFuture<'a, Result<Changes>> {
        Box::pin(async move {
            let mut script = self.call("folder_page")?;
            script.folder_reads.push((folder.to_owned(), from.cloned()));
            script
                .folder_pages
                .pop_front()
                .expect("unexpected folder request")
        })
    }

    fn older<'a>(
        &'a self,
        from: Option<&'a SyncCursor>,
        _limit: usize,
    ) -> BoxFuture<'a, Result<Changes>> {
        let r = self.call("older").and_then(|mut s| {
            s.older_cursors.push(from.cloned());
            s.older_pages.pop_front().unwrap_or_else(|| {
                Ok(Changes {
                    changes: Vec::new(),
                    cursor: SyncCursor("older-end".into()),
                    more: false,
                    unopened: Vec::new(),
                })
            })
        });
        Box::pin(async move { r })
    }

    fn apply<'a>(&'a self, action: &'a Action) -> BoxFuture<'a, Result<Applied>> {
        Box::pin(async move {
            let delay = self.call("apply")?.apply_delay;
            if let Some(d) = delay {
                tokio::time::sleep(d).await;
            }
            let (applied, lost, delay) = {
                let mut s = self.script();
                s.apply_answers.pop_front().unwrap_or(Ok(()))?;
                if let Some(error) = s.apply_errors.get(target(action)) {
                    return Err(error.clone());
                }
                let applied = s.act(action)?;
                s.applied.push(action.clone());
                (
                    applied,
                    std::mem::take(&mut s.lose_next_answer),
                    s.answer_delay,
                )
            };
            if let Some(d) = delay {
                tokio::time::sleep(d).await;
            }
            if lost {
                return Err(Error::Offline("connection lost".into()));
            }
            Ok(applied)
        })
    }

    fn apply_all<'a>(
        &'a self,
        actions: &'a [Action],
        priority: Priority,
    ) -> BoxFuture<'a, Vec<Result<Applied>>> {
        Box::pin(async move {
            let (groups, short) = {
                let mut s = self.script();
                s.group_sizes.push((actions.len(), priority));
                let messages: HashSet<&str> = actions.iter().map(target).collect();
                assert_eq!(
                    messages.len(),
                    actions.len(),
                    "one message twice in a group"
                );
                (s.groups, s.short_answer.take())
            };
            let mut results = if groups {
                split(actions, |part| self.request(part)).await
            } else {
                one_by_one(self, actions).await
            };
            results.truncate(short.unwrap_or(actions.len()));
            results
        })
    }

    fn mirror_draft<'a>(
        &'a self,
        draft: &'a hyperbox_core::contract::source::DraftMirror,
        raw: Option<&'a [u8]>,
    ) -> BoxFuture<'a, Result<Option<String>>> {
        Box::pin(async move {
            let (refused, hold) = {
                let script = self.call("mirror")?;
                (script.no_draft_mirror, script.mirror_hold.clone())
            };
            if refused {
                return Err(Error::Rejected(
                    "Draft sync is unavailable for this account.".into(),
                ));
            }
            if let Some(hold) = hold {
                hold.notified().await;
            }
            let mut script = self.script();
            script.mirror_answers.pop_front().unwrap_or(Ok(()))?;
            script
                .mirrored
                .push((draft.revision(), raw.map(ToOwned::to_owned)));
            Ok(Some(format!("remote-{}", draft.revision())))
        })
    }
    fn append<'a>(
        &'a self,
        folder: &'a str,
        raw: &'a [u8],
        flags: Flags,
    ) -> BoxFuture<'a, Result<()>> {
        let r = self.call("append").and_then(|mut s| {
            let answer = s.append_answers.pop_front().unwrap_or(Ok(()));
            if answer.is_ok() {
                s.appended.push((folder.to_string(), raw.to_vec(), flags));
            }
            answer
        });
        Box::pin(async move { r })
    }
}

/// The Message of an action.
pub fn target(action: &Action) -> &str {
    let (Action::SetFlags { remote_id, .. }
    | Action::Move { remote_id, .. }
    | Action::Trash { remote_id }
    | Action::Delete { remote_id }) = action;
    remote_id
}

impl MailSubmission for Fake {
    fn send<'a>(
        &'a self,
        raw: &'a [u8],
        thread: Option<&'a str>,
    ) -> BoxFuture<'a, Result<SentCopy>> {
        let r = self.call("send").map(|mut s| {
            let answer = s
                .send_answers
                .pop_front()
                .unwrap_or(Ok(if s.send_keeps_copy {
                    SentCopy::ServerKept(Some("sent-copy".into()))
                } else {
                    SentCopy::AppendNeeded
                }));
            if answer.is_ok() {
                s.sent.push((raw.to_vec(), thread.map(str::to_string)));
            }
            (answer, s.send_delay)
        });
        Box::pin(async move {
            let (answer, delay) = r?;
            if let Some(d) = delay {
                tokio::time::sleep(d).await;
            }
            answer
        })
    }
}

/// One line of a listing: the Message and its Folders in order.
pub(crate) fn row<'a>(remote_id: &str, folders: impl Iterator<Item = &'a str>) -> String {
    let mut on: Vec<&str> = folders.collect();
    on.sort();
    format!("{remote_id}: {}", on.join(", "))
}

pub fn folder(remote_id: &str, name: &str, role: Option<FolderRole>) -> RemoteFolder {
    RemoteFolder::new(remote_id, name, role)
}

pub fn gmail_folders() -> Vec<RemoteFolder> {
    vec![
        folder("INBOX", "Inbox", Some(FolderRole::Inbox)),
        folder("SENT", "Sent", Some(FolderRole::Sent)),
        folder("TRASH", "Trash", Some(FolderRole::Trash)),
        folder("Label_1", "Travel", None),
    ]
}

pub fn imap_folders() -> Vec<RemoteFolder> {
    vec![
        folder("INBOX", "Inbox", Some(FolderRole::Inbox)),
        folder("Sent", "Sent", Some(FolderRole::Sent)),
        folder("Trash", "Trash", Some(FolderRole::Trash)),
        folder("Archive", "Archive", Some(FolderRole::Archive)),
        folder("Travel", "Travel", None),
    ]
}

/// A small personal message. `n` makes the Message-ID and the subject.
pub fn raw(n: u32) -> Vec<u8> {
    format!(
        "From: Lina Haddad <lina@example.com>\r\n\
         To: Omar Nasser <omar@example.org>\r\n\
         Subject: Gate change {n}\r\n\
         Date: Mon, 09 Nov 2026 09:{:02}:00 +0000\r\n\
         Message-ID: <msg-{n}@mail.example.com>\r\n\
         MIME-Version: 1.0\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\
         \r\n\
         The gate moved to B{n}.\r\n",
        n % 60
    )
    .into_bytes()
}

/// A reply from Omar to message `parent`, as his Sent copy.
pub fn reply_raw(n: u32, parent: u32) -> Vec<u8> {
    format!(
        "From: Omar Nasser <omar@example.org>\r\n\
         To: Lina Haddad <lina@example.com>\r\n\
         Subject: Re: Gate change {parent}\r\n\
         Date: Mon, 09 Nov 2026 10:{:02}:00 +0000\r\n\
         Message-ID: <msg-{n}@mail.example.org>\r\n\
         In-Reply-To: <msg-{parent}@mail.example.com>\r\n\
         References: <msg-{parent}@mail.example.com>\r\n\
         \r\n\
         Thanks.\r\n",
        n % 60
    )
    .into_bytes()
}

/// `Change::New` for message `n` with remote id `m<n>`.
pub fn new(n: u32, folders: &[&str], flags: Flags, thread: Option<&str>) -> Change {
    Change::New(RemoteMessage {
        remote_id: format!("m{n}"),
        provider_thread: thread.map(str::to_string),
        folders: folders.iter().map(|f| f.to_string()).collect(),
        flags,
        received: None,
        raw: raw(n),
    })
}

pub fn inbox(n: u32) -> Change {
    new(n, &["INBOX"], Flags::default(), None)
}
