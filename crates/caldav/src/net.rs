//! What discovery asks the network: DNS SRV and TXT records, and where a request goes.

use std::time::Duration;

use hickory_resolver::TokioResolver;
use hickory_resolver::proto::rr::{Name, RData};
use hyperbox_core::contract::BoxFuture;
use reqwest::Url;

/// A DNS answer gives up after this; discovery then tries its next step.
const DNS_TIMEOUT: Duration = Duration::from_secs(3);

/// One SRV record (RFC 2782).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Srv {
    pub priority: u16,
    pub weight: u16,
    pub port: u16,
    /// Lowercase ASCII (an international name in its `xn--` form), without the final dot;
    /// empty for `.`, which means "no service here".
    pub target: String,
}

pub trait Net: Send + Sync {
    /// The SRV records of `name`; none when the lookup fails.
    fn srv<'a>(&'a self, name: &'a str) -> BoxFuture<'a, Vec<Srv>>;

    /// The TXT strings of `name`; none when the lookup fails.
    fn txt<'a>(&'a self, name: &'a str) -> BoxFuture<'a, Vec<String>>;

    /// The URL a request for `url` goes to. The system sends it to `url` itself; the
    /// conformance fake sends each host name to its own local server. Every check of hosts
    /// and sites uses `url`, never this one.
    fn route(&self, url: &Url) -> Url {
        url.clone()
    }

    /// True when [`route`](Self::route) sends requests over plain HTTP: only the conformance
    /// fake, whose local servers have no TLS. Every other `Net` keeps the transport's HTTPS-only
    /// check, so the password never goes out in plain text.
    fn plain_http(&self) -> bool {
        false
    }
}

/// The system resolver. The answers are not DNSSEC-checked, so discovery trusts an SRV
/// target only inside the address's own domain (RFC 6764 section 8).
pub struct SystemNet {
    resolver: Option<TokioResolver>,
}

impl SystemNet {
    /// Without a readable system DNS configuration every lookup answers nothing, and
    /// discovery goes on with `.well-known` and the known providers.
    pub fn new() -> Self {
        let resolver = TokioResolver::builder_tokio()
            .ok()
            .and_then(|b| b.build().ok());
        Self { resolver }
    }
}

impl Default for SystemNet {
    fn default() -> Self {
        Self::new()
    }
}

impl Net for SystemNet {
    fn srv<'a>(&'a self, name: &'a str) -> BoxFuture<'a, Vec<Srv>> {
        Box::pin(async move {
            let Some(resolver) = &self.resolver else {
                return Vec::new();
            };
            let Ok(Ok(answer)) = tokio::time::timeout(DNS_TIMEOUT, resolver.srv_lookup(name)).await
            else {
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
                        target: target(&srv.target),
                    }),
                    _ => None,
                })
                .collect()
        })
    }

    fn txt<'a>(&'a self, name: &'a str) -> BoxFuture<'a, Vec<String>> {
        Box::pin(async move {
            let Some(resolver) = &self.resolver else {
                return Vec::new();
            };
            let Ok(Ok(answer)) = tokio::time::timeout(DNS_TIMEOUT, resolver.txt_lookup(name)).await
            else {
                return Vec::new();
            };
            answer
                .answers()
                .iter()
                .filter_map(|r| match &r.data {
                    RData::TXT(txt) => Some(
                        txt.txt_data
                            .iter()
                            .map(|part| String::from_utf8_lossy(part))
                            .collect::<String>(),
                    ),
                    _ => None,
                })
                .collect()
        })
    }
}

/// An SRV target as the URL parser and the site check see it: the ASCII form, so an
/// international name is a plain host name.
fn target(name: &Name) -> String {
    name.to_ascii().trim_end_matches('.').to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_international_target_is_its_ascii_form() {
        let name = Name::from_utf8("Dav.Bücher.example.").unwrap();
        assert_eq!(target(&name), "dav.xn--bcher-kva.example");
        assert_eq!(target(&Name::root()), "");
    }
}
