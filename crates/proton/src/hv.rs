//! Proton human verification (API code 9001): the challenge details and the app callback
//! that solves it.
//!
//! Proton returns the challenge token, the methods it accepts and the verification page in
//! `Details`. The app loads the page, captures the verification token it posts, and the
//! transport retries the challenged request with `x-pm-human-verification-token` and
//! `x-pm-human-verification-token-type`.

use std::pin::Pin;
use std::sync::Arc;

use hyperbox_core::contract::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The challenge details of a Proton response with code 9001.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HumanVerification {
    /// The challenge token from `Details.HumanVerificationToken`.
    pub token: String,
    /// The methods Proton accepts, such as `captcha`, `email` or `sms`.
    pub methods: Vec<String>,
    /// The verification page URL from `Details.WebUrl`, when Proton sent one.
    #[serde(default)]
    pub web_url: Option<String>,
}

impl HumanVerification {
    /// The challenge in a Proton answer with code 9001, if the answer has one.
    pub fn from_body(body: &[u8]) -> Option<Self> {
        let value: Value = serde_json::from_slice(body).ok()?;
        if value.get("Code").and_then(Value::as_i64) != Some(crate::error::CODE_HV) {
            return None;
        }
        let details = value.get("Details");
        let token = details
            .and_then(|d| d.get("HumanVerificationToken"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let methods = details
            .and_then(|d| d.get("HumanVerificationMethods"))
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let web_url = details
            .and_then(|d| d.get("WebUrl"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|url| !url.is_empty())
            .map(str::to_owned);
        Some(Self {
            token,
            methods,
            web_url,
        })
    }

    /// The Proton verification page to show in the app's web view. The page is kept on
    /// `verify.proton.me` and embedded so it hands the verification token back without
    /// redeeming it first.
    pub fn verification_url(&self) -> Option<String> {
        let mut url = match self.web_url.as_deref().and_then(trusted_verification_url) {
            Some(url) => url,
            None => {
                if self.token.trim().is_empty() {
                    return None;
                }
                let mut url = reqwest::Url::parse("https://verify.proton.me/").ok()?;
                let methods = self
                    .methods
                    .iter()
                    .map(String::as_str)
                    .filter(|m| !m.is_empty())
                    .collect::<Vec<_>>();
                let methods = if methods.is_empty() {
                    "captcha".to_owned()
                } else {
                    methods.join(",")
                };
                url.query_pairs_mut()
                    .append_pair("methods", &methods)
                    .append_pair("token", &self.token)
                    .append_pair("embed", "1");
                return Some(url.to_string());
            }
        };
        let pairs = url
            .query_pairs()
            .filter(|(key, _)| key != "embed")
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect::<Vec<_>>();
        url.query_pairs_mut()
            .clear()
            .extend_pairs(pairs)
            .append_pair("embed", "1");
        Some(url.to_string())
    }
}

/// Only Proton's verification page is loaded in the app's web view, and only when it names the
/// challenge token and methods. Other URLs from the answer are ignored in favor of the page
/// built from the challenge details.
fn trusted_verification_url(raw: &str) -> Option<reqwest::Url> {
    let url = reqwest::Url::parse(raw).ok()?;
    if url.scheme() != "https" || url.host_str() != Some("verify.proton.me") {
        return None;
    }
    let has_token = url
        .query_pairs()
        .any(|(key, value)| key == "token" && !value.is_empty());
    let has_methods = url
        .query_pairs()
        .any(|(key, value)| key == "methods" && !value.is_empty());
    (has_token && has_methods).then_some(url)
}

/// A solved challenge: the verification token and the method that produced it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HvSolution {
    pub token: String,
    pub kind: String,
}

impl HvSolution {
    fn valid(&self) -> bool {
        let kind = matches!(
            self.kind.as_str(),
            "captcha"
                | "email"
                | "sms"
                | "invite"
                | "coupon"
                | "payment"
                | "ownership-email"
                | "ownership-sms"
                | "session-notification"
        );
        let token = !self.token.trim().is_empty()
            && self.token.len() <= 8192
            && !self.token.chars().any(char::is_control);
        kind && token
    }
}

/// Asks the app to solve a challenge and returns its verification token.
pub type HvSolver = Arc<
    dyn Fn(
            HumanVerification,
        ) -> Pin<Box<dyn std::future::Future<Output = Result<HvSolution>> + Send>>
        + Send
        + Sync,
>;

/// The verification token and its method for the retry headers. `None` when the token is
/// malformed.
pub(crate) fn headers(solution: &HvSolution) -> Option<(String, String)> {
    if !solution.valid() {
        return None;
    }
    Some((solution.token.clone(), solution.kind.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_challenge_details() {
        let body = br#"{
            "Code": 9001,
            "Error": "Human verification required",
            "Details": {
                "HumanVerificationToken": "challenge-token",
                "HumanVerificationMethods": ["captcha", "email"],
                "WebUrl": "https://verify.proton.me/?methods=captcha,email&token=challenge-token"
            }
        }"#;
        let challenge = HumanVerification::from_body(body).unwrap();
        assert_eq!(challenge.token, "challenge-token");
        assert_eq!(challenge.methods, ["captcha", "email"]);
        assert_eq!(
            challenge.web_url.as_deref(),
            Some("https://verify.proton.me/?methods=captcha,email&token=challenge-token")
        );
        let url = challenge.verification_url().unwrap();
        assert!(url.starts_with("https://verify.proton.me/?"));
        assert!(url.contains("embed=1"));
    }

    #[test]
    fn builds_the_verification_url_without_a_web_url() {
        let challenge = HumanVerification {
            token: "a/b+c".into(),
            methods: vec!["captcha".into()],
            web_url: Some("https://evil.example/phish".into()),
        };
        let url = challenge.verification_url().unwrap();
        assert!(url.starts_with("https://verify.proton.me/?"));
        assert!(url.contains("methods=captcha"));
        assert!(url.contains("token=a%2Fb%2Bc"));
        assert!(url.contains("embed=1"));
    }

    #[test]
    fn a_challenge_without_a_page_or_token_has_no_url() {
        let challenge = HumanVerification {
            token: String::new(),
            methods: vec!["captcha".into()],
            web_url: None,
        };
        assert_eq!(challenge.verification_url(), None);
    }

    #[test]
    fn accepts_only_valid_solutions() {
        let good = HvSolution {
            token: "captcha-token".into(),
            kind: "captcha".into(),
        };
        assert!(good.valid());
        assert!(
            !HvSolution {
                token: String::new(),
                kind: "captcha".into(),
            }
            .valid()
        );
        assert!(
            !HvSolution {
                token: "a\nb".into(),
                kind: "captcha".into(),
            }
            .valid()
        );
        assert!(
            !HvSolution {
                token: "ok".into(),
                kind: "other".into(),
            }
            .valid()
        );
    }
}
