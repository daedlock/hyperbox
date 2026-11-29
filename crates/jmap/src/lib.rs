//! Hyperbox mail backend over JMAP (RFC 8620 core, RFC 8621 mail; docs/adr/0016, contract v17,
//! P-23). It has:
//!
//! - [`Jmap::connect`]: reads the session resource and checks it (`session.rs`): the primary
//!   mail account, every URL on the pinned hosts, the request limits clamped.
//! - [`Jmap::folders`]: the mailboxes with their roles (`folders.rs`).
//! - The read sync of [`MailSource`]: the first sync, `Email/changes`, older mail
//!   (`sync.rs`, `email.rs`), and bodies and attachments from the raw message (`body.rs`).
//!
//! The transport is `hyperbox_net::Http`: rustls and HTTPS only, redirects only on the same
//! origin, a body-size limit, no URL, id or token in an error's text. The method calls of one
//! request follow the session's limits, and a rate limiter holds the account (`api.rs`).
//! Errors are the contract kinds (`error.rs` has the table). The actions, sending and the
//! EventSource push come in P-23c and P-23d. This crate does not store, sleep or retry.

mod api;
mod body;
mod email;
mod error;
mod folders;
mod session;
mod sync;

use std::sync::Arc;

use hyperbox_core::contract::model::Flags;
use hyperbox_core::contract::source::{
    Action, Applied, Changes, DeltaKind, MailCapabilities, MailSource, Priority, Progress,
    PushKind, RemoteFolder, SyncCursor, TokenSource,
};
use hyperbox_core::contract::{BoxFuture, Error, Result};
use hyperbox_net::Lane;

pub use session::{Limits, Session};

/// One JMAP account.
pub struct Jmap {
    api: api::Api,
    /// The sync window in days (`with_window`); `None`: a first sync brings all mail.
    window: Option<u32>,
    last: body::LastMessage,
}

impl Jmap {
    /// `session`: the HTTPS URL of the session resource. `hosts`: the only hosts the token may
    /// go to, from the provider profile (Fastmail: the API host and the download host); with
    /// none, only the host of `session`. A `session` off these hosts is `Invalid`.
    pub fn new(token: Arc<dyn TokenSource>, session: &str, hosts: &[&str]) -> Result<Self> {
        Ok(Self::with_api(api::Api::new(token, session, hosts, None)?))
    }

    /// For a test fake (feature `fake`): every request goes to `origin`, also over plain
    /// HTTP. Every check of the session still uses `session` and `hosts`, so the fake writes
    /// its URLs on those hosts.
    #[cfg(feature = "fake")]
    pub fn routed(
        token: Arc<dyn TokenSource>,
        session: &str,
        hosts: &[&str],
        origin: &str,
    ) -> Result<Self> {
        let origin = reqwest::Url::parse(origin)
            .map_err(|_| hyperbox_core::contract::Error::Invalid("bad fake JMAP address".into()))?;
        Ok(Self::with_api(api::Api::new(
            token,
            session,
            hosts,
            Some(origin),
        )?))
    }

    fn with_api(api: api::Api) -> Self {
        Self {
            api,
            window: None,
            last: body::LastMessage::default(),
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

    /// Reads the session again. The engine calls it at the start of each sync round.
    pub async fn connect(&self) -> Result<Arc<Session>> {
        self.api.fetch_session().await
    }

    /// The mailboxes, each with its role. Reads the session first when none is known.
    pub async fn folders(&self) -> Result<Vec<RemoteFolder>> {
        folders::folders(&self.api).await
    }
}

fn not_yet<T>(what: &str) -> Result<T> {
    Err(Error::Rejected(format!(
        "{what} for JMAP mail is not available yet"
    )))
}

impl MailSource for Jmap {
    fn connect(&self) -> BoxFuture<'_, Result<MailCapabilities>> {
        Box::pin(async move {
            Jmap::connect(self).await?;
            Ok(MailCapabilities {
                // `apply` comes in P-23c and the EventSource push in P-23d.
                moves: false,
                object_ids: true,
                delta: DeltaKind::History,
                push: PushKind::None,
                server_search: false,
                draft_mirror: false,
                body_on_demand: true,
            })
        })
    }

    fn folders(&self) -> BoxFuture<'_, Result<Vec<RemoteFolder>>> {
        Box::pin(Jmap::folders(self))
    }

    fn sync<'a>(
        &'a self,
        since: Option<&'a SyncCursor>,
        limit: usize,
    ) -> BoxFuture<'a, Result<Changes>> {
        Box::pin(sync::sync(&self.api, self.window, since, limit))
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

    fn apply<'a>(&'a self, _action: &'a Action) -> BoxFuture<'a, Result<Applied>> {
        Box::pin(std::future::ready(not_yet("Changing a message")))
    }

    fn append<'a>(
        &'a self,
        _folder: &'a str,
        _raw: &'a [u8],
        _flags: Flags,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(std::future::ready(not_yet("Saving a copy")))
    }
}
