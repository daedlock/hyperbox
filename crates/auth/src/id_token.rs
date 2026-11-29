//! The address in an OpenID Connect `id_token` (Microsoft's identity claim), and whether the
//! account is a personal Microsoft account (its `tid`, HB-265).
//!
//! The token comes straight from the token endpoint over TLS, so its signature is not checked
//! (OpenID Connect Core 3.1.3.7, item 6). Its audience must be this client.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;

/// A claim that is one string or a list of strings (`aud`, RFC 7519 4.1.3).
#[derive(Deserialize)]
#[serde(untagged)]
enum Audience {
    One(String),
    Many(Vec<String>),
}

impl Audience {
    fn contains(&self, id: &str) -> bool {
        match self {
            Audience::One(a) => a == id,
            Audience::Many(all) => all.iter().any(|a| a == id),
        }
    }
}

#[derive(Deserialize)]
struct Claims {
    aud: Audience,
    #[serde(default)]
    email: Option<String>,
    /// A work account's sign-in name. Microsoft sends no `email` for some work accounts.
    #[serde(default)]
    preferred_username: Option<String>,
    /// The tenant of the account (Microsoft identity platform).
    #[serde(default)]
    tid: Option<String>,
}

/// The tenant of every personal Microsoft account (Outlook.com, Hotmail, a Microsoft account
/// on any other address): https://learn.microsoft.com/entra/identity-platform/id-token-claims-reference
/// (`tid`, checked 2026-11-20).
const CONSUMER_TENANT: &str = "9188040d-6c67-4c5b-b112-36a304b66dad";

/// The claims of `id_token` when it is for `client_id`.
fn claims(id_token: &str, client_id: &str) -> Option<Claims> {
    let mut parts = id_token.split('.');
    let (Some(_header), Some(payload), Some(_signature), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    let json = URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?;
    let claims: Claims = serde_json::from_slice(&json).ok()?;
    claims.aud.contains(client_id).then_some(claims)
}

/// Whether the account of `id_token` is a personal Microsoft account: its `tid` is the
/// consumer tenant. `None` when the token cannot be read, is for another client, or has no
/// `tid`.
pub fn personal(id_token: &str, client_id: &str) -> Option<bool> {
    let tid = claims(id_token, client_id)?.tid?;
    Some(tid.trim().eq_ignore_ascii_case(CONSUMER_TENANT))
}

/// The address in `id_token` for `client_id`: `email`, else a `preferred_username` that is an
/// address. `None` for a token that cannot be read, is for another client, or has no address.
pub fn email(id_token: &str, client_id: &str) -> Option<String> {
    let claims = claims(id_token, client_id)?;
    [claims.email, claims.preferred_username]
        .into_iter()
        .flatten()
        .map(|a| a.trim().to_owned())
        .find(|a| is_address(a))
}

/// One `@` with text on both sides, and no space or control character.
fn is_address(text: &str) -> bool {
    text.split_once('@').is_some_and(|(local, domain)| {
        !local.is_empty() && !domain.is_empty() && !domain.contains('@')
    }) && !text.chars().any(|c| c.is_whitespace() || c.is_control())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn token(claims: serde_json::Value) -> String {
        format!(
            "e30.{}.c2ln",
            URL_SAFE_NO_PAD.encode(claims.to_string().as_bytes())
        )
    }

    #[test]
    fn reads_the_email_for_this_client() {
        let t = token(json!({"aud": "client", "email": "p@example.com"}));
        assert_eq!(email(&t, "client").as_deref(), Some("p@example.com"));
        let t = token(json!({"aud": ["other", "client"], "email": "p@example.com"}));
        assert_eq!(email(&t, "client").as_deref(), Some("p@example.com"));
    }

    #[test]
    fn a_work_account_without_email_uses_its_sign_in_name() {
        let t = token(json!({"aud": "client", "preferred_username": "p@example.com"}));
        assert_eq!(email(&t, "client").as_deref(), Some("p@example.com"));
        let t = token(json!({"aud": "client", "preferred_username": "+15550100"}));
        assert_eq!(email(&t, "client"), None);
    }

    #[test]
    fn a_token_for_another_client_gives_no_address() {
        let t = token(json!({"aud": "other", "email": "p@example.com"}));
        assert_eq!(email(&t, "client"), None);
        let t = token(json!({"email": "p@example.com"}));
        assert_eq!(email(&t, "client"), None);
    }

    /// HB-265: the tenant says "personal", not the address: a personal account on its own
    /// domain or on gmail.com is personal, and a work account is not.
    #[test]
    fn the_consumer_tenant_is_a_personal_account_whatever_the_address() {
        for address in ["p@outlook.com", "p@example.com", "p@gmail.com"] {
            let t = token(json!({"aud": "client", "email": address, "tid": CONSUMER_TENANT}));
            assert_eq!(personal(&t, "client"), Some(true), "{address}");
        }
        let work = "72f988bf-86f1-41af-91ab-2d7cd011db47";
        let t = token(json!({"aud": "client", "email": "p@outlook.com", "tid": work}));
        assert_eq!(personal(&t, "client"), Some(false));
        let t = token(json!({"aud": "client", "email": "p@example.com"}));
        assert_eq!(personal(&t, "client"), None);
        let t = token(json!({"aud": "other", "tid": CONSUMER_TENANT}));
        assert_eq!(personal(&t, "client"), None);
    }

    /// Untrusted bytes from the token endpoint: nothing here panics.
    #[test]
    fn malformed_tokens_give_none() {
        let long = "a".repeat(100_000);
        let cases = [
            String::new(),
            ".".into(),
            "..".into(),
            "...".into(),
            "a.b.c.d".into(),
            "e30.!!!.c2ln".into(),
            format!("e30.{}.c2ln", URL_SAFE_NO_PAD.encode("not json")),
            format!("e30.{}.c2ln", URL_SAFE_NO_PAD.encode("[1,2]")),
            format!("e30.{}.c2ln", URL_SAFE_NO_PAD.encode([0xff, 0xfe, 0x00])),
            format!("e30.{}.c2ln", URL_SAFE_NO_PAD.encode(r#"{"aud":1}"#)),
            format!("e30.{long}.c2ln"),
            token(json!({"aud": "client", "email": "two@at@example.com"})),
            token(json!({"aud": "client", "email": "p@example.com\r\nBcc: x"})),
            token(json!({"aud": "client", "email": "@example.com"})),
        ];
        for case in &cases {
            assert_eq!(email(case, "client"), None, "{case:.40}");
            assert_eq!(personal(case, "client"), None, "{case:.40}");
        }
        // Every prefix of a good token.
        let good = token(json!({"aud": "client", "email": "p@example.com"}));
        for end in 0..good.len() {
            let _ = email(&good[..end], "client");
        }
    }
}
