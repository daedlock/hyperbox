//! A Cloudflare account on a local server, with state: zones, DNS records, Workers with their tags,
//! buckets, routing rules, sending domains, and the mailbox that a deployed Worker is. It answers
//! for `api.cloudflare.com`, for the Worker's address and for the MTA-STS host; their paths differ.
//!
//! It behaves as Cloudflare was seen to behave, or as it documents: a sending domain adds
//! `p=reject` when there is no DMARC record, Email Routing adds no second SPF record and stops at
//! the MX records of another provider, a bucket's name is blocked for a time after its deletion, a
//! new address shows a page of HTML first, and a new sending domain refuses mail for a time. The
//! migration of the Worker's class works once. A list of needed records has another order each time.
//! An SRV record goes in as its parts and comes back as a text.
//!
//! A Worker keeps each version with its bindings, and one is in use. A new version can take a binding
//! from an earlier one, a new password is a version too, and an old version with another password
//! does not come back. While the latest version is not in use, Cloudflare takes no new password. The
//! code of a version answers with its own number. The Durable Object is always active, as with an app
//! that is connected: it runs its older code until a deployment that is for it at once. A bucket has only a count
//! of its messages, so a million of them costs nothing; it goes only when it is empty. Email Routing
//! that goes takes each MX record of the domain with it.
//!
//! [`Cut`] ends a request before or after it took effect. A request is named by what it asks for
//! ([`Call`]), not by its place among all: reads that run at the same time arrive in any order.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hyperbox_cloudflare::{Cloudflare, Permission, Token};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

pub const TOKEN: &str = "cfut_a-token-for-tests";
pub const DOMAIN: &str = "example.com";
pub const ADDRESS: &str = "me@example.com";
const ZONE: &str = "0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a";
const ACCOUNT: &str = "0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b";
/// The other domain of the account ([`State::elsewhere`]).
const ELSEWHERE: &str = "example.net";
const ZONE_ELSEWHERE: &str = "0e0e0e0e0e0e0e0e0e0e0e0e0e0e0e0e";
/// Each error of the fake says this: Cloudflare's own text can name the domain, so no error of
/// Hyperbox may have it.
pub const SECRET_TEXT: &str = "text-of-the-server";
const FOLDERS: [&str; 6] = ["inbox", "drafts", "sent", "archive", "junk", "trash"];

/// How a request ends that does not end well.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// The connection closes without an answer.
    Close,
    /// HTTP 500, which says nothing about the effect.
    Error,
}

/// One request of a set-up. Requests at the same time all ask for different things, and the others
/// come one after the other, so each set-up of the same account has the same calls.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Call {
    /// The method and the path.
    pub what: String,
    /// The calls for the same before this one.
    pub nth: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cut {
    pub at: Call,
    /// The request took effect.
    pub after: bool,
    pub how: How,
    /// Each later request ends in the same way, before its effect: the network is gone.
    pub lasting: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Entry {
    pub kind: String,
    pub name: String,
    pub content: String,
    pub priority: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FakeRule {
    pub name: String,
    pub enabled: bool,
    /// `None` for the catch-all.
    pub to: Option<String>,
    pub action: (String, Vec<String>),
}

/// What is wrong with new code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Broken {
    /// It answers nothing.
    Silent,
    /// It says its version, and cannot open its store.
    NoStore,
    /// It works, and the network of this computer blocks its address.
    Blocked,
}

#[derive(Debug, Clone, Default)]
pub struct FakeVersion {
    pub id: String,
    /// The number that the code gives at `/version`.
    pub code: u32,
    pub bindings: Vec<Value>,
    pub annotations: Value,
    /// The modules, the name of the main one, and the compatibility date.
    source: Value,
}

impl FakeVersion {
    fn make_version(&mut self, code: u32) {
        let text = STANDARD.encode(format!("export const VERSION = {code};"));
        self.code = code;
        self.source["modules"] = json!([{
            "name": self.source["main_module"],
            "content_type": "application/javascript+module",
            "content_base64": text,
        }, { "name": "version.ts", "content_base64": text }]);
    }

    fn text(&self, name: &str) -> Option<String> {
        let binding = self.bindings.iter().find(|b| b["name"] == name)?;
        Some(text(&binding["text"]))
    }

    /// As Cloudflare gives it: a secret without its value.
    fn wire(&self) -> Value {
        let mut bindings = self.bindings.clone();
        for binding in &mut bindings {
            if binding["type"] == "secret_text" {
                binding.as_object_mut().unwrap().remove("text");
            }
        }
        json!({ "id": self.id, "bindings": bindings, "annotations": self.annotations })
    }
}

#[derive(Debug, Clone, Default)]
pub struct FakeWorker {
    pub tags: Vec<String>,
    /// Uploads of code.
    pub versions: usize,
    /// Each version, also the ones that a new password made.
    pub history: Vec<FakeVersion>,
    /// The place in `history` of the version that is in use.
    pub used: usize,
    /// The place in `history` of the version that the Durable Object runs.
    pub object: usize,
    /// Another version shares the requests with it.
    pub shares: bool,
    /// Other Workers that need this one.
    pub used_by: Vec<String>,
    pub bucket: String,
    pub address: String,
    pub password: String,
    /// Each password that the mailbox had.
    pub passwords: usize,
    pub open: bool,
    pub emails: Vec<Email>,
    blobs: Vec<Vec<u8>>,
}

impl FakeWorker {
    /// A Worker without code.
    pub fn tagged(tags: &[&str]) -> Self {
        Self {
            tags: tags.iter().map(|t| t.to_string()).collect(),
            ..Self::default()
        }
    }

    /// A Worker of the person, with this binding.
    pub fn bound_to(binding: Value) -> Self {
        let mut worker = Self {
            versions: 1,
            ..Self::default()
        };
        worker.history.push(FakeVersion {
            bindings: vec![binding],
            ..FakeVersion::default()
        });
        worker
    }

    pub fn version(&self) -> &FakeVersion {
        &self.history[self.used]
    }

    /// `at_once`: the Durable Object does not go on with its older code.
    fn use_version(&mut self, at: usize, at_once: bool) {
        self.used = at;
        if at_once {
            self.object = at;
        }
        self.shares = false;
        let version = &self.history[at];
        let password = version.text("MAILBOX_PASSWORD").unwrap();
        let address = version.text("MAILBOX_ADDRESS").unwrap();
        (self.password, self.address) = (password, address);
    }

    fn removes(&self) -> bool {
        self.version().text("MAILBOX_REMOVAL").is_some()
    }
}

#[derive(Debug, Clone)]
pub struct Email {
    id: String,
    folder: &'static str,
    headers: Vec<(String, String)>,
}

impl Email {
    pub fn subject(&self) -> &str {
        let subject = self.headers.iter().find(|(name, _)| name == "Subject");
        subject.map_or("", |(_, value)| value.trim())
    }
}

#[derive(Clone)]
pub struct State {
    pub zone_status: &'static str,
    pub zone_type: &'static str,
    /// Other domains of the token.
    pub more_zones: usize,
    /// The rules of another active domain in the account; `None` without that domain.
    pub elsewhere: Option<Vec<FakeRule>>,
    pub dns: Vec<Entry>,
    pub buckets: Vec<String>,
    /// The messages in each bucket.
    pub mail: BTreeMap<String, u64>,
    /// The events that each mailbox says it has.
    pub events: u64,
    /// The bucket and the key of each other object.
    pub files: Vec<(String, String)>,
    /// The messages that one call of a removal deletes.
    pub batch: u64,
    /// A message is written when the removal found none any more, once.
    pub late_message: bool,
    /// Code from this version on does not work.
    pub broken: Option<(u32, Broken)>,
    /// For so many looks at `/version` after a change of the code, each second one comes from version 1.
    pub old_answers: u32,
    /// Creations of a bucket that fail, as after its deletion.
    pub bucket_blocked: usize,
    pub r2_on: bool,
    pub workers: BTreeMap<String, FakeWorker>,
    pub workers_dev: Option<String>,
    pub recipient_mode: &'static str,
    pub routing: bool,
    /// Email Routing gives its needed records in the older form.
    pub old_form: bool,
    pub rules: Vec<FakeRule>,
    pub sending: bool,
    /// More codes in the preview of the sending domain.
    pub conflicts: Vec<&'static str>,
    /// Cloudflare does not respect the DMARC record that is there.
    pub always_reject: bool,
    /// The body of `/.well-known/mta-sts.txt`; `None` is a 404.
    pub sts_policy: Option<String>,
    pub no_read: Vec<Permission>,
    pub no_write: Vec<Permission>,
    /// Answers of the Worker's address that are a page of HTML.
    pub pages: usize,
    /// Messages that Email Sending refuses.
    pub refusals: usize,
    /// Messages that leave and never arrive.
    pub lost: usize,
    /// A lost message arrives when Hyperbox looked for test messages twice and found none.
    pub late: bool,
    /// The next mark with this state is on its way until another set-up wrote its own, and some
    /// time more.
    pub slow_mark: Option<&'static str>,
    /// That mark is on its way now.
    pub under_way_mark: bool,
    /// The answer to the next request with this path comes when the mailbox is complete.
    pub slow_answer: Option<&'static str>,
    /// Hyperbox gets no list at the looks for test messages after this many.
    pub good_looks: usize,
    /// The web records at the root go through Cloudflare.
    pub proxied: bool,
    /// The Sent copy becomes a new Email just before it is removed, once.
    pub renewed: bool,
    pub sent: usize,
    pub cut: Option<Cut>,
    /// The answer to this request is this text.
    pub garbage: Option<(Call, String)>,
    /// How long a request with this path is under way.
    pub delay: Option<fn(&str) -> Duration>,
    /// The most requests that were under way at the same time.
    pub most_at_once: usize,
    /// Each request, in the order in which they came.
    pub calls: Vec<Call>,
    /// Each request that changed something in the account, in order.
    pub changes: Vec<String>,
    /// What no client may do: the token on another host, a password on the API.
    pub wrong: Vec<String>,
    at_once: usize,
    ids: usize,
    /// Messages on their way, and the looks at Drafts: only the removal of test messages looks
    /// there.
    under_way: Vec<Email>,
    looks: usize,
}

impl State {
    fn new() -> Self {
        let mut state = Self {
            zone_status: "active",
            zone_type: "full",
            more_zones: 0,
            elsewhere: None,
            dns: Vec::new(),
            buckets: vec!["photos".into()],
            mail: BTreeMap::new(),
            events: 0,
            files: Vec::new(),
            batch: 5000,
            late_message: false,
            broken: None,
            old_answers: 0,
            bucket_blocked: 0,
            r2_on: true,
            workers: BTreeMap::from([("shop".into(), FakeWorker::default())]),
            workers_dev: Some("lina".into()),
            recipient_mode: "arbitrary",
            routing: false,
            old_form: false,
            // Every zone has the catch-all, switched off.
            rules: vec![FakeRule {
                name: String::new(),
                enabled: false,
                to: None,
                action: ("drop".into(), Vec::new()),
            }],
            sending: false,
            conflicts: Vec::new(),
            always_reject: false,
            sts_policy: None,
            no_read: Vec::new(),
            no_write: Vec::new(),
            pages: 1,
            refusals: 1,
            lost: 0,
            late: false,
            slow_mark: None,
            under_way_mark: false,
            slow_answer: None,
            good_looks: usize::MAX,
            proxied: false,
            renewed: false,
            sent: 0,
            cut: None,
            garbage: None,
            delay: None,
            most_at_once: 0,
            calls: Vec::new(),
            changes: Vec::new(),
            wrong: Vec::new(),
            at_once: 0,
            ids: 0,
            under_way: Vec::new(),
            looks: 0,
        };
        state.add("A", "www", "192.0.2.1");
        state.add("TXT", "@", "\"site-verification=1\"");
        state
    }

    /// A record of the zone; `@` is the zone itself.
    pub fn add(&mut self, kind: &str, name: &str, content: &str) {
        let name = match name {
            "@" => DOMAIN.to_owned(),
            name => format!("{name}.{DOMAIN}"),
        };
        self.dns.push(made(kind, &name, content));
    }

    pub fn dmarc(&self) -> Vec<&str> {
        let name = format!("_dmarc.{DOMAIN}");
        let records = self.dns.iter().filter(|r| r.name == name);
        records.map(|r| r.content.as_str()).collect()
    }

    /// The records that say where the JMAP service of the domain is.
    pub fn service_records(&self) -> Vec<&Entry> {
        let name = format!("_jmap._tcp.{DOMAIN}");
        self.dns.iter().filter(|r| r.name == name).collect()
    }

    /// The tag with what Hyperbox added to the domain.
    pub fn added(&self) -> Option<&str> {
        let tags = &self.mailbox().1.tags;
        tags.iter().find_map(|t| t.strip_prefix("hyperbox-added="))
    }

    pub fn has(&self, kind: &str, name: &str) -> bool {
        self.dns.iter().any(|r| r.kind == kind && r.name == name)
    }

    /// The Worker of the mailbox.
    pub fn mailbox(&self) -> (&String, &FakeWorker) {
        let mut ours = self.workers.iter().filter(|(name, _)| *name != "shop");
        let mailbox = ours.next().expect("no mailbox Worker");
        assert!(ours.next().is_none(), "two mailbox Workers");
        mailbox
    }

    /// The Worker of the mailbox of `address`, when there is one.
    pub fn mailbox_of(&self, address: &str) -> Option<(&String, &FakeWorker)> {
        let tag = format!("hyperbox-address={address}");
        self.workers.iter().find(|(_, w)| w.tags.contains(&tag))
    }

    /// Each mailbox that is there has the code of version 1.
    pub fn make_old(&mut self) {
        self.make_version(1);
    }

    /// Each mailbox that is there has the code of this version.
    pub fn make_version(&mut self, code: u32) {
        for worker in self.workers.values_mut() {
            for version in &mut worker.history {
                version.make_version(code);
            }
        }
    }

    fn arrives(&mut self, request: &Request) -> Call {
        let what = format!("{} {}", request.method, request.path);
        let nth = self.calls.iter().filter(|c| c.what == what).count();
        let call = Call { what, nth };
        self.calls.push(call.clone());
        call
    }

    fn next_id(&mut self) -> String {
        self.ids += 1;
        format!("{:032x}", self.ids)
    }
}

pub struct Fake {
    pub origin: String,
    state: Arc<Mutex<State>>,
    server: JoinHandle<()>,
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.server.abort();
    }
}

impl Fake {
    pub async fn start() -> Self {
        Self::start_from(State::new()).await
    }

    /// An account that has this already.
    pub async fn start_from(state: State) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let state = Arc::new(Mutex::new(state));
        let shared = Arc::clone(&state);
        let server = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(serve(stream, Arc::clone(&shared)));
            }
        });
        Self {
            origin,
            state,
            server,
        }
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Hyperbox on a computer that knows nothing but the token.
    pub fn client(&self) -> Cloudflare {
        self.client_with(TOKEN)
    }

    pub fn client_with(&self, token: &str) -> Cloudflare {
        Cloudflare::routed(Token::new(token).unwrap(), &self.origin).unwrap()
    }
}

struct Request {
    method: String,
    path: String,
    query: BTreeMap<String, String>,
    authorization: String,
    body: Vec<u8>,
}

impl Request {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn page<T: Clone>(&self, all: &[T], most: usize) -> (Vec<T>, Value) {
        let number = |name: &str, or: usize| {
            let value = self.query.get(name).and_then(|v| v.parse().ok());
            value.unwrap_or(or)
        };
        let (page, size) = (number("page", 1), number("per_page", 20).min(most));
        let items = all.iter().skip((page - 1) * size).take(size);
        let info = json!({
            "page": page, "per_page": size, "total_count": all.len(),
            "total_pages": all.len().div_ceil(size),
        });
        (items.cloned().collect(), info)
    }
}

struct Reply {
    status: u16,
    body: String,
}

fn reply(status: u16, body: Value) -> Reply {
    Reply {
        status,
        body: body.to_string(),
    }
}

fn ok(result: Value) -> Reply {
    reply(
        200,
        json!({ "success": true, "errors": [], "messages": [], "result": result }),
    )
}

fn listed((items, info): (Vec<Value>, Value)) -> Reply {
    reply(
        200,
        json!({ "success": true, "errors": [], "result": items, "result_info": info }),
    )
}

fn no(status: u16, code: u64) -> Reply {
    let error = json!({ "code": code, "message": format!("{SECRET_TEXT} {DOMAIN}") });
    reply(
        status,
        json!({ "success": false, "errors": [error], "result": null }),
    )
}

fn html(status: u16) -> Reply {
    Reply {
        status,
        body: "<!DOCTYPE html><title>There is nothing here yet</title>".into(),
    }
}

async fn serve(mut stream: TcpStream, state: Arc<Mutex<State>>) {
    let Some(request) = receive(&mut stream).await else {
        return;
    };
    hold_mark(&request, &state).await;
    be_under_way(&request, &state).await;
    let answer = {
        let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
        let call = state.arrives(&request);
        let is_cut = |cut: &Cut| cut.at == call || (cut.lasting && state.calls.contains(&cut.at));
        let cut = state.cut.clone().filter(is_cut);
        let takes_effect = cut.as_ref().is_none_or(|cut| cut.after && cut.at == call);
        let mut answer = takes_effect.then(|| state.answer(&request));
        if let Some((at, text)) = &state.garbage
            && *at == call
        {
            answer = answer.map(|a| Reply {
                body: text.clone(),
                ..a
            });
        }
        match cut.map(|cut| cut.how) {
            None => answer,
            Some(How::Close) => None,
            Some(How::Error) => Some(html(500)),
        }
    };
    hold_answer(&request, &state).await;
    if let Some(Reply { status, body }) = answer {
        let head = format!(
            "HTTP/1.1 {status} Fake\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(head.as_bytes()).await;
        let _ = stream.write_all(body.as_bytes()).await;
    }
    let _ = stream.shutdown().await;
}

async fn be_under_way(request: &Request, state: &Mutex<State>) {
    let locked = || state.lock().unwrap_or_else(PoisonError::into_inner);
    let delay = {
        let mut state = locked();
        state.at_once += 1;
        state.most_at_once = state.most_at_once.max(state.at_once);
        state.delay.map(|delay| delay(&request.path))
    };
    if let Some(delay) = delay {
        tokio::time::sleep(delay).await;
    }
    locked().at_once -= 1;
}

async fn hold_mark(request: &Request, state: &Mutex<State>) {
    let locked = || state.lock().unwrap_or_else(PoisonError::into_inner);
    let body = String::from_utf8_lossy(&request.body);
    let before = {
        let mut state = locked();
        let is_it = |mark: &mut &str| body.contains(&format!("hyperbox-state={mark}:"));
        if state.slow_mark.take_if(is_it).is_none() {
            return;
        }
        state.under_way_mark = true;
        state.mailbox().1.tags.clone()
    };
    while locked().mailbox().1.tags == before {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    // Two seconds of a real set-up.
    tokio::time::sleep(Duration::from_millis(40)).await;
}

async fn hold_answer(request: &Request, state: &Mutex<State>) {
    let locked = || state.lock().unwrap_or_else(PoisonError::into_inner);
    let is_it = |path: &mut &str| request.method == "POST" && request.path.ends_with(*path);
    if locked().slow_answer.take_if(is_it).is_none() {
        return;
    }
    let complete = |tag: &String| tag.starts_with("hyperbox-state=complete");
    while !locked().mailbox().1.tags.iter().any(complete) {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

async fn receive(stream: &mut TcpStream) -> Option<Request> {
    let mut bytes = Vec::new();
    let end = loop {
        if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
            break end;
        }
        if stream.read_buf(&mut bytes).await.ok()? == 0 {
            return None;
        }
    };
    let head = String::from_utf8(bytes[..end].to_vec()).ok()?;
    let header = |name: &str| {
        head.lines().skip(1).find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case(name)
                .then(|| value.trim().to_owned())
        })
    };
    let length: usize = header("content-length").map_or(0, |v| v.parse().unwrap());
    let mut body = bytes[end + 4..].to_vec();
    while body.len() < length {
        if stream.read_buf(&mut body).await.ok()? == 0 {
            return None;
        }
    }
    let mut line = head.lines().next()?.split(' ');
    let (method, target) = (line.next()?, line.next()?);
    let url = reqwest::Url::parse(&format!("http://fake{target}")).ok()?;
    Some(Request {
        method: method.into(),
        path: url.path().into(),
        query: url.query_pairs().into_owned().collect(),
        authorization: header("authorization").unwrap_or_default(),
        body,
    })
}

impl State {
    fn answer(&mut self, request: &Request) -> Reply {
        if let Some(path) = request.path.strip_prefix("/client/v4/") {
            return self.api(request, path);
        }
        if request.authorization.contains("Bearer") {
            self.wrong.push(format!("the token on {}", request.path));
        }
        if request.path == "/.well-known/mta-sts.txt" {
            if !request.authorization.is_empty() {
                self.wrong.push("a sign-in on the MTA-STS host".into());
            }
            return match &self.sts_policy {
                Some(body) => Reply {
                    status: 200,
                    body: body.clone(),
                },
                None => html(404),
            };
        }
        self.worker_answers(request)
    }

    fn api(&mut self, request: &Request, path: &str) -> Reply {
        if request.authorization != format!("Bearer {TOKEN}") {
            if !request.authorization.starts_with("Bearer ") {
                self.wrong.push(format!("no token on {path}"));
            }
            // Cloudflare looks at the form of a token first.
            return match path {
                _ if request.authorization.len() < "Bearer ".len() + 20 => no(400, 6003),
                "user/tokens/verify" => no(401, 1000),
                _ => no(403, 9109),
            };
        }
        let parts: Vec<&str> = path.split('/').collect();
        let call = (request.method.as_str(), &parts[..]);
        let reads = request.method == "GET" || path.ends_with("/preview");
        let permission = match parts[..] {
            ["user", ..] => None,
            ["zones"] => Some(Permission::Zone),
            ["zones", _, "dns_records", ..] => Some(Permission::Dns),
            ["zones", _, "email", "routing", "rules", ..] => Some(Permission::RoutingRules),
            ["zones", _, "email", "routing", ..] => Some(Permission::ZoneSettings),
            ["zones" | "accounts", _, "email", "sending", ..] => Some(Permission::Sending),
            ["accounts", _, "r2", ..] => Some(Permission::Storage),
            ["accounts", _, "workers", ..] => Some(Permission::Workers),
            _ => return no(404, 7003),
        };
        if permission
            .is_some_and(|p| self.no_read.contains(&p) || (!reads && self.no_write.contains(&p)))
        {
            return no(403, 10000);
        }
        let rest = match parts[..] {
            ["zones", ZONE_ELSEWHERE, "email", "routing", "rules"] if self.elsewhere.is_some() => {
                let rules = self.elsewhere.iter().flatten().map(rule);
                return listed(request.page(&rules.collect::<Vec<_>>(), 50));
            }
            ["zones", id, ..] if id != ZONE => return no(404, 7003),
            ["accounts", id, ..] if id != ACCOUNT => return no(404, 7003),
            ["zones" | "accounts", _, ref rest @ ..] => rest,
            _ => &[],
        };
        let reply = match (call.0, parts[0], rest) {
            ("GET", "user", _) => ok(json!({ "id": "1", "status": "active" })),
            ("GET", "zones", []) => self.zones(request),
            ("GET", _, ["dns_records"]) => {
                let records = self.dns.iter().map(|record| {
                    let mut wire = entry(record);
                    let web = ["A", "AAAA", "CNAME"].contains(&record.kind.as_str());
                    wire["proxied"] = json!(web && self.proxied && record.name == DOMAIN);
                    wire
                });
                let records: Vec<Value> = records.collect();
                listed(request.page(&records, 5000))
            }
            ("POST", _, ["dns_records"]) => match record(&request.json()) {
                Some(record) => {
                    self.dns.push(record);
                    ok(json!({ "id": self.next_id() }))
                }
                None => no(400, 1004),
            },
            ("PUT", _, ["dns_records", id]) => {
                let there = self.dns.iter().position(|r| entry_id(r) == *id);
                match (there, record(&request.json())) {
                    (None, _) => no(404, 81044),
                    (_, None) => no(400, 1004),
                    (Some(at), Some(record)) => {
                        self.dns[at] = record;
                        ok(json!({ "id": id }))
                    }
                }
            }
            ("DELETE", _, ["dns_records", id]) => {
                let there = self.dns.iter().position(|r| entry_id(r) == *id);
                match there {
                    Some(at) => {
                        self.dns.remove(at);
                        ok(json!({ "id": id }))
                    }
                    None => no(404, 81044),
                }
            }
            ("GET", _, ["email", "routing"]) => ok(json!({
                "enabled": self.routing,
                "status": if self.routing { "ready" } else { "unconfigured" },
            })),
            ("GET", _, ["email", "routing", "dns"]) => {
                let needed = self.in_some_order(routing_records());
                ok(if self.old_form {
                    json!({ "errors": [], "record": needed })
                } else {
                    json!(needed)
                })
            }
            ("POST", _, ["email", "routing", "dns"]) => self.turn_routing_on(),
            ("DELETE", _, ["email", "routing", "dns"]) => {
                self.routing = false;
                let own = routing_records();
                let goes = |r: &Entry| own.contains(r) || (r.kind == "MX" && r.name == DOMAIN);
                self.dns.retain(|r| !goes(r));
                ok(json!({ "enabled": false, "status": "unconfigured" }))
            }
            ("GET", _, ["email", "routing", "rules"]) => {
                let rules: Vec<Value> = self.rules.iter().map(rule).collect();
                listed(request.page(&rules, 50))
            }
            ("POST", _, ["email", "routing", "rules"]) => self.add_rule(&request.json()),
            ("DELETE", _, ["email", "routing", "rules", id]) => {
                match self.rules.iter().position(|r| rule_id(r) == *id) {
                    Some(at) => {
                        self.rules.remove(at);
                        ok(json!({ "id": id }))
                    }
                    None => no(404, 2014),
                }
            }
            ("GET", _, ["email", "sending", "limits"]) => {
                ok(json!({ "quota": null, "usage": null, "recipient_mode": self.recipient_mode }))
            }
            ("GET", _, ["email", "sending", "subdomains"]) => {
                let domain = json!({ "tag": "1", "name": DOMAIN, "enabled": true });
                ok(if self.sending {
                    json!([domain])
                } else {
                    json!([])
                })
            }
            ("POST", _, ["email", "sending", "subdomains"]) => {
                assert_eq!(request.json()["name"], DOMAIN);
                self.turn_sending_on()
            }
            ("POST", _, ["email", "sending", "subdomains", "preview"]) => self.preview(),
            ("DELETE", _, ["email", "sending", "subdomains", "1"]) if self.sending => {
                self.sending = false;
                // The DMARC record stays.
                let own = sending_records();
                let goes = |r: &Entry| own.contains(r) && !r.name.starts_with("_dmarc.");
                self.dns.retain(|r| !goes(r));
                ok(Value::Null)
            }
            ("DELETE", _, ["email", "sending", "subdomains", _]) => no(404, 2040),
            ("GET", _, ["r2", "buckets"]) => {
                if !self.r2_on {
                    return no(403, 10042);
                }
                let part = &request.query["name_contains"];
                let found = self.buckets.iter().filter(|b| b.contains(part));
                let found: Vec<Value> = found.map(|b| json!({ "name": b })).collect();
                ok(json!({ "buckets": found }))
            }
            ("POST", _, ["r2", "buckets"]) => {
                let name = text(&request.json()["name"]);
                if self.bucket_blocked > 0 {
                    self.bucket_blocked -= 1;
                    return no(409, 10073);
                }
                if self.buckets.contains(&name) {
                    return no(409, 10073);
                }
                self.buckets.push(name);
                ok(json!({}))
            }
            ("GET", _, ["r2", "buckets", name, "objects"]) => self.objects(request, name),
            ("DELETE", _, ["r2", "buckets", name]) => {
                if !self.buckets.iter().any(|b| b == name) {
                    no(404, 10006)
                } else if self.mail.get(*name).is_some_and(|n| *n > 0)
                    || self.files.iter().any(|(bucket, _)| bucket == name)
                {
                    no(409, 10008)
                } else {
                    self.buckets.retain(|b| b != name);
                    ok(json!({}))
                }
            }
            (_, _, ["workers", rest @ ..]) => self.workers_api(request, rest),
            _ => return no(405, 10405),
        };
        if !reads && reply.status == 200 {
            let place = parts[2..].join("/");
            self.changes.push(format!("{} {place}", request.method));
        }
        reply
    }

    fn zones(&self, request: &Request) -> Reply {
        let zone = |name: &str, id: &str, status: &str| {
            json!({
                "id": id, "name": name, "status": status, "type": self.zone_type,
                "account": { "id": ACCOUNT, "name": "Lina" },
            })
        };
        let mut zones = vec![zone(DOMAIN, ZONE, self.zone_status)];
        if self.elsewhere.is_some() {
            zones.push(zone(ELSEWHERE, ZONE_ELSEWHERE, "active"));
        }
        zones.extend((0..self.more_zones).map(|n| {
            zone(
                &format!("more{n}.example.net"),
                &format!("{n:032x}"),
                "pending",
            )
        }));
        if let Some(name) = request.query.get("name") {
            zones.retain(|z| z["name"] == name.as_str());
        }
        listed(request.page(&zones, 50))
    }

    /// The keys of a bucket in their order. A message has its number as its key.
    fn objects(&self, request: &Request, bucket: &str) -> Reply {
        let query = |name: &str| request.query.get(name).cloned();
        let prefix = query("prefix").unwrap_or_default();
        let from = query("cursor").or(query("start_after")).unwrap_or_default();
        let most: usize = request.query["per_page"].parse().unwrap();
        let messages = self.mail.get(bucket).copied().unwrap_or_default();
        let first = match from.strip_prefix("mail/") {
            Some(number) => number.parse::<u64>().map_or(messages, |n| n + 1),
            None if from.as_str() < "mail/" => 0,
            None => messages,
        };
        let files = self.files.iter().filter(|(of, _)| of == bucket);
        let mut keys: Vec<(String, u64)> = files.map(|(_, key)| (key.clone(), 1)).collect();
        let some = (first..messages).take(most + 1);
        keys.extend(some.map(|n| (format!("mail/{n:036}"), 10)));
        keys.retain(|(key, _)| key.starts_with(&prefix) && *key > from);
        keys.sort();
        let more = keys.len() > most;
        keys.truncate(most);
        let list: Vec<Value> = keys
            .iter()
            .map(|(key, size)| json!({ "key": key, "size": size }))
            .collect();
        let cursor = more.then(|| keys.last().unwrap().0.clone());
        reply(
            200,
            json!({
                "success": true, "errors": [], "messages": [], "result": list,
                "result_info": { "cursor": cursor, "is_truncated": more, "per_page": most },
            }),
        )
    }

    fn turn_routing_on(&mut self) -> Reply {
        let is_foreign = |r: &Entry| {
            r.kind == "MX" && r.name == DOMAIN && !r.content.ends_with(".mx.cloudflare.net")
        };
        if self.dns.iter().any(is_foreign) {
            return no(400, 2008);
        }
        let has_spf = self
            .dns
            .iter()
            .any(|r| r.name == DOMAIN && r.content.contains("v=spf1"));
        for record in routing_records() {
            let skip = self.dns.contains(&record) || (has_spf && record.content.contains("v=spf1"));
            if !skip {
                self.dns.push(record);
            }
        }
        self.routing = true;
        ok(json!({ "enabled": true, "status": "ready" }))
    }

    fn turn_sending_on(&mut self) -> Reply {
        for record in sending_records() {
            let is_dmarc = record.name.starts_with("_dmarc.");
            let skip = self.dns.contains(&record)
                || (is_dmarc && !self.always_reject && !self.dmarc().is_empty());
            if !skip {
                self.dns.push(record);
            }
        }
        self.sending = true;
        ok(json!({ "tag": "1", "name": DOMAIN, "enabled": true }))
    }

    fn preview(&self) -> Reply {
        let mut errors: Vec<Value> = Vec::new();
        for record in sending_records() {
            let is_dmarc = record.name.starts_with("_dmarc.");
            let there = if is_dmarc {
                !self.dmarc().is_empty()
            } else {
                self.dns.contains(&record)
            };
            if !there {
                let kind = match () {
                    () if is_dmarc => "dmarc",
                    () if record.kind == "MX" => "mx",
                    () if record.content.contains("v=spf1") => "spf",
                    () => "dkim",
                };
                errors
                    .push(json!({ "code": format!("{kind}.missing"), "missing": entry(&record) }));
            }
        }
        errors.extend(self.conflicts.iter().map(|code| json!({ "code": code })));
        let records = self.in_some_order(sending_records());
        ok(json!({ "records": records, "errors": errors }))
    }

    fn in_some_order(&self, mut records: Vec<Entry>) -> Vec<Value> {
        let by = self.calls.len() % records.len();
        records.rotate_left(by);
        records.iter().map(entry).collect()
    }

    fn add_rule(&mut self, body: &Value) -> Reply {
        let [matcher] = &body["matchers"].as_array().unwrap()[..] else {
            return no(400, 2007);
        };
        let [action] = &body["actions"].as_array().unwrap()[..] else {
            return no(400, 2007);
        };
        assert_eq!(
            (&matcher["type"], &matcher["field"]),
            (&json!("literal"), &json!("to"))
        );
        // Cloudflare says nothing of a second rule for an address, so it is taken here: a test
        // then sees it.
        self.rules.push(FakeRule {
            name: text(&body["name"]),
            enabled: body["enabled"] == true,
            to: Some(text(&matcher["value"])),
            action: (
                text(&action["type"]),
                serde_json::from_value(action["value"].clone()).unwrap(),
            ),
        });
        ok(json!({ "id": self.next_id() }))
    }

    fn workers_api(&mut self, request: &Request, rest: &[&str]) -> Reply {
        let body = request.json();
        match (request.method.as_str(), rest) {
            ("GET", ["subdomain"]) => match &self.workers_dev {
                Some(name) => ok(json!({ "subdomain": name })),
                None => no(404, 10007),
            },
            ("PUT", ["subdomain"]) => {
                if self.workers_dev.is_some() {
                    self.wrong.push("the workers.dev name was changed".into());
                }
                self.workers_dev = Some(text(&body["subdomain"]));
                ok(body)
            }
            ("POST", ["workers"]) => {
                let name = text(&body["name"]);
                if self.workers.contains_key(&name) {
                    return no(409, 10040);
                }
                // Not seen on Cloudflare: the strict answer.
                if body["subdomain"]["enabled"] == true && self.workers_dev.is_none() {
                    return no(404, 10007);
                }
                let tags = match tags(&body) {
                    Ok(tags) => tags,
                    Err(refused) => return refused,
                };
                let worker = FakeWorker {
                    tags,
                    ..FakeWorker::default()
                };
                self.workers.insert(name.clone(), worker);
                ok(self.worker_wire(&name))
            }
            ("GET", ["workers"]) => {
                let all: Vec<Value> = self.workers.keys().map(|n| self.worker_wire(n)).collect();
                listed(request.page(&all, 50))
            }
            ("GET", ["workers", name]) if self.workers.contains_key(*name) => {
                ok(self.worker_wire(name))
            }
            ("GET", ["workers", id, "versions", version]) => {
                let worker = self.worker_named(id).map(|name| &self.workers[&name]);
                match worker.and_then(|w| w.history.iter().rfind(|v| is_version(v, version))) {
                    Some(version) => {
                        let mut wire = version.wire();
                        if request.query.get("include").is_some_and(|i| i == "modules") {
                            let source = version.source.as_object().unwrap();
                            wire.as_object_mut().unwrap().extend(source.clone());
                        }
                        ok(wire)
                    }
                    None => no(404, 10007),
                }
            }
            ("GET", ["scripts", name, "settings"]) => match self.workers.get(*name) {
                Some(worker) if worker.versions > 0 => ok(worker.version().wire()),
                _ => no(404, 10007),
            },
            ("GET", ["scripts", name, "deployments"]) => match self.workers.get(*name) {
                Some(worker) if worker.versions > 0 => {
                    let share = |at: usize, percentage: u32| {
                        let id = &worker.history[at].id;
                        json!({ "version_id": id, "percentage": percentage })
                    };
                    let versions = if worker.shares {
                        json!([share(worker.used, 90), share(0, 10)])
                    } else {
                        json!([share(worker.used, 100)])
                    };
                    let older = json!({ "versions": [share(0, 100)] });
                    ok(json!({ "deployments": [{ "versions": versions }, older] }))
                }
                _ => no(404, 10007),
            },
            ("POST", ["scripts", name, "deployments"]) => {
                let Some(worker) = self.workers.get_mut(*name) else {
                    return no(404, 10007);
                };
                let wanted = &body["versions"][0];
                assert_eq!(
                    (&body["strategy"], &wanted["percentage"]),
                    (&json!("percentage"), &json!(100))
                );
                let id = text(&wanted["version_id"]);
                let Some(at) = worker.history.iter().position(|v| v.id == id) else {
                    return no(404, 10007);
                };
                // Cloudflare does not go back over a new secret by itself.
                let password = worker.history[at].text("MAILBOX_PASSWORD");
                if at < worker.used && password.as_ref() != Some(&worker.password) {
                    return no(400, 10220);
                }
                worker.use_version(at, body["code_update_strategy"]["mode"] == "immediate");
                ok(json!({ "id": "d" }))
            }
            ("DELETE", ["workers", id]) => {
                assert_eq!(request.query["force"], "true");
                match self.worker_named(id) {
                    Some(name) => {
                        self.workers.remove(&name);
                        ok(Value::Null)
                    }
                    None => no(404, 10007),
                }
            }
            // Not seen on Cloudflare for a Worker without code: the strict answer.
            ("DELETE", ["scripts", name])
                if self.workers.get(*name).is_some_and(|w| w.versions == 0) =>
            {
                no(404, 10007)
            }
            ("DELETE", ["scripts", name]) => {
                assert_eq!(request.query["force"], "true");
                match self.workers.remove(*name) {
                    // Cloudflare gives no body.
                    Some(_) => Reply {
                        status: 200,
                        body: String::new(),
                    },
                    None => no(404, 10007),
                }
            }
            ("PATCH", ["workers", id]) => {
                let Some(name) = self.worker_named(id) else {
                    return no(404, 10007);
                };
                let tags = match tags(&body) {
                    Ok(tags) => tags,
                    Err(refused) => return refused,
                };
                self.workers.get_mut(&name).unwrap().tags = tags;
                ok(self.worker_wire(&name))
            }
            ("POST", ["workers", id, "versions"]) => {
                let deploys = request.query.get("deploy").is_some_and(|d| d == "true");
                self.upload(id, &body, deploys)
            }
            ("PUT", ["scripts", name, "secrets"]) => match self.workers.get_mut(*name) {
                Some(worker) if worker.versions > 0 => {
                    assert_eq!(body["name"], "MAILBOX_PASSWORD");
                    if worker.used != worker.history.len() - 1 {
                        return no(400, 10215);
                    }
                    let mut version = worker.history.last().unwrap().clone();
                    version.id = version_id(worker.history.len());
                    version.annotations = Value::Null;
                    let bindings = &mut version.bindings;
                    bindings.retain(|b| b["name"] != "MAILBOX_PASSWORD");
                    bindings.push(body.clone());
                    worker.history.push(version);
                    worker.use_version(worker.history.len() - 1, false);
                    worker.passwords += 1;
                    ok(json!({ "name": body["name"], "type": body["type"] }))
                }
                _ => no(404, 10007),
            },
            ("POST", ["scripts", name, "subdomain"]) => match self.workers.get_mut(*name) {
                Some(worker) if worker.versions > 0 => {
                    assert_eq!(body["previews_enabled"], false);
                    worker.open = body["enabled"] == true;
                    ok(body)
                }
                _ => no(404, 10007),
            },
            _ => no(404, 10007),
        }
    }

    /// The Worker's id is its name with other characters.
    fn worker_named(&self, id: &str) -> Option<String> {
        self.workers.keys().find(|n| worker_id(n) == id).cloned()
    }

    fn worker_wire(&self, name: &str) -> Value {
        let worker = &self.workers[name];
        json!({
            "id": worker_id(name),
            "name": name,
            "tags": worker.tags,
            "deployed_on": (worker.versions > 0).then_some("2026-12-22T10:00:00Z"),
            "references": {
                "workers": worker.used_by.iter().map(|n| json!({ "id": n, "name": n })).collect::<Vec<_>>(),
                "domains": [],
                "dispatch_namespace_outbounds": [],
                // Its own class.
                "durable_objects": [{ "worker_name": name, "namespace_name": "Mailbox" }],
                "queues": [],
            },
        })
    }

    fn upload(&mut self, id: &str, body: &Value, deploys: bool) -> Reply {
        let Some(name) = self.worker_named(id) else {
            return no(404, 10007);
        };
        let history = &self.workers[&name].history;
        let mut bindings = Vec::new();
        for binding in body["bindings"].as_array().unwrap() {
            if binding["type"] != "inherit" {
                bindings.push(binding.clone());
                continue;
            }
            let from = text(&binding["version_id"]);
            let from = history.iter().rfind(|v| is_version(v, &from));
            let inherited =
                from.and_then(|v| v.bindings.iter().find(|b| b["name"] == binding["name"]));
            match inherited {
                Some(inherited) => bindings.push(inherited.clone()),
                None => return no(400, 10057),
            }
        }
        let mail = bindings.iter().find(|b| b["name"] == "MAIL").unwrap();
        let bucket = text(&mail["bucket_name"]);
        if !self.buckets.contains(&bucket) {
            return no(400, 10085);
        }
        let modules = body["modules"].as_array().unwrap();
        if !modules.iter().any(|m| m["name"] == body["main_module"]) {
            return no(400, 10021);
        }
        let worker = self.workers.get_mut(&name).unwrap();
        // The class can be made once.
        let makes_class = body["migrations"]["new_sqlite_classes"] == json!(["Mailbox"]);
        if makes_class != (worker.versions == 0) {
            return no(400, 10074);
        }
        // Only a version that is in use at once can make a class.
        if makes_class && !deploys {
            return no(400, 10211);
        }
        let version = FakeVersion {
            id: version_id(worker.history.len()),
            code: code(modules),
            bindings,
            annotations: body["annotations"].clone(),
            source: json!({
                "main_module": body["main_module"],
                "compatibility_date": body["compatibility_date"],
                "modules": modules,
            }),
        };
        let answer = version.wire();
        worker.history.push(version);
        if deploys {
            worker.use_version(worker.history.len() - 1, makes_class);
        }
        worker.versions += 1;
        worker.bucket = bucket;
        worker.passwords += 1;
        ok(answer)
    }

    /// The mailbox at its own address. The host name is not here, so it is the open Worker of the
    /// address that signs in.
    fn worker_answers(&mut self, request: &Request) -> Reply {
        if self.pages > 0 {
            self.pages -= 1;
            return html(404);
        }
        let basic = request.authorization.strip_prefix("Basic ");
        let given = basic.and_then(|b| String::from_utf8(STANDARD.decode(b).ok()?).ok());
        let user = given.as_deref().and_then(|g| g.split(':').next());
        let open = |(_, w): &(&String, &FakeWorker)| w.open && user == Some(w.address.as_str());
        let Some(name) = self.workers.iter().find(open).map(|(name, _)| name.clone()) else {
            return html(404);
        };
        let broken = self.broken;
        if broken.is_some_and(|(_, how)| how == Broken::Blocked) {
            return html(403);
        }
        let mail = self.mail.entry(name.clone()).or_default();
        let worker = self.workers.get_mut(&name).unwrap();
        let sign_in = STANDARD.encode(format!("{}:{}", worker.address, worker.password));
        if request.authorization != format!("Basic {sign_in}") {
            return reply(401, json!({ "detail": "Sign in." }));
        }
        let host = format!(
            "https://{name}.{}.workers.dev",
            self.workers_dev.as_ref().unwrap()
        );
        let call = (request.method.as_str(), request.path.as_str());
        if worker.removes() {
            if worker.object != worker.used {
                self.wrong
                    .push("the alarm of the older code still sends mail".into());
            }
            if call != ("POST", "/removal") {
                return reply(404, json!({ "status": 404 }));
            }
            let deleted = self.batch.min(*mail);
            *mail -= deleted;
            let left = *mail;
            if left == 0 && std::mem::take(&mut self.late_message) {
                *mail = 1;
            }
            return reply(200, json!({ "deleted": deleted, "left": left }));
        }
        let code = worker.version().code;
        let object = worker.history[worker.object].code;
        let is = |how: Broken, code: u32| broken.is_some_and(|(from, b)| b == how && code >= from);
        let no_store = is(Broken::NoStore, object);
        if is(Broken::Silent, code) || (no_store && call == ("POST", "/jmap/")) {
            return reply(500, json!({ "detail": "The mailbox could not answer." }));
        }
        match call {
            ("GET", "/version") if code > 1 && self.old_answers > 0 => {
                self.old_answers -= 1;
                let from = if self.old_answers.is_multiple_of(2) {
                    1
                } else {
                    code
                };
                let store = (from > 1).then_some(object);
                reply(200, json!({ "version": from, "store": store }))
            }
            ("GET", "/version") if code == 1 => reply(200, json!({ "version": code })),
            ("GET", "/version") => {
                // Version 1 of the Durable Object cannot say it.
                let store = if no_store || object == 1 { 0 } else { object };
                reply(200, json!({ "version": code, "store": store }))
            }
            ("GET", "/size") if code == 2 => {
                reply(200, json!({ "messages": *mail, "bytes": *mail * 10 }))
            }
            ("GET", "/size") if code > 2 => reply(
                200,
                json!({ "messages": *mail, "bytes": *mail * 10, "events": self.events }),
            ),
            ("GET", "/.well-known/jmap") => reply(200, session(&host)),
            ("POST", "/jmap/upload/mailbox/") => {
                worker.blobs.push(request.body.clone());
                let blob = format!("b{}", worker.blobs.len() - 1);
                reply(200, json!({ "blobId": blob }))
            }
            ("POST", "/jmap/") => {
                let mut answers = Vec::new();
                for call in request.json()["methodCalls"].as_array().unwrap() {
                    let answer = self.jmap(&name, call[0].as_str().unwrap(), &call[1]);
                    answers.push(json!([call[0], answer, call[2]]));
                }
                reply(
                    200,
                    json!({ "methodResponses": answers, "sessionState": "v1" }),
                )
            }
            _ => reply(404, json!({ "status": 404 })),
        }
    }

    fn jmap(&mut self, name: &str, method: &str, args: &Value) -> Value {
        let id = format!("e{}", self.next_id());
        let worker = self.workers.get_mut(name).unwrap();
        match method {
            "Mailbox/query" => {
                let role = &args["filter"]["role"];
                let ids: Vec<&str> = FOLDERS
                    .into_iter()
                    .filter(|f| role.is_null() || role == f)
                    .collect();
                json!({ "queryState": "1", "ids": ids })
            }
            "Mailbox/get" => {
                let list = FOLDERS.map(|f| json!({ "id": f, "name": f, "role": f }));
                json!({ "list": list })
            }
            "Identity/get" => json!({ "list": [{ "id": "i", "email": worker.address }] }),
            "Email/import" => {
                let blob = args["emails"]["m"]["blobId"].as_str().unwrap();
                let raw = &worker.blobs[blob[1..].parse::<usize>().unwrap()];
                worker.emails.push(email(id.clone(), "drafts", raw));
                json!({ "created": { "m": { "id": id } } })
            }
            "EmailSubmission/set" => self.submit(name, id),
            "Email/query" => {
                let folder = args["filter"]["inMailbox"].as_str().unwrap();
                let newest = worker.emails.iter().rev().filter(|e| e.folder == folder);
                let ids: Vec<&String> = newest.map(|e| &e.id).collect();
                let from = ids.iter().position(|id| args["anchor"] == id.as_str());
                let limit = args["limit"].as_u64().unwrap() as usize;
                let page = ids
                    .into_iter()
                    .skip(from.map_or(0, |at| at + 1))
                    .take(limit);
                let answer = json!({ "ids": page.collect::<Vec<_>>() });
                self.looks += usize::from(folder == "drafts");
                if self.looks >= 2 {
                    worker.emails.append(&mut self.under_way);
                }
                if self.looks > self.good_looks {
                    return json!({});
                }
                answer
            }
            "Email/get" => {
                let wanted = args["ids"].as_array().unwrap();
                let found = |e: &&Email| wanted.iter().any(|id| *id == e.id.as_str());
                let list: Vec<Value> = worker.emails.iter().filter(found).map(email_wire).collect();
                json!({ "state": "s", "list": list, "notFound": [] })
            }
            "Email/set" => {
                if std::mem::take(&mut self.renewed) {
                    let copy = worker.emails.iter_mut().find(|e| e.folder == "sent");
                    copy.unwrap().id = id;
                }
                let has = |id: &Value| worker.emails.iter().any(|e| *id == e.id.as_str());
                let ids = args["destroy"].as_array().unwrap();
                let (there, gone): (Vec<&Value>, Vec<&Value>) = ids.iter().partition(|id| has(id));
                let gone: BTreeMap<&str, Value> = gone
                    .into_iter()
                    .map(|id| (id.as_str().unwrap(), json!({ "type": "notFound" })))
                    .collect();
                let answer = json!({ "destroyed": there, "notDestroyed": gone });
                worker
                    .emails
                    .retain(|e| !ids.iter().any(|id| *id == e.id.as_str()));
                answer
            }
            other => panic!("the fake mailbox has no {other}"),
        }
    }

    /// Sends the draft that was imported last, to the mailbox itself.
    fn submit(&mut self, name: &str, id: String) -> Value {
        if self.refusals > 0 || !self.sending {
            self.refusals = self.refusals.saturating_sub(1);
            return json!({ "notCreated": { "s": { "type": "forbiddenToSend" } } });
        }
        self.sent += 1;
        let worker = &self.workers[name];
        let to_worker = ("worker".to_owned(), vec![name.to_owned()]);
        let ruled = self
            .rules
            .iter()
            .any(|r| r.enabled && r.to.as_ref() == Some(&worker.address) && r.action == to_worker);
        let arrives = self.routing && self.has("MX", DOMAIN) && ruled;
        let lost = self.lost > 0;
        self.lost = self.lost.saturating_sub(1);
        let emails = &mut self.workers.get_mut(name).unwrap().emails;
        let draft = emails.last_mut().unwrap();
        draft.folder = "sent";
        if arrives {
            let received = Email {
                id,
                folder: "inbox",
                ..draft.clone()
            };
            match (lost, self.late) {
                (false, _) => emails.push(received),
                (true, true) => self.under_way.push(received),
                (true, false) => {}
            }
        }
        json!({ "created": { "s": { "id": "s" } } })
    }
}

/// A message of a stranger in the mailbox.
pub fn stranger(subject: &str) -> Email {
    let raw = format!("From: sam@example.net\r\nSubject: {subject}\r\n\r\nHi");
    email(format!("x{}", subject.len()), "inbox", raw.as_bytes())
}

fn email(id: String, folder: &'static str, raw: &[u8]) -> Email {
    let text = String::from_utf8_lossy(raw);
    let head = text.split("\r\n\r\n").next().unwrap();
    let headers = head
        .replace("\r\n ", " ")
        .lines()
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
    Email {
        id,
        folder,
        headers,
    }
}

fn email_wire(email: &Email) -> Value {
    let headers: Vec<Value> = email
        .headers
        .iter()
        .map(|(name, value)| json!({ "name": name, "value": value }))
        .collect();
    json!({
        "id": email.id, "threadId": "t", "mailboxIds": { email.folder: true }, "keywords": {},
        "size": 1, "receivedAt": "2026-12-22T10:00:00Z", "preview": "", "headers": headers,
    })
}

fn session(host: &str) -> Value {
    let (mail, submission) = (
        "urn:ietf:params:jmap:mail",
        "urn:ietf:params:jmap:submission",
    );
    json!({
        "capabilities": {
            "urn:ietf:params:jmap:core": {
                "maxCallsInRequest": 16, "maxObjectsInGet": 200, "maxSizeRequest": 1048576,
                "maxConcurrentRequests": 8,
            },
            mail: {}, submission: {},
        },
        "accounts": { "mailbox": { "accountCapabilities": { mail: {}, submission: {} } } },
        "primaryAccounts": { mail: "mailbox" },
        "apiUrl": format!("{host}/jmap/"),
        "downloadUrl": format!("{host}/jmap/download/{{accountId}}/{{blobId}}/{{name}}"),
        "uploadUrl": format!("{host}/jmap/upload/{{accountId}}/"),
        "eventSourceUrl": format!("{host}/jmap/eventsource/"),
        "state": "v1",
    })
}

/// The tags of a change, by the rules of Cloudflare, or its refusal.
fn tags(body: &Value) -> Result<Vec<String>, Reply> {
    let tags: Vec<String> = serde_json::from_value(body["tags"].clone()).unwrap();
    let fits = |t: &String| t.len() <= 1024 && !t.contains([',', '&']);
    match tags.len() {
        0..=8 if tags.iter().all(fits) => Ok(tags),
        0..=8 => Err(no(400, 100134)),
        _ => Err(no(403, 100103)),
    }
}

fn version_id(number: usize) -> String {
    format!("0c0c0c0c-0c0c-4c0c-8c0c-{number:012}")
}

/// `id` can be "latest".
fn is_version(version: &FakeVersion, id: &str) -> bool {
    id == "latest" || version.id == id
}

/// The number in `version.ts` of the uploaded code.
fn code(modules: &[Value]) -> u32 {
    let module = modules.iter().find(|m| m["name"] == "version.ts").unwrap();
    let bytes = STANDARD.decode(text(&module["content_base64"])).unwrap();
    let source = String::from_utf8(bytes).unwrap();
    let (_, number) = source.split_once("VERSION = ").unwrap();
    number.split(';').next().unwrap().parse().unwrap()
}

/// A place in a list says nothing after a deletion, so an id comes from what the thing is.
fn id_of(what: &str) -> String {
    let mut hasher = DefaultHasher::new();
    what.hash(&mut hasher);
    format!("{:032x}", hasher.finish())
}

fn entry_id(record: &Entry) -> String {
    id_of(&format!("{record:?}"))
}

fn rule_id(rule: &FakeRule) -> String {
    id_of(&format!("{rule:?}"))
}

fn worker_id(name: &str) -> String {
    format!("id-{}", name.replace("hyperbox", "h"))
}

fn text(value: &Value) -> String {
    value.as_str().expect("a text").to_owned()
}

fn entry(record: &Entry) -> Value {
    let mut wire = json!({ "id": entry_id(record), "type": record.kind, "name": record.name, "content": record.content, "ttl": 1 });
    if let Some(priority) = record.priority {
        wire["priority"] = json!(priority);
    }
    wire
}

/// The record of a change, or `None` when Cloudflare refuses it.
fn record(body: &Value) -> Option<Entry> {
    let (kind, name) = (text(&body["type"]), text(&body["name"]));
    if kind != "SRV" {
        return Some(made(&kind, &name, &text(&body["content"])));
    }
    let (priority, content) = srv(body)?;
    Some(Entry {
        priority: Some(priority),
        ..made(&kind, &name, &content)
    })
}

/// The priority of a new SRV record, and its text as the lists then give it: the weight, the port
/// and the target. Cloudflare takes the parts in `data`; the text is only for reading.
fn srv(body: &Value) -> Option<(u64, String)> {
    let data = &body["data"];
    let number = |part: &str| data[part].as_u64().filter(|n| *n <= 65535);
    let (priority, weight, port) = (number("priority")?, number("weight")?, number("port")?);
    let of_a_host = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '.';
    let target = data["target"].as_str()?;
    let fits = !target.is_empty() && target.chars().all(of_a_host) && body["content"].is_null();
    fits.then(|| (priority, format!("{weight} {port} {target}")))
}

fn rule(rule: &FakeRule) -> Value {
    let matcher = match &rule.to {
        Some(to) => json!({ "type": "literal", "field": "to", "value": to }),
        None => json!({ "type": "all" }),
    };
    json!({
        "id": rule_id(rule), "name": rule.name, "enabled": rule.enabled, "matchers": [matcher],
        "actions": [{ "type": rule.action.0, "value": rule.action.1 }],
    })
}

fn made(kind: &str, name: &str, content: &str) -> Entry {
    Entry {
        priority: ["MX", "SRV"].contains(&kind).then_some(30),
        kind: kind.into(),
        name: name.into(),
        content: content.into(),
    }
}

const SPF: &str = "\"v=spf1 include:_spf.mx.cloudflare.net ~all\"";
const DKIM: &str = "\"v=DKIM1; h=sha256; k=rsa; p=AAAA\" \"BBBB\"";

pub fn routing_records() -> Vec<Entry> {
    vec![
        made("MX", DOMAIN, "route1.mx.cloudflare.net"),
        made("MX", DOMAIN, "route2.mx.cloudflare.net"),
        made("MX", DOMAIN, "route3.mx.cloudflare.net"),
        made("TXT", DOMAIN, SPF),
        made("TXT", &format!("cf2024-1._domainkey.{DOMAIN}"), DKIM),
    ]
}

pub fn sending_records() -> Vec<Entry> {
    let bounce = format!("cf-bounce.{DOMAIN}");
    vec![
        made("MX", &bounce, "route1.mx.cloudflare.net"),
        made("MX", &bounce, "route2.mx.cloudflare.net"),
        made("MX", &bounce, "route3.mx.cloudflare.net"),
        made("TXT", &bounce, SPF),
        made("TXT", &format!("cf-bounce._domainkey.{DOMAIN}"), DKIM),
        made(
            "TXT",
            &format!("_dmarc.{DOMAIN}"),
            "\"v=DMARC1; p=reject;\"",
        ),
    ]
}
