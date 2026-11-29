//! A fake Gmail (wiremock) that enforces Google's 2026 per-user quota with
//! `hyperbox_net::fake::Ledger`: 6,000 units in any minute, with the 2026-05-01 costs
//! (developers.google.com/workspace/gmail/api/reference/quota).
//! A first sync of 10,000 Messages runs against it under paused tokio time.
//!
//! The fake runs on its own thread and cannot see the test's paused clock, so the token says
//! when each request left: the token source gives `t<ms>`, the tokio time it was asked at, which
//! is just after the request took its quota units.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hyperbox_core::contract::source::{Change, MailSource, Priority, TokenSource};
use hyperbox_core::contract::{BoxFuture, Result};
use serde_json::json;
use tokio::time::Instant;
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use crate::GmailSource;

const LIMIT: u64 = 6_000;
const MINUTE: Duration = Duration::from_secs(60);

/// Gives a token that holds the tokio time in ms since `start`.
struct ClockToken {
    start: Instant,
}

impl TokenSource for ClockToken {
    fn access_token(&self) -> BoxFuture<'_, Result<String>> {
        let ms = self.start.elapsed().as_millis();
        Box::pin(async move { Ok(format!("t{ms}")) })
    }

    fn invalidate(&self, _: &str) {}
}

/// Google's per-user quota, and what the tests look at.
struct Ledger {
    quota: hyperbox_net::fake::Ledger,
    bodies: u64,
    /// When each whole message (`format=raw`) left, by its id: just after its quota units.
    raw_sent: HashMap<String, u64>,
}

impl Default for Ledger {
    fn default() -> Self {
        Self {
            quota: hyperbox_net::fake::Ledger::new(LIMIT, MINUTE),
            bodies: 0,
            raw_sent: HashMap::new(),
        }
    }
}

/// The fake mailbox: `total` Messages `m0` (newest) … `m<total-1>`.
struct FakeGmail {
    total: usize,
    ledger: Arc<Mutex<Ledger>>,
}

/// Google's 2026 cost of a request.
fn cost(path: &str, format: Option<&str>) -> u64 {
    let rest = path.trim_start_matches("/gmail/v1/users/me/");
    match rest.split('/').collect::<Vec<_>>()[..] {
        ["profile"] | ["labels"] => 1,
        ["messages"] => 5,
        ["history"] => 2,
        ["messages", _] if matches!(format, Some("raw" | "full")) => 60,
        ["messages", _] => 20,
        ["messages", _, "attachments", _] => 20,
        _ => 60,
    }
}

impl Respond for FakeGmail {
    fn respond(&self, req: &Request) -> ResponseTemplate {
        let query = |key: &str| {
            req.url
                .query_pairs()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.into_owned())
        };
        let at: u64 = req
            .headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer t"))
            .and_then(|ms| ms.parse().ok())
            .expect("a clock token");
        let path = req.url.path();
        let format = query("format");
        let cost = cost(path, format.as_deref());
        {
            let mut ledger = self.ledger.lock().unwrap();
            if !ledger.quota.spend(at, cost) {
                return ResponseTemplate::new(429).set_body_json(json!({"error": {
                    "code": 429,
                    "message": "Quota exceeded for quota metric 'Queries' and limit 'Units per minute per user'",
                    "errors": [{"reason": "rateLimitExceeded"}],
                }}));
            }
            if cost == 60 {
                ledger.bodies += 1;
            }
            if format.as_deref() == Some("raw") {
                let id = path.rsplit('/').next().unwrap_or_default().to_owned();
                ledger.raw_sent.insert(id, at);
            }
        }
        let rest = path.trim_start_matches("/gmail/v1/users/me/");
        let body = match rest.split('/').collect::<Vec<_>>()[..] {
            ["profile"] => json!({"historyId": "5000", "emailAddress": "me@example.com"}),
            ["labels"] => json!({"labels":[{"id":"INBOX","name":"INBOX"}]}),
            ["messages"] => {
                let from: usize = query("pageToken").map_or(0, |p| p.parse().unwrap());
                let max: usize = query("maxResults").unwrap().parse().unwrap();
                let to = (from + max).min(self.total);
                let ids: Vec<_> = (from..to).map(|n| json!({"id": format!("m{n}")})).collect();
                let mut page = json!({"messages": ids, "resultSizeEstimate": self.total});
                if to < self.total {
                    page["nextPageToken"] = json!(to.to_string());
                }
                page
            }
            ["messages", id] if format.as_deref() == Some("raw") => json!({
                "id": id,
                "raw": "RnJvbTogbGluYUBleGFtcGxlLmNvbQ0KDQpHYXRlIGNoYW5nZQ0K",
            }),
            ["messages", id] if format.as_deref() == Some("full") => json!({
                "id": id,
                "payload": {"mimeType": "multipart/mixed", "parts": [{
                    "partId": "1",
                    "mimeType": "application/pdf",
                    "body": {"size": 4, "attachmentId": "a1"},
                }]},
            }),
            ["messages", _, "attachments", _] => json!({"size": 4, "data": "ZmlsZQ"}),
            ["messages", id] => json!({
                "id": id,
                "threadId": id,
                "labelIds": ["INBOX"],
                "snippet": "Gate change",
                "internalDate": "1762851600000",
                "sizeEstimate": 2048,
                "payload": {"mimeType": "text/plain", "headers": [
                    {"name": "From", "value": "Lina Haddad <lina@example.com>"},
                    {"name": "Subject", "value": format!("Message {id}")},
                    {"name": "Message-ID", "value": format!("<{id}@example.com>")},
                ]},
            }),
            _ => return ResponseTemplate::new(404),
        };
        ResponseTemplate::new(200).set_body_json(body)
    }
}

#[tokio::test(start_paused = true)]
async fn a_first_sync_of_10000_messages_stays_within_the_quota() {
    const TOTAL: usize = 10_000;
    let server = MockServer::start().await;
    let ledger = Arc::new(Mutex::new(Ledger::default()));
    Mock::given(wiremock::matchers::any())
        .respond_with(FakeGmail {
            total: TOTAL,
            ledger: Arc::clone(&ledger),
        })
        .mount(&server)
        .await;
    let start = Instant::now();
    let gmail = GmailSource::new(Arc::new(ClockToken { start }), &server.uri()).unwrap();

    let mut cursor = None;
    let mut summaries = 0;
    let mut pages = 0;
    loop {
        // The sync engine asks for 200 per call.
        let page = gmail
            .sync(cursor.as_ref(), 200)
            .await
            .expect("no quota error");
        summaries += page
            .changes
            .iter()
            .filter(|c| matches!(c, Change::Summary(_)))
            .count();
        pages += 1;
        cursor = Some(page.cursor);
        if !page.more {
            break;
        }
    }

    let ledger = ledger.lock().unwrap();
    assert_eq!(
        ledger.quota.refused(),
        0,
        "requests over 6,000 units a minute"
    );
    assert_eq!(ledger.bodies, 0, "a first sync downloads no body");
    assert_eq!(summaries, TOTAL);
    // 10,000 × 20 units, a list per page, the labels and the profile, at 80 units a second.
    let units = ledger.quota.spent();
    assert_eq!(units, TOTAL as u64 * 20 + pages * 5 + 2);
    let minutes = start.elapsed().as_secs_f64() / 60.0;
    assert!(
        (40.0..45.0).contains(&minutes),
        "{minutes:.1} minutes for {units} units"
    );
}

/// HB-150, the worst case: a long first sync, the open folder's bodies downloading ahead, files
/// downloading ahead, and a person who opens messages meanwhile. A download ahead of need never
/// waits for quota units (it would hold its body, and a person who opens that message would
/// wait behind the whole sync), and each opened body arrives at once.
#[tokio::test(start_paused = true)]
async fn opened_bodies_go_first_during_a_first_sync_and_downloads_ahead() {
    const TOTAL: usize = 2_000;
    let server = MockServer::start().await;
    let ledger = Arc::new(Mutex::new(Ledger::default()));
    Mock::given(wiremock::matchers::any())
        .respond_with(FakeGmail {
            total: TOTAL,
            ledger: Arc::clone(&ledger),
        })
        .mount(&server)
        .await;
    let start = Instant::now();
    let gmail = GmailSource::new(Arc::new(ClockToken { start }), &server.uri()).unwrap();
    let synced = AtomicBool::new(false);

    let sync = async {
        let mut cursor = None;
        loop {
            let page = gmail.sync(cursor.as_ref(), 200).await.unwrap();
            cursor = Some(page.cursor);
            if !page.more {
                break;
            }
        }
        synced.store(true, Ordering::SeqCst);
    };
    let ms = || start.elapsed().as_millis() as u64;
    // As the engine does: ask, and when the source cannot start now, wait 200 ms to 2 s. The
    // engine holds the body's claim during each ask.
    let bodies_ahead = async {
        let mut asked = HashMap::new();
        let mut pause = Duration::from_millis(200);
        let mut n = 100;
        while !synced.load(Ordering::SeqCst) {
            let id = format!("m{n}");
            let at = ms();
            if gmail.try_prefetch_body(&id).await.unwrap().is_some() {
                asked.insert(id, at);
                n += 1;
                pause = Duration::from_millis(200);
            } else {
                tokio::time::sleep(pause).await;
                pause = (pause * 2).min(Duration::from_secs(2));
            }
        }
        asked
    };
    let files_ahead = async {
        let mut n = 500;
        while !synced.load(Ordering::SeqCst) {
            let got = gmail
                .fetch_attachment(&format!("m{n}"), "1", Priority::Background, &|_, _| {})
                .await
                .unwrap();
            assert_eq!(got.as_deref(), Some(&b"file"[..]));
            n += 1;
        }
    };
    let person = async {
        let mut asked = HashMap::new();
        for round in 0..4 {
            tokio::time::sleep(Duration::from_secs(10)).await;
            let mut open = |n: usize| {
                let id = format!("m{}", 1000 + round * 4 + n);
                asked.insert(id.clone(), ms());
                let gmail = &gmail;
                async move { gmail.body(&id).await.unwrap() }
            };
            let bodies = (open(0), open(1), open(2), open(3));
            tokio::join!(bodies.0, bodies.1, bodies.2, bodies.3);
        }
        asked
    };
    let ((), ahead, (), opened) = tokio::join!(sync, bodies_ahead, files_ahead, person);

    let ledger = ledger.lock().unwrap();
    let waits = |asked: &HashMap<String, u64>| {
        let mut waits: Vec<u64> = asked
            .iter()
            .map(|(id, at)| ledger.raw_sent[id] - at)
            .collect();
        waits.sort_unstable();
        waits
    };
    assert!(!ahead.is_empty() && opened.len() == 16);
    assert_eq!(
        waits(&ahead).last(),
        Some(&0),
        "a body ahead of need waited for units"
    );
    // Four opened at once spend 240 units into debt: the last waits for them at 80 a second,
    // not for the sync.
    let opened = waits(&opened);
    assert!(opened[15] <= 3_000, "{opened:?}");
    assert_eq!(ledger.quota.refused(), 0);
}
