//! The image host client: uploads a signature's logo and link icons to `r2.hyperbox.email`
//! (`services/images/README.md`) and gives their public addresses.
//!
//! The one network part of this crate, behind [`ImageHost`], so tests use a fake. The client
//! is the shared transport (`hyperbox-net`): rustls only, HTTPS only, no redirects for a POST,
//! a connect and a read timeout, and a limiter at the host's own rate. Errors are the contract
//! kinds; their text never holds the address, the key or the host's own words.

use std::sync::Arc;

use hyperbox_core::contract::{BoxFuture, Error};
use hyperbox_net::http::retry_after;
use hyperbox_net::{Budget, Http, Lane, Limiter, Transport};
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap};
use reqwest::{Method, StatusCode, Url};
use serde::Deserialize;

use crate::sanitize::is_hosted_image;

/// The image host.
pub const HOST: &str = "https://r2.hyperbox.email";
/// The largest image the host takes.
pub const MAX_IMAGE_BYTES: usize = 1 << 20;

/// The host takes 20 uploads a minute for each key.
const BUDGET: Budget = Budget {
    rate: 20.0 / 60.0,
    min_rate: 0.1,
    burst: 20.0,
};
/// The host's answer is a short JSON object.
const MAX_ANSWER: usize = 16 << 10;

/// An image on the host.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Hosted {
    pub url: String,
    pub width: u32,
    pub height: u32,
}

/// Where a signature's images go.
pub trait ImageHost: Send + Sync {
    /// Uploads a PNG, JPEG or GIF and gives its address. The same bytes give the same address.
    fn upload(&self, bytes: Vec<u8>) -> BoxFuture<'_, Result<Hosted, Error>>;
}

/// The image host over HTTPS.
pub struct HttpImageHost {
    base: String,
    key: String,
    http: Http,
}

impl HttpImageHost {
    /// The host with this install's key (`hbi_` and 43 base64url characters).
    pub fn new(key: &str) -> Result<HttpImageHost, Error> {
        HttpImageHost::build(HOST, key, true)
    }

    /// A local test server without TLS: only for tests.
    pub fn insecure_for_tests(base: &str, key: &str) -> Result<HttpImageHost, Error> {
        HttpImageHost::build(base, key, false)
    }

    fn build(base: &str, key: &str, https_only: bool) -> Result<HttpImageHost, Error> {
        if !valid_key(key) {
            return Err(Error::Invalid(
                "The image host key of this install is not valid.".into(),
            ));
        }
        let mut builder = Http::builder().https_only(https_only);
        if !https_only {
            builder = builder.without_timeouts();
        }
        let http = builder
            .build(Arc::new(Limiter::new(BUDGET)), busy)
            .map_err(|_| Error::Invalid("Hyperbox could not start the image upload.".into()))?;
        Ok(HttpImageHost {
            base: base.trim_end_matches('/').to_owned(),
            key: key.to_owned(),
            http,
        })
    }

    async fn send(&self, bytes: Vec<u8>) -> Result<Hosted, Error> {
        if bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES {
            return Err(Error::Rejected(
                "The image is too large. The image host takes at most 1 MB.".into(),
            ));
        }
        let url = Url::parse(&format!("{}/i", self.base))
            .map_err(|_| Error::Invalid("The image host address is not valid.".into()))?;
        self.http.limiter().take(1, Lane::Now).await;
        let request = self
            .http
            .request(Method::POST, url)
            .header(AUTHORIZATION, format!("Bearer {}", self.key))
            .header(CONTENT_TYPE, "application/octet-stream")
            .body(bytes);
        let answer = self
            .http
            .send_limited(request, None, MAX_ANSWER)
            .await
            .map_err(|e| match e {
                Transport::Invalid(_) => {
                    Error::Rejected("Hyperbox could not make the image upload.".into())
                }
                // The same bytes give the same image: an upload cut midway is safe to send again.
                Transport::Offline(_) | Transport::Cut { .. } => {
                    Error::Offline("Hyperbox could not reach the image host.".into())
                }
            })?;
        let status = answer.status;
        if answer.busy.is_some() || status == StatusCode::TOO_MANY_REQUESTS {
            return Err(Error::Server {
                message: "The image host asked Hyperbox to wait.".into(),
                retry_after: answer.busy.or_else(|| retry_after(&answer.headers)),
            });
        }
        if status.is_server_error() {
            return Err(Error::Server {
                message: "The image host did not answer. Hyperbox will try again.".into(),
                retry_after: retry_after(&answer.headers),
            });
        }
        if answer.too_large || answer.cut {
            return Err(Error::Offline(
                "Hyperbox could not read the image host's answer.".into(),
            ));
        }
        match status {
            StatusCode::OK | StatusCode::CREATED => {
                let hosted: Hosted = serde_json::from_slice(&answer.body).map_err(|_| {
                    Error::Server {
                        message: "The image host gave an answer Hyperbox cannot read.".into(),
                        retry_after: None,
                    }
                })?;
                // Only an address on the host goes into a signature.
                if !is_hosted_image(&hosted.url) {
                    return Err(Error::Server {
                        message: "The image host gave an answer Hyperbox cannot read.".into(),
                        retry_after: None,
                    });
                }
                Ok(hosted)
            }
            StatusCode::UNAUTHORIZED => Err(Error::Rejected(
                "The image host did not accept the key of this install.".into(),
            )),
            StatusCode::PAYLOAD_TOO_LARGE => Err(Error::Rejected(
                "The image is too large. The image host takes at most 1 MB and 2048 px on each side."
                    .into(),
            )),
            StatusCode::UNSUPPORTED_MEDIA_TYPE | StatusCode::BAD_REQUEST => Err(Error::Rejected(
                "The image host takes PNG, JPEG and GIF images only.".into(),
            )),
            _ => Err(Error::Rejected(
                "The image host refused the image.".into(),
            )),
        }
    }
}

impl ImageHost for HttpImageHost {
    fn upload(&self, bytes: Vec<u8>) -> BoxFuture<'_, Result<Hosted, Error>> {
        Box::pin(self.send(bytes))
    }
}

/// `hbi_` and 32 bytes in base64url (43 characters): it goes in a header, so nothing else.
fn valid_key(key: &str) -> bool {
    key.strip_prefix("hbi_").is_some_and(|k| {
        k.len() == 43
            && k.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    })
}

/// A 429 or a 503 holds the next uploads for the time the host names.
fn busy(status: StatusCode, headers: &HeaderMap, _: &[u8]) -> Option<u64> {
    (status == StatusCode::TOO_MANY_REQUESTS || status == StatusCode::SERVICE_UNAVAILABLE)
        .then(|| retry_after(headers).unwrap_or(30))
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{body_bytes, header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn key() -> String {
        format!("hbi_{}", "A".repeat(43))
    }

    fn hosted() -> String {
        format!("https://r2.hyperbox.email/i/{}.png", "b".repeat(64))
    }

    async fn host(status: u16, body: serde_json::Value) -> (MockServer, HttpImageHost) {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/i"))
            .and(header(
                "authorization",
                format!("Bearer {}", key()).as_str(),
            ))
            .and(body_bytes(b"png bytes".to_vec()))
            .respond_with(ResponseTemplate::new(status).set_body_json(body))
            .mount(&server)
            .await;
        let client = HttpImageHost::insecure_for_tests(&server.uri(), &key()).unwrap();
        (server, client)
    }

    #[tokio::test]
    async fn uploads_and_gives_the_address() {
        let (_server, client) = host(
            201,
            serde_json::json!({"url": hosted(), "width": 32, "height": 32, "bytes": 9}),
        )
        .await;
        let got = client.upload(b"png bytes".to_vec()).await.unwrap();
        assert_eq!(
            got,
            Hosted {
                url: hosted(),
                width: 32,
                height: 32
            }
        );
    }

    #[tokio::test]
    async fn errors_say_what_to_do() {
        let cases = [
            (401, "bad_key"),
            (413, "too_large"),
            (415, "bad_image"),
            (400, "empty"),
        ];
        for (status, code) in cases {
            let (server, client) = host(status, serde_json::json!({"error": code})).await;
            let err = client.upload(b"png bytes".to_vec()).await.unwrap_err();
            assert!(matches!(err, Error::Rejected(_)), "{status}: {err:?}");
            let text = format!("{err:?}");
            assert!(
                !text.contains(&server.uri()) && !text.contains("hbi_"),
                "{text}"
            );
            assert!(
                !text.contains(code),
                "the host's own words stay out: {text}"
            );
        }
        let (_s, client) = host(500, serde_json::json!({})).await;
        assert!(matches!(
            client.upload(b"png bytes".to_vec()).await,
            Err(Error::Server { .. })
        ));
        // An address that is not on the host is never used.
        let (_s, client) = host(
            201,
            serde_json::json!({"url": "https://example.com/x.png", "width": 1, "height": 1}),
        )
        .await;
        assert!(matches!(
            client.upload(b"png bytes".to_vec()).await,
            Err(Error::Server { .. })
        ));
    }

    #[tokio::test]
    async fn rate_limit_is_a_server_wait() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(
                ResponseTemplate::new(429)
                    .insert_header("retry-after", "0")
                    .set_body_json(serde_json::json!({"error": "rate_limited"})),
            )
            .mount(&server)
            .await;
        let client = HttpImageHost::insecure_for_tests(&server.uri(), &key()).unwrap();
        match client.upload(b"x".to_vec()).await {
            Err(Error::Server { retry_after, .. }) => assert_eq!(retry_after, Some(0)),
            other => panic!("{other:?}"),
        }
    }

    #[tokio::test]
    async fn offline_and_bad_input() {
        // Nothing listens on this port.
        let client = HttpImageHost::insecure_for_tests("http://127.0.0.1:9", &key()).unwrap();
        assert!(matches!(
            client.upload(b"x".to_vec()).await,
            Err(Error::Offline(_))
        ));
        assert!(matches!(
            client.upload(vec![0; MAX_IMAGE_BYTES + 1]).await,
            Err(Error::Rejected(_))
        ));
        assert!(HttpImageHost::new("hbi_short").is_err());
        assert!(HttpImageHost::new(&format!("hbi_{}", "A".repeat(42))).is_err());
        assert!(HttpImageHost::new(&format!("hbi_{}\r\nX: y", "A".repeat(39))).is_err());
        // The real host is HTTPS only.
        assert!(HttpImageHost::new(&key()).is_ok());
    }
}
