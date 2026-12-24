//! Cloudflare's API (`api.cloudflare.com/client/v4`): the only place that has the token.
//!
//! - A request goes to [`ROOT`] and nowhere else. The mailbox answers on another host, and `web.rs`
//!   goes there with a transport that never has the token.
//! - One call is one request: nothing here tries again. After `Offline` on a change nobody knows
//!   if Cloudflare made it, so the set-up reads the state again.

use std::sync::Arc;

use hyperbox_core::contract::Error;
use hyperbox_net::{Budget, ErrorStatusHook, Http, Lane, Limiter};
use reqwest::header::CONTENT_TYPE;
use reqwest::{Method, StatusCode, Url};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::error::{self, Refusal};

const ROOT: &str = "https://api.cloudflare.com/client/v4";

/// Cloudflare allows 1,200 requests in five minutes, four a second, and counts what the person
/// does in the dashboard too (developers.cloudflare.com/fundamentals/api/reference/limits,
/// 2026-12-22). A sign-in, a plan and a set-up are about 60 requests. A removal also looks at each
/// other Worker of the account.
const BUDGET: Budget = Budget {
    rate: 2.0,
    min_rate: 0.2,
    burst: 40.0,
};
/// A page of 1,000 DNS records is the largest answer.
const MAX_ANSWER: usize = 8 << 20;
/// More pages than any account has: a server that never ends its list does not hold the set-up.
const MAX_PAGES: usize = 200;

/// An API token of the person. It is kept in memory only: it has no `Debug`, and no error or file
/// gets it.
pub struct Token(String);

impl Token {
    /// `Invalid` when the text cannot be a token.
    pub fn new(text: &str) -> Result<Self, Error> {
        let text = text.trim();
        if text.is_empty() || text.len() > 512 || !text.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(Error::Invalid(
                "This text is not a Cloudflare API token.".into(),
            ));
        }
        Ok(Self(text.to_owned()))
    }
}

pub(crate) struct Api {
    http: Http,
    token: Token,
    /// Where requests go instead: a test fake's origin (feature `fake` only).
    route: Option<Url>,
}

/// The form of every answer.
#[derive(Deserialize, Default)]
struct Envelope {
    #[serde(default)]
    success: bool,
    #[serde(default)]
    errors: Option<Vec<Problem>>,
    #[serde(default)]
    result: Value,
    #[serde(default)]
    result_info: Option<Info>,
}

#[derive(Deserialize)]
struct Problem {
    #[serde(default)]
    code: Option<u64>,
}

#[derive(Deserialize)]
struct Info {
    #[serde(default)]
    total_pages: Option<usize>,
    #[serde(default)]
    total_count: Option<usize>,
    /// Of a list of objects in a bucket.
    #[serde(default)]
    cursor: Option<String>,
    #[serde(default)]
    is_truncated: bool,
}

impl Api {
    pub fn new(token: Token, route: Option<Url>) -> Result<Self, Error> {
        // A fake's local server has no TLS, and has no limit.
        let budget = match route {
            None => BUDGET,
            Some(_) => Budget {
                rate: 1e6,
                min_rate: 1e6,
                burst: 1e6,
            },
        };
        let http = Http::builder()
            .https_only(route.is_none())
            .build(Arc::new(Limiter::new(budget)), ErrorStatusHook(error::busy))
            .map_err(|e| error::from_transport(e).error)?;
        Ok(Self { http, token, route })
    }

    pub async fn get<T: DeserializeOwned>(
        &self,
        path: &[&str],
        query: &[(&str, &str)],
    ) -> Result<T, Refusal> {
        read(self.call(Method::GET, path, query, None).await?.result)
    }

    /// A call with a JSON body, and what it answers.
    pub async fn send(&self, method: Method, path: &[&str], body: Value) -> Result<Value, Refusal> {
        Ok(self.call(method, path, &[], Some(body)).await?.result)
    }

    /// As [`send`](Self::send), with a query.
    pub async fn send_with(
        &self,
        method: Method,
        path: &[&str],
        query: &[(&str, &str)],
        body: Value,
    ) -> Result<Value, Refusal> {
        Ok(self.call(method, path, query, Some(body)).await?.result)
    }

    /// A page of a list that goes on at a cursor, and the cursor when there is more.
    pub async fn page<T: DeserializeOwned>(
        &self,
        path: &[&str],
        query: &[(&str, &str)],
    ) -> Result<(Vec<T>, Option<String>), Refusal> {
        let answer = self.call(Method::GET, path, query, None).await?;
        let next = answer.result_info.filter(|i| i.is_truncated);
        let next = next.map(|i| i.cursor.ok_or_else(error::unreadable));
        Ok((read(answer.result)?, next.transpose()?))
    }

    /// Something that is gone already is deleted.
    pub async fn delete(&self, path: &[&str], query: &[(&str, &str)]) -> Result<(), Refusal> {
        match self.call(Method::DELETE, path, query, None).await {
            Err(refusal) if !refusal.missing() => Err(refusal),
            _ => Ok(()),
        }
    }

    /// Every item of a list, page by page. A list that does not end is unreadable: a part of it
    /// would say that a record is not there.
    pub async fn list<T: DeserializeOwned>(
        &self,
        path: &[&str],
        query: &[(&str, &str)],
        per_page: usize,
    ) -> Result<Vec<T>, Refusal> {
        let mut all = Vec::new();
        for page in 1..=MAX_PAGES {
            let (number, size) = (page.to_string(), per_page.to_string());
            let mut query = query.to_vec();
            query.extend([("page", number.as_str()), ("per_page", size.as_str())]);
            let answer = self.call(Method::GET, path, &query, None).await?;
            let items: Vec<T> = read(answer.result)?;
            let got = items.len();
            all.extend(items);
            // The server can give less than was asked for on a page, so its own count decides.
            let info = answer.result_info;
            let more = match info.map(|i| (i.total_pages, i.total_count)) {
                Some((Some(pages), _)) => page < pages,
                Some((None, Some(count))) => all.len() < count,
                _ => got >= per_page,
            };
            if !more || got == 0 {
                return Ok(all);
            }
        }
        Err(error::unreadable())
    }

    async fn call(
        &self,
        method: Method,
        path: &[&str],
        query: &[(&str, &str)],
        body: Option<Value>,
    ) -> Result<Envelope, Refusal> {
        // Cloudflare gives no body when it deleted a Worker.
        let can_be_empty = method == Method::DELETE;
        let mut request = self
            .http
            .request(method, self.url(path, query))
            .bearer_auth(&self.token.0);
        if let Some(body) = body {
            request = request
                .header(CONTENT_TYPE, "application/json")
                .body(body.to_string());
        }
        self.http.limiter().take(1, Lane::Now).await;
        let answer = self
            .http
            .send_limited(request, None, MAX_ANSWER)
            .await
            .map_err(error::from_transport)?;
        if answer.status == StatusCode::TOO_MANY_REQUESTS {
            self.http.limiter().slow_down().await;
        }
        if can_be_empty && answer.status.is_success() && answer.body.is_empty() && !answer.cut {
            return Ok(Envelope::default());
        }
        let envelope = serde_json::from_slice::<Envelope>(&answer.body);
        let code = envelope
            .as_ref()
            .ok()
            .and_then(|e| e.errors.as_ref()?.first()?.code);
        if !answer.status.is_success() {
            return Err(error::from_answer(answer.status, answer.busy, code));
        }
        let envelope = envelope.map_err(|_| error::unreadable())?;
        if !envelope.success {
            return Err(error::from_answer(answer.status, None, code));
        }
        Ok(envelope)
    }

    /// Each part of `path` is one segment: an id cannot lead to another path.
    fn url(&self, path: &[&str], query: &[(&str, &str)]) -> Url {
        let mut url = Url::parse(ROOT).expect("the API's address is a URL");
        url.path_segments_mut()
            .expect("an HTTPS URL has a path")
            .extend(path);
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }
        routed(self.route.as_ref(), url)
    }
}

/// `url` on the origin of a test fake, when there is one.
pub(crate) fn routed(route: Option<&Url>, url: Url) -> Url {
    let Some(route) = route else {
        return url;
    };
    let mut routed = route.clone();
    routed.set_path(url.path());
    routed.set_query(url.query());
    routed
}

pub(crate) fn read<T: DeserializeOwned>(result: Value) -> Result<T, Refusal> {
    serde_json::from_value(result).map_err(|_| error::unreadable())
}

/// An id or a name that Cloudflare gave, before it goes into a path or a host name.
pub(crate) fn checked(id: &str) -> Result<&str, Refusal> {
    let ok = (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    ok.then_some(id).ok_or_else(error::unreadable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_is_one_word_of_plain_characters() {
        assert_eq!(Token::new("  abc_DEF-123\n").unwrap().0, "abc_DEF-123");
        for bad in [
            "",
            "  ",
            "two words",
            "a\nb",
            "t\u{f6}ken",
            &"x".repeat(513),
        ] {
            assert!(matches!(Token::new(bad), Err(Error::Invalid(_))), "{bad:?}");
        }
    }

    #[test]
    fn an_id_stays_in_its_place_in_the_path() {
        let api = Api::new(Token::new("t").unwrap(), None).unwrap();
        assert_eq!(
            api.url(&["zones", "a/../b?c#d", "dns_records"], &[("name", "a&b")])
                .as_str(),
            "https://api.cloudflare.com/client/v4/zones/a%2F..%2Fb%3Fc%23d/dns_records?name=a%26b"
        );
        for bad in ["", "..", "a/b", "a.b", &"a".repeat(65)] {
            assert!(checked(bad).is_err(), "{bad:?}");
        }
        assert_eq!(checked("0a-B_9").unwrap(), "0a-B_9");
    }
}
