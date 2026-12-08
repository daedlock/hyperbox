//! The client for the analytics gate (`services/telemetry`, `t.hyperbox.email`): one gzipped
//! `POST /batch` at a time, through the shared transport (`hyperbox-net`): rustls only, HTTPS only,
//! no redirect for a POST, a connect and a read timeout. Behind [`Transport`], so tests use a fake.

use std::io::Write;
use std::sync::Arc;

use flate2::Compression;
use flate2::write::GzEncoder;
use hyperbox_core::contract::BoxFuture;
use hyperbox_net::http::retry_after;
use hyperbox_net::{Budget, Http, Limiter};
use reqwest::header::{CONTENT_ENCODING, CONTENT_TYPE, HeaderMap};
use reqwest::{Method, StatusCode, Url};

/// The gate.
pub const ENDPOINT: &str = "https://t.hyperbox.email/batch";

/// What became of one batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sent {
    /// The gate took it.
    Done,
    /// The gate refused it for good (a 4xx other than 429): drop it, never send it again.
    Refused,
    /// Not now (offline, a 429, a 5xx): keep it and try later, after `retry_after` seconds when
    /// the gate named a wait.
    Later(Option<u64>),
}

pub trait Transport: Send + Sync {
    /// Sends one batch: the JSON body, not yet packed.
    fn send(&self, json: Vec<u8>) -> BoxFuture<'_, Sent>;
}

pub struct HttpTransport {
    url: Url,
    http: Http,
}

/// The gate takes 30 batches a minute from one address; the app sends at most one a minute.
const BUDGET: Budget = Budget {
    rate: 1.0 / 60.0,
    min_rate: 1.0 / 600.0,
    burst: 3.0,
};

impl HttpTransport {
    pub fn new() -> Option<HttpTransport> {
        HttpTransport::build(ENDPOINT, true)
    }

    /// A local test server without TLS: only for tests.
    pub fn insecure_for_tests(url: &str) -> Option<HttpTransport> {
        HttpTransport::build(url, false)
    }

    fn build(url: &str, https_only: bool) -> Option<HttpTransport> {
        let mut builder = Http::builder().https_only(https_only);
        if !https_only {
            builder = builder.without_timeouts();
        }
        let http = builder.build(Arc::new(Limiter::new(BUDGET)), busy).ok()?;
        Some(HttpTransport {
            url: Url::parse(url).ok()?,
            http,
        })
    }

    async fn post(&self, json: Vec<u8>) -> Sent {
        let Some(body) = gzip(&json) else {
            return Sent::Refused;
        };
        let request = self
            .http
            .request(Method::POST, self.url.clone())
            .header(CONTENT_TYPE, "application/json")
            .header(CONTENT_ENCODING, "gzip")
            .body(body);
        // The gate answers with no body.
        match self.http.send_limited(request, None, 1024).await {
            Err(_) => Sent::Later(None),
            Ok(answer) => match answer.status {
                s if s.is_success() => Sent::Done,
                s if s == StatusCode::TOO_MANY_REQUESTS || s.is_server_error() => {
                    Sent::Later(answer.busy.or_else(|| retry_after(&answer.headers)))
                }
                _ => Sent::Refused,
            },
        }
    }
}

impl Transport for HttpTransport {
    fn send(&self, json: Vec<u8>) -> BoxFuture<'_, Sent> {
        Box::pin(self.post(json))
    }
}

fn gzip(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut out = GzEncoder::new(Vec::new(), Compression::default());
    out.write_all(bytes).ok()?;
    out.finish().ok()
}

/// A 429 or a 503 holds the next batch for the time the gate names.
fn busy(status: StatusCode, headers: &HeaderMap, _: &[u8]) -> Option<u64> {
    (status == StatusCode::TOO_MANY_REQUESTS || status == StatusCode::SERVICE_UNAVAILABLE)
        .then(|| retry_after(headers).unwrap_or(60))
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::read::GzDecoder;
    use std::io::Read;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, Request, ResponseTemplate};

    async fn gate(status: u16) -> (MockServer, HttpTransport) {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/batch"))
            .and(header("content-encoding", "gzip"))
            .respond_with(ResponseTemplate::new(status))
            .mount(&server)
            .await;
        let client = HttpTransport::insecure_for_tests(&format!("{}/batch", server.uri())).unwrap();
        (server, client)
    }

    #[tokio::test]
    async fn sends_the_batch_gzipped() {
        let (server, client) = gate(204).await;
        assert_eq!(client.send(br#"{"id":"x"}"#.to_vec()).await, Sent::Done);
        let got: Vec<Request> = server.received_requests().await.unwrap();
        let mut json = String::new();
        GzDecoder::new(&got[0].body[..])
            .read_to_string(&mut json)
            .unwrap();
        assert_eq!(json, r#"{"id":"x"}"#);
    }

    #[tokio::test]
    async fn each_answer_maps_to_keep_or_drop() {
        for (status, sent) in [
            (400, Sent::Refused),
            (413, Sent::Refused),
            (503, Sent::Later(Some(60))),
            (500, Sent::Later(None)),
        ] {
            let (_server, client) = gate(status).await;
            assert_eq!(client.send(b"{}".to_vec()).await, sent, "status {status}");
        }
    }

    #[tokio::test]
    async fn offline_keeps_the_batch() {
        let client = HttpTransport::insecure_for_tests("http://127.0.0.1:9/batch").unwrap();
        assert_eq!(client.send(b"{}".to_vec()).await, Sent::Later(None));
    }

    #[test]
    fn the_real_gate_is_https() {
        assert!(HttpTransport::new().is_some());
        assert!(ENDPOINT.starts_with("https://"));
    }
}
