//! Token endpoint failures to [`contract::Error`](Error), sorted by what the app does about them.
//!
//! | The token endpoint says | Error |
//! | --- | --- |
//! | 400 or 401 that says the admin must consent (Microsoft `error_codes` 65001, `consent_required`) | `Blocked { AdminConsent }`, the caller adds the admin-consent page |
//! | 400 or 401 with an OAuth error (`invalid_grant`: revoked or expired, `invalid_client`…) | `Auth`: sign in again |
//! | another 4xx, or a redirect (never followed) | `Rejected` |
//! | 429, 5xx | `Server` with `retry_after` from the `Retry-After` header |
//! | a success answer that is not the documented JSON | `Server` |
//! | no answer (connect, timeout, cut connection) | `Offline` |
//!
//! At a sign-in, [`refuses_client`] tells a refused client (a wrong client id or secret) from
//! the other `Auth` answers, because a new sign-in cannot fix it. `issuer` is the name in the
//! message ("Google", "Microsoft").
//!
//! The message keeps only the short `error` name and Microsoft's AADSTS numbers, never
//! `error_description`: Microsoft writes trace, correlation and client ids, a timestamp and
//! sometimes the tenant or the person's address there, and the message reaches Details and logs.

use hyperbox_core::contract::{Blocked, Error};
use reqwest::StatusCode;
use reqwest::header::{HeaderMap, RETRY_AFTER};
use serde::Deserialize;

/// RFC 6749 5.2: `{"error": "invalid_grant", "error_description": "…"}`.
#[derive(Debug, Default, Deserialize)]
struct Body {
    #[serde(default)]
    error: String,
    #[serde(default)]
    error_description: String,
    /// Microsoft's AADSTS numbers (`[65001]`), and its `suberror`.
    #[serde(default)]
    error_codes: serde_json::Value,
    #[serde(default)]
    suberror: serde_json::Value,
}

/// Microsoft's "the user or administrator has not consented" (AADSTS65001).
const CONSENT_REQUIRED_CODE: u64 = 65001;

impl Body {
    /// The issuer wants a consent that a new sign-in of this person cannot give by itself:
    /// AADSTS65001 (`error_codes`), or `consent_required` as the error (OpenID Connect Core
    /// 3.1.2.6) or Microsoft's `suberror`.
    fn consent_required(&self) -> bool {
        self.error == "consent_required"
            || self.suberror.as_str() == Some("consent_required")
            || self.error_codes.as_array().is_some_and(|codes| {
                codes
                    .iter()
                    .any(|c| c.as_u64() == Some(CONSENT_REQUIRED_CODE))
            })
    }
}

impl Body {
    /// "`issuer` answered `status`: `error` (AADSTSnnnn)", with each part only when the answer
    /// has it in its plain form.
    fn message(&self, issuer: &str, status: StatusCode) -> String {
        let mut message = format!("{issuer} answered {status}");
        if !self.error.is_empty() {
            message += ": ";
            message += crate::loopback::error_code(&self.error);
        }
        let codes = self.aadsts_codes();
        if !codes.is_empty() {
            message += &format!(" ({})", codes.join(", "));
        }
        message
    }

    /// `AADSTSnnnn` for each number in `error_codes`; without them, the one that starts
    /// `error_description`. At most three: the numbers are for a search, not a dump.
    fn aadsts_codes(&self) -> Vec<String> {
        let listed: Vec<String> = self
            .error_codes
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(serde_json::Value::as_u64)
            .take(3)
            .map(|c| format!("AADSTS{c}"))
            .collect();
        if !listed.is_empty() {
            return listed;
        }
        let digits: String = self
            .error_description
            .strip_prefix("AADSTS")
            .unwrap_or_default()
            .chars()
            .take_while(char::is_ascii_digit)
            .take(9)
            .collect();
        if digits.is_empty() {
            Vec::new()
        } else {
            vec![format!("AADSTS{digits}")]
        }
    }
}

/// OAuth error codes for which the issuer refused the client itself, not the grant: a wrong client
/// id or secret, a deleted client, or a client type that may not use this flow.
const CLIENT_ERRORS: [&str; 3] = ["invalid_client", "unauthorized_client", "deleted_client"];

/// Whether a failed token response says that the issuer refused the client itself.
pub fn refuses_client(status: StatusCode, body: &[u8]) -> bool {
    matches!(status, StatusCode::BAD_REQUEST | StatusCode::UNAUTHORIZED)
        && serde_json::from_slice::<Body>(body)
            .is_ok_and(|b| CLIENT_ERRORS.contains(&b.error.as_str()))
}

/// The error for a response that is not a success. A `Blocked` has no `help`: the caller knows
/// the issuer's admin-consent page.
pub fn from_status(issuer: &str, status: StatusCode, headers: &HeaderMap, body: &[u8]) -> Error {
    let body = serde_json::from_slice::<Body>(body).unwrap_or_default();
    if matches!(status, StatusCode::BAD_REQUEST | StatusCode::UNAUTHORIZED)
        && body.consent_required()
    {
        return Error::Blocked {
            reason: Blocked::AdminConsent,
            help: None,
        };
    }
    let message = body.message(issuer, status);
    match status {
        StatusCode::BAD_REQUEST | StatusCode::UNAUTHORIZED if !body.error.is_empty() => {
            if body.error == "invalid_request" {
                Error::Rejected(message)
            } else {
                Error::Auth(message)
            }
        }
        s if s.is_redirection() || (s.is_client_error() && s != StatusCode::TOO_MANY_REQUESTS) => {
            Error::Rejected(message)
        }
        _ => Error::Server {
            message,
            retry_after: retry_after(headers),
        },
    }
}

/// A request that got no HTTP answer, or an answer that cannot be read. The text has no URL.
pub fn from_reqwest(issuer: &str, err: reqwest::Error) -> Error {
    let err = err.without_url();
    if err.is_decode() {
        Error::Server {
            message: format!("{issuer} sent an answer that cannot be read: {err}"),
            retry_after: None,
        }
    } else if err.is_builder() {
        Error::Invalid(format!("bad sign-in request: {err}"))
    } else {
        Error::Offline(format!("{issuer} sign-in is not reachable: {err}"))
    }
}

/// `Retry-After` in seconds. The HTTP-date form gives `None`: the issuers send seconds.
fn retry_after(headers: &HeaderMap) -> Option<u64> {
    headers.get(RETRY_AFTER)?.to_str().ok()?.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::HeaderValue;

    fn err(status: u16, retry: Option<&str>, body: &str) -> Error {
        let mut headers = HeaderMap::new();
        if let Some(r) = retry {
            headers.insert(RETRY_AFTER, HeaderValue::from_str(r).unwrap());
        }
        from_status(
            "Google",
            StatusCode::from_u16(status).unwrap(),
            &headers,
            body.as_bytes(),
        )
    }

    #[test]
    fn a_revoked_grant_is_auth() {
        let body =
            r#"{"error":"invalid_grant","error_description":"Token has been expired or revoked."}"#;
        assert_eq!(
            err(400, None, body),
            Error::Auth("Google answered 400 Bad Request: invalid_grant".into())
        );
        assert!(matches!(
            err(401, None, r#"{"error":"invalid_client"}"#),
            Error::Auth(_)
        ));
    }

    #[test]
    fn only_client_errors_refuse_the_client() {
        let client = [
            (
                401,
                r#"{"error":"invalid_client","error_description":"Unauthorized"}"#,
            ),
            (400, r#"{"error":"unauthorized_client"}"#),
            (401, r#"{"error":"deleted_client"}"#),
        ];
        for (status, body) in client {
            let status = StatusCode::from_u16(status).unwrap();
            assert!(refuses_client(status, body.as_bytes()), "{body}");
        }
        let other = [
            (400, r#"{"error":"invalid_grant"}"#),
            (400, r#"{"error":"invalid_request"}"#),
            (500, r#"{"error":"invalid_client"}"#),
            (401, "invalid_client"),
            (401, ""),
        ];
        for (status, body) in other {
            let status = StatusCode::from_u16(status).unwrap();
            assert!(!refuses_client(status, body.as_bytes()), "{status} {body}");
        }
    }

    #[test]
    fn a_missing_admin_consent_is_blocked_and_nothing_else_is() {
        let blocked = Error::Blocked {
            reason: Blocked::AdminConsent,
            help: None,
        };
        let consent = [
            (
                400,
                r#"{"error":"invalid_grant","error_description":"AADSTS65001: The user or administrator has not consented to use the application with ID '00000000-0000-0000-0000-00000000c11e'.","error_codes":[65001],"suberror":"consent_required"}"#,
            ),
            (400, r#"{"error":"invalid_grant","error_codes":[65001]}"#),
            (
                400,
                r#"{"error":"invalid_grant","suberror":"consent_required"}"#,
            ),
            (401, r#"{"error":"consent_required"}"#),
        ];
        for (status, body) in consent {
            assert_eq!(err(status, None, body), blocked, "{body}");
        }
        let other = [
            (400, r#"{"error":"invalid_grant","error_codes":[70000]}"#),
            (400, r#"{"error":"invalid_grant","error_codes":"65001"}"#),
            (
                400,
                r#"{"error":"invalid_grant","suberror":["consent_required"]}"#,
            ),
            (
                400,
                r#"{"error":"invalid_grant","error_codes":[65001.5, null]}"#,
            ),
            (500, r#"{"error":"consent_required","error_codes":[65001]}"#),
            (403, r#"{"error":"consent_required"}"#),
        ];
        for (status, body) in other {
            assert!(
                !matches!(err(status, None, body), Error::Blocked { .. }),
                "{status} {body}"
            );
        }
        // No id or URL of the answer in the text for people.
        let text = blocked.to_string();
        assert!(!text.contains("c11e") && !text.contains("http"), "{text}");
    }

    #[test]
    fn microsofts_description_keeps_only_its_aadsts_number() {
        let bodies = [
            (
                r#"{"error":"invalid_grant","error_description":"AADSTS70008: The provided authorization code or refresh token has expired due to inactivity. Send a new interactive authorization request for this user and resource. Trace ID: 11111111-trace Correlation ID: 22222222-corr Timestamp: 2026-11-19 10:00:00Z","error_codes":[70008],"timestamp":"2026-11-19 10:00:00Z","trace_id":"11111111-trace","correlation_id":"22222222-corr"}"#,
                "Microsoft answered 400 Bad Request: invalid_grant (AADSTS70008)",
            ),
            (
                r#"{"error":"unauthorized_client","error_description":"AADSTS700016: Application with identifier '00000000-0000-0000-0000-00000000c11e' was not found in the directory 'example.com'. Trace ID: 11111111-trace Correlation ID: 22222222-corr Timestamp: 2026-11-19 10:00:00Z"}"#,
                "Microsoft answered 400 Bad Request: unauthorized_client (AADSTS700016)",
            ),
            (
                r#"{"error":"invalid grant <b>a@example.com</b>","error_codes":[50076,"x",1,2,3]}"#,
                "Microsoft answered 400 Bad Request: unknown (AADSTS50076, AADSTS1, AADSTS2)",
            ),
        ];
        for (body, want) in bodies {
            let e = from_status(
                "Microsoft",
                StatusCode::BAD_REQUEST,
                &HeaderMap::new(),
                body.as_bytes(),
            );
            assert_eq!(
                e.to_string(),
                Error::Auth(want.into()).to_string(),
                "{body}"
            );
            let text = format!("{e} {e:?}");
            for id in ["trace", "corr", "Timestamp", "2026", "c11e", "example.com"] {
                assert!(!text.contains(id), "{id} in {text}");
            }
        }
    }

    #[test]
    fn a_bad_request_is_rejected() {
        assert!(matches!(
            err(400, None, r#"{"error":"invalid_request"}"#),
            Error::Rejected(_)
        ));
        assert!(matches!(err(400, None, "not json"), Error::Rejected(_)));
        assert!(matches!(err(404, None, ""), Error::Rejected(_)));
        assert!(matches!(err(302, None, ""), Error::Rejected(_)));
    }

    #[test]
    fn rate_limits_and_server_errors_retry() {
        for status in [429, 500, 503] {
            let e = err(status, Some(" 12 "), "");
            assert!(e.is_transient());
            assert!(matches!(
                e,
                Error::Server {
                    retry_after: Some(12),
                    ..
                }
            ));
        }
    }
}
