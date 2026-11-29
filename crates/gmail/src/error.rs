//! Gmail HTTP failures to [`contract::Error`], sorted by what the app does about them.
//!
//! | Gmail says | Error |
//! | --- | --- |
//! | 401 | `Auth`: the token is not valid any more |
//! | 403 with a rate or quota reason | `Server` with `retry_after` (60 s if Google gives none: the quota is per minute) |
//! | 403, other reasons (missing scope, access denied) | `Auth`: sign in again to grant access |
//! | 404 | `NotFound` |
//! | 400 on a request with a `pageToken` | `CursorExpired`: the page token is too old |
//! | other 4xx (and 3xx: only a same-origin redirect is followed) | `Rejected`: retrying does not help |
//! | 429 | as a rate 403 |
//! | 5xx | `Server` with `retry_after` from the `Retry-After` header |
//! | no connection | `Offline` |
//! | an answer that was cut (timeout, cut connection) | `Offline`; on a send, `SendUnconfirmed` |
//!
//! The busy answers (a 429, a rate 403, a 5xx with `Retry-After`) are the [`busy`] hook of the
//! account's `Http`: it holds every lane of the account for that long before the error is made.
//! `sync` also gives `CursorExpired` for a history 404 and for a cursor it cannot read.

use hyperbox_core::contract::Error;
use hyperbox_net::Transport;
use hyperbox_net::http::retry_after;
use reqwest::StatusCode;
use reqwest::header::HeaderMap;
use serde::Deserialize;

/// Google's error body: `{"error": {"code": 403, "message": "…", "errors": [{"reason": "…"}]}}`.
#[derive(Debug, Default, Deserialize)]
struct Body {
    #[serde(default)]
    error: Detail,
}

#[derive(Debug, Default, Deserialize)]
struct Detail {
    #[serde(default)]
    errors: Vec<Reason>,
}

#[derive(Debug, Deserialize)]
struct Reason {
    #[serde(default)]
    reason: String,
}

/// 403 reasons that mean "too much, slow down", not "no access".
const RATE_REASONS: &[&str] = &[
    "rateLimitExceeded",
    "userRateLimitExceeded",
    "dailyLimitExceeded",
    "quotaExceeded",
];

/// Seconds to wait after a quota answer without `Retry-After`. Gmail counts its per-user quota
/// per minute, so a shorter wait only hits the same limit again.
const QUOTA_WAIT: u64 = 60;

/// The `ResponseHook`: the seconds to wait after a "too much, slow down" answer (a 429, a 403
/// with a rate reason, a 5xx with `Retry-After`), `None` for every other answer.
pub fn busy(status: StatusCode, headers: &HeaderMap, body: &[u8]) -> Option<u64> {
    match status {
        StatusCode::TOO_MANY_REQUESTS => retry_after(headers).or(Some(QUOTA_WAIT)),
        StatusCode::FORBIDDEN if rate_limited(body) => retry_after(headers).or(Some(QUOTA_WAIT)),
        s if s.is_server_error() => retry_after(headers),
        _ => None,
    }
}

/// A quota answer (a 429, a rate 403): the limiter halves its rate.
pub fn is_quota(status: StatusCode, busy: Option<u64>) -> bool {
    status == StatusCode::TOO_MANY_REQUESTS || status == StatusCode::FORBIDDEN && busy.is_some()
}

/// The error for an answer that is not a success. `busy`: what the [`busy`] hook said about
/// it. `paged`: the request carried a `pageToken`.
pub fn from_status(status: StatusCode, busy: Option<u64>, paged: bool) -> Error {
    let message = format!("Gmail answered {status}");
    match status {
        StatusCode::UNAUTHORIZED => Error::Auth(message),
        StatusCode::FORBIDDEN if busy.is_none() => Error::Auth(message),
        StatusCode::NOT_FOUND => Error::NotFound(message),
        StatusCode::BAD_REQUEST if paged => Error::CursorExpired(message),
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

fn rate_limited(body: &[u8]) -> bool {
    serde_json::from_slice::<Body>(body)
        .unwrap_or_default()
        .error
        .errors
        .iter()
        .any(|r| RATE_REASONS.contains(&r.reason.as_str()))
}

/// A request without a whole answer. `delivery`: a send, which may have been accepted. The
/// transport's text holds no URL (it holds message ids).
pub fn from_transport(err: Transport, delivery: bool) -> Error {
    match err {
        Transport::Invalid(text) => Error::Invalid(format!("bad Gmail request: {text}")),
        Transport::Offline(text) => Error::Offline(format!("Gmail is not reachable: {text}")),
        // A 4xx explicitly refuses the send even if its error body was cut short.
        Transport::Cut {
            status: Some(status),
            ..
        } if delivery && status.is_client_error() => {
            from_status(status, busy(status, &HeaderMap::new(), &[]), false)
        }
        Transport::Cut { .. } if delivery => Error::SendUnconfirmed,
        Transport::Cut { message, .. } => {
            Error::Offline(format!("Gmail is not reachable: {message}"))
        }
    }
}

/// A success answer that is not the JSON the API documents.
pub fn bad_json(err: serde_json::Error) -> Error {
    Error::Server {
        message: format!(
            "Gmail sent an unreadable answer at line {}, column {}",
            err.line(),
            err.column()
        ),
        retry_after: None,
    }
}

/// An answer longer than this crate reads: a raw message or attachment is `Rejected` (the same
/// message is always as large); any other API answer is `Server`.
pub fn too_large(raw: bool) -> Error {
    if raw {
        Error::Rejected(
            "Gmail sent a message or attachment that is too large for this app to read".into(),
        )
    } else {
        Error::Server {
            message: "Gmail sent an answer that is too large".into(),
            retry_after: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::{HeaderValue, RETRY_AFTER};

    fn err_paged(status: u16, retry: Option<&str>, body: &str, paged: bool) -> Error {
        let mut headers = HeaderMap::new();
        if let Some(r) = retry {
            headers.insert(RETRY_AFTER, HeaderValue::from_str(r).unwrap());
        }
        let status = StatusCode::from_u16(status).unwrap();
        from_status(status, busy(status, &headers, body.as_bytes()), paged)
    }

    fn err(status: u16, retry: Option<&str>, body: &str) -> Error {
        err_paged(status, retry, body, false)
    }

    fn google(code: u16, reason: &str) -> String {
        format!(r#"{{"error":{{"code":{code},"message":"m","errors":[{{"reason":"{reason}"}}]}}}}"#)
    }

    #[test]
    fn unauthorized_is_auth() {
        assert!(matches!(
            err(401, None, &google(401, "authError")),
            Error::Auth(_)
        ));
        assert!(matches!(err_paged(401, None, "", true), Error::Auth(_)));
    }

    #[test]
    fn forbidden_is_auth_unless_rate_limited() {
        assert!(matches!(
            err(403, None, &google(403, "insufficientPermissions")),
            Error::Auth(_)
        ));
        assert_eq!(
            err(403, Some("7"), &google(403, "userRateLimitExceeded")),
            Error::Server {
                message: "Gmail answered 403 Forbidden".into(),
                retry_after: Some(7),
            }
        );
    }

    #[test]
    fn not_found() {
        assert!(matches!(err(404, None, ""), Error::NotFound(_)));
    }

    #[test]
    fn rate_limit_and_server_errors_retry() {
        for status in [429, 500, 502, 503] {
            let e = err(status, Some(" 30 "), "not json");
            assert!(e.is_transient());
            assert!(matches!(
                e,
                Error::Server {
                    retry_after: Some(30),
                    ..
                }
            ));
        }
        assert!(matches!(
            err(503, Some("Wed, 21 Oct 2026 07:28:00 GMT"), ""),
            Error::Server {
                retry_after: None,
                ..
            }
        ));
    }

    #[test]
    fn other_client_errors_are_rejected() {
        for status in [400, 405, 409, 413, 302] {
            let e = err(status, Some("30"), &google(status, "invalidArgument"));
            assert!(matches!(e, Error::Rejected(_)), "{status}: {e:?}");
            assert!(!e.is_transient());
        }
    }

    #[test]
    fn bad_request_with_a_page_token_is_an_expired_cursor() {
        assert!(matches!(
            err_paged(400, None, &google(400, "invalidArgument"), true),
            Error::CursorExpired(_)
        ));
        assert!(matches!(err_paged(413, None, "", true), Error::Rejected(_)));
    }
}
