//! The transport: one authorized request to Graph on the account's `Http`.
//!
//! Every request carries `Prefer: IdType="ImmutableId"` (an event keeps its id when it moves)
//! and `outlook.timezone="UTC"` (every time comes back in UTC); a delta page and a read of one
//! event also ask for `outlook.body-content-type="text"` (the notes are plain text, not
//! Outlook's HTML).
//! Microsoft limits an app to 4 requests in flight and 10,000 requests in 10 minutes per
//! mailbox (throttling limits, Outlook service, checked 2026-11-19): a semaphore keeps the
//! first, the limiter the second, and a 429 or a 503 with `Retry-After` holds every request of
//! the mailbox (`Http`'s busy hook). Every client of one mailbox shares one [`MailboxLimit`]. After a 401 one request refreshes the token while the
//! others wait at the account's gate; a second 401 is `Auth`.

use std::sync::Arc;

use hyperbox_core::contract::source::TokenSource;
use hyperbox_net::{Answer, Budget, ErrorStatusHook, Gate, Http, Lane, Limiter, Transport};
use reqwest::header::{CONTENT_RANGE, CONTENT_TYPE, HeaderMap, IF_MATCH};
use reqwest::{Method, StatusCode, Url};
use serde_json::Value;
use tokio::sync::Semaphore;

use crate::error::{self, Asked, Error, Result};

/// The API root. Every link Graph sends must stay under it.
pub(crate) const ROOT: &str = "https://graph.microsoft.com/v1.0/";
/// Microsoft: 4 concurrent requests per app per mailbox.
const IN_FLIGHT: usize = 4;
/// Microsoft: 10,000 requests per 10 minutes per app per mailbox (16.7 per second); this stays
/// under it with room for the mail side's requests on the same mailbox.
const BUDGET: Budget = Budget {
    rate: 12.0,
    min_rate: 1.0,
    burst: 24.0,
};
/// The body limit of a calendar list, a master, a write answer.
pub(crate) const SMALL: usize = 4 << 20;
/// The body limit of a delta page: 50 events with their HTML bodies.
const LARGE: usize = 32 << 20;
/// Events per delta page (Evolution's `EVENTS_DELTA_MAX_PAGE_SIZE`: without it the first page
/// of a large calendar timed out with 504).
pub(crate) const PAGE_SIZE: u32 = 50;
/// The smallest page a run asks for after a page over the limit.
pub(crate) const MIN_PAGE_SIZE: u32 = 10;

/// What a request carries.
pub(crate) enum Body {
    Json(Value),
    /// A whole RFC 5322 message in base64, as `sendMail` takes it.
    Mime(String),
    /// No body at all (`Content-Length: 0`), as `send` and `permanentDelete` take it.
    Empty,
}

/// One request.
pub(crate) struct Request {
    pub method: Method,
    /// The Graph URL, under [`ROOT`].
    pub url: Url,
    pub body: Option<Body>,
    pub if_match: Option<String>,
    pub max: usize,
    pub lane: Lane,
    pub asked: Asked,
    /// A delta page: asks for at most this many events.
    pub page_size: Option<u32>,
}

impl Request {
    pub(crate) fn get(url: Url, asked: Asked) -> Self {
        Self {
            method: Method::GET,
            url,
            body: None,
            if_match: None,
            max: SMALL,
            lane: Lane::Sync,
            asked,
            page_size: None,
        }
    }

    /// A write: a person waits for it.
    pub(crate) fn write(method: Method, url: Url, body: Option<Value>) -> Self {
        Self {
            method,
            url,
            body: body.map(Body::Json),
            if_match: None,
            max: SMALL,
            lane: Lane::Now,
            asked: Asked::Write,
            page_size: None,
        }
    }
}

/// Microsoft's limits of one mailbox: the requests in flight, the rate and a busy hold. Every
/// Graph client of the mailbox (the engine's calendar, a week read, the send fallback) takes a
/// clone of the same one.
#[derive(Clone)]
pub struct MailboxLimit {
    limiter: Arc<Limiter>,
    slots: Arc<Semaphore>,
}

impl MailboxLimit {
    pub fn new() -> Self {
        Self {
            limiter: Arc::new(Limiter::new(BUDGET)),
            slots: Arc::new(Semaphore::new(IN_FLIGHT)),
        }
    }
}

impl Default for MailboxLimit {
    fn default() -> Self {
        Self::new()
    }
}

pub(crate) struct Api {
    http: Http,
    token: Arc<dyn TokenSource>,
    gate: Gate,
    slots: Arc<Semaphore>,
    /// Where requests go instead of Graph: a test fake's origin (feature `fake` only).
    route: Option<Url>,
    /// The body limit of a delta page.
    pub(crate) page_limit: usize,
}

impl Api {
    pub(crate) fn new(
        token: Arc<dyn TokenSource>,
        route: Option<Url>,
        limit: &MailboxLimit,
    ) -> Result<Self> {
        // A fake's local server has no TLS.
        let http = Http::builder()
            .https_only(route.is_none())
            .build(Arc::clone(&limit.limiter), ErrorStatusHook(error::busy))
            .map_err(error::from_transport)?;
        Ok(Self {
            http,
            token,
            gate: Gate::default(),
            slots: Arc::clone(&limit.slots),
            route,
            page_limit: LARGE,
        })
    }

    /// `path` under the API root, each segment escaped: an id never changes the path.
    pub(crate) fn url(&self, segments: &[&str]) -> Url {
        let mut url = Url::parse(ROOT).expect("the Graph root is a URL");
        url.path_segments_mut()
            .expect("the Graph root is a base")
            .pop_if_empty()
            .extend(segments);
        url
    }

    /// One request, and once more with a new token after a 401. Every whole answer is `Ok`
    /// whatever its status, except a 401 after the refresh and a busy answer.
    pub(crate) async fn send(&self, request: &Request) -> Result<Answer> {
        let pass = self.gate.pass().await;
        let mut token = self.token.access_token().await?;
        for attempt in 0..2 {
            let answer = self.attempt(request, &token).await?;
            if !answer.refresh {
                return Ok(answer);
            }
            if attempt == 0 {
                token = self
                    .gate
                    .refresh(
                        pass,
                        || self.token.invalidate(&token),
                        || self.token.access_token(),
                    )
                    .await?;
                continue;
            }
            self.token.invalidate(&token);
        }
        Err(Error::Auth(
            "Microsoft Graph refused the sign-in: sign in again".into(),
        ))
    }

    /// The body of a success; the error for every other answer. A 3xx was not followed.
    pub(crate) async fn json(&self, request: &Request) -> Result<Value> {
        let answer = self.send(request).await?;
        if answer.is_success() {
            return serde_json::from_slice(&answer.body).map_err(|_| error::unreadable());
        }
        Err(self.failure(&answer, request.asked).await)
    }

    /// The error for an answer that is not a success. A send's answer over the body limit
    /// still maps by its status: `Server` would send the message again.
    pub(crate) async fn failure(&self, answer: &Answer, asked: Asked) -> Error {
        if answer.too_large && asked != Asked::Send {
            return error::too_large();
        }
        if answer.status.is_redirection() {
            return error::moved();
        }
        if answer.status == StatusCode::TOO_MANY_REQUESTS {
            self.http.limiter().slow_down().await;
        }
        error::from_status(answer.status, answer.busy, &answer.body, asked)
    }

    /// The body of the delta page at `url`. A page over the size limit is asked for again with
    /// half the events, down to 10 (`page_size` keeps the smaller size for the next pages); a
    /// page still over the limit is `Rejected`.
    pub(crate) async fn delta_body(&self, url: &Url, page_size: &mut u32) -> Result<Value> {
        match self.delta_page(url, page_size).await? {
            Ok(body) => Ok(body),
            Err(answer) => Err(self.failure(&answer, Asked::Delta).await),
        }
    }

    /// As [`Api::delta_body`], but a page that is not a success comes back as Graph's answer.
    pub(crate) async fn delta_page(
        &self,
        url: &Url,
        page_size: &mut u32,
    ) -> Result<std::result::Result<Value, Answer>> {
        loop {
            let request = Request {
                max: self.page_limit,
                page_size: Some(*page_size),
                ..Request::get(url.clone(), Asked::Delta)
            };
            let answer = self.send(&request).await?;
            if answer.too_large {
                if *page_size <= MIN_PAGE_SIZE {
                    return Err(error::page_too_large());
                }
                *page_size = (*page_size / 2).max(MIN_PAGE_SIZE);
                continue;
            }
            if !answer.is_success() {
                return Ok(Err(answer));
            }
            return serde_json::from_slice(&answer.body)
                .map(Ok)
                .map_err(|_| error::unreadable());
        }
    }

    async fn attempt(&self, request: &Request, token: &str) -> Result<Answer> {
        self.http.limiter().take(1, request.lane).await;
        let _slot = self
            .slots
            .acquire()
            .await
            .expect("the semaphore stays open");
        let mut prefer = String::from(r#"IdType="ImmutableId", outlook.timezone="UTC""#);
        if matches!(request.asked, Asked::Delta | Asked::Item) {
            prefer.push_str(r#", outlook.body-content-type="text""#);
        }
        if let Some(size) = request.page_size {
            prefer.push_str(&format!(", odata.maxpagesize={size}"));
        }
        let mut req = self
            .http
            .request(request.method.clone(), self.routed(&request.url))
            .bearer_auth(token)
            .header("Prefer", prefer);
        if let Some(etag) = &request.if_match {
            req = req.header(IF_MATCH, etag);
        }
        if let Some(body) = &request.body {
            req = match body {
                Body::Json(json) => req
                    .header(CONTENT_TYPE, "application/json")
                    .body(json.to_string()),
                Body::Mime(base64) => req.header(CONTENT_TYPE, "text/plain").body(base64.clone()),
                Body::Empty => req.body(Vec::new()),
            };
        } else if request.method == Method::POST {
            req = req.header(CONTENT_TYPE, "application/json").body("{}");
        }
        match self.http.send_limited(req, None, request.max).await {
            // Busy or refused by its headers, but cut: Graph may still have taken the message.
            Ok(answer) if request.asked == Asked::Send && answer.cut => Err(Error::SendUnconfirmed),
            Ok(answer) => Ok(answer),
            // Graph took the message: only the rest of its answer was lost.
            Err(Transport::Cut {
                status: Some(status),
                ..
            }) if request.asked == Asked::Send && status.is_success() => Ok(Answer {
                status,
                headers: HeaderMap::new(),
                body: Vec::new(),
                busy: None,
                refresh: false,
                too_large: false,
                cut: true,
            }),
            Err(err) if request.asked == Asked::Send => Err(error::from_send_transport(err)),
            Err(err) => Err(error::from_transport(err)),
        }
    }

    /// One byte range of an attachment upload session (`PUT` on its `uploadUrl`, HB-247). The
    /// URL is pre-authenticated: no token goes with it. The mailbox's limits hold it as any
    /// other request.
    pub(crate) async fn upload(
        &self,
        url: &Url,
        from: usize,
        total: usize,
        bytes: Vec<u8>,
    ) -> Result<Answer> {
        self.http.limiter().take(1, Lane::Now).await;
        let _slot = self
            .slots
            .acquire()
            .await
            .expect("the semaphore stays open");
        let last = from + bytes.len() - 1;
        let req = self
            .http
            .request(Method::PUT, self.routed(url))
            .header(CONTENT_TYPE, "application/octet-stream")
            .header(CONTENT_RANGE, format!("bytes {from}-{last}/{total}"))
            .body(bytes);
        self.http
            .send_limited(req, None, SMALL)
            .await
            .map_err(error::from_transport)
    }

    /// Where the request goes: Graph, or a test fake. `Http` sends HTTPS only (not to a fake)
    /// and follows a redirect only on the same origin, scheme included.
    fn routed(&self, url: &Url) -> Url {
        let Some(route) = &self.route else {
            return url.clone();
        };
        let mut routed = route.clone();
        routed.set_path(url.path());
        routed.set_query(url.query());
        routed
    }
}

/// A link Graph sent (`@odata.nextLink`, `@odata.deltaLink`), if it stays under the API root:
/// HTTPS, Graph's host and port, `/v1.0/`. Any other link would carry the token elsewhere.
pub(crate) fn graph_link(link: &str) -> Option<Url> {
    let url = Url::parse(link).ok()?;
    let root = Url::parse(ROOT).expect("the Graph root is a URL");
    let on_root = url.scheme() == root.scheme()
        && url.host_str() == root.host_str()
        && url.port_or_known_default() == root.port_or_known_default()
        && url.username().is_empty()
        && url.password().is_none()
        && url.path().starts_with(root.path());
    on_root.then_some(url)
}

/// The hosts Microsoft documents for an attachment session's `uploadUrl`: "the
/// `https://outlook.office.com` domain"
/// (https://learn.microsoft.com/en-us/graph/outlook-large-attachments and
/// https://learn.microsoft.com/en-us/graph/api/attachment-createuploadsession, checked
/// 2026-11-20). The national clouds are not documented, and this app uses only the global
/// Graph.
const UPLOAD_HOSTS: &[&str] = &["outlook.office.com"];

/// An attachment session's `uploadUrl`, if it is where Microsoft documents it: HTTPS on an
/// [`UPLOAD_HOSTS`] host, default port, no user. The file's bytes go nowhere else.
pub(crate) fn upload_link(link: &str) -> Option<Url> {
    let url = Url::parse(link).ok()?;
    let on_outlook = url.scheme() == "https"
        && url
            .host_str()
            .is_some_and(|h| UPLOAD_HOSTS.iter().any(|ok| h.eq_ignore_ascii_case(ok)))
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none();
    on_outlook.then_some(url)
}

/// A page link of a `calendarView/delta` read: under Graph's root, as [`graph_link`], and on a
/// `…/calendarView/delta` path, so a stored cursor or a sent link cannot point the token at
/// another API (mail, files) whose answer would be read as a delta page.
pub(crate) fn delta_link(link: &str) -> Option<Url> {
    const DELTA: &str = "/calendarView/delta";
    let url = graph_link(link)?;
    let path = url.path();
    let on_delta = path.len() > DELTA.len()
        && path
            .get(path.len() - DELTA.len()..)
            .is_some_and(|end| end.eq_ignore_ascii_case(DELTA));
    on_delta.then_some(url)
}

/// A page link of a mail folder's `messages/delta` read and the folder's id: under Graph's
/// root, as [`graph_link`], and exactly `/v1.0/me/mailFolders/{id}/messages/delta` or
/// `/v1.0/me/mailFolders('{id}')/messages/delta` (the form Microsoft's samples show), so a
/// stored cursor or a sent link cannot point the token at another API.
pub(crate) fn mail_delta_link(link: &str) -> Option<(Url, String)> {
    let url = graph_link(link)?;
    let segments: Vec<&str> = url.path_segments()?.collect();
    let is = |segment: &str, name: &str| segment.eq_ignore_ascii_case(name);
    let (head, tail) = segments.split_at_checked(2)?;
    let (folder, tail) = tail.split_at_checked(tail.len().checked_sub(2)?)?;
    let on_delta =
        is(head[0], "v1.0") && is(head[1], "me") && is(tail[0], "messages") && is(tail[1], "delta");
    let id = mail_folder_id(folder)?;
    on_delta.then_some((url, id))
}

/// A page link of a mail folder's `messages` list and the folder's id: under Graph's root,
/// as [`graph_link`], and exactly `/v1.0/me/mailFolders/{id}/messages` or
/// `/v1.0/me/mailFolders('{id}')/messages`.
pub(crate) fn mail_messages_link(link: &str) -> Option<(Url, String)> {
    let url = graph_link(link)?;
    let segments: Vec<&str> = url.path_segments()?.collect();
    let is = |segment: &str, name: &str| segment.eq_ignore_ascii_case(name);
    let (head, tail) = segments.split_at_checked(2)?;
    let (folder, tail) = tail.split_at_checked(tail.len().checked_sub(1)?)?;
    let on_messages = is(head[0], "v1.0") && is(head[1], "me") && is(tail[0], "messages");
    let id = mail_folder_id(folder)?;
    on_messages.then_some((url, id))
}

fn mail_folder_id(folder: &[&str]) -> Option<String> {
    let id = match folder {
        [name, id] if name.eq_ignore_ascii_case("mailFolders") => percent_decoded(id)?,
        [key] => folder_key(&percent_decoded(key)?)?,
        _ => return None,
    };
    (!id.is_empty()).then_some(id)
}

/// The id in an OData key segment `mailFolders('{id}')`, any case; a quote in the id is
/// doubled.
fn folder_key(segment: &str) -> Option<String> {
    let (name, rest) = segment.split_at_checked("mailFolders".len())?;
    let quoted = rest.strip_prefix("('")?.strip_suffix("')")?;
    let paired = !quoted.replace("''", "").contains('\'');
    (name.eq_ignore_ascii_case("mailFolders") && paired).then(|| quoted.replace("''", "'"))
}

/// A path segment with its `%XX` escapes undone; `None` when that is not UTF-8.
fn percent_decoded(segment: &str) -> Option<String> {
    let bytes = segment.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match (bytes[i], bytes.get(i + 1), bytes.get(i + 2)) {
            (b'%', Some(&h), Some(&l)) if hex(h).is_some() && hex(l).is_some() => {
                out.push((hex(h)? * 16 + hex(l)?) as u8);
                i += 3;
            }
            (b, _, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_link_under_the_graph_root_is_followed() {
        let ok = "https://graph.microsoft.com/v1.0/me/calendarView/delta?$skiptoken=a";
        assert!(graph_link(ok).is_some());
        for bad in [
            "http://graph.microsoft.com/v1.0/me/events",
            "https://graph.microsoft.com.example.com/v1.0/me/events",
            "https://graph.microsoft.com:8443/v1.0/me/events",
            "https://user@graph.microsoft.com/v1.0/me/events",
            "https://graph.microsoft.com/beta/me/events",
            "https://example.com/v1.0/me/events",
            "/v1.0/me/events",
        ] {
            assert!(graph_link(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn an_upload_goes_only_to_the_documented_outlook_host() {
        for ok in [
            "https://outlook.office.com/api/v2.0/me/messages/m/AttachmentSessions/s?authtoken=t",
            "https://OUTLOOK.Office.com:443/api/v2.0/me/messages/m/AttachmentSessions/s",
        ] {
            assert!(upload_link(ok).is_some(), "{ok}");
        }
        for bad in [
            "http://outlook.office.com/api/v2.0/s",
            "https://outlook.office.com.evil.example/api/v2.0/s",
            "https://outlook.office.com@evil.example/api/v2.0/s",
            "https://evil.example/outlook.office.com/api/v2.0/s",
            "https://outlook.office.com:8443/api/v2.0/s",
            "https://user:pw@outlook.office.com/api/v2.0/s",
            "https://user@outlook.office.com/api/v2.0/s",
            "https://outlook.office.com./api/v2.0/s",
            "https://xn--outlook-office-com.example/api/v2.0/s",
            "https://outlook.office365.com/api/v2.0/s",
            "https://graph.microsoft.com/v1.0/me/messages/m",
            "//outlook.office.com/api/v2.0/s",
            "/api/v2.0/me/messages/m/AttachmentSessions/s",
        ] {
            assert!(upload_link(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn only_a_calendar_view_delta_link_is_a_delta_page() {
        for ok in [
            "https://graph.microsoft.com/v1.0/me/calendarView/delta?$skiptoken=a",
            "https://graph.microsoft.com/v1.0/me/calendars/c1/calendarView/delta?$deltatoken=b",
        ] {
            assert!(delta_link(ok).is_some(), "{ok}");
        }
        for bad in [
            "https://graph.microsoft.com/v1.0/me/messages?$skiptoken=a",
            "https://graph.microsoft.com/v1.0/me/calendarView/delta/../../messages?x=1",
            "https://graph.microsoft.com/v1.0/me/calendarView/deltas?x=1",
            "https://graph.microsoft.com/v1.0/me/drive/root/calendarView/delta.json",
            "https://graph.microsoft.com/beta/me/calendarView/delta?x=1",
            "https://example.com/v1.0/me/calendarView/delta?x=1",
        ] {
            assert!(delta_link(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn only_a_mail_folder_delta_link_is_a_mail_page() {
        // The first six are Microsoft's own samples (delta-query-messages, checked 2026-11-20).
        for (ok, folder) in [
            (
                "https://graph.microsoft.com/v1.0/me/mailfolders('AQMkADNkNAAAgEMAAAA')/messages/delta?$skiptoken=GwcBoTmPuoTQWfcsAbkYM",
                "AQMkADNkNAAAgEMAAAA",
            ),
            (
                "https://graph.microsoft.com/v1.0/me/mailfolders('AQMkADNkNAAAgEMAAAA')/messages/delta?$deltatoken=GwcBoTmPuoGNlgXgF1nyUNMXY",
                "AQMkADNkNAAAgEMAAAA",
            ),
            (
                "https://graph.microsoft.com/v1.0/me/mailfolders/AQMkADNkNAAAgEMAAAA/messages/delta?$skiptoken=GwcBoTmPuoTQWfcsAbkYM",
                "AQMkADNkNAAAgEMAAAA",
            ),
            (
                "https://graph.microsoft.com/v1.0/me/mailFolders/AQMkADNkNAAAgEMAAAA/messages/delta?$skiptoken=GwcBoTmPKILK4jLH7mAd1lLU",
                "AQMkADNkNAAAgEMAAAA",
            ),
            (
                "https://graph.microsoft.com/v1.0/me/mailFolders/AAMkAGUwNc4LTMzAAA=/messages/delta?$skiptoken=EPuhZPRDHo-r3EBfscYE444fuGSBRV1eXex3JZkLzT9fRM",
                "AAMkAGUwNc4LTMzAAA=",
            ),
            (
                "https://graph.microsoft.com/v1.0/me/mailFolders/AAMkAGUwNc4LTMzAAA=/messages/delta?$deltatoken=P4lmXpjPRrjB6haAQ_37roqIbjXe66KoV7SMlLH--Jgi8",
                "AAMkAGUwNc4LTMzAAA=",
            ),
            (
                "https://graph.microsoft.com/v1.0/me/MAILFOLDERS('a''b')/messages/delta",
                "a'b",
            ),
            (
                "https://graph.microsoft.com/v1.0/me/mailFolders%28%27AQMk%2Fx%27%29/messages/delta",
                "AQMk/x",
            ),
            (
                "https://graph.microsoft.com/v1.0/me/mailFolders/AQMk%2Fx/messages/delta",
                "AQMk/x",
            ),
        ] {
            assert_eq!(
                mail_delta_link(ok).map(|(_, f)| f).as_deref(),
                Some(folder),
                "{ok}"
            );
        }
        for bad in [
            "https://graph.microsoft.com/v1.0/me/calendarView/delta?$skiptoken=a",
            "https://graph.microsoft.com/v1.0/me/mailFolders//messages/delta",
            "https://graph.microsoft.com/v1.0/me/mailFolders/a/b/messages/delta",
            "https://graph.microsoft.com/v1.0/me/mailFolders/a/messages/delta/x",
            "https://graph.microsoft.com/v1.0/me/messages/delta",
            "https://graph.microsoft.com/v1.0/me/drive/a/messages/delta",
            "https://graph.microsoft.com/beta/me/mailFolders/a/messages/delta",
            "https://example.com/v1.0/me/mailFolders/a/messages/delta",
            "https://example.com/v1.0/me/mailfolders('a')/messages/delta",
            "https://graph.microsoft.com/v1.0/me/mailfolders('')/messages/delta",
            "https://graph.microsoft.com/v1.0/me/mailfolders('a')x('b')/messages/delta",
            "https://graph.microsoft.com/v1.0/me/mailfolders('a/messages/delta",
            "https://graph.microsoft.com/v1.0/me/contactFolders('a')/messages/delta",
            "https://graph.microsoft.com/v1.0/me/mailfolders('a')/childFolders/messages/delta",
            "https://graph.microsoft.com/v1.0/users/x/mailfolders('a')/messages/delta",
        ] {
            assert!(mail_delta_link(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn only_a_mail_folder_messages_link_is_a_folder_page() {
        for (ok, folder) in [
            (
                "https://graph.microsoft.com/v1.0/me/mailFolders/AQMkADNk/messages?$skip=50",
                "AQMkADNk",
            ),
            (
                "https://graph.microsoft.com/v1.0/me/mailfolders('AQMkADNk')/messages?$skip=50",
                "AQMkADNk",
            ),
            (
                "https://graph.microsoft.com/v1.0/me/MAILFOLDERS('a''b')/messages",
                "a'b",
            ),
            (
                "https://graph.microsoft.com/v1.0/me/mailFolders/AQMk%2Fx/messages?$top=10",
                "AQMk/x",
            ),
        ] {
            assert_eq!(
                mail_messages_link(ok).map(|(_, f)| f).as_deref(),
                Some(folder),
                "{ok}"
            );
        }
        for bad in [
            "https://graph.microsoft.com/v1.0/me/mailFolders/a/messages/delta?$skiptoken=x",
            "https://graph.microsoft.com/v1.0/me/mailFolders/a/childFolders",
            "https://graph.microsoft.com/v1.0/me/messages?$skip=50",
            "https://graph.microsoft.com/v1.0/me/mailFolders//messages",
            "https://graph.microsoft.com/v1.0/me/mailfolders('')/messages",
            "https://graph.microsoft.com/v1.0/users/x/mailFolders/a/messages",
            "https://graph.microsoft.com/beta/me/mailFolders/a/messages",
            "https://example.com/v1.0/me/mailFolders/a/messages",
            "http://graph.microsoft.com/v1.0/me/mailFolders/a/messages",
        ] {
            assert!(mail_messages_link(bad).is_none(), "{bad}");
        }
    }

    struct NoToken;

    impl TokenSource for NoToken {
        fn access_token(
            &self,
        ) -> hyperbox_core::contract::BoxFuture<'_, hyperbox_core::contract::Result<String>>
        {
            Box::pin(async { Ok(String::new()) })
        }
        fn invalidate(&self, _: &str) {}
    }

    #[test]
    fn an_id_stays_one_path_segment() {
        let api = Api::new(Arc::new(NoToken), None, &MailboxLimit::new()).unwrap();
        let url = api.url(&["me", "events", "AAMk/../../x?y#z"]);
        assert_eq!(
            url.as_str(),
            "https://graph.microsoft.com/v1.0/me/events/AAMk%2F..%2F..%2Fx%3Fy%23z"
        );
    }

    #[tokio::test]
    async fn only_https_goes_out() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let plain = Url::parse(&format!(
            "http://{}/v1.0/me/calendars",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        let api = Api::new(Arc::new(NoToken), None, &MailboxLimit::new()).unwrap();

        let err = api
            .send(&Request::get(plain, Asked::Read))
            .await
            .unwrap_err();

        assert!(matches!(&err, Error::Invalid(_)), "{err:?}");
        assert!(listener.accept().is_err(), "a connection was made");
    }
}
