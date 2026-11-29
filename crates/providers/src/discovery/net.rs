//! What the ladder asks the network. Every answer is untrusted: the steps check each value.

use std::sync::Arc;

use hickory_resolver::TokioResolver;
use hickory_resolver::proto::rr::RData;
use hyperbox_net::{Budget, ErrorStatusHook, Http, Limiter};
use reqwest::header::HeaderMap;
use reqwest::{Method, StatusCode, Url};

use super::BoxFuture;

/// The largest answer a step reads: autoconfig files and the tenant document are a few KB.
const MAX_BYTES: usize = 64 * 1024;

/// A few lookups per address; this only keeps a stuck loop polite.
const BUDGET: Budget = Budget {
    rate: 10.0,
    min_rate: 2.0,
    burst: 20.0,
};

/// DNS, HTTPS and TCP for the ladder. Failures are empty answers: a step that gets nothing
/// fails, and the next one is used.
pub trait Net: Send + Sync {
    /// The body of a `200` answer to a GET of an `https` URL, at most 64 KiB.
    fn get<'a>(&'a self, url: &'a str) -> BoxFuture<'a, Option<Vec<u8>>>;
    /// The domain's MX hosts, the preferred first.
    fn mx<'a>(&'a self, domain: &'a str) -> BoxFuture<'a, Vec<String>>;
    /// The SRV records of a name such as `_imaps._tcp.example.org`.
    fn srv<'a>(&'a self, name: &'a str) -> BoxFuture<'a, Vec<Srv>>;
    /// The host takes a TCP connection on the port.
    fn reachable<'a>(&'a self, host: &'a str, port: u16) -> BoxFuture<'a, bool>;
}

/// One SRV record (RFC 2782).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Srv {
    pub priority: u16,
    pub weight: u16,
    pub port: u16,
    pub target: String,
}

/// The real network: the system resolver, `hyperbox-net`'s client (rustls, `https` only,
/// same-origin redirects, no URL in error text) and TCP.
pub struct SystemNet {
    resolver: TokioResolver,
    http: Http,
}

impl SystemNet {
    pub fn new() -> Option<Self> {
        Some(Self {
            resolver: TokioResolver::builder_tokio().ok()?.build().ok()?,
            http: Http::builder()
                .build(Arc::new(Limiter::new(BUDGET)), ErrorStatusHook(never_busy))
                .ok()?,
        })
    }
}

/// Discovery never waits on a server's `Retry-After`: the next step answers instead.
fn never_busy(_: StatusCode, _: &HeaderMap, _: &[u8]) -> Option<u64> {
    None
}

impl Net for SystemNet {
    fn get<'a>(&'a self, url: &'a str) -> BoxFuture<'a, Option<Vec<u8>>> {
        Box::pin(async move {
            let url = Url::parse(url).ok()?;
            let request = self.http.request(Method::GET, url);
            let answer = self
                .http
                .send_limited(request, None, MAX_BYTES)
                .await
                .ok()?;
            (answer.status == StatusCode::OK && answer.is_success() && !answer.cut)
                .then_some(answer.body)
        })
    }

    fn mx<'a>(&'a self, domain: &'a str) -> BoxFuture<'a, Vec<String>> {
        Box::pin(async move {
            let Ok(answer) = self.resolver.mx_lookup(format!("{domain}.")).await else {
                return Vec::new();
            };
            let mut records: Vec<(u16, String)> = answer
                .answers()
                .iter()
                .filter_map(|r| match &r.data {
                    RData::MX(mx) => Some((mx.preference, mx.exchange.to_utf8())),
                    _ => None,
                })
                .collect();
            records.sort_by_key(|(preference, _)| *preference);
            records.into_iter().map(|(_, host)| host).collect()
        })
    }

    fn srv<'a>(&'a self, name: &'a str) -> BoxFuture<'a, Vec<Srv>> {
        Box::pin(async move {
            let Ok(answer) = self.resolver.srv_lookup(format!("{name}.")).await else {
                return Vec::new();
            };
            answer
                .answers()
                .iter()
                .filter_map(|r| match &r.data {
                    RData::SRV(srv) => Some(Srv {
                        priority: srv.priority,
                        weight: srv.weight,
                        port: srv.port,
                        target: srv.target.to_utf8(),
                    }),
                    _ => None,
                })
                .collect()
        })
    }

    fn reachable<'a>(&'a self, host: &'a str, port: u16) -> BoxFuture<'a, bool> {
        // The ladder's time limit ends a connect that hangs.
        Box::pin(async move { tokio::net::TcpStream::connect((host, port)).await.is_ok() })
    }
}
