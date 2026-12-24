//! Every host that is not Cloudflare's API: the mailbox's own address, and the web server with the
//! domain's MTA-STS policy. This transport never has the token.

use std::sync::Arc;

use hyperbox_core::contract::Error;
use hyperbox_net::{Answer, Budget, ErrorStatusHook, Http, Lane, Limiter};
use reqwest::{Method, Url};
use serde::Deserialize;

use crate::api::routed;
use crate::error;

/// A few reads in a set-up or an update, and the calls of a removal, each of some seconds.
const BUDGET: Budget = Budget {
    rate: 5.0,
    min_rate: 1.0,
    burst: 20.0,
};
/// The most that RFC 8461 §3.3 lets a policy have.
const MAX_ANSWER: usize = 64 << 10;

pub(crate) struct Web {
    http: Http,
    route: Option<Url>,
}

/// What a mailbox says at `/version`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub(crate) struct Said {
    pub version: u32,
    /// The version of the code that has the store open; 0 when none has. Version 1 does not say it.
    #[serde(default)]
    store: Option<u32>,
}

impl Said {
    /// The store is open, with the code of this version.
    pub fn is_open(self) -> bool {
        self.store.is_none_or(|store| store == self.version)
    }
}

/// The end of a look at `/version`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Look {
    Said(Said),
    /// The Worker is there and fails.
    Failed,
    /// Nobody knows how the mailbox is: it did not take the password, or this computer cannot reach it.
    Nothing,
}

/// What a mailbox says at `/size`.
#[derive(Deserialize)]
pub(crate) struct Size {
    pub messages: u64,
    pub bytes: u64,
    /// The events of its calendar. Version 2 does not say it, and has none.
    pub events: Option<u64>,
}

/// One call of a removal (`services/mailbox/src/removal.ts`).
#[derive(Debug, Clone, Copy, Deserialize)]
pub(crate) struct Deleted {
    pub deleted: u64,
    /// 0 only when the bucket has no message any more.
    pub left: u64,
}

impl Web {
    pub fn new(route: Option<Url>) -> Result<Self, Error> {
        // No answer is "busy" here. A Worker that still has the password before this one can say
        // 429 for ten minutes, and the new one answers in some seconds.
        let http = Http::builder()
            .https_only(route.is_none())
            .build(
                Arc::new(Limiter::new(BUDGET)),
                ErrorStatusHook(|_, _: &_, _: &[u8]| None),
            )
            .map_err(|e| error::from_transport(e).error)?;
        Ok(Self { http, route })
    }

    /// The version of the mailbox on `host`, when it answers and takes this address and password. A
    /// new address on `workers.dev` shows a page of Cloudflare first.
    pub async fn version(&self, host: &str, sign_in: (&str, &str)) -> Option<Said> {
        match self.look(host, sign_in).await {
            Look::Said(said) => Some(said),
            Look::Failed | Look::Nothing => None,
        }
    }

    pub async fn look(&self, host: &str, sign_in: (&str, &str)) -> Look {
        let answer = self.ask(Method::GET, host, "/version", Some(sign_in)).await;
        match answer {
            Some(a) if a.is_success() => {
                serde_json::from_slice(&a.body).map_or(Look::Nothing, Look::Said)
            }
            Some(a) if a.status.is_server_error() => Look::Failed,
            _ => Look::Nothing,
        }
    }

    /// What the mailbox has. Version 1 does not say it.
    pub async fn size(&self, host: &str, sign_in: (&str, &str)) -> Option<Size> {
        let body = self.get(host, "/size", Some(sign_in)).await?;
        serde_json::from_slice(&body).ok()
    }

    /// The Worker for a removal deletes messages for some seconds.
    pub async fn delete_mail(&self, host: &str, sign_in: (&str, &str)) -> Option<Deleted> {
        let answer = self.ask(Method::POST, host, "/removal", Some(sign_in));
        let answer = answer.await.filter(Answer::is_success)?;
        serde_json::from_slice(&answer.body).ok()
    }

    /// The MTA-STS policy of `domain`; `None` when there is none to read.
    pub async fn sts_policy(&self, domain: &str) -> Option<String> {
        let host = format!("mta-sts.{domain}");
        let body = self.get(&host, "/.well-known/mta-sts.txt", None).await?;
        String::from_utf8(body).ok()
    }

    async fn get(&self, host: &str, path: &str, sign_in: Option<(&str, &str)>) -> Option<Vec<u8>> {
        let answer = self.ask(Method::GET, host, path, sign_in).await;
        answer.filter(Answer::is_success).map(|a| a.body)
    }

    async fn ask(
        &self,
        method: Method,
        host: &str,
        path: &str,
        sign_in: Option<(&str, &str)>,
    ) -> Option<Answer> {
        let url = Url::parse(&format!("https://{host}{path}")).ok()?;
        let mut request = self.http.request(method, routed(self.route.as_ref(), url));
        if let Some((user, password)) = sign_in {
            request = request.basic_auth(user, Some(password));
        }
        self.http.limiter().take(1, Lane::Now).await;
        let answer = self.http.send_limited(request, None, MAX_ANSWER).await;
        answer.ok()
    }
}
