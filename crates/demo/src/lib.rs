//! The demo mail source: the approved demo Accounts and threads
//! (`hyperbox_core::demo`, `fixtures/demo.json`) as a [`MailSource`] that serves RFC 5322 mail.
//! The app, its tests and the design captures run the whole pipeline (sync → MIME → store → UI)
//! with it and no real account. No network: everything is in memory.
//!
//! The mail is fixed in time: the newest row is at 09:41 on [`DEMO_NOW`]'s day, and a row that
//! shows a weekday is in the week before it. Each [`DemoSource`] serves one Account.

mod mail;

use std::sync::{Mutex, MutexGuard, PoisonError};

use hyperbox_core::contract::model::{
    Account, AccountId, CredentialRef, Flags, FolderRole, GrantId, MailBackend, MailSemantics,
    ProfileId, ServiceConfig, SubmitBackend, Timestamp,
};
use hyperbox_core::contract::source::{
    Action, Applied, Change, Changes, DeltaKind, MailCapabilities, MailSource, MailSubmission,
    PushKind, RemoteFolder, RemoteMessage, SentCopy, SyncCursor,
};
use hyperbox_core::contract::{BoxFuture, Error, Result};
use hyperbox_core::demo::demo;

use mail::DemoMessage;
pub use mail::{LONG_THREAD, LONG_THREAD_LIST};

/// The "now" of the demo: 2026-11-10T10:00:00Z, a Tuesday. Tests and captures format the demo
/// dates against it.
pub const DEMO_NOW: Timestamp = 1_794_304_800;

/// The three demo Accounts of `demo.json` (tone, name, address), all Gmail, with
/// `settings: {"demo": true}`. Their ids are 0: the store gives the ids.
pub fn demo_accounts() -> Vec<Account> {
    demo().accounts.into_iter().map(account).collect()
}

fn account(a: hyperbox_core::mail::Account) -> Account {
    let mail = CredentialRef::OAuth {
        grant: GrantId::Mail,
    };
    Account {
        id: AccountId(0),
        address: a.address,
        name: a.name,
        tone: a.tone,
        profile: ProfileId::Google,
        identities: Vec::new(),
        mail: ServiceConfig::new(MailBackend::GmailRest, mail.clone()),
        submit: ServiceConfig::new(SubmitBackend::GmailRest, mail),
        calendar: None,
        semantics: MailSemantics::gmail(),
        settings: serde_json::json!({ "demo": true }),
    }
}

/// What the app asked a [`DemoSource`] to do, for tests.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recorded {
    pub actions: Vec<Action>,
    /// Current server draft copies, by their Message-ID.
    pub drafts: std::collections::HashMap<String, Vec<u8>>,
    /// Each sent message and its provider thread.
    pub sent: Vec<(Vec<u8>, Option<String>)>,
    /// Each appended message: Folder, bytes and flags.
    pub appended: Vec<(String, Vec<u8>, Flags)>,
}

/// The demo server of one Account: its Folders and its mail, newest first.
pub struct DemoSource {
    mail: Mutex<Vec<DemoMessage>>,
    folders: Vec<RemoteFolder>,
    recorded: Mutex<Recorded>,
}

/// The Folders of the demo Account with `tone`, as the Gmail source lists labels: the system
/// labels, and the user labels of the sidebar artboards (Main). The first Account also
/// has Gmail's inbox categories.
fn folders(tone: u8) -> Vec<RemoteFolder> {
    let folder = |remote_id: &str, name: &str, role| RemoteFolder {
        remote_id: remote_id.into(),
        name: name.into(),
        role,
    };
    let mut list = vec![
        folder(mail::INBOX, "Inbox", Some(FolderRole::Inbox)),
        folder(mail::SENT, "Sent", Some(FolderRole::Sent)),
        folder("DRAFT", "Drafts", Some(FolderRole::Drafts)),
        folder(mail::TRASH, "Trash", Some(FolderRole::Trash)),
        folder("SPAM", "Spam", Some(FolderRole::Spam)),
        folder(mail::STARRED, "Starred", Some(FolderRole::Starred)),
        folder("IMPORTANT", "Important", Some(FolderRole::Important)),
        folder(mail::TRAVEL, "Travel", None),
    ];
    let labels: &[(&str, &str)] = match tone {
        1 => &[
            ("CATEGORY_PROMOTIONS", "Promotions"),
            ("CATEGORY_SOCIAL", "Social"),
            ("CATEGORY_UPDATES", "Updates"),
            ("CATEGORY_FORUMS", "Forums"),
            ("Label_2", "Legal"),
            ("Label_3", "Receipts"),
            ("Label_4", "Travel/2026"),
        ],
        3 => &[
            ("Label_2", "Clients"),
            ("Label_3", "Clients/North"),
            ("Label_4", "Invoices"),
        ],
        _ => &[],
    };
    list.extend(labels.iter().map(|(id, name)| folder(id, name, None)));
    list
}

impl DemoSource {
    /// The source of the demo Account with `tone` (1 … 3). Panics for another tone: the demo
    /// has no such Account.
    pub fn new(tone: u8) -> Self {
        let demo = demo();
        let owner = demo
            .account(tone)
            .unwrap_or_else(|| panic!("the demo has no Account with tone {tone}"))
            .address
            .clone();
        Self {
            mail: Mutex::new(mail::mail(&demo, tone, &owner)),
            folders: folders(tone),
            recorded: Mutex::new(Recorded::default()),
        }
    }

    /// The Account's demo mail `copies` times, for speed checks of long lists: copy 0 is the
    /// approved mail; each later copy has its own ids (remote, thread and Message-ID), so every
    /// copy is its own Thread.
    pub fn repeated(tone: u8, copies: usize) -> Self {
        let one = Self::new(tone)
            .mail
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner);
        let mut mail = Vec::with_capacity(one.len() * copies);
        for copy in 0..copies {
            for m in &one {
                if copy == 0 {
                    mail.push(m.clone());
                    continue;
                }
                let tag = format!("c{copy}");
                mail.push(DemoMessage {
                    remote_id: format!("{}-{tag}", m.remote_id),
                    provider_thread: format!("{}-{tag}", m.provider_thread),
                    raw: replace(&m.raw, b"demo-", format!("demo{tag}-").as_bytes()),
                    ..m.clone()
                });
            }
        }
        Self {
            mail: Mutex::new(mail),
            folders: folders(tone),
            recorded: Mutex::new(Recorded::default()),
        }
    }

    /// A copy of what the app asked this source to do.
    pub fn recorded(&self) -> Recorded {
        self.record().clone()
    }

    fn record(&self) -> MutexGuard<'_, Recorded> {
        self.recorded.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn messages(&self) -> MutexGuard<'_, Vec<DemoMessage>> {
        self.mail.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The changes after the first `start` Messages. The cursor counts the Messages served.
    fn page(&self, start: usize, limit: usize) -> Changes {
        let mail = self.messages();
        let end = start.saturating_add(limit.max(1)).min(mail.len());
        let changes = mail[start..end].iter().map(remote_change).collect();
        Changes {
            changes,
            cursor: SyncCursor(format!("demo:{end}")),
            more: end < mail.len(),
        }
    }

    /// The number of Messages served before `cursor`, when it is a cursor of this source.
    fn served(&self, cursor: &SyncCursor) -> Result<usize> {
        cursor
            .0
            .strip_prefix("demo:")
            .and_then(|n| n.parse().ok())
            .filter(|&n| n <= self.messages().len())
            .ok_or_else(|| Error::CursorExpired("not a demo cursor".into()))
    }
}

fn remote_change(m: &DemoMessage) -> Change {
    Change::New(RemoteMessage {
        remote_id: m.remote_id.clone(),
        provider_thread: Some(m.provider_thread.clone()),
        folders: m.folders.clone(),
        flags: m.flags,
        received: Some(m.date),
        raw: m.raw.clone(),
    })
}

impl MailSource for DemoSource {
    /// The demo has no server: its ids never change, and it pages a list of changes.
    fn connect(&self) -> BoxFuture<'_, Result<MailCapabilities>> {
        Box::pin(std::future::ready(Ok(MailCapabilities {
            moves: true,
            object_ids: true,
            delta: DeltaKind::History,
            push: PushKind::None,
            server_search: false,
            draft_mirror: true,
            body_on_demand: true,
        })))
    }

    fn folders(&self) -> BoxFuture<'_, Result<Vec<RemoteFolder>>> {
        Box::pin(std::future::ready(Ok(self.folders.clone())))
    }

    /// A first sync serves the mail newest first, `limit` Messages a call. The demo mail never
    /// changes, so after the last page a sync has no changes.
    fn sync<'a>(
        &'a self,
        since: Option<&'a SyncCursor>,
        limit: usize,
    ) -> BoxFuture<'a, Result<Changes>> {
        let start = since.map_or(Ok(0), |cursor| self.served(cursor));
        Box::pin(std::future::ready(
            start.map(|start| self.page(start, limit)),
        ))
    }

    fn folder_page<'a>(
        &'a self,
        folder: &'a str,
        from: Option<&'a SyncCursor>,
        limit: usize,
    ) -> BoxFuture<'a, Result<Changes>> {
        Box::pin(async move {
            if !self.folders.iter().any(|f| f.remote_id == folder) {
                return Err(Error::NotFound("unknown demo folder".into()));
            }
            let mail = self.messages();
            let prefix = format!("demo:{folder}:");
            let start = match from {
                Some(cursor) => cursor
                    .0
                    .strip_prefix(&prefix)
                    .and_then(|s| s.parse::<usize>().ok())
                    .filter(|&start| start <= mail.len())
                    .ok_or_else(|| Error::CursorExpired("invalid demo folder cursor".into()))?,
                None => 0,
            };
            // The offset belongs to the stable mail array: a move between requests
            // cannot shift the position of all the messages after it in the folder.
            let mut pending = mail
                .iter()
                .enumerate()
                .skip(start)
                .filter(|(_, m)| m.folders.iter().any(|f| f == folder));
            let mut next = start;
            let changes = pending
                .by_ref()
                .take(limit.max(1))
                .map(|(index, m)| {
                    next = index + 1;
                    remote_change(m)
                })
                .collect();
            Ok(Changes {
                changes,
                cursor: SyncCursor(format!("{prefix}{next}")),
                more: pending.next().is_some(),
            })
        })
    }

    fn body<'a>(&'a self, remote_id: &'a str) -> BoxFuture<'a, Result<Vec<u8>>> {
        Box::pin(async move {
            self.messages()
                .iter()
                .find(|m| m.remote_id == remote_id)
                .map(|m| m.raw.clone())
                .ok_or_else(|| Error::NotFound("no such demo message".into()))
        })
    }

    fn attachment<'a>(
        &'a self,
        remote_id: &'a str,
        part: &'a str,
    ) -> BoxFuture<'a, Result<Vec<u8>>> {
        let data = self
            .messages()
            .iter()
            .find(|m| m.remote_id == remote_id)
            .and_then(|m| m.files.iter().find(|(p, _)| p == part))
            .map(|(_, data)| data.clone())
            .ok_or_else(|| Error::NotFound("no such demo attachment".into()));
        Box::pin(std::future::ready(data))
    }

    /// The demo never renames a Message: the `remote_id` stays.
    fn apply<'a>(&'a self, action: &'a Action) -> BoxFuture<'a, Result<Applied>> {
        let (Action::Move { remote_id, .. }
        | Action::SetFlags { remote_id, .. }
        | Action::Trash { remote_id }) = action;
        if let Some(m) = self
            .messages()
            .iter_mut()
            .find(|m| m.remote_id == *remote_id)
        {
            match action {
                Action::SetFlags { changes, .. } => {
                    if let Some(seen) = changes.seen {
                        m.flags.seen = seen;
                    }
                    if let Some(answered) = changes.answered {
                        m.flags.answered = answered;
                    }
                    if let Some(starred) = changes.starred {
                        m.flags.starred = starred;
                        m.folders.retain(|f| f != mail::STARRED);
                        if starred {
                            m.folders.push(mail::STARRED.into());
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
                    m.folders = vec![mail::TRASH.into()];
                }
            }
        }
        self.record().actions.push(action.clone());
        Box::pin(std::future::ready(Ok(Applied::Unchanged)))
    }

    fn mirror_draft<'a>(
        &'a self,
        draft: &'a hyperbox_core::contract::source::DraftMirror,
        raw: Option<&'a [u8]>,
    ) -> BoxFuture<'a, Result<Option<String>>> {
        let mut recorded = self.record();
        if let Some(raw) = raw {
            recorded
                .drafts
                .insert(draft.message_id().to_owned(), raw.to_vec());
        } else {
            recorded.drafts.remove(draft.message_id());
        }
        Box::pin(std::future::ready(Ok(None)))
    }

    fn append<'a>(
        &'a self,
        folder: &'a str,
        raw: &'a [u8],
        flags: Flags,
    ) -> BoxFuture<'a, Result<()>> {
        self.record()
            .appended
            .push((folder.into(), raw.to_vec(), flags));
        Box::pin(std::future::ready(Ok(())))
    }
}

impl MailSubmission for DemoSource {
    /// Like Gmail, the server keeps the sent copy and names it.
    fn send<'a>(
        &'a self,
        raw: &'a [u8],
        thread: Option<&'a str>,
    ) -> BoxFuture<'a, Result<SentCopy>> {
        let mut recorded = self.record();
        recorded.sent.push((raw.to_vec(), thread.map(String::from)));
        let id = format!("demo-sent-{}", recorded.sent.len());
        Box::pin(std::future::ready(Ok(SentCopy::ServerKept(Some(id)))))
    }
}

/// `bytes` with every `from` replaced by `to`.
fn replace(bytes: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut rest = bytes;
    while let Some(at) = rest.windows(from.len()).position(|w| w == from) {
        out.extend_from_slice(&rest[..at]);
        out.extend_from_slice(to);
        rest = &rest[at + from.len()..];
    }
    out.extend_from_slice(rest);
    out
}
