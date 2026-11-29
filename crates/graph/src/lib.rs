//! Hyperbox calendar backend and mail submission over Microsoft Graph (docs/adr/0016 D3–D7,
//! D9): Outlook.com and Microsoft 365. Shaped after evolution-ews's Microsoft 365 backend, as
//! a small API:
//!
//! - [`Graph::calendars`]: the calendars of the mailbox, with the server's colors;
//!   [`Graph::primary`]: the primary one.
//! - [`Graph::changes`]: the windowed read sync of one calendar (`calendarView/delta`), page
//!   by page, with an opaque cursor that holds the window.
//! - [`Graph::create`], [`update`](Graph::update), [`delete`](Graph::delete),
//!   [`respond`](Graph::respond), [`cancel`](Graph::cancel): the writes.
//! - [`Graph::send_mime`]: sends a whole message when the tenant turned SMTP AUTH off.
//! - [`GraphMail`] (`mail/`): Microsoft mail: the folders and the headers-first sync with a
//!   `messages/delta` link per folder (P-26a), bodies and attachments as MIME (P-26c), and
//!   its `MailSubmission` through `sendMail` (P-26d1).
//! - `CalendarSource for Graph` (`source.rs`): the engine's read of the primary calendar,
//!   one Graph delta page per engine page (P-20a), with series masters converted to RRULE
//!   where the pattern maps (`recurrence.rs`, P-20b), and its writes (`put.rs`, P-20d): `put`,
//!   `delete` and `respond`, with RRULE written back as `patternedRecurrence`.
//!
//! The transport is `hyperbox_net::Http`: rustls and HTTPS only, redirects only on the same
//! origin, a body-size limit per kind of answer, no URL, id or token in an error's text, and
//! a link Graph sends is followed only under Graph's own root. The token comes from the
//! account's Graph `TokenSource` (`hyperbox-auth`, one refresh token for mail and Graph).
//! Errors are the contract kinds plus `Blocked` (`error.rs` has the table).
//! This crate does not store, sleep or retry: the caller saves what it returns.

mod api;
mod calendars;
mod error;
mod event;
mod mail;
mod put;
mod recurrence;
mod send;
mod source;
mod split;
mod sync;
mod write;

use std::sync::{Arc, Mutex, OnceLock};

use hyperbox_core::contract::source::TokenSource;

pub use api::MailboxLimit;
pub use calendars::Calendar;
pub use error::{Blocked, Error, Result};
pub use event::{
    Attendee, DateTimeTimeZone, Draft, EmailAddress, Event, EventType, IdOnly, ItemBody, Location,
    MeetingProvider, OnlineMeeting, PatternedRecurrence, Recipient, ResponseStatus, Span,
};
pub use mail::{GraphMail, KeyPage, MessageKey};
pub use send::ServerKept;
pub use sync::{Coverage, Cursor, Known, Page, Run};
pub use write::{Rsvp, Write};

/// The admin-consent page of the client for the account, when its tenant has an admin
/// (HB-265). Asked when Graph refuses for want of consent: the token says by then whether
/// the account is a personal one.
pub type ConsentPage = Arc<dyn Fn() -> Option<String> + Send + Sync>;

/// One mailbox's calendars on Graph.
pub struct Graph {
    api: api::Api,
    /// The id of the primary calendar once read: it never changes for a mailbox.
    primary_id: OnceLock<String>,
    /// What the calendar source read of series masters and their occurrences (`source.rs`).
    series: Mutex<source::Memo>,
    /// The account's address: its own attendee entry is the one it answers with.
    address: String,
    /// The `transactionId`s of the creates this process sent (`put.rs`): a second try of one
    /// looks for the event first.
    sent: Mutex<std::collections::HashSet<String>>,
    /// The admin-consent page of the client (`with_consent_page`).
    consent_page: Option<ConsentPage>,
}

impl Graph {
    /// `token`: the account's source for the Graph resource; `limit`: the mailbox's, shared by
    /// every client of the mailbox.
    pub fn new(token: Arc<dyn TokenSource>, limit: &MailboxLimit) -> Result<Self> {
        Ok(Self {
            api: api::Api::new(token, None, limit)?,
            primary_id: OnceLock::new(),
            series: Mutex::default(),
            address: String::new(),
            sent: Mutex::default(),
            consent_page: None,
        })
    }

    /// The account's address: the calendar source marks its attendee entry as the account's
    /// own (`Guest::is_self`), the one an answer changes.
    pub fn with_address(mut self, address: &str) -> Self {
        self.address = address.trim().to_owned();
        self
    }

    /// `page`, the admin-consent page of the client, is the `help` of a calendar read or
    /// write that the tenant refused (`Blocked(AdminConsent)`, HB-265).
    pub fn with_consent_page(mut self, page: ConsentPage) -> Self {
        self.consent_page = Some(page);
        self
    }

    /// The contract's error, with the admin-consent page on a refused consent.
    pub(crate) fn contract(&self, err: Error) -> hyperbox_core::contract::Error {
        source::with_page(err, self.consent_page.as_ref())
    }

    /// For a test fake (feature `fake`, which only this crate's tests turn on): every request
    /// goes to `origin` instead of Graph, also over plain HTTP. Every check of links still uses
    /// Graph's own root, so the fake writes its links on `graph.microsoft.com`.
    #[cfg(feature = "fake")]
    pub fn routed(token: Arc<dyn TokenSource>, origin: &str) -> Result<Self> {
        Self::routed_with(token, origin, &MailboxLimit::new())
    }

    /// [`Graph::routed`] with the mailbox's shared limit.
    #[cfg(feature = "fake")]
    pub fn routed_with(
        token: Arc<dyn TokenSource>,
        origin: &str,
        limit: &MailboxLimit,
    ) -> Result<Self> {
        let origin = reqwest::Url::parse(origin).map_err(|_| {
            hyperbox_core::contract::Error::Invalid("bad fake Graph address".into())
        })?;
        Ok(Self {
            api: api::Api::new(token, Some(origin), limit)?,
            primary_id: OnceLock::new(),
            series: Mutex::default(),
            address: String::new(),
            sent: Mutex::default(),
            consent_page: None,
        })
    }

    /// For a test fake: the body limit of a delta page, so a test needs no 32 MB answer.
    #[cfg(feature = "fake")]
    pub fn with_page_limit(mut self, bytes: usize) -> Self {
        self.api.page_limit = bytes;
        self
    }
}
