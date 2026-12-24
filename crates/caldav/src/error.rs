//! CalDAV HTTP failures to [`contract::Error`](Error), sorted by what the app does about them.
//!
//! | The server says | Error |
//! | --- | --- |
//! | 401 | `Auth`: the app password is wrong or was revoked |
//! | 403, 409 or 412 with `DAV:valid-sync-token` on a sync | `CursorExpired`: list the calendar again |
//! | 404, 410 | `NotFound`; for the calendar of a delete `Server` (`change.rs`) |
//! | 412 | a write turns it into its own result (`write.rs`); else `Rejected` |
//! | 403 or 409 to a write, with a CalDAV, scheduling or WebDAV precondition | `Rejected` with a message for people (a create whose UID is at a named href: `write.rs`) |
//! | 507 or a quota precondition to a write | `Rejected`: the account is full |
//! | 429 | `Server` with `retry_after` (30 s when the server names no time) |
//! | 5xx | `Server` with `retry_after` from the `Retry-After` header |
//! | other 4xx, a 3xx that is not followed | `Rejected`: retrying does not help |
//! | an object href on another host | `Rejected`: the server's address set-up is wrong |
//! | no connection, an answer that was cut | `Offline` |
//! | a body that is not the XML the RFCs describe, or longer than the limit | `Server`: a later try can work |
//! | a plain `http://` URL | `Rejected`: the password goes only over TLS |
//!
//! The busy answers (a 429, a 5xx with `Retry-After`) are the [`busy`] hook of the account's
//! `Http`: it holds every lane of the account for that long before the error is made. No text
//! holds a URL, an href, a user name or a password.

use hyperbox_core::contract::Error;
use hyperbox_net::Transport;
use hyperbox_net::http::retry_after;
use reqwest::StatusCode;
use reqwest::header::HeaderMap;

use crate::xml::{self, Ns};

/// Seconds to wait after a 429 without `Retry-After`.
const BUSY_WAIT: u64 = 30;

/// The `ResponseHook`: the seconds to wait after a "too much, slow down" answer.
pub(crate) fn busy(status: StatusCode, headers: &HeaderMap, _body: &[u8]) -> Option<u64> {
    match status {
        StatusCode::TOO_MANY_REQUESTS => retry_after(headers).or(Some(BUSY_WAIT)),
        s if s.is_server_error() => retry_after(headers),
        _ => None,
    }
}

/// The error for an answer that is not a success. `busy`: what the [`busy`] hook said.
pub(crate) fn from_status(status: StatusCode, busy: Option<u64>) -> Error {
    let message = format!("the CalDAV server answered {status}");
    match status {
        StatusCode::UNAUTHORIZED => Error::Auth(message),
        StatusCode::NOT_FOUND | StatusCode::GONE => Error::NotFound(message),
        _ if busy.is_some() => Error::Server {
            message,
            retry_after: busy,
        },
        s if s.is_server_error() => Error::Server {
            message,
            retry_after: None,
        },
        _ => Error::Rejected(message),
    }
}

/// A request without a whole answer. The transport's text holds no URL.
pub(crate) fn from_transport(err: Transport) -> Error {
    match err {
        Transport::Invalid(text) => Error::Invalid(format!("bad CalDAV request: {text}")),
        Transport::Offline(text) | Transport::Cut { message: text, .. } => {
            Error::Offline(format!("the CalDAV server is not reachable: {text}"))
        }
    }
}

/// A success answer whose body is not the XML the RFCs describe.
pub(crate) fn unreadable() -> Error {
    Error::Server {
        message: "the CalDAV server sent an answer that is not valid WebDAV XML".into(),
        retry_after: None,
    }
}

/// A 3xx this crate does not follow (too many, no `Location`, not HTTPS, or a redirect a
/// sync does not take).
pub(crate) fn moved() -> Error {
    Error::Rejected("the CalDAV server sent a redirect this app does not follow".into())
}

/// An href or a home on a host that the account's server does not own.
pub(crate) fn other_host() -> Error {
    Error::Rejected("the CalDAV server named a calendar on another host".into())
}

/// An answer longer than this crate reads for its kind of request.
pub(crate) fn too_large() -> Error {
    Error::Server {
        message: "the CalDAV server sent an answer that is too large".into(),
        retry_after: None,
    }
}

/// A URL that is not HTTPS: the password would go in plain text.
pub(crate) fn plain_http() -> Error {
    Error::Rejected("the CalDAV server must use HTTPS".into())
}

/// A sync answer, a listing or a multiget named an object on another host. Dropping it would
/// make the object look deleted, and a retry gets the same answer: the person must fix the
/// server's address set-up.
pub(crate) fn foreign_href() -> Error {
    Error::Rejected("the CalDAV server answers with addresses on another host".into())
}

/// A multistatus with a 507: the server cut the answer short.
pub(crate) fn cut_short() -> Error {
    Error::Server {
        message: "the CalDAV server cut its answer short".into(),
        retry_after: None,
    }
}

/// A stored etag that is not a valid header value. It came from the server, and a retry sends
/// it again.
pub(crate) fn bad_etag() -> Error {
    Error::Rejected("the CalDAV server gave an event revision this app cannot send back".into())
}

/// The calendar of a change is not there now. The next list of the calendars says if it is gone.
pub(crate) fn no_calendar() -> Error {
    Error::Server {
        message: "the CalDAV server does not have this calendar now".into(),
        retry_after: None,
    }
}

/// A write that the account's storage cannot hold. Waiting does not free space.
pub(crate) fn full() -> Error {
    Error::Rejected("the calendar account is full".into())
}

/// The preconditions a server names in the `DAV:error` body of a refused write (RFC 4791
/// 5.3.2.1 and 5.3.4, RFC 6638 3.2.4, RFC 3744 7.1.1, RFC 4331), with the message for people.
const PRECONDITIONS: &[(Ns, &str, &str)] = &[
    (
        Ns::CalDav,
        "supported-calendar-data",
        "the calendar server does not accept this event's data",
    ),
    (
        Ns::CalDav,
        "valid-calendar-data",
        "the calendar server does not accept this event's data",
    ),
    (
        Ns::CalDav,
        "valid-calendar-object-resource",
        "the calendar server does not accept this event's data",
    ),
    (
        Ns::CalDav,
        "supported-calendar-component",
        "this calendar cannot hold events",
    ),
    (
        Ns::CalDav,
        "no-uid-conflict",
        "this calendar already has a copy of this event",
    ),
    (
        Ns::CalDav,
        "unique-scheduling-object-resource",
        "this calendar already has a copy of this event",
    ),
    (
        Ns::CalDav,
        "max-resource-size",
        "the event is too large for the calendar server",
    ),
    (
        Ns::CalDav,
        "min-date-time",
        "the calendar server does not accept the event's date",
    ),
    (
        Ns::CalDav,
        "max-date-time",
        "the calendar server does not accept the event's date",
    ),
    (
        Ns::CalDav,
        "max-instances",
        "the event repeats more times than the calendar server allows",
    ),
    (
        Ns::CalDav,
        "max-attendees-per-instance",
        "the event has more guests than the calendar server allows",
    ),
    (
        Ns::CalDav,
        "valid-organizer",
        "the calendar server does not accept the event's organizer",
    ),
    (
        Ns::CalDav,
        "same-organizer-in-all-components",
        "the calendar server does not accept the event's organizer",
    ),
    (
        Ns::CalDav,
        "valid-scheduling-message",
        "the calendar server does not accept this change to a meeting",
    ),
    (
        Ns::CalDav,
        "allowed-organizer-scheduling-object-change",
        "the calendar server does not accept this change to a meeting",
    ),
    (
        Ns::CalDav,
        "allowed-attendee-scheduling-object-change",
        "the calendar server does not accept this change to a meeting",
    ),
    (
        Ns::Dav,
        "need-privileges",
        "you do not have permission to change this calendar",
    ),
];

/// The error a refused write's body names; `None` for a body without a known precondition.
/// The body is untrusted: an href in it never reaches the message.
pub(crate) fn precondition(body: &[u8]) -> Option<Error> {
    let root = xml::parse(body).ok()?;
    if !root.is(Ns::Dav, "error") {
        return None;
    }
    if root.child(Ns::Dav, "quota-not-exceeded").is_some()
        || root.child(Ns::Dav, "sufficient-disk-space").is_some()
    {
        return Some(full());
    }
    PRECONDITIONS
        .iter()
        .find(|(ns, name, _)| root.child(*ns, name).is_some())
        .map(|(_, _, message)| Error::Rejected((*message).into()))
}

/// The href a refused create names as the object that already has its UID: RFC 4791
/// `no-uid-conflict` (5.3.2.1) or RFC 6638 `unique-scheduling-object-resource` (3.2.4.1).
/// Untrusted: the caller checks its host.
pub(crate) fn uid_conflict(body: &[u8]) -> Option<String> {
    let root = xml::parse(body).ok()?;
    if !root.is(Ns::Dav, "error") {
        return None;
    }
    ["no-uid-conflict", "unique-scheduling-object-resource"]
        .iter()
        .find_map(|name| root.child(Ns::CalDav, name))?
        .child(Ns::Dav, "href")
        .map(|h| h.text())
        .filter(|h| !h.is_empty())
        .map(str::to_owned)
}
