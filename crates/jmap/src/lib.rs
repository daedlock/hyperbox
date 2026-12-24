//! Hyperbox mail backend over JMAP (RFC 8620 core, RFC 8621 mail; docs/adr/0016, contract v17).
//! It has:
//!
//! - [`Jmap::connect`]: reads the session resource and checks it (`session.rs`): the primary
//!   mail account, every URL on the pinned hosts, the request limits clamped.
//! - [`Jmap::folders`]: the mailboxes with their roles (`folders.rs`).
//! - The read sync of [`MailSource`]: the first sync, `Email/changes`, older mail, a page of
//!   the open folder and a recheck of single Emails (`sync.rs`, `email.rs`), and bodies and
//!   attachments from the raw message (`body.rs`).
//! - [`MailSource::apply`]: flags, moves and trash, each one `Email/set`, and
//!   [`MailSource::append`]; and [`Jmap::destroy`] (`actions.rs`).
//! - [`MailSubmission`]: upload, then `Email/import` and `EmailSubmission/set` in one request
//!   (`submit.rs`).
//! - [`MailSource::watch`]: the EventSource push, one stream for the account (`push.rs`).
//!
//! The transport is `hyperbox_net::Http`: rustls and HTTPS only, redirects only on the same
//! origin, a body-size limit, no URL, id or token in an error's text. The method calls of one
//! request follow the session's limits, and a rate limiter holds the account (`api.rs`).
//! Errors are the contract kinds (`error.rs` has the table). This crate does not store, sleep
//! or retry; only a silent push stream times out.

mod actions;
mod api;
mod body;
mod email;
mod error;
mod folders;
mod push;
mod session;
mod submit;
mod sync;

use std::sync::Arc;

use hyperbox_core::contract::model::Flags;
use hyperbox_core::contract::source::{
    Action, Applied, Change, Changes, DeltaKind, MailCapabilities, MailSource, MailSubmission,
    PasswordSource, Priority, Progress, PushKind, RemoteFolder, SentCopy, SyncCursor, TokenSource,
};
use hyperbox_core::contract::{BoxFuture, Result};
use hyperbox_net::Lane;

pub use session::{Limits, Session};

/// How the account signs in.
#[derive(Clone)]
pub enum SignIn {
    /// An OAuth access token (Fastmail).
    Bearer(Arc<dyn TokenSource>),
    /// HTTP Basic with the user name and the account's password or app password (RFC 8620
    /// §1.1 leaves the scheme to the server; self-hosted servers such as Stalwart and Cyrus
    /// take Basic).
    Password {
        user: String,
        password: Arc<dyn PasswordSource>,
    },
}

/// One JMAP account.
pub struct Jmap {
    api: api::Api,
    /// The sync window in days (`with_window`); `None`: a first sync brings all mail.
    window: Option<u32>,
    last: body::LastMessage,
    /// The stream also says the account's calendar changes (`with_calendar_push`).
    calendar_push: bool,
}

impl Jmap {
    /// `session`: the HTTPS URL of the session resource. `hosts`: the only hosts the token may
    /// go to, from the provider profile (Fastmail: the API host and the download host); with
    /// none, only the host of `session`. A `session` off these hosts is `Invalid`.
    pub fn new(sign_in: SignIn, session: &str, hosts: &[&str]) -> Result<Self> {
        Ok(Self::with_api(api::Api::new(
            sign_in, session, hosts, None,
        )?))
    }

    /// For a test fake (feature `fake`): every request goes to `origin`, also over plain
    /// HTTP. Every check of the session still uses `session` and `hosts`, so the fake writes
    /// its URLs on those hosts.
    #[cfg(feature = "fake")]
    pub fn routed(sign_in: SignIn, session: &str, hosts: &[&str], origin: &str) -> Result<Self> {
        let origin = reqwest::Url::parse(origin)
            .map_err(|_| hyperbox_core::contract::Error::Invalid("bad fake JMAP address".into()))?;
        Ok(Self::with_api(api::Api::new(
            sign_in,
            session,
            hosts,
            Some(origin),
        )?))
    }

    /// As [`routed`](Self::routed), without the limit on requests per second: for a test of
    /// hundreds of whole runs.
    #[cfg(feature = "fake")]
    pub fn unlimited(sign_in: SignIn, session: &str, hosts: &[&str], origin: &str) -> Result<Self> {
        let origin = reqwest::Url::parse(origin)
            .map_err(|_| hyperbox_core::contract::Error::Invalid("bad fake JMAP address".into()))?;
        let no_limit = hyperbox_net::Budget {
            rate: 1e6,
            min_rate: 1e6,
            burst: 1e6,
        };
        let api = api::Api::with_budget(sign_in, session, hosts, Some(origin), no_limit)?;
        Ok(Self::with_api(api))
    }

    fn with_api(api: api::Api) -> Self {
        Self {
            api,
            window: None,
            last: body::LastMessage::default(),
            calendar_push: false,
        }
    }

    /// A first sync brings only the mail of the last `days` days (at least 1); older mail
    /// comes page by page from [`MailSource::older`].
    pub fn with_window(self, days: u32) -> Self {
        Self {
            window: Some(days.max(1)),
            ..self
        }
    }

    /// The push stream also says when the account's calendar changes, with
    /// [`CALENDAR_PUSH`](hyperbox_core::contract::source::CALENDAR_PUSH): for an Account whose
    /// CalDAV calendar is on this server, which then needs no timed refresh.
    pub fn with_calendar_push(self) -> Self {
        Self {
            calendar_push: true,
            ..self
        }
    }

    /// Reads the session again. The engine calls it at the start of each sync round.
    pub async fn connect(&self) -> Result<Arc<Session>> {
        self.api.fetch_session().await
    }

    /// Removes Emails for good, also those that are not in Trash. The app itself only moves mail
    /// to Trash; this is for a message that Hyperbox made and that is not for the person, such as
    /// the test of a new mailbox.
    pub async fn destroy(&self, ids: &[String]) -> Result<()> {
        actions::destroy(&self.api, ids).await
    }

    /// The mailboxes, each with its role. Reads the session first when none is known.
    pub async fn folders(&self) -> Result<Vec<RemoteFolder>> {
        folders::folders(&self.api).await
    }
}

impl MailSource for Jmap {
    fn connect(&self) -> BoxFuture<'_, Result<MailCapabilities>> {
        Box::pin(async move {
            Jmap::connect(self).await?;
            Ok(MailCapabilities {
                moves: true,
                object_ids: true,
                delta: DeltaKind::History,
                push: PushKind::EventSource,
                server_search: false,
                draft_mirror: false,
                body_on_demand: true,
            })
        })
    }

    fn folders(&self) -> BoxFuture<'_, Result<Vec<RemoteFolder>>> {
        Box::pin(Jmap::folders(self))
    }

    /// One stream for the account (`push.rs`): any change calls `changed` with the Inbox, the
    /// first of `folders`.
    fn watch<'a>(
        &'a self,
        folders: &'a [String],
        changed: &'a (dyn Fn(&str) + Send + Sync),
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            match folders.first() {
                Some(inbox) => push::watch(&self.api, inbox, self.calendar_push, changed).await,
                None => Ok(()),
            }
        })
    }

    fn sync<'a>(
        &'a self,
        since: Option<&'a SyncCursor>,
        limit: usize,
    ) -> BoxFuture<'a, Result<Changes>> {
        Box::pin(sync::sync(&self.api, self.window, since, limit))
    }

    fn folder_page<'a>(
        &'a self,
        folder: &'a str,
        from: Option<&'a SyncCursor>,
        limit: usize,
    ) -> BoxFuture<'a, Result<Changes>> {
        Box::pin(sync::folder_page(&self.api, folder, from, limit))
    }

    fn recheck_members<'a>(&'a self, ids: &'a [String]) -> BoxFuture<'a, Result<Vec<Change>>> {
        Box::pin(sync::recheck(&self.api, ids))
    }

    fn sync_total(&self) -> BoxFuture<'_, Result<Option<u64>>> {
        Box::pin(sync::total(&self.api, self.window))
    }

    fn sync_window(&self) -> Option<u32> {
        self.window
    }

    fn older<'a>(
        &'a self,
        from: Option<&'a SyncCursor>,
        limit: usize,
    ) -> BoxFuture<'a, Result<Changes>> {
        Box::pin(sync::older(&self.api, self.window, from, limit))
    }

    fn body<'a>(&'a self, remote_id: &'a str) -> BoxFuture<'a, Result<Vec<u8>>> {
        Box::pin(body::message(&self.api, &self.last, remote_id, Lane::Now))
    }

    fn prefetch_body<'a>(&'a self, remote_id: &'a str) -> BoxFuture<'a, Result<Vec<u8>>> {
        Box::pin(body::message(&self.api, &self.last, remote_id, Lane::Sync))
    }

    fn attachment<'a>(
        &'a self,
        remote_id: &'a str,
        part: &'a str,
    ) -> BoxFuture<'a, Result<Vec<u8>>> {
        Box::pin(body::part(
            &self.api,
            &self.last,
            remote_id,
            part,
            Lane::Now,
        ))
    }

    fn fetch_attachment<'a>(
        &'a self,
        remote_id: &'a str,
        part: &'a str,
        priority: Priority,
        progress: &'a Progress,
    ) -> BoxFuture<'a, Result<Option<Vec<u8>>>> {
        let lane = match priority {
            Priority::Now => Lane::Now,
            Priority::Background => Lane::Background,
        };
        Box::pin(async move {
            let bytes = body::part(&self.api, &self.last, remote_id, part, lane).await?;
            let n = bytes.len() as u64;
            progress(n, n);
            Ok(Some(bytes))
        })
    }

    fn apply<'a>(&'a self, action: &'a Action) -> BoxFuture<'a, Result<Applied>> {
        Box::pin(actions::apply(&self.api, action))
    }

    fn append<'a>(
        &'a self,
        folder: &'a str,
        raw: &'a [u8],
        flags: Flags,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(actions::append(&self.api, folder, raw, flags))
    }
}

impl MailSubmission for Jmap {
    /// A JMAP server keeps a reply in its thread from its `In-Reply-To` and `References`
    /// headers (RFC 8621 §3), so `thread` is not used.
    fn send<'a>(
        &'a self,
        raw: &'a [u8],
        _thread: Option<&'a str>,
    ) -> BoxFuture<'a, Result<SentCopy>> {
        Box::pin(submit::send(&self.api, raw))
    }
}
