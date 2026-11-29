//! A fake JMAP server (RFC 8620, RFC 8621) for `hyperbox-jmap`: one local wiremock server with
//! a small state machine.
//!
//! - `GET /jmap/session`: [`JmapState::session`], the session JSON, which a test can change
//!   (its URLs, limits, capabilities). Its URLs are on [`HOST`], as a real server writes them;
//!   the client sends them to this server.
//! - `POST /jmap/api/`: `Mailbox/query` (pages by `position` and `limit`, with
//!   [`JmapState::query_state`]; a `role` filter) and `Mailbox/get` over
//!   [`JmapState::mailboxes`]; `Email/get`, `Email/query` (newest first, `after` and `before`,
//!   `position` or `anchor` paging, `calculateTotal`) and `Email/changes` over
//!   [`JmapState::emails`] and its change log ([`FakeJmap::add_email`],
//!   [`FakeJmap::update_email`], [`FakeJmap::destroy_email`]). Every request body is kept in
//!   [`JmapState::requests`].
//! - `GET /jmap/download/{accountId}/{blobId}/{name}`: [`JmapState::blobs`].
//! - The session's limits hold: a request with more calls than `maxCallsInRequest` or more bytes
//!   than `maxSizeRequest` is a 400 `limit` problem; a `/get` with more ids than
//!   `maxObjectsInGet` is a `requestTooLarge` method error.
//! - Faults: queued HTTP answers ([`JmapState::faults`]: a 429 with `Retry-After`, a 503, a
//!   401), a method error by method name ([`JmapState::method_errors`]), a raw body for the
//!   session or the API ([`JmapState::raw_session`], [`JmapState::raw_api`]), and a new
//!   `queryState` after some queries ([`JmapState::query_state_after`]), changes that the
//!   server forgot ([`JmapState::forgot_before`]), a clamped query limit
//!   ([`JmapState::max_query`]), a download that redirects ([`JmapState::download_redirect`]).
//!
//! A request without `Authorization: Bearer` [`TOKEN`] gets a 401. Every address is
//! example.com and the token is a test value.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::{Value, json};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

/// The host the session's URLs are written on.
pub const HOST: &str = "jmap.example.com";
/// The session URL the client is made with.
pub const SESSION: &str = "https://jmap.example.com/jmap/session";
/// The access token the fake takes.
pub const TOKEN: &str = "fake-jmap-token";
/// The primary mail account.
pub const ACCOUNT: &str = "u1a2b3c4";

/// One queued HTTP answer, given in place of the next request's.
#[derive(Debug, Clone)]
pub struct Fault {
    pub status: u16,
    pub retry_after: Option<u64>,
    pub body: Value,
}

#[derive(Debug)]
pub struct JmapState {
    pub session: Value,
    /// Mailbox objects (`id`, `name`, `role`), in query order.
    pub mailboxes: Vec<Value>,
    pub query_state: String,
    /// After this many `Mailbox/query` calls, `query_state` changes (a folder was made).
    pub query_state_after: Option<usize>,
    pub faults: VecDeque<Fault>,
    /// A method error type for each call of the method.
    pub method_errors: HashMap<String, String>,
    pub raw_session: Option<Vec<u8>>,
    pub raw_api: Option<Vec<u8>>,
    /// The bodies of the API requests that reached the fake (not the refused ones).
    pub requests: Vec<Value>,
    pub session_reads: usize,
    queries: usize,
    /// Email objects, as `Email/get` gives them with every property.
    pub emails: Vec<Value>,
    /// The Email state: the number of changes so far (`"e{n}"`).
    pub email_state: u64,
    /// The Email change log: the state each change made, and the change.
    pub email_log: Vec<(u64, EmailChange)>,
    /// `Email/changes` from a state below this is `cannotCalculateChanges`.
    pub forgot_before: u64,
    /// The highest `limit` of an `Email/query`.
    pub max_query: Option<usize>,
    /// Raw messages by blob id.
    pub blobs: HashMap<String, Vec<u8>>,
    /// A download answers 302 to this URL.
    pub download_redirect: Option<String>,
}

/// One entry of the Email change log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmailKind {
    Created,
    Updated,
    Destroyed,
}

#[derive(Debug, Clone)]
pub struct EmailChange {
    pub kind: EmailKind,
    pub id: String,
}

/// An Email in `mailbox`, received `received` (a UTC date and time), with a small raw message
/// whose blob is `b-{id}`.
pub fn email(id: &str, mailbox: &str, received: &str) -> Value {
    json!({
        "id": id,
        "blobId": format!("b-{id}"),
        "threadId": format!("t-{id}"),
        "mailboxIds": { mailbox: true },
        "keywords": {},
        "size": 120,
        "receivedAt": received,
        "preview": format!("Text of {id}"),
        "headers": [
            { "name": "From", "value": " Sam <sam@example.com>" },
            { "name": "Subject", "value": format!(" Mail {id}") },
            { "name": "Message-ID", "value": format!(" <{id}@example.com>") },
        ],
    })
}

/// The raw message of [`email`].
pub fn raw(id: &str) -> Vec<u8> {
    format!(
        "From: Sam <sam@example.com>\r\nSubject: Mail {id}\r\nMessage-ID: <{id}@example.com>\r\n\
         MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"b\"\r\n\r\n\
         --b\r\nContent-Type: text/plain\r\n\r\nText of {id}\r\n\
         --b\r\nContent-Type: text/plain; name=\"a.txt\"\r\nContent-Disposition: attachment; filename=\"a.txt\"\r\n\r\n\
         file of {id}\r\n--b--\r\n"
    )
    .into_bytes()
}

/// The session the fake starts with: the limits Fastmail's session shows (2026-11).
pub fn session() -> Value {
    let base = format!("https://{HOST}/jmap");
    json!({
        "capabilities": {
            "urn:ietf:params:jmap:core": {
                "maxSizeUpload": 250_000_000,
                "maxConcurrentUpload": 10,
                "maxSizeRequest": 10_000_000,
                "maxConcurrentRequests": 10,
                "maxCallsInRequest": 50,
                "maxObjectsInGet": 4096,
                "maxObjectsInSet": 4096,
                "collationAlgorithms": ["i;ascii-numeric", "i;ascii-casemap", "i;octet"]
            },
            "urn:ietf:params:jmap:mail": {},
            "urn:ietf:params:jmap:submission": {}
        },
        "accounts": {
            ACCOUNT: {
                "name": "lina@example.com",
                "isPersonal": true,
                "isReadOnly": false,
                "accountCapabilities": {
                    "urn:ietf:params:jmap:mail": {
                        "maxMailboxesPerEmail": null,
                        "maxMailboxDepth": null,
                        "maxSizeMailboxName": 490,
                        "maxSizeAttachmentsPerEmail": 50_000_000,
                        "emailQuerySortOptions": ["receivedAt"],
                        "mayCreateTopLevelMailbox": true
                    },
                    "urn:ietf:params:jmap:submission": {
                        "maxDelayedSend": 0,
                        "submissionExtensions": {}
                    }
                }
            }
        },
        "primaryAccounts": {
            "urn:ietf:params:jmap:mail": ACCOUNT,
            "urn:ietf:params:jmap:submission": ACCOUNT
        },
        "username": "lina@example.com",
        "apiUrl": format!("{base}/api/"),
        "downloadUrl": format!("{base}/download/{{accountId}}/{{blobId}}/{{name}}?accept={{type}}"),
        "uploadUrl": format!("{base}/upload/{{accountId}}/"),
        "eventSourceUrl": format!("{base}/eventsource/?types={{types}}&closeafter={{closeafter}}&ping={{ping}}"),
        "state": "s1"
    })
}

/// A mailbox object.
pub fn mailbox(id: &str, name: &str, role: Option<&str>) -> Value {
    json!({ "id": id, "name": name, "role": role })
}

pub struct FakeJmap {
    server: MockServer,
    state: Arc<Mutex<JmapState>>,
}

impl FakeJmap {
    /// An account with an Inbox, Sent, Drafts, Trash, Junk, Archive and one folder of its own.
    pub async fn start() -> Self {
        let state = JmapState {
            session: session(),
            mailboxes: vec![
                mailbox("mb-inbox", "Inbox", Some("inbox")),
                mailbox("mb-sent", "Sent", Some("sent")),
                mailbox("mb-drafts", "Drafts", Some("drafts")),
                mailbox("mb-trash", "Trash", Some("trash")),
                mailbox("mb-junk", "Spam", Some("junk")),
                mailbox("mb-archive", "Archive", Some("archive")),
                mailbox("mb-travel", "Travel", None),
            ],
            query_state: "q1".into(),
            query_state_after: None,
            faults: VecDeque::new(),
            method_errors: HashMap::new(),
            raw_session: None,
            raw_api: None,
            requests: Vec::new(),
            session_reads: 0,
            queries: 0,
            emails: Vec::new(),
            email_state: 0,
            email_log: Vec::new(),
            forgot_before: 0,
            max_query: None,
            blobs: HashMap::new(),
            download_redirect: None,
        };
        let server = MockServer::start().await;
        let state = Arc::new(Mutex::new(state));
        Mock::given(wiremock::matchers::any())
            .respond_with(Responder(Arc::clone(&state)))
            .mount(&server)
            .await;
        Self { server, state }
    }

    /// Where the client sends its requests.
    pub fn uri(&self) -> String {
        self.server.uri()
    }

    pub fn state(&self) -> MutexGuard<'_, JmapState> {
        self.state.lock().unwrap()
    }

    /// Sets one limit of the core capability.
    pub fn set_limit(&self, name: &str, value: Value) {
        self.state().session["capabilities"]["urn:ietf:params:jmap:core"][name] = value;
    }

    /// A new Email (see [`email`]) and its raw message: one change.
    pub fn add_email(&self, email: Value) {
        let mut state = self.state();
        let id = email["id"].as_str().unwrap().to_owned();
        state.blobs.insert(format!("b-{id}"), raw(&id));
        state.emails.push(email);
        state.log(EmailKind::Created, &id);
    }

    /// Changes the Email `id` (its keywords or mailboxes): one change.
    pub fn update_email(&self, id: &str, change: impl FnOnce(&mut Value)) {
        let mut state = self.state();
        let email = state.emails.iter_mut().find(|e| e["id"] == id).unwrap();
        change(email);
        state.log(EmailKind::Updated, id);
    }

    /// Removes the Email `id` from the account: one change.
    pub fn destroy_email(&self, id: &str) {
        let mut state = self.state();
        state.emails.retain(|e| e["id"] != id);
        state.log(EmailKind::Destroyed, id);
    }

    /// The method calls of each API request that reached the fake.
    pub fn calls(&self) -> Vec<Vec<Value>> {
        self.state()
            .requests
            .iter()
            .map(|r| r["methodCalls"].as_array().cloned().unwrap_or_default())
            .collect()
    }
}

impl JmapState {
    fn log(&mut self, kind: EmailKind, id: &str) {
        self.email_state += 1;
        let at = self.email_state;
        self.email_log.push((
            at,
            EmailChange {
                kind,
                id: id.into(),
            },
        ));
    }
}

struct Responder(Arc<Mutex<JmapState>>);

impl Respond for Responder {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let mut state = self.0.lock().unwrap();
        let bearer = request
            .headers
            .get("authorization")
            .and_then(|v| v.to_str().ok());
        if bearer != Some(&format!("Bearer {TOKEN}")) {
            return ResponseTemplate::new(401);
        }
        if let Some(fault) = state.faults.pop_front() {
            let mut answer = ResponseTemplate::new(fault.status).set_body_json(fault.body);
            if let Some(seconds) = fault.retry_after {
                answer = answer.insert_header("Retry-After", seconds.to_string().as_str());
            }
            return answer;
        }
        match (request.method.as_str(), request.url.path()) {
            ("GET", "/jmap/session") => {
                state.session_reads += 1;
                match &state.raw_session {
                    Some(raw) => {
                        ResponseTemplate::new(200).set_body_raw(raw.clone(), "application/json")
                    }
                    None => ResponseTemplate::new(200).set_body_json(state.session.clone()),
                }
            }
            ("POST", "/jmap/api/") => api(&mut state, &request.body),
            ("GET", path) if path.starts_with("/jmap/download/") => download(&state, path),
            _ => ResponseTemplate::new(404),
        }
    }
}

fn download(state: &JmapState, path: &str) -> ResponseTemplate {
    if let Some(to) = &state.download_redirect {
        return ResponseTemplate::new(302).insert_header("Location", to.as_str());
    }
    let parts: Vec<&str> = path
        .trim_start_matches("/jmap/download/")
        .split('/')
        .collect();
    match (
        parts.as_slice(),
        state.blobs.get(*parts.get(1).unwrap_or(&"")),
    ) {
        ([ACCOUNT, _, _], Some(raw)) => {
            ResponseTemplate::new(200).set_body_raw(raw.clone(), "message/rfc822")
        }
        _ => ResponseTemplate::new(404),
    }
}

fn problem(limit: &str) -> ResponseTemplate {
    ResponseTemplate::new(400).set_body_json(json!({
        "type": "urn:ietf:params:jmap:error:limit",
        "limit": limit,
        "status": 400,
    }))
}

fn api(state: &mut JmapState, body: &[u8]) -> ResponseTemplate {
    let core = state.session["capabilities"]["urn:ietf:params:jmap:core"].clone();
    let limit = |name: &str| core[name].as_u64().unwrap_or(u64::MAX) as usize;
    if body.len() > limit("maxSizeRequest") {
        return problem("maxSizeRequest");
    }
    let Ok(request) = serde_json::from_slice::<Value>(body) else {
        return ResponseTemplate::new(400).set_body_json(json!({
            "type": "urn:ietf:params:jmap:error:notJSON", "status": 400
        }));
    };
    let calls = request["methodCalls"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    if calls.len() > limit("maxCallsInRequest") {
        return problem("maxCallsInRequest");
    }
    state.requests.push(request);
    if let Some(raw) = &state.raw_api {
        return ResponseTemplate::new(200).set_body_raw(raw.clone(), "application/json");
    }
    let mut responses = Vec::new();
    for call in calls {
        let (name, args, id) = (
            call[0].as_str().unwrap_or_default().to_owned(),
            &call[1],
            call[2].clone(),
        );
        let answer = match state.method_errors.get(&name) {
            Some(kind) => Err(kind.clone()),
            None => method(state, &name, args, limit("maxObjectsInGet")),
        };
        responses.push(match answer {
            Ok(args) => json!([name, args, id]),
            Err(kind) => json!(["error", { "type": kind }, id]),
        });
    }
    let session_state = state.session["state"].clone();
    ResponseTemplate::new(200).set_body_json(json!({
        "methodResponses": responses,
        "sessionState": session_state,
    }))
}

fn method(
    state: &mut JmapState,
    name: &str,
    args: &Value,
    max_objects: usize,
) -> Result<Value, String> {
    if args["accountId"] != ACCOUNT {
        return Err("accountNotFound".into());
    }
    match name {
        "Mailbox/query" => {
            state.queries += 1;
            if state.query_state_after == Some(state.queries - 1) {
                state.query_state = format!("{}x", state.query_state);
            }
            let position = args["position"].as_u64().unwrap_or(0) as usize;
            let limit = args["limit"].as_u64().map_or(usize::MAX, |l| l as usize);
            let role = args["filter"]["role"].as_str();
            let ids: Vec<Value> = state
                .mailboxes
                .iter()
                .filter(|m| role.is_none_or(|r| m["role"] == r))
                .skip(position)
                .take(limit)
                .map(|m| m["id"].clone())
                .collect();
            Ok(json!({
                "accountId": ACCOUNT,
                "queryState": state.query_state,
                "canCalculateChanges": false,
                "position": position,
                "ids": ids,
            }))
        }
        "Mailbox/get" => {
            let ids = args["ids"].as_array().cloned().unwrap_or_default();
            if ids.len() > max_objects {
                return Err("requestTooLarge".into());
            }
            let (list, not_found): (Vec<_>, Vec<_>) = ids
                .iter()
                .partition(|id| state.mailboxes.iter().any(|m| &m["id"] == *id));
            let list: Vec<Value> = list
                .iter()
                .filter_map(|id| state.mailboxes.iter().find(|m| &m["id"] == *id).cloned())
                .collect();
            Ok(json!({
                "accountId": ACCOUNT,
                "state": "m1",
                "list": list,
                "notFound": not_found,
            }))
        }
        "Email/get" => {
            let ids = args["ids"].as_array().cloned().unwrap_or_default();
            if ids.len() > max_objects {
                return Err("requestTooLarge".into());
            }
            let properties: Option<Vec<String>> = args["properties"].as_array().map(|p| {
                p.iter()
                    .filter_map(|p| p.as_str().map(str::to_owned))
                    .collect()
            });
            let mut list = Vec::new();
            let mut not_found = Vec::new();
            for id in ids {
                match state.emails.iter().find(|e| e["id"] == id) {
                    Some(email) => list.push(match &properties {
                        Some(props) => {
                            let mut out = json!({ "id": id });
                            for p in props {
                                if let Some(v) = email.get(p) {
                                    out[p] = v.clone();
                                }
                            }
                            out
                        }
                        None => email.clone(),
                    }),
                    None => not_found.push(id),
                }
            }
            Ok(json!({
                "accountId": ACCOUNT,
                "state": format!("e{}", state.email_state),
                "list": list,
                "notFound": not_found,
            }))
        }
        "Email/query" => {
            let time = |v: &Value| v.as_str().and_then(|t| t.parse::<jiff::Timestamp>().ok());
            let (after, before) = (
                time(&args["filter"]["after"]),
                time(&args["filter"]["before"]),
            );
            let mut found: Vec<&Value> = state
                .emails
                .iter()
                .filter(|e| {
                    let at = time(&e["receivedAt"]).unwrap_or(jiff::Timestamp::UNIX_EPOCH);
                    after.is_none_or(|a| at >= a) && before.is_none_or(|b| at < b)
                })
                .collect();
            // Newest first; the later added first among equal times.
            found.reverse();
            found.sort_by_key(|e| std::cmp::Reverse(time(&e["receivedAt"])));
            let ids: Vec<Value> = found.iter().map(|e| e["id"].clone()).collect();
            let position = match args["anchor"].as_str() {
                Some(anchor) => {
                    let Some(at) = ids.iter().position(|id| id == anchor) else {
                        return Err("anchorNotFound".into());
                    };
                    (at as i64 + args["anchorOffset"].as_i64().unwrap_or(0)).max(0) as usize
                }
                None => args["position"].as_u64().unwrap_or(0) as usize,
            };
            let mut limit = args["limit"].as_u64().map_or(usize::MAX, |l| l as usize);
            if let Some(max) = state.max_query {
                limit = limit.min(max);
            }
            let page: Vec<Value> = ids.iter().skip(position).take(limit).cloned().collect();
            let mut answer = json!({
                "accountId": ACCOUNT,
                "queryState": format!("eq{}", state.email_state),
                "canCalculateChanges": false,
                "position": position,
                "ids": page,
            });
            if state.max_query.is_some() {
                answer["limit"] = json!(limit);
            }
            if args["calculateTotal"] == true {
                answer["total"] = json!(ids.len());
            }
            Ok(answer)
        }
        "Email/changes" => {
            let since = args["sinceState"]
                .as_str()
                .and_then(|s| s.strip_prefix('e'))
                .and_then(|n| n.parse::<u64>().ok());
            let Some(since) =
                since.filter(|s| *s >= state.forgot_before && *s <= state.email_state)
            else {
                return Err("cannotCalculateChanges".into());
            };
            let max = args["maxChanges"]
                .as_u64()
                .map_or(usize::MAX, |m| m as usize);
            let waiting: Vec<&(u64, EmailChange)> = state
                .email_log
                .iter()
                .filter(|(at, _)| *at > since)
                .collect();
            let taken = &waiting[..waiting.len().min(max)];
            let (mut created, mut updated, mut destroyed) = (Vec::new(), Vec::new(), Vec::new());
            for (_, change) in taken {
                let id = change.id.clone();
                match change.kind {
                    EmailKind::Created => created.push(id),
                    EmailKind::Updated if !created.contains(&id) && !updated.contains(&id) => {
                        updated.push(id)
                    }
                    EmailKind::Updated => {}
                    EmailKind::Destroyed => {
                        created.retain(|c| *c != id);
                        updated.retain(|u| *u != id);
                        destroyed.push(id);
                    }
                }
            }
            let new_state = taken.last().map_or(since, |(at, _)| *at);
            Ok(json!({
                "accountId": ACCOUNT,
                "oldState": format!("e{since}"),
                "newState": format!("e{new_state}"),
                "hasMoreChanges": taken.len() < waiting.len(),
                "created": created,
                "updated": updated,
                "destroyed": destroyed,
            }))
        }
        _ => Err("unknownMethod".into()),
    }
}
