//! The Proton HTTP transport: the account's `Http`, its token refresh, the Proton envelope
//! and the contract's error map.
//!
//! Proton uses the `x-pm-appversion` header and `Authorization: Bearer` + `x-pm-uid`. An
//! answer with a non-success `Code` in its JSON body is an error even with HTTP 200. After a
//! 401 one request refreshes the session while the others wait at the account's gate; a second
//! 401 is `Auth`.

use std::sync::{Arc, Mutex, PoisonError};

use hyperbox_auth::{SecretKind, Secrets};
use hyperbox_core::contract::model::AccountId;
use hyperbox_core::contract::{BoxFuture, Error, Result};
use hyperbox_net::{Budget, ErrorStatusHook, Gate, Http, Lane, Limiter};
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use reqwest::{Method, StatusCode, Url};
use serde_json::Value;

use crate::auth::ProtonSecret;
use crate::error;
use crate::hv::{HumanVerification, HvSolution, HvSolver, headers as hv_headers};

/// Requests per second for one account. Proton publishes no rate; this stays low.
const BUDGET: Budget = Budget {
    rate: 4.0,
    min_rate: 0.5,
    burst: 8.0,
};
/// The default API root.
pub const DEFAULT_BASE_URL: &str = "https://mail.proton.me/api";
/// The largest JSON answer this crate reads.
const ANSWER_LIMIT: usize = 32 << 20;

#[derive(Clone)]
pub(crate) struct Persist {
    pub secrets: Arc<dyn Secrets>,
    pub account: AccountId,
}

#[derive(Clone)]
pub(crate) enum Body {
    None,
    Json(Value),
    Raw {
        bytes: Vec<u8>,
        content_type: String,
    },
}

/// What a request is for. A send that may have reached the server is `SendUnconfirmed`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Purpose {
    Read,
    Send,
}

pub(crate) struct Api {
    http: Http,
    base_url: String,
    route: Option<Url>,
    gate: Gate,
    secret: Mutex<ProtonSecret>,
    persist: Option<Persist>,
    hv_solver: Option<HvSolver>,
    hv_solution: Mutex<Option<HvSolution>>,
}

impl Api {
    pub(crate) fn new(
        secret: ProtonSecret,
        persist: Option<Persist>,
        route: Option<Url>,
    ) -> Result<Self> {
        let http = Http::builder()
            .https_only(route.is_none())
            .build(Arc::new(Limiter::new(BUDGET)), ErrorStatusHook(error::busy))
            .map_err(error::from_transport)?;
        Ok(Self {
            http,
            base_url: secret.base_url.trim_end_matches('/').to_owned(),
            route,
            gate: Gate::default(),
            secret: Mutex::new(secret),
            persist,
            hv_solver: None,
            hv_solution: Mutex::new(None),
        })
    }

    pub(crate) fn set_hv_solver(&mut self, solver: HvSolver) {
        self.hv_solver = Some(solver);
    }

    /// Ask the app to solve a challenge and keep the solution for the retried request.
    /// Returns false when no solver is attached.
    async fn solve_hv(&self, challenge: HumanVerification) -> Result<bool> {
        let Some(solver) = self.hv_solver.clone() else {
            return Ok(false);
        };
        let solution = solver(challenge).await?;
        if hv_headers(&solution).is_none() {
            return Err(Error::Auth(
                "Proton's human verification returned an invalid token.".into(),
            ));
        }
        *self
            .hv_solution
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(solution);
        Ok(true)
    }

    fn attach_hv(&self, mut req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        let solution = self
            .hv_solution
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some((token, kind)) = solution.as_ref().and_then(hv_headers) {
            req = req
                .header("x-pm-human-verification-token", token)
                .header("x-pm-human-verification-token-type", kind);
        }
        req
    }

    pub(crate) fn secret(&self) -> ProtonSecret {
        self.secret
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(crate) async fn set_tokens(&self, uid: String, access: String, refresh: String) {
        let mut s = self.secret.lock().unwrap_or_else(PoisonError::into_inner);
        s.uid = uid;
        s.access = access;
        s.refresh = refresh;
    }

    pub(crate) fn persist_secret(&self, secret: &ProtonSecret) -> BoxFuture<'_, Result<()>> {
        let persist = self.persist.clone();
        let text = serde_json::to_string(secret).ok();
        Box::pin(async move {
            let (Some(p), Some(text)) = (persist, text) else {
                return Ok(());
            };
            p.secrets
                .store(p.account, SecretKind::ProtonSession, &text)
                .await
        })
    }

    fn url(&self, path: &str) -> Result<Url> {
        let full = format!("{}{}", self.base_url, path);
        let url = Url::parse(&full).map_err(|_| Error::Invalid("bad Proton address".into()))?;
        let Some(route) = &self.route else {
            if url.scheme() != "https" {
                return Err(Error::Invalid("Proton uses HTTPS only".into()));
            }
            return Ok(url);
        };
        let mut routed = route.clone();
        routed.set_path(path);
        Ok(routed)
    }

    /// A login-step call: sessions/auth do not refresh, and the session tokens are attached
    /// once the unauth session exists (2FA needs them).
    pub(crate) async fn public_json(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, String)],
        body: Option<Value>,
        unauth_session: bool,
    ) -> Result<Value> {
        let mut hv_tried = false;
        loop {
            let url = self.url(path)?;
            let secret = self.secret();
            self.http.limiter().take(1, Lane::Now).await;
            let mut req = self
                .http
                .request(method.clone(), url)
                .header("x-pm-appversion", "Other")
                .header(ACCEPT, "application/json");
            if !secret.uid.is_empty() {
                req = req.header("x-pm-uid", secret.uid.clone());
            }
            if !secret.access.is_empty() {
                req = req.header(AUTHORIZATION, format!("Bearer {}", secret.access));
            }
            if unauth_session {
                req = req.header("x-enforce-unauthsession", "true");
            }
            if !query.is_empty() {
                req = req.query(query);
            }
            if let Some(v) = body.clone() {
                req = req
                    .header(CONTENT_TYPE, "application/json")
                    .body(v.to_string());
            }
            let req = self.attach_hv(req);
            let answer = self
                .http
                .send_limited(req, None, ANSWER_LIMIT)
                .await
                .map_err(error::from_transport)?;
            if !hv_tried
                && let Some(challenge) = HumanVerification::from_body(&answer.body)
                && self.solve_hv(challenge).await?
            {
                hv_tried = true;
                continue;
            }
            return self.envelope(answer, Purpose::Read).await;
        }
    }

    pub(crate) async fn public_post(&self, path: &str, body: Value) -> Result<Value> {
        self.public_json(Method::POST, path, &[], Some(body), false)
            .await
    }

    pub(crate) async fn get_json(
        &self,
        path: &str,
        query: &[(&str, String)],
        lane: Lane,
    ) -> Result<Value> {
        self.send(Method::GET, path, query, Body::None, lane, Purpose::Read)
            .await
    }

    pub(crate) async fn post_json(&self, path: &str, body: Value, lane: Lane) -> Result<Value> {
        self.send(
            Method::POST,
            path,
            &[],
            Body::Json(body),
            lane,
            Purpose::Read,
        )
        .await
    }

    pub(crate) async fn put_json(&self, path: &str, body: Value, lane: Lane) -> Result<Value> {
        self.send(
            Method::PUT,
            path,
            &[],
            Body::Json(body),
            lane,
            Purpose::Read,
        )
        .await
    }

    /// A send: an answer cut after the request may have been accepted is `SendUnconfirmed`.
    pub(crate) async fn post_send(&self, path: &str, body: Value) -> Result<Value> {
        self.send(
            Method::POST,
            path,
            &[],
            Body::Json(body),
            Lane::Now,
            Purpose::Send,
        )
        .await
    }

    pub(crate) async fn post_body(&self, path: &str, body: Body, lane: Lane) -> Result<Value> {
        self.send(Method::POST, path, &[], body, lane, Purpose::Read)
            .await
    }

    pub(crate) async fn send_raw(
        &self,
        method: Method,
        path: &str,
        body: Body,
        lane: Lane,
    ) -> Result<Vec<u8>> {
        self.send_bytes(method, path, &[], body, lane, Purpose::Read)
            .await
    }

    async fn send(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, String)],
        body: Body,
        lane: Lane,
        purpose: Purpose,
    ) -> Result<Value> {
        let bytes = self
            .send_bytes(method, path, query, body, lane, purpose)
            .await?;
        let value: Value = match serde_json::from_slice(&bytes) {
            Ok(value) => value,
            Err(_) if purpose == Purpose::Send => return Err(Error::SendUnconfirmed),
            Err(_) => return Err(error::unreadable()),
        };
        self.envelope_value(value, purpose)
    }

    async fn send_bytes(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, String)],
        body: Body,
        lane: Lane,
        purpose: Purpose,
    ) -> Result<Vec<u8>> {
        let mut pass = Some(self.gate.pass().await);
        let mut token = self.token();
        let mut refreshed = false;
        let mut hv_tried = false;
        loop {
            let answer = self
                .attempt(
                    method.clone(),
                    path,
                    query,
                    body.clone(),
                    lane,
                    &token,
                    purpose,
                )
                .await?;
            if !hv_tried
                && let Some(challenge) = HumanVerification::from_body(&answer.body)
                && self.solve_hv(challenge).await?
            {
                hv_tried = true;
                continue;
            }
            if answer.refresh && !refreshed {
                refreshed = true;
                let pass = pass.take().expect("the gate pass is used once");
                self.refresh(pass).await?;
                token = self.token();
                continue;
            }
            return self.finish_bytes(
                answer.status,
                answer.headers,
                answer.body,
                answer.busy,
                answer.cut,
                purpose,
            );
        }
    }

    /// Returns the raw answer; a 401 sets `refresh` for the retry loop.
    #[allow(clippy::too_many_arguments)]
    async fn attempt(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, String)],
        body: Body,
        lane: Lane,
        token: &str,
        purpose: Purpose,
    ) -> Result<hyperbox_net::Answer> {
        let url = self.url(path)?;
        let secret = self.secret();
        self.http.limiter().take(1, lane).await;
        let (bytes, content_type) = match &body {
            Body::None => (Vec::new(), "application/json"),
            Body::Json(v) => (v.to_string().into_bytes(), "application/json"),
            Body::Raw {
                bytes,
                content_type,
            } => (bytes.clone(), content_type.as_str()),
        };
        let mut req = self
            .http
            .request(method, url)
            .header("x-pm-appversion", "Other")
            .header(ACCEPT, "application/json")
            .header(AUTHORIZATION, format!("Bearer {token}"))
            .header("x-pm-uid", secret.uid.clone())
            .header(CONTENT_TYPE, content_type);
        if !query.is_empty() {
            req = req.query(query);
        }
        if !matches!(body, Body::None) {
            req = req.body(bytes);
        }
        let req = self.attach_hv(req);
        match self.http.send_limited(req, None, ANSWER_LIMIT).await {
            Ok(answer) => Ok(answer),
            Err(err) if purpose == Purpose::Send => Err(error::from_send_transport(err)),
            Err(err) => Err(error::from_transport(err)),
        }
    }

    fn token(&self) -> String {
        self.secret
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .access
            .clone()
    }

    async fn refresh(&self, pass: hyperbox_net::Pass) -> Result<()> {
        let Some(hold) = self.gate.hold(pass).await else {
            return Ok(());
        };
        let (uid, refresh) = {
            let s = self.secret.lock().unwrap_or_else(PoisonError::into_inner);
            (s.uid.clone(), s.refresh.clone())
        };
        let url = self.url("/auth/v4/refresh")?;
        self.http.limiter().take(1, Lane::Now).await;
        let req = self
            .http
            .request(Method::POST, url)
            .header("x-pm-appversion", "Other")
            .header(CONTENT_TYPE, "application/json")
            .header(ACCEPT, "application/json")
            .body(
                serde_json::json!({
                    "UID": uid,
                    "RefreshToken": refresh,
                    "ResponseType": "token",
                    "GrantType": "refresh_token",
                    "RedirectURI": "https://protonmail.ch",
                    "State": "0",
                })
                .to_string(),
            );
        let answer = self
            .http
            .send_limited(req, None, ANSWER_LIMIT)
            .await
            .map_err(error::from_transport)?;
        let value = if answer.is_success() {
            serde_json::from_slice::<Value>(&answer.body).map_err(|_| error::unreadable())?
        } else {
            return Err(error::from_status(
                answer.status,
                code_of(&answer.body),
                answer.busy,
            ));
        };
        if let Some(code) = envelope_error(&value) {
            return Err(error::from_code(code));
        }
        let access = value
            .get("AccessToken")
            .and_then(Value::as_str)
            .ok_or_else(error::unreadable)?;
        let refresh = value
            .get("RefreshToken")
            .and_then(Value::as_str)
            .ok_or_else(error::unreadable)?;
        let updated = {
            let mut s = self.secret.lock().unwrap_or_else(PoisonError::into_inner);
            s.access = access.to_owned();
            s.refresh = refresh.to_owned();
            s.clone()
        };
        self.persist_secret(&updated).await?;
        drop(hold);
        Ok(())
    }

    async fn envelope(&self, answer: hyperbox_net::Answer, purpose: Purpose) -> Result<Value> {
        let bytes = self.finish_bytes(
            answer.status,
            answer.headers,
            answer.body,
            answer.busy,
            answer.cut,
            purpose,
        )?;
        let value: Value = serde_json::from_slice(&bytes).map_err(|_| error::unreadable())?;
        self.envelope_value(value, purpose)
    }

    fn finish_bytes(
        &self,
        status: StatusCode,
        _headers: reqwest::header::HeaderMap,
        body: Vec<u8>,
        busy: Option<u64>,
        cut: bool,
        purpose: Purpose,
    ) -> Result<Vec<u8>> {
        if cut && purpose == Purpose::Send {
            return Err(Error::SendUnconfirmed);
        }
        if status.is_success() {
            return Ok(body);
        }
        if status.is_server_error() && purpose == Purpose::Send {
            return Err(Error::SendUnconfirmed);
        }
        Err(error::from_status(status, code_of(&body), busy))
    }

    fn envelope_value(&self, value: Value, purpose: Purpose) -> Result<Value> {
        if let Some(code) = envelope_error(&value) {
            if (5000..6000).contains(&code) && purpose == Purpose::Send {
                return Err(Error::SendUnconfirmed);
            }
            return Err(error::from_code(code));
        }
        Ok(value)
    }
}

fn envelope_error(value: &Value) -> Option<i64> {
    let code = value.get("Code").and_then(Value::as_i64)?;
    (!matches!(code, 0 | 1000 | 1001)).then_some(code)
}

fn code_of(body: &[u8]) -> Option<i64> {
    serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|v| v.get("Code").and_then(Value::as_i64))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyperbox_net::Transport;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn solver(seen: Arc<Mutex<Vec<HumanVerification>>>) -> HvSolver {
        Arc::new(move |challenge| {
            let seen = Arc::clone(&seen);
            Box::pin(async move {
                seen.lock().unwrap().push(challenge);
                Ok(HvSolution {
                    token: "captcha-answer".into(),
                    kind: "captcha".into(),
                })
            })
        })
    }

    fn api(server: &MockServer, solver: Option<HvSolver>) -> Api {
        let mut api = Api::new(
            ProtonSecret::new(
                DEFAULT_BASE_URL,
                "uid".into(),
                "access".into(),
                "refresh".into(),
                String::new(),
            ),
            None,
            Some(Url::parse(&server.uri()).unwrap()),
        )
        .unwrap();
        if let Some(solver) = solver {
            api.set_hv_solver(solver);
        }
        api
    }

    #[tokio::test]
    async fn public_login_call_solves_human_verification_and_retries() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/core/v4/auth/info"))
            .and(header("x-pm-human-verification-token", "captcha-answer"))
            .and(header("x-pm-human-verification-token-type", "captcha"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({ "Code": 1000, "Salt": "ok" })),
            )
            .with_priority(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/core/v4/auth/info"))
            .respond_with(ResponseTemplate::new(422).set_body_json(serde_json::json!({
                "Code": 9001,
                "Error": "Human verification required",
                "Details": {
                    "HumanVerificationToken": "challenge-1",
                    "HumanVerificationMethods": ["captcha", "email"],
                    "WebUrl": "https://verify.proton.me/?methods=captcha,email&token=challenge-1"
                }
            })))
            .with_priority(2)
            .mount(&server)
            .await;

        let seen = Arc::new(Mutex::new(Vec::new()));
        let api = api(&server, Some(solver(Arc::clone(&seen))));
        let answer = api
            .public_json(
                Method::POST,
                "/core/v4/auth/info",
                &[],
                Some(serde_json::json!({ "Username": "ada@example.com" })),
                false,
            )
            .await
            .unwrap();
        assert_eq!(answer["Salt"], "ok");
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].token, "challenge-1");
        assert_eq!(seen[0].methods, ["captcha", "email"]);
        assert_eq!(
            seen[0].web_url.as_deref(),
            Some("https://verify.proton.me/?methods=captcha,email&token=challenge-1")
        );
    }

    #[tokio::test]
    async fn authenticated_call_solves_verification_inside_a_200_envelope() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/core/v4/users"))
            .and(header("x-pm-human-verification-token", "captcha-answer"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({ "Code": 1000, "User": { "ID": "u1" } })),
            )
            .with_priority(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/core/v4/users"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "Code": 9001,
                "Error": "Human verification required",
                "Details": {
                    "HumanVerificationToken": "challenge-2",
                    "HumanVerificationMethods": ["captcha"]
                }
            })))
            .with_priority(2)
            .mount(&server)
            .await;

        let seen = Arc::new(Mutex::new(Vec::new()));
        let api = api(&server, Some(solver(Arc::clone(&seen))));
        let answer = api
            .get_json("/core/v4/users", &[], Lane::Now)
            .await
            .unwrap();
        assert_eq!(answer["User"]["ID"], "u1");
        assert_eq!(seen.lock().unwrap()[0].token, "challenge-2");
    }

    #[tokio::test]
    async fn without_a_solver_human_verification_is_an_auth_error() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/core/v4/users"))
            .respond_with(ResponseTemplate::new(422).set_body_json(serde_json::json!({
                "Code": 9001,
                "Details": { "HumanVerificationToken": "challenge-1", "HumanVerificationMethods": ["captcha"] }
            })))
            .mount(&server)
            .await;
        let api = api(&server, None);
        let error = api
            .get_json("/core/v4/users", &[], Lane::Now)
            .await
            .unwrap_err();
        assert!(matches!(error, Error::Auth(_)), "{error:?}");
    }

    #[test]
    fn send_transport_errors_keep_retryable_failures_apart_from_unconfirmed() {
        assert!(matches!(
            error::from_send_transport(Transport::Offline("no route".into())),
            Error::Offline(_)
        ));
        assert!(matches!(
            error::from_send_transport(Transport::Invalid("bad request".into())),
            Error::Invalid(_)
        ));
        assert!(matches!(
            error::from_send_transport(Transport::Cut {
                status: Some(StatusCode::BAD_REQUEST),
                message: "cut".into(),
            }),
            Error::Rejected(_)
        ));
        assert!(matches!(
            error::from_send_transport(Transport::Cut {
                status: Some(StatusCode::TOO_MANY_REQUESTS),
                message: "cut".into(),
            }),
            Error::Server { .. }
        ));
        assert_eq!(
            error::from_send_transport(Transport::Cut {
                status: Some(StatusCode::OK),
                message: "cut".into(),
            }),
            Error::SendUnconfirmed
        );
        assert_eq!(
            error::from_send_transport(Transport::Cut {
                status: None,
                message: "cut".into(),
            }),
            Error::SendUnconfirmed
        );
    }

    #[tokio::test]
    async fn a_send_refusal_is_rejected_and_a_server_failure_is_unconfirmed() {
        let refused = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/mail/v4/messages/m1"))
            .respond_with(ResponseTemplate::new(400).set_body_json(serde_json::json!({
                "Code": 8000, "Error": "bad"
            })))
            .mount(&refused)
            .await;
        let err = api(&refused, None)
            .post_send("/mail/v4/messages/m1", serde_json::json!({}))
            .await
            .unwrap_err();
        assert!(matches!(err, Error::Rejected(_)), "{err:?}");

        let failed = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/mail/v4/messages/m1"))
            .respond_with(ResponseTemplate::new(500))
            .mount(&failed)
            .await;
        let err = api(&failed, None)
            .post_send("/mail/v4/messages/m1", serde_json::json!({}))
            .await
            .unwrap_err();
        assert_eq!(err, Error::SendUnconfirmed);
    }

    #[tokio::test]
    async fn an_unreadable_send_answer_is_unconfirmed() {
        for body in ["not json", ""] {
            let server = MockServer::start().await;
            Mock::given(method("POST"))
                .and(path("/mail/v4/messages/m1"))
                .respond_with(ResponseTemplate::new(200).set_body_string(body))
                .mount(&server)
                .await;
            let err = api(&server, None)
                .post_send("/mail/v4/messages/m1", serde_json::json!({}))
                .await
                .unwrap_err();
            assert_eq!(err, Error::SendUnconfirmed);
        }
    }

    #[tokio::test]
    async fn an_offline_send_stays_offline() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        drop(listener);
        let api = Api::new(
            ProtonSecret::new(
                DEFAULT_BASE_URL,
                "uid".into(),
                "access".into(),
                "refresh".into(),
                String::new(),
            ),
            None,
            Some(Url::parse(&origin).unwrap()),
        )
        .unwrap();
        let err = api
            .post_send("/mail/v4/messages/m1", serde_json::json!({}))
            .await
            .unwrap_err();
        assert!(matches!(err, Error::Offline(_)), "{err:?}");
    }
}
