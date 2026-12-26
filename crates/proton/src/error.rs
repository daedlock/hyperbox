//! Proton failures to the contract's [`Error`], sorted by what the app does about them.
//!
//! | The server says | Error |
//! | --- | --- |
//! | HTTP 401, also after one token refresh | `Auth`: sign in again |
//! | Proton code 9100 (token lacks the scope) | `Auth` |
//! | Proton code 9001 (human verification) | `Auth`: the person must complete it |
//! | HTTP 429 | `Server` with `retry_after` |
//! | HTTP 5xx | `Server`, `retry_after` from `Retry-After` |
//! | HTTP 404 | `NotFound` |
//! | HTTP 400/422, other 4xx, a 3xx (never followed) | `Rejected` |
//! | no connection, an answer that was cut | `Offline` |
//! | a body that is not Proton's JSON, longer than the limit | `Server` |
//!
//! No text holds a URL, an id, a token or the server's `Error` text, which can name the
//! account. Only the HTTP status or a plain Proton code is shown.

use hyperbox_core::contract::Error;
use hyperbox_net::Transport;
use hyperbox_net::http::retry_after;
use reqwest::StatusCode;
use reqwest::header::HeaderMap;

/// Code for a session that lacks a scope the call needs.
pub(crate) const CODE_SCOPE: i64 = 9100;
/// Code for a human-verification challenge.
pub(crate) const CODE_HV: i64 = 9001;
/// Code for an event id the server no longer keeps.
pub(crate) const CODE_EVENT_GONE: i64 = 11208;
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

/// The error for an HTTP answer or a Proton envelope code.
pub(crate) fn from_status(status: StatusCode, code: Option<i64>, busy: Option<u64>) -> Error {
    let message = match code {
        Some(code) => format!("the Proton server answered {status} ({code})"),
        None => format!("the Proton server answered {status}"),
    };
    if code == Some(CODE_HV) {
        return Error::Auth(
            "Proton asked for human verification in a browser. Complete it and sign in again."
                .into(),
        );
    }
    if code == Some(CODE_EVENT_GONE) {
        return Error::CursorExpired(
            "this Proton mail cursor is too old: sync from the start".into(),
        );
    }
    match status {
        StatusCode::UNAUTHORIZED => Error::Auth("the Proton session expired: sign in again".into()),
        StatusCode::FORBIDDEN => Error::Auth("this Proton account cannot use this service".into()),
        _ if code == Some(CODE_SCOPE) => {
            Error::Auth("this Proton session does not allow this service".into())
        }
        StatusCode::NOT_FOUND => Error::NotFound(message),
        StatusCode::TOO_MANY_REQUESTS => Error::Server {
            message,
            retry_after: busy.or(Some(BUSY_WAIT)),
        },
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

/// The error for a non-success Proton envelope code on a 2xx answer.
pub(crate) fn from_code(code: i64) -> Error {
    if code == CODE_HV {
        return Error::Auth(
            "Proton asked for human verification in a browser. Complete it and sign in again."
                .into(),
        );
    }
    if code == CODE_EVENT_GONE {
        return Error::CursorExpired(
            "this Proton mail cursor is too old: sync from the start".into(),
        );
    }
    if code == CODE_SCOPE {
        return Error::Auth("this Proton session does not allow this service".into());
    }
    match code {
        401 => Error::Auth("the Proton session expired: sign in again".into()),
        429 | 5000..=5999 => Error::Server {
            message: format!("the Proton server refused a request ({code})"),
            retry_after: None,
        },
        _ => Error::Rejected(format!("the Proton server refused a request ({code})")),
    }
}

/// A request without a whole answer. The transport's text holds no URL.
pub(crate) fn from_transport(err: Transport) -> Error {
    match err {
        Transport::Invalid(text) => Error::Invalid(format!("bad Proton request: {text}")),
        Transport::Offline(text) | Transport::Cut { message: text, .. } => {
            Error::Offline(format!("the Proton server is not reachable: {text}"))
        }
    }
}

/// A send without a whole answer and without a 2xx status line (`Api` reads that one as a
/// success). Only a request that never reached Proton, or a 4xx, may be sent again.
pub(crate) fn from_send_transport(err: Transport) -> Error {
    match err {
        Transport::Cut {
            status: Some(status),
            ..
        } if status.is_client_error() => from_status(status, None, None),
        Transport::Cut { .. } => Error::SendUnconfirmed,
        other => from_transport(other),
    }
}

pub(crate) fn unreadable() -> Error {
    Error::Server {
        message: "the Proton server sent an answer this app cannot read".into(),
        retry_after: None,
    }
}
