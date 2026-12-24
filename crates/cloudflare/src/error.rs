//! Cloudflare's failures to the contract's [`Error`], sorted by what the app does about them.
//!
//! | Cloudflare says | Error |
//! | --- | --- |
//! | HTTP 401, HTTP 403 | `Auth`, and [`Refusal::denied`]: the token does not have the permission of this call |
//! | HTTP 400 with the code [`NO_TOKEN`]: the text is not a token | `Auth` |
//! | HTTP 403 with a code of [`NOT_THE_TOKEN`] (R2 is not on, too many Workers or tags, a locked zone) | `Rejected` |
//! | HTTP 404 | `NotFound` |
//! | HTTP 429 | `Server` with `retry_after`; Cloudflare then refuses every call for five minutes |
//! | HTTP 5xx | `Server`, `retry_after` from `Retry-After` |
//! | another 4xx, a 3xx (never followed to another host), `"success": false` in a 2xx | `Rejected` |
//! | no connection, an answer that was cut | `Offline`: a change can have been made |
//! | a body that is not the documented JSON, or longer than the limit | `Server` |
//!
//! No text holds a URL, an id, the token or Cloudflare's own message (it can name the domain);
//! only the HTTP status and Cloudflare's number for the error.

use hyperbox_core::contract::Error;
use hyperbox_net::Transport;
use hyperbox_net::http::retry_after;
use reqwest::StatusCode;
use reqwest::header::HeaderMap;

/// Seconds to wait after a 429 without `Retry-After`: the time that Cloudflare documents.
const BUSY_WAIT: u64 = 300;

/// R2 needs a subscription first ("NotEntitled").
pub(crate) const R2_OFF: u64 = 10042;
/// A bucket has this name, or had it until a minute ago ("BucketConflict").
pub(crate) const BUCKET_TAKEN: u64 = 10073;
/// A bucket goes only without objects ("BucketNotEmpty").
pub(crate) const BUCKET_NOT_EMPTY: u64 = 10008;
/// A version from before the last new password does not come in use by itself.
pub(crate) const OLD_PASSWORD: u64 = 10220;
/// "Invalid request headers": a text that does not have the form of a token, for example a part of
/// one. Every other header is ours.
const NO_TOKEN: u64 = 6003;
/// A 403 that no other token would change: R2 is not on, the account has its most Workers, the
/// Worker has its most tags, an admin locked the zone's email settings.
const NOT_THE_TOKEN: [u64; 4] = [R2_OFF, 10037, 100103, 2043];

/// A call that did not work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Refusal {
    pub error: Error,
    /// Cloudflare's number for the error.
    pub code: Option<u64>,
}

impl Refusal {
    /// The token does not open this call.
    pub fn denied(&self) -> bool {
        matches!(self.error, Error::Auth(_))
    }

    pub fn missing(&self) -> bool {
        matches!(self.error, Error::NotFound(_))
    }

    pub fn is(&self, code: u64) -> bool {
        self.code == Some(code)
    }
}

/// The `ResponseHook`: the seconds to wait after a "too much, slow down" answer.
pub(crate) fn busy(status: StatusCode, headers: &HeaderMap, _: &[u8]) -> Option<u64> {
    match status {
        StatusCode::TOO_MANY_REQUESTS => retry_after(headers).or(Some(BUSY_WAIT)),
        s if s.is_server_error() => retry_after(headers),
        _ => None,
    }
}

/// The error of an answer that is not a success, also of a 2xx that says so in its body.
pub(crate) fn from_answer(status: StatusCode, busy: Option<u64>, code: Option<u64>) -> Refusal {
    let message = match code {
        Some(code) => format!("Cloudflare answered {status} (error {code})"),
        None => format!("Cloudflare answered {status}"),
    };
    let error = match status {
        StatusCode::FORBIDDEN if code.is_some_and(|c| NOT_THE_TOKEN.contains(&c)) => {
            Error::Rejected(message)
        }
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Error::Auth(message),
        StatusCode::BAD_REQUEST if code == Some(NO_TOKEN) => Error::Auth(message),
        StatusCode::NOT_FOUND => Error::NotFound(message),
        s if busy.is_some() || s.is_server_error() => Error::Server {
            message,
            retry_after: busy,
        },
        _ => Error::Rejected(message),
    };
    Refusal { error, code }
}

/// A request without a whole answer. The transport's text holds no URL.
pub(crate) fn from_transport(err: Transport) -> Refusal {
    let error = match err {
        Transport::Invalid(text) => Error::Invalid(format!("bad Cloudflare request: {text}")),
        Transport::Offline(text) | Transport::Cut { message: text, .. } => {
            Error::Offline(format!("Cloudflare is not reachable: {text}"))
        }
    };
    Refusal { error, code: None }
}

/// An answer that is not the JSON that Cloudflare documents, or longer than Hyperbox reads.
pub(crate) fn unreadable() -> Refusal {
    Refusal {
        error: Error::Server {
            message: "Cloudflare sent an answer that Hyperbox cannot read".into(),
            retry_after: None,
        },
        code: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_status_maps_to_what_the_app_does() {
        let map =
            |status: u16, code| from_answer(StatusCode::from_u16(status).unwrap(), None, code);
        for status in [401, 403] {
            assert!(map(status, Some(10000)).denied(), "{status}");
        }
        assert!(map(400, Some(6003)).denied());
        for code in [10042, 10037, 100103, 2043] {
            let refusal = map(403, Some(code));
            assert!(matches!(refusal.error, Error::Rejected(_)), "{code}");
            assert!(refusal.is(code));
        }
        assert!(map(404, Some(10007)).missing());
        for status in [200, 302, 400, 409, 412] {
            assert!(
                matches!(map(status, None).error, Error::Rejected(_)),
                "{status}"
            );
        }
        assert!(matches!(map(502, None).error, Error::Server { .. }));
        let busy = busy(StatusCode::TOO_MANY_REQUESTS, &HeaderMap::new(), b"");
        assert_eq!(
            from_answer(StatusCode::TOO_MANY_REQUESTS, busy, None).error,
            Error::Server {
                message: "Cloudflare answered 429 Too Many Requests".into(),
                retry_after: Some(300),
            }
        );
    }
}
