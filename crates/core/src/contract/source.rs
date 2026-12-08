//! A mail provider, as the sync engine sees it: Gmail (`hyperbox-gmail`), IMAP and SMTP
//! (`hyperbox-imap`), Microsoft Graph (`hyperbox-graph`), JMAP (`hyperbox-jmap`), or the mail on
//! this computer (`hyperbox_backends::local`, contract v19). A source knows the server, never the
//! local database: it returns changes, and the sync engine parses them (`hyperbox-mime`) and
//! stores them (`hyperbox-store`).

use serde::{Deserialize, Serialize};

use super::BoxFuture;
use super::Result;
use super::model::{FlagChanges, Flags, FolderRole, Timestamp};

/// A Folder as the server lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteFolder {
    /// The IMAP mailbox path, or the Gmail label id.
    pub remote_id: String,
    pub name: String,
    pub role: Option<FolderRole>,
}

/// A Message as the server gives it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteMessage {
    pub remote_id: String,
    pub provider_thread: Option<String>,
    /// The `remote_id`s of the Folders that hold it.
    pub folders: Vec<String>,
    pub flags: Flags,
    /// The server's received time, when the Date header is missing or wrong.
    pub received: Option<Timestamp>,
    /// The full RFC 5322 message.
    pub raw: Vec<u8>,
}

/// A Message as the server gives it without its body (contract v8): enough for a list row,
/// threading and search by people and subject. [`MailSource::body`] gives the whole message
/// later.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteSummary {
    /// The provider saw this message arrive beyond a previous delivery checkpoint.
    /// Initial scans, older pages, search hits and ordinary header refreshes leave this false.
    #[serde(default)]
    pub arrived: bool,
    pub remote_id: String,
    pub provider_thread: Option<String>,
    /// The `remote_id`s of the Folders that hold it.
    pub folders: Vec<String>,
    pub flags: Flags,
    /// The server's received time, when the Date header is missing or wrong.
    pub received: Option<Timestamp>,
    /// The header section of the RFC 5322 message, with the empty line that ends it.
    pub headers: Vec<u8>,
    /// The start of the body text as plain text, from the server.
    pub snippet: String,
    /// Bytes of the whole message, as the server gives it.
    pub size: u64,
}

/// An account-scoped, batched check for headers that are already durable. Providers
/// can use it after discovering the IDs of a page, before transferring header bytes.
pub trait StoredMessages: Send + Sync {
    fn existing<'a>(
        &'a self,
        ids: &'a [String],
    ) -> BoxFuture<'a, Result<std::collections::HashSet<String>>>;
}

impl StoredMessages for std::collections::HashSet<String> {
    fn existing<'a>(
        &'a self,
        ids: &'a [String],
    ) -> BoxFuture<'a, Result<std::collections::HashSet<String>>> {
        Box::pin(async move {
            Ok(ids
                .iter()
                .filter(|id| self.contains(*id))
                .cloned()
                .collect())
        })
    }
}

/// A bounded search response. More may be available even if copies coincide or some
/// matching messages disappeared before their headers could be fetched.
#[derive(Debug, Default)]
pub struct SearchPage {
    /// Matching message identities in newest-first order, including cached matches.
    pub remote_ids: Vec<String>,
    /// Headers needed to materialize hits that the caller does not have.
    pub messages: Vec<RemoteSummary>,
    pub more: bool,
    pub identity_state: Option<SyncCursor>,
}

/// One change on the server since the last sync. A source sends one `New` (or `Summary`) per
/// Message-ID: copies of a Message in several IMAP mailboxes are one `New` with every mailbox in
/// `folders`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Change {
    /// A new Message (or one the store must replace).
    New(RemoteMessage),
    /// A new Message without its body (contract v8). The store keeps it with its body not
    /// fetched ([`MessageBody::missing`]); a body the store has already stays.
    ///
    /// [`MessageBody::missing`]: super::model::MessageBody::missing
    Summary(RemoteSummary),
    Flags {
        remote_id: String,
        flags: Flags,
    },
    Folders {
        remote_id: String,
        folders: Vec<String>,
    },
    Deleted {
        remote_id: String,
    },
}

/// Where a source stopped. Opaque to everyone but the source that made it (a Gmail historyId,
/// or IMAP UIDVALIDITY/MODSEQ per Folder). The store keeps one per Account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncCursor(pub String);

/// A batch of changes and the cursor after it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changes {
    pub changes: Vec<Change>,
    pub cursor: SyncCursor,
    /// More changes are waiting: call [`MailSource::sync`] again with `cursor`.
    pub more: bool,
}

/// What the app asks the server to do. The store has already done it locally (local-first).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    SetFlags {
        remote_id: String,
        changes: FlagChanges,
    },
    /// Folder `remote_id`s to add and to remove (Archive = remove the inbox).
    Move {
        remote_id: String,
        add: Vec<String>,
        remove: Vec<String>,
    },
    /// To the trash; the server decides when it is gone.
    Trash { remote_id: String },
}

/// The Message's id after an [`Action`] (contract v13, docs/adr/0016 D3). It replaces the
/// `Option<String>` of [`MailSource::apply`], where `None` meant two things.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Applied {
    /// The id did not change.
    Unchanged,
    /// The server gave the Message this new id (an IMAP move with COPYUID).
    Renamed(String),
    /// The backend cannot name the new id, or the server had already moved the Message; the
    /// engine holds the header until the next sync matches it again by Message-ID.
    Unknown,
}

/// Logical Gmail Archive. The API has no label for mail outside the five standard mailboxes.
pub const GMAIL_ARCHIVE_VIEW: &str = "\0hyperbox:archive";

pub use super::draft::DraftMirror;

/// Who waits for a transfer (contract v11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Priority {
    /// A person waits: preview, save, open, copy or drag.
    Now,
    /// A download ahead of need: the lowest priority, below sync and body downloads.
    Background,
}

/// Bytes of a transfer received so far and the bytes expected, 0 when unknown (contract v11).
/// Both count the decoded file, so "1.2 MB of 4.0 MB" reads as the file's size.
pub type Progress = dyn Fn(u64, u64) + Send + Sync;

/// What the server offered after sign-in (contract v14b, docs/adr/0016 D3). Known only after
/// [`MailSource::connect`]; the engine asks once per sync round and keeps the last value.
/// What local work needs before the first connect is in
/// [`MailSemantics`](super::model::MailSemantics); no value is in both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailCapabilities {
    /// The server moves a Message itself (IMAP MOVE or UIDPLUS); else a move is `Rejected`.
    pub moves: bool,
    /// This source's Message ids survive a move: Gmail's `X-GM-MSGID`, the Gmail API. IMAP
    /// `OBJECTID` (RFC 8474) gives stable EMAILIDs, but a source whose ids are mailbox UIDs
    /// does not set it.
    pub object_ids: bool,
    pub delta: DeltaKind,
    pub push: PushKind,
    pub server_search: bool,
    /// [`MailSource::mirror_draft`] keeps a server copy of a draft.
    pub draft_mirror: bool,
    /// `sync` can give a [`Change::Summary`], and [`MailSource::body`] gives its body later.
    pub body_on_demand: bool,
}

/// How the server tells what changed since the last sync.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeltaKind {
    /// IMAP CONDSTORE: changed flags by MODSEQ; gone Messages by a UID diff.
    Modseq,
    /// IMAP QRESYNC: changed flags and gone Messages by MODSEQ.
    Qresync,
    /// A change log: the Gmail API history, Graph delta, JMAP `/changes`.
    History,
    /// Nothing but a full diff of each Folder. The source checks each Folder's status first
    /// and skips the ones that did not change (IMAP STATUS), and the engine syncs every
    /// [`MailSemantics::poll`](super::model::MailSemantics::poll).
    FullDiff,
}

/// How the server tells about new mail without a poll.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushKind {
    None,
    /// IMAP IDLE. `many`: on several connections at once, within
    /// [`MailSemantics::max_connections`](super::model::MailSemantics::max_connections): the
    /// engine watches the Inbox and the open Folder (contract v14c). Without `many`, it
    /// watches the Inbox only.
    Idle {
        many: bool,
    },
    /// One stream for the whole account (JMAP EventSource, RFC 8620 §7.3, contract v17).
    /// The engine watches the Inbox only. `watch` calls `changed` with the Inbox's remote id
    /// for any Email or Mailbox state change, and the engine syncs the account. The stream
    /// uses one connection, separate from `max_connections`.
    EventSource,
}

pub trait MailSource: Send + Sync {
    /// Signs in when needed and says what the server offers (contract v14b). The engine calls it
    /// at the start of each sync round. It fails as `sync` would: `Auth`, `Offline`, `Server`.
    fn connect(&self) -> BoxFuture<'_, Result<MailCapabilities>>;

    fn folders(&self) -> BoxFuture<'_, Result<Vec<RemoteFolder>>>;

    /// Changes since `since`. `None` starts a first sync: the newest Messages first, at most
    /// `limit` per call, then older ones on later calls until `more` is false. A cursor the
    /// server no longer accepts is [`Error::CursorExpired`](super::Error::CursorExpired): the
    /// engine then calls `sync(None, …)` again. A Message may come twice as `Change::New`.
    fn sync<'a>(
        &'a self,
        since: Option<&'a SyncCursor>,
        limit: usize,
    ) -> BoxFuture<'a, Result<Changes>>;

    /// Search one account and return bounded, body-free matches. An IMAP source can also
    /// return its updated copy identities, without advancing the background scan. Recheck search
    /// membership on the server, using `stored` to reuse durable headers for just the matched
    /// IDs. Normal sync still reconciles flags and folders.
    fn search<'a>(
        &'a self,
        _query: &'a super::query::Query,
        _limit: usize,
        _account_cursor: Option<&'a SyncCursor>,
        _stored: &'a dyn StoredMessages,
    ) -> BoxFuture<'a, Result<SearchPage>> {
        Box::pin(async {
            Err(super::Error::Rejected(
                "This account does not support server search.".into(),
            ))
        })
    }

    /// A read-only page of the open folder, newest first. The remote folder ID and cursor
    /// belong together. This page never advances the account sync or starts a deletion sweep.
    fn folder_page<'a>(
        &'a self,
        _folder: &'a str,
        _from: Option<&'a SyncCursor>,
        _limit: usize,
    ) -> BoxFuture<'a, Result<Changes>> {
        Box::pin(async {
            Err(super::Error::Rejected(
                "Folder paging is unavailable.".into(),
            ))
        })
    }

    /// The same folder page with the account's current identity map. IMAP can return an
    /// updated map for copies seen on this page. The caller serializes the read and save
    /// with account sync and stores the replacement only after the changes are durable.
    fn folder_page_with_state<'a>(
        &'a self,
        folder: &'a str,
        from: Option<&'a SyncCursor>,
        limit: usize,
        _account_cursor: Option<&'a SyncCursor>,
    ) -> BoxFuture<'a, Result<(Changes, Option<SyncCursor>)>> {
        Box::pin(async move { Ok((self.folder_page(folder, from, limit).await?, None)) })
    }

    /// Refresh known rows using only mutable server metadata when the source supports it.
    fn folder_page_cached<'a>(
        &'a self,
        folder: &'a str,
        from: Option<&'a SyncCursor>,
        limit: usize,
        account_cursor: Option<&'a SyncCursor>,
        _stored: &'a dyn StoredMessages,
    ) -> BoxFuture<'a, Result<(Changes, Option<SyncCursor>)>> {
        self.folder_page_with_state(folder, from, limit, account_cursor)
    }

    /// Confirm the state of cached messages missing from the newest folder page. A missing
    /// position in a partial list cannot establish a move or a deletion.
    fn recheck_members<'a>(&'a self, _ids: &'a [String]) -> BoxFuture<'a, Result<Vec<Change>>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    /// Reconcile specific older cached messages after an action whose original state was
    /// unavailable. A provider returns only fields it can confirm for this exact identity.
    fn recheck_actions<'a>(&'a self, ids: &'a [String]) -> BoxFuture<'a, Result<Vec<Change>>> {
        self.recheck_members(ids)
    }

    /// Listen for changes in `folders` (contract v14c): remote ids, the Inbox first, then the
    /// open Folder. `changed` gets the remote id of a Folder whose mail changed; it schedules
    /// reconciliation and never mutates stored mail. A source watches as many of `folders`, in
    /// order, as its connections allow ([`PushKind::Idle`]); the others keep the normal
    /// polling. Dropping the future closes every subscription. A source without push returns
    /// `Ok(())` at once. A transient error ends the call, and the engine calls again later.
    fn watch<'a>(
        &'a self,
        _folders: &'a [String],
        _changed: &'a (dyn Fn(&str) + Send + Sync),
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }

    /// A person asked to refresh (contract v14c): the next [`MailSource::sync`] checks every
    /// Folder in full, also one that a status pre-check would skip ([`DeltaKind::FullDiff`]).
    /// A timed poll and a push never call it. The default does nothing: a source with a
    /// change log has no pre-check to skip.
    fn refresh(&self) {}

    /// The bytes of one attachment part, for open and download.
    fn attachment<'a>(
        &'a self,
        remote_id: &'a str,
        part: &'a str,
    ) -> BoxFuture<'a, Result<Vec<u8>>>;

    /// [`MailSource::attachment`] with a priority and progress (contract v11). `progress` gets
    /// the bytes as they arrive. Dropping the future cancels the transfer. With
    /// [`Priority::Background`], a source that shares one connection with sync returns
    /// `Ok(None)` while that connection is busy, and starts nothing; `Ok(None)` means only
    /// that. The default fetches with `attachment` and reports once, at the end.
    fn fetch_attachment<'a>(
        &'a self,
        remote_id: &'a str,
        part: &'a str,
        priority: Priority,
        progress: &'a Progress,
    ) -> BoxFuture<'a, Result<Option<Vec<u8>>>> {
        let _ = priority;
        Box::pin(async move {
            let bytes = self.attachment(remote_id, part).await?;
            let n = bytes.len() as u64;
            progress(n, n);
            Ok(Some(bytes))
        })
    }

    /// The whole RFC 5322 message of one that `sync` or `older` gave as a `Change::Summary`
    /// (contract v8). [`Error::NotFound`](super::Error::NotFound) when it is gone from the
    /// server. A source that never sends a `Summary` keeps this default, which refuses.
    fn body<'a>(&'a self, remote_id: &'a str) -> BoxFuture<'a, Result<Vec<u8>>> {
        Box::pin(async move {
            Err(super::Error::Rejected(format!(
                "this source sends whole messages; {remote_id} has its body"
            )))
        })
    }

    /// Fetches the same bytes as `body` while idle. A rate-limited provider lets work for the
    /// reader spend its quota before a background download.
    fn prefetch_body<'a>(&'a self, remote_id: &'a str) -> BoxFuture<'a, Result<Vec<u8>>> {
        self.body(remote_id)
    }

    /// Start a background transfer if the source can accept one now. A source that
    /// shares a connection with sync can return None while it is occupied. The engine
    /// then releases its claim so a reader can request that same message immediately.
    fn try_prefetch_body<'a>(
        &'a self,
        remote_id: &'a str,
    ) -> BoxFuture<'a, Result<Option<Vec<u8>>>> {
        Box::pin(async move { self.prefetch_body(remote_id).await.map(Some) })
    }

    /// About how many Messages a full sync brings, when the server can say it cheaply
    /// (contract v8); `None` when it cannot. For progress only ("1,200 of about 3,400").
    fn sync_total(&self) -> BoxFuture<'_, Result<Option<u64>>> {
        Box::pin(async { Ok(None) })
    }

    /// How many days back a full sync goes (contract v8): Messages older than that come only
    /// from [`MailSource::older`]. `None` (the default): a full sync brings all mail.
    fn sync_window(&self) -> Option<u32> {
        None
    }

    /// One page of the Messages older than the window of [`MailSource::sync_window`], newest
    /// first, at most `limit` (contract v8). `from` is `None` for the first page, then the
    /// cursor of the page before; `more` is false after the oldest Message. A cursor the
    /// server no longer accepts is [`Error::CursorExpired`](super::Error::CursorExpired): the
    /// engine starts again from `None` (pages may repeat). The default has no older mail.
    fn older<'a>(
        &'a self,
        from: Option<&'a SyncCursor>,
        limit: usize,
    ) -> BoxFuture<'a, Result<Changes>> {
        let _ = limit;
        Box::pin(async move {
            Ok(Changes {
                changes: Vec::new(),
                cursor: from.cloned().unwrap_or(SyncCursor(String::new())),
                more: false,
            })
        })
    }

    /// Does `action` on the server and says what became of the Message's `remote_id`:
    /// [`Applied::Renamed`] when it changed (an IMAP move: UIDPLUS COPYUID gives the new UID),
    /// [`Applied::Unchanged`] when it did not (a flag change, any action on a source whose ids
    /// survive a move). [`Applied::Unknown`] when the source cannot tell the new id (an IMAP move
    /// without COPYUID) or the server had already moved the Message (a move or trash of a
    /// mailbox UID that is gone): the engine holds the Message's later actions, with its
    /// Message-ID header, until a sync finds it again.
    fn apply<'a>(&'a self, action: &'a Action) -> BoxFuture<'a, Result<Applied>>;

    /// Stores `raw` in the Folder `folder` (a `RemoteFolder::remote_id`) with `flags`: the Sent
    /// copy of a Message sent over SMTP. Gmail keeps its own Sent copy and uses this only for
    /// other Folders.
    fn append<'a>(
        &'a self,
        folder: &'a str,
        raw: &'a [u8],
        flags: Flags,
    ) -> BoxFuture<'a, Result<()>>;

    /// Reconcile one owned draft in this account. A retry after a lost acknowledgement
    /// must reuse the saved revision. With `raw = None`, remove only its earlier copies.
    fn mirror_draft<'a>(
        &'a self,
        _draft: &'a DraftMirror,
        _raw: Option<&'a [u8]>,
    ) -> BoxFuture<'a, Result<Option<String>>> {
        Box::pin(async {
            Err(super::Error::Rejected(
                "Draft sync is unavailable for this account.".into(),
            ))
        })
    }
}

/// Where the Sent copy of a submitted Message is (contract v14a). It replaces the
/// `"sent_copy"` key of `Account::settings`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SentCopy {
    /// The server keeps its own copy in Sent (the Gmail API, Gmail's and Microsoft 365's SMTP),
    /// with its `remote_id` when the server names it. The engine appends none.
    ServerKept(Option<String>),
    /// No server keeps a copy: the engine appends one to Sent with [`MailSource::append`].
    AppendNeeded,
}

/// Sends mail for an Account (contract v14a, docs/adr/0016 D3). It is apart from
/// [`MailSource`] because an Account can read with one protocol and send with another
/// (Microsoft 365: IMAP in, Graph `sendMail` out).
pub trait MailSubmission: Send + Sync {
    /// Sends a whole RFC 5322 message (from the Outbox). `thread` is the provider thread of the
    /// Message it replies to (the Gmail API keeps the reply in its thread with it; SMTP ignores
    /// it). An ambiguous delivery returns [`Error::SendUnconfirmed`](super::Error::SendUnconfirmed)
    /// so the Outbox can ask the user to check Sent before retrying; any other error means the
    /// message did not leave.
    fn send<'a>(
        &'a self,
        raw: &'a [u8],
        thread: Option<&'a str>,
    ) -> BoxFuture<'a, Result<SentCopy>>;
}

/// Gives a fresh OAuth access token (`hyperbox-auth`); a source asks for one per request.
pub trait TokenSource: Send + Sync {
    fn access_token(&self) -> BoxFuture<'_, Result<String>>;

    /// The server refused `token` (HTTP 401, IMAP AUTHENTICATE failure). The next
    /// `access_token` refreshes instead of returning it again. A source calls this and retries
    /// the request once; a second refusal is `Error::Auth`.
    fn invalidate(&self, token: &str);
}

/// Reads an Account's password from the keyring before each sign-in and never keeps it
/// (docs/adr/0016 D7). Used by IMAP/SMTP (`hyperbox-imap`) and CalDAV (`hyperbox-caldav`). A
/// missing secret is [`Error::Auth`](super::Error::Auth).
pub trait PasswordSource: Send + Sync {
    fn password(&self) -> BoxFuture<'_, Result<String>>;
}
