//! The error type of the mail core contracts.

use std::fmt;

pub type Result<T> = std::result::Result<T, Error>;

/// What went wrong, sorted by what the app does about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The provider rejected the credentials: the app shows "sign-in expired".
    Auth(String),
    /// The network or the server is not reachable now: retry later, the app shows offline.
    Offline(String),
    /// The server is busy or failed (rate limit, quota, 5xx): retry later. `retry_after` in
    /// seconds when known.
    Server {
        message: String,
        retry_after: Option<u64>,
    },
    /// The server refused this request for good (a bad request, an invalid label, a rejected
    /// send). Do not retry: the app shows the failure (an Outbox Message shows "not sent").
    Rejected(String),
    /// Delivery may already have succeeded. Only an explicit retry may send it again.
    SendUnconfirmed,
    /// A [`SyncCursor`](super::source::SyncCursor) the server no longer accepts (too old, a
    /// changed IMAP UIDVALIDITY, an expired page token). The engine starts a full sync.
    CursorExpired(String),
    /// The thing does not exist (any more).
    NotFound(String),
    /// Bad input from the user, such as a query that does not parse. The message is for people.
    Invalid(String),
    /// Mail that cannot be parsed. The raw message is kept; this is logged, not shown.
    Parse(String),
    /// The local database failed.
    Storage(String),
    /// The provider or an admin turned this service off (contract v14d). The engine pauses
    /// only this service and never retries it by itself; the app shows the provider's help
    /// with "Try again". `help` is the provider's page for the fix, when it has one.
    Blocked {
        reason: Blocked,
        help: Option<String>,
    },
}

/// Why a service is [`Error::Blocked`]. A variant enters only with its exact wire signal
/// (docs/adr/0016 D4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Blocked {
    /// The organization's admin must allow Hyperbox first (Microsoft `AADSTS65001`,
    /// `consent_required`). `help` is the admin-consent page.
    AdminConsent,
    /// The Microsoft 365 tenant turned SMTP AUTH off (`535 5.7.139` to AUTH, before any
    /// message is sent, contract v14d note). A Microsoft account then sends through Graph.
    SmtpAuthOff,
    /// The server on this computer (Proton Bridge, on a loopback address) shows another
    /// certificate than the one Hyperbox trusted on its first connect (contract v14d note). The
    /// connection stops before any sign-in; only the person can trust the new certificate.
    TrustChanged,
}

impl Error {
    /// A retry later can work.
    pub fn is_transient(&self) -> bool {
        matches!(self, Error::Offline(_) | Error::Server { .. })
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Auth(m) => write!(f, "sign-in failed: {m}"),
            Error::Offline(m) => write!(f, "offline: {m}"),
            Error::Server { message, .. } => write!(f, "server error: {message}"),
            Error::Rejected(m) => write!(f, "refused by the server: {m}"),
            Error::SendUnconfirmed => write!(
                f,
                "Delivery was not confirmed. Check Sent before you retry."
            ),
            Error::CursorExpired(m) => write!(f, "sync must start again: {m}"),
            Error::NotFound(m) => write!(f, "not found: {m}"),
            Error::Invalid(m) => write!(f, "{m}"),
            Error::Parse(m) => write!(f, "cannot parse message: {m}"),
            Error::Storage(m) => write!(f, "storage: {m}"),
            Error::Blocked { reason, .. } => write!(f, "{reason}"),
        }
    }
}

impl std::error::Error for Error {}

/// Text for people, without the help URL.
impl fmt::Display for Blocked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Blocked::AdminConsent => {
                write!(f, "Your organization's admin must allow Hyperbox first.")
            }
            Blocked::SmtpAuthOff => {
                write!(f, "Your organization turned off sending mail over SMTP.")
            }
            Blocked::TrustChanged => write!(
                f,
                "The mail server on this computer shows a new certificate."
            ),
        }
    }
}
