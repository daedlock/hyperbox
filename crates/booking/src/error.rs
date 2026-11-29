//! The service's answers as the core contract's error kinds (docs/adr/0016 D4): what the app
//! does about each. The text is for people; it never holds a URL, a key or a token.

use hyperbox_core::contract::Error;
use reqwest::StatusCode;

use crate::model::ErrorBody;

/// The service is not reachable. Booking pages still work: the service is separate from the
/// app (the spec's "Service unreachable" state).
pub const UNREACHABLE: &str = "Booking cannot reach the service. Your links still work.";
const AUTH: &str = "Booking needs you to sign in again.";
const BUSY: &str = "The booking service is busy. Hyperbox tries again soon.";
const REFUSED: &str = "The booking service refused this change.";

/// A failed call: what the app does (`error`), and the service's own code and field, so a
/// form can show the text under the field it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// `Offline` and `Server` retry later; `Auth` asks for a new key; `Rejected`, `Invalid`
    /// and `NotFound` are never retried.
    pub error: Error,
    /// The service's code: `slug_taken`, `taken`, `gone`, `invalid`, `too_late`, … `None` when
    /// the answer had no error body (a transport failure, a proxy page).
    pub code: Option<String>,
    pub field: Option<String>,
}

pub type Result<T> = std::result::Result<T, Failure>;

impl Failure {
    pub fn new(error: Error) -> Self {
        Self {
            error,
            code: None,
            field: None,
        }
    }

    /// The service could not be reached, or the answer was cut.
    pub fn unreachable() -> Self {
        Self::new(Error::Offline(UNREACHABLE.into()))
    }

    /// A later try may work: the app keeps a queued edit for it.
    pub fn retries(&self) -> bool {
        matches!(self.error, Error::Offline(_) | Error::Server { .. })
    }

    /// Text for people.
    pub fn text(&self) -> &str {
        match &self.error {
            Error::Auth(m)
            | Error::Offline(m)
            | Error::Rejected(m)
            | Error::NotFound(m)
            | Error::Invalid(m)
            | Error::Parse(m)
            | Error::Storage(m)
            | Error::CursorExpired(m)
            | Error::Server { message: m, .. } => m,
            Error::SendUnconfirmed | Error::Blocked { .. } => REFUSED,
        }
    }

    pub fn is(&self, code: &str) -> bool {
        self.code.as_deref() == Some(code)
    }
}

impl From<Failure> for Error {
    fn from(failure: Failure) -> Self {
        failure.error
    }
}

/// The longest service text the app shows; a longer body is not a message for people.
const MAX_TEXT: usize = 300;

/// The error of a non-success answer. `retry_after` from the answer's header.
pub(crate) fn from_answer(status: StatusCode, body: &[u8], retry_after: Option<u64>) -> Failure {
    let parsed: Option<ErrorBody> = serde_json::from_slice(body).ok();
    let (code, field, message) = match parsed {
        Some(b) if !b.error.is_empty() => {
            let message = b.message.trim();
            let message =
                (!message.is_empty() && message.len() <= MAX_TEXT).then(|| message.to_owned());
            (Some(b.error), b.field, message)
        }
        _ => (None, None, None),
    };
    let text = |fallback: &str| message.clone().unwrap_or_else(|| fallback.to_owned());
    let error = match (status.as_u16(), code.as_deref()) {
        (401, _) | (_, Some("unauthorized")) => Error::Auth(AUTH.into()),
        (429, _) | (_, Some("rate_limited")) => Error::Server {
            message: BUSY.into(),
            retry_after: Some(retry_after.unwrap_or(60)),
        },
        (_, Some("calendar_unreachable")) => Error::Server {
            message: text("The booking service cannot reach your calendar now."),
            retry_after,
        },
        (500..=599, _) => Error::Server {
            message: text(BUSY),
            retry_after,
        },
        (404, _) | (_, Some("not_found")) => Error::NotFound(text("This booking item is gone.")),
        (_, Some("invalid" | "slug_taken")) => Error::Invalid(text(REFUSED)),
        (422, None) => Error::Invalid(text(REFUSED)),
        _ => Error::Rejected(text(REFUSED)),
    };
    Failure { error, code, field }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(code: &str, message: &str, field: Option<&str>) -> Vec<u8> {
        serde_json::json!({ "error": code, "message": message, "field": field })
            .to_string()
            .into_bytes()
    }

    #[test]
    fn each_status_and_code_maps_to_what_the_app_does() {
        let f = from_answer(StatusCode::UNAUTHORIZED, b"", None);
        assert!(matches!(f.error, Error::Auth(_)));
        assert!(!f.retries());

        let f = from_answer(StatusCode::TOO_MANY_REQUESTS, b"", Some(12));
        assert_eq!(
            f.error,
            Error::Server {
                message: BUSY.into(),
                retry_after: Some(12)
            }
        );
        assert!(f.retries());

        let f = from_answer(StatusCode::BAD_GATEWAY, b"<html>proxy</html>", None);
        assert!(matches!(f.error, Error::Server { .. }) && f.code.is_none());

        let f = from_answer(
            StatusCode::CONFLICT,
            &body("slug_taken", "The link intro-call is taken", Some("slug")),
            None,
        );
        assert_eq!(
            f.error,
            Error::Invalid("The link intro-call is taken".into())
        );
        assert!(f.is("slug_taken") && f.field.as_deref() == Some("slug"));
        assert!(!f.retries());

        let f = from_answer(
            StatusCode::CONFLICT,
            &body("taken", "Time taken", None),
            None,
        );
        assert_eq!(f.error, Error::Rejected("Time taken".into()));

        let f = from_answer(StatusCode::GONE, &body("gone", "Link off", None), None);
        assert!(matches!(f.error, Error::Rejected(_)) && f.is("gone"));

        let f = from_answer(StatusCode::NOT_FOUND, b"", None);
        assert!(matches!(f.error, Error::NotFound(_)));

        let f = from_answer(
            StatusCode::SERVICE_UNAVAILABLE,
            &body("calendar_unreachable", "", None),
            Some(30),
        );
        assert!(matches!(
            f.error,
            Error::Server {
                retry_after: Some(30),
                ..
            }
        ));
    }

    #[test]
    fn a_long_or_odd_body_never_becomes_the_text() {
        let long = "x".repeat(MAX_TEXT + 1);
        let f = from_answer(
            StatusCode::BAD_REQUEST,
            &body("bad_request", &long, None),
            None,
        );
        assert_eq!(f.text(), REFUSED);
        let f = from_answer(StatusCode::BAD_REQUEST, &[0xff, 0x00, 0x7b], None);
        assert_eq!(f.text(), REFUSED);
    }
}
