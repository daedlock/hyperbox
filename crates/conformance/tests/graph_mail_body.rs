//! `GraphMail` bodies and attachments (P-26c) on the fake Graph mail service: the MIME of
//! `$value` reaches the parser byte for byte (hostile bytes too), attachments by their part
//! path, the size limit, the error kinds, and the automated-mail headers of the sync (and the
//! sync without them when Graph refuses the field).
use std::collections::BTreeSet;

use hyperbox_conformance::gmail::FakeToken;
use hyperbox_conformance::graph_mail::{CLIENTS, FakeFolder, FakeGraphMail, INBOX, SENT, TOKEN};
use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::AccountId;
use hyperbox_core::contract::source::{Change, MailSource, Priority, SyncCursor};
use hyperbox_graph::{GraphMail, MailboxLimit};
use serde_json::json;

fn source(fake: &FakeGraphMail) -> GraphMail {
    GraphMail::routed(FakeToken::new(TOKEN), &fake.uri(), &MailboxLimit::new()).unwrap()
}

const PDF: &[u8] = b"%PDF-1.4\n% Hyperbox test file\n";

/// A message with a text and an HTML body, a PDF, a text file and a forwarded message.
fn mime() -> Vec<u8> {
    let pdf = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, PDF);
    format!(
        "From: Lina Haddad <lina@example.com>\r\n\
         To: Sam <sam@example.com>\r\n\
         Subject: Tickets\r\n\
         Date: Fri, 20 Nov 2026 09:00:00 +0000\r\n\
         Message-ID: <tickets@example.com>\r\n\
         MIME-Version: 1.0\r\n\
         Content-Type: multipart/mixed; boundary=\"m\"\r\n\r\n\
         --m\r\n\
         Content-Type: multipart/alternative; boundary=\"a\"\r\n\r\n\
         --a\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\r\n\
         The tickets are attached.\r\n\
         --a\r\n\
         Content-Type: text/html; charset=utf-8\r\n\r\n\
         <p>The tickets are attached.</p>\r\n\
         --a--\r\n\
         --m\r\n\
         Content-Type: application/pdf; name=\"tickets.pdf\"\r\n\
         Content-Disposition: attachment; filename=\"tickets.pdf\"\r\n\
         Content-Transfer-Encoding: base64\r\n\r\n\
         {pdf}\r\n\
         --m\r\n\
         Content-Type: text/plain; charset=utf-8; name=\"notes.txt\"\r\n\
         Content-Disposition: attachment; filename=\"notes.txt\"\r\n\
         Content-Transfer-Encoding: quoted-printable\r\n\r\n\
         Room 412=3D late.\r\n\
         --m\r\n\
         Content-Type: message/rfc822\r\n\
         Content-Disposition: attachment\r\n\r\n\
         From: Rami <rami@example.com>\r\n\
         Subject: Old plan\r\n\r\n\
         The old plan.\r\n\
         --m--\r\n"
    )
    .into_bytes()
}

#[tokio::test]
async fn a_body_is_the_mime_of_value_byte_for_byte() {
    let fake = FakeGraphMail::start().await;
    fake.deliver(INBOX, "m1", "Tickets", "2026-11-20T09:00:00Z");
    fake.set_mime("m1", &mime());
    let mail = source(&fake);

    assert_eq!(mail.body("m1").await.unwrap(), mime());
    assert_eq!(mail.prefetch_body("m1").await.unwrap(), mime());
    assert_eq!(mail.try_prefetch_body("m1").await.unwrap(), Some(mime()));

    let seen = fake.take_seen();
    assert_eq!(seen.len(), 3);
    for request in &seen {
        assert_eq!(request.method, "GET");
        assert_eq!(request.path, "/v1.0/me/messages/m1/$value");
        assert!(request.prefer.contains(r#"IdType="ImmutableId""#));
    }

    let (meta, body) = hyperbox_mime::parse(&mime(), AccountId(1), "m1", None).unwrap();
    assert_eq!(meta.subject, "Tickets");
    assert_eq!(
        body.text.as_deref().map(str::trim),
        Some("The tickets are attached.")
    );
    let names: Vec<&str> = meta.attachments.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["tickets.pdf", "notes.txt", "Old plan.eml"]);
}

#[tokio::test]
async fn an_attachment_is_its_part_of_the_mime_decoded() {
    let fake = FakeGraphMail::start().await;
    fake.deliver(INBOX, "m1", "Tickets", "2026-11-20T09:00:00Z");
    fake.set_mime("m1", &mime());
    let mail = source(&fake);
    let (meta, _) = hyperbox_mime::parse(&mime(), AccountId(1), "m1", None).unwrap();

    let parts: Vec<&str> = meta.attachments.iter().map(|a| a.part.as_str()).collect();
    assert_eq!(parts, ["2", "3", "4"]);
    assert_eq!(mail.attachment("m1", "2").await.unwrap(), PDF);
    assert_eq!(
        mail.attachment("m1", "3").await.unwrap(),
        b"Room 412= late."
    );
    let forwarded = mail.attachment("m1", "4").await.unwrap();
    assert!(forwarded.starts_with(b"From: Rami <rami@example.com>\r\n"));
    for a in &meta.attachments {
        let bytes = mail.attachment("m1", &a.part).await.unwrap();
        assert_eq!(bytes.len() as u64, a.size, "{}", a.part);
    }

    let heard = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let told = heard.clone();
    let progress = move |n: u64, of: u64| told.lock().unwrap().push((n, of));
    let got = mail
        .fetch_attachment("m1", "2", Priority::Background, &progress)
        .await
        .unwrap();
    assert_eq!(got.as_deref(), Some(PDF));
    assert_eq!(
        *heard.lock().unwrap(),
        [(PDF.len() as u64, PDF.len() as u64)]
    );

    // A container has no bytes of its own; a path with no part is not found.
    for part in ["1", "", "5", "2.1", "0", "x"] {
        let err = mail.attachment("m1", part).await.unwrap_err();
        assert!(matches!(err, Error::NotFound(_)), "{part:?}: {err:?}");
    }
}

/// xorshift64*, seeded: a failure repeats.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// Graph's bytes are untrusted: mangled, cut and random MIME comes back unchanged and goes
/// through the parser and the part search without a panic. Few rounds: each request waits
/// for the mailbox's limiter; `hyperbox-mime`'s fuzz tests take many more inputs offline.
#[tokio::test]
async fn hostile_mime_reaches_the_parser_unchanged_and_never_panics() {
    let fake = FakeGraphMail::start().await;
    fake.deliver(INBOX, "m1", "Tickets", "2026-11-20T09:00:00Z");
    let mail = source(&fake);
    let good = mime();
    let mut rng = Rng(0x5eed_0257);
    for round in 0..60 {
        let mut bytes = good.clone();
        match round % 3 {
            0 => {
                for _ in 0..1 + rng.below(16) {
                    let at = rng.below(bytes.len());
                    match rng.below(3) {
                        0 => bytes[at] = rng.next() as u8,
                        1 => {
                            bytes.remove(at);
                        }
                        _ => bytes.insert(at, b"\r\n:<>=?\"-;\\\0\xff"[rng.below(13)]),
                    }
                }
            }
            1 => bytes.truncate(rng.below(bytes.len())),
            _ => bytes = (0..rng.below(4_096)).map(|_| rng.next() as u8).collect(),
        }
        fake.set_mime("m1", &bytes);
        assert_eq!(mail.body("m1").await.unwrap(), bytes, "round {round}");
        if let Ok((meta, _)) = hyperbox_mime::parse(&bytes, AccountId(1), "m1", None) {
            for a in &meta.attachments {
                match mail.attachment("m1", &a.part).await {
                    Ok(_) | Err(Error::NotFound(_)) => {}
                    Err(e) => panic!("round {round}, part {}: {e:?}", a.part),
                }
            }
        }
        for part in ["1", "2", "4", "1.2"] {
            hyperbox_mime::part(&bytes, part);
        }
        if round % 4 == 0 {
            match mail.attachment("m1", "2").await {
                Ok(_) | Err(Error::NotFound(_)) => {}
                Err(e) => panic!("round {round}, part 2: {e:?}"),
            }
        }
    }
}

#[tokio::test]
async fn a_message_over_the_limit_is_refused_and_never_retried() {
    let fake = FakeGraphMail::start().await;
    fake.deliver(INBOX, "big", "Big", "2026-11-20T09:00:00Z");
    fake.deliver(INBOX, "ok", "Large but fine", "2026-11-20T09:00:00Z");
    let limit = 64 << 20;
    let mut big = mime();
    big.resize(limit + 1, b'a');
    fake.set_mime("big", &big);
    let mut fine = mime();
    fine.resize(8 << 20, b'a');
    fake.set_mime("ok", &fine);
    let mail = source(&fake);

    let err = mail.body("big").await.unwrap_err();
    assert!(matches!(err, Error::Rejected(_)), "{err:?}");
    let err = mail.attachment("big", "2").await.unwrap_err();
    assert!(matches!(err, Error::Rejected(_)), "{err:?}");
    // One request each: a refusal is final, nothing asks again.
    assert_eq!(fake.take_seen().len(), 2);

    assert_eq!(mail.body("ok").await.unwrap().len(), 8 << 20);
}

#[tokio::test]
async fn only_graphs_item_not_found_says_a_message_is_gone() {
    let fake = FakeGraphMail::start().await;
    fake.deliver(INBOX, "m1", "Tickets", "2026-11-20T09:00:00Z");
    fake.deliver(INBOX, "m2", "Old", "2026-11-19T09:00:00Z");
    fake.delete("m2");
    let mail = source(&fake);

    let err = mail.body("m2").await.unwrap_err();
    assert!(matches!(err, Error::NotFound(_)), "{err:?}");
    let err = mail.attachment("m2", "2").await.unwrap_err();
    assert!(matches!(err, Error::NotFound(_)), "{err:?}");

    // A 404 with another code does not say the message is gone: a later try can work.
    fake.fault(404, None, Some("MailboxNotEnabledForRESTAPI"));
    let err = mail.body("m1").await.unwrap_err();
    assert!(matches!(err, Error::Server { .. }), "{err:?}");
    fake.fault(429, Some("1"), Some("ApplicationThrottled"));
    let err = mail.body("m1").await.unwrap_err();
    assert!(
        matches!(
            err,
            Error::Server {
                retry_after: Some(1),
                ..
            }
        ),
        "{err:?}"
    );
    fake.fault(403, None, Some("ErrorAccessDenied"));
    let err = mail.body("m1").await.unwrap_err();
    assert!(matches!(err, Error::Rejected(_)), "{err:?}");
    assert!(mail.body("m1").await.is_ok());

    // Error text has no id, URL or token.
    for err in [
        mail.body("m2").await.unwrap_err(),
        mail.attachment("m1", "9").await.unwrap_err(),
    ] {
        let text = format!("{err}");
        assert!(!text.contains("m2") && !text.contains("http") && !text.contains(TOKEN));
    }
}

#[tokio::test]
async fn a_refused_sign_in_refreshes_once_then_stops_as_auth() {
    let fake = FakeGraphMail::start().await;
    fake.deliver(INBOX, "m1", "Tickets", "2026-11-20T09:00:00Z");
    let token = FakeToken::rotating(&["old-token", "older-token"]);
    let mail = GraphMail::routed(token.clone(), &fake.uri(), &MailboxLimit::new()).unwrap();
    let err = mail.body("m1").await.unwrap_err();
    assert!(matches!(err, Error::Auth(_)), "{err:?}");
    assert_eq!(fake.take_seen().len(), 2);
}

/// The engine runs the automated-mail rule on the summary headers only, so the sync brings
/// the list and bulk headers, as Gmail's metadata headers do.
#[tokio::test]
async fn list_mail_is_automated_from_the_sync_headers() {
    let fake = FakeGraphMail::start().await;
    fake.deliver(INBOX, "list", "News", "2026-11-20T09:00:00Z");
    fake.deliver(INBOX, "person", "Lunch", "2026-11-20T10:00:00Z");
    fake.deliver(INBOX, "post", "Plan", "2026-11-20T11:00:00Z");
    {
        let mut state = fake.state();
        let mut headers = |id: &str, value| {
            state.messages.get_mut(id).unwrap().json["internetMessageHeaders"] = value;
        };
        headers(
            "list",
            json!([
                { "name": "Received", "value": "from a by b" },
                { "name": "List-Id", "value": "<news.example.com>" },
                { "name": "List-Unsubscribe", "value": "<mailto:leave@example.com>" }
            ]),
        );
        headers(
            "person",
            json!([{ "name": "Received", "value": "from a by b" }]),
        );
        headers(
            "post",
            json!([
                { "name": "List-Id", "value": "<team.example.com>" },
                { "name": "List-Post", "value": "<mailto:team@example.com>" }
            ]),
        );
    }
    let mail = source(&fake);
    let page = mail.sync(None, 10).await.unwrap();

    let automated: Vec<(String, bool)> = page
        .changes
        .iter()
        .filter_map(|c| match c {
            Change::Summary(s) => {
                let (meta, _) =
                    hyperbox_mime::parse(&s.headers, AccountId(1), &s.remote_id, s.received)
                        .unwrap();
                Some((s.remote_id.clone(), meta.automated))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        automated,
        [
            ("post".to_string(), false),
            ("person".to_string(), false),
            ("list".to_string(), true)
        ]
    );
    let first = &fake.take_seen()[..];
    let delta = first
        .iter()
        .find(|s| s.path.ends_with("/messages/delta"))
        .unwrap();
    assert!(
        delta.query.contains("internetMessageHeaders"),
        "{}",
        delta.query
    );
}

/// Every call until `more` is false: the ids of the summaries and the last cursor.
async fn drain(mail: &GraphMail, since: Option<SyncCursor>) -> (BTreeSet<String>, SyncCursor) {
    let mut ids = BTreeSet::new();
    let mut cursor = since;
    for _ in 0..100 {
        let page = mail.sync(cursor.as_ref(), 10).await.unwrap();
        for change in page.changes {
            if let Change::Summary(s) = change {
                ids.insert(s.remote_id);
            }
        }
        cursor = Some(page.cursor);
        if !page.more {
            return (ids, cursor.unwrap());
        }
    }
    panic!("the sync never ended");
}

/// The delta requests since the last call that ask for `internetMessageHeaders`, and all.
fn header_asks(fake: &FakeGraphMail) -> (usize, usize) {
    let deltas: Vec<_> = fake
        .take_seen()
        .into_iter()
        .filter(|s| s.path.ends_with("/messages/delta"))
        .collect();
    let asks = deltas
        .iter()
        .filter(|s| s.query.contains("internetMessageHeaders"))
        .count();
    (asks, deltas.len())
}

fn ids(ids: &[&str]) -> BTreeSet<String> {
    ids.iter().map(|s| s.to_string()).collect()
}

/// `internetMessageHeaders` on a delta has no Microsoft support statement. When Graph refuses
/// it, mail still syncs in every folder without it (list mail is then not marked automated),
/// and the cursor keeps that choice: a restart does not ask again. A full sync from a new
/// cursor tries once more.
#[tokio::test]
async fn a_sync_without_the_header_list_when_graph_refuses_it() {
    let fake = FakeGraphMail::start().await;
    fake.state().refused_fields = vec!["internetMessageHeaders"];
    fake.deliver(INBOX, "in1", "News", "2026-11-20T09:00:00Z");
    fake.deliver(SENT, "se1", "Plan", "2026-11-20T10:00:00Z");
    fake.deliver(CLIENTS, "cl1", "Offer", "2026-11-20T11:00:00Z");
    fake.state().messages.get_mut("in1").unwrap().json["internetMessageHeaders"] =
        json!([{ "name": "List-Id", "value": "<news.example.com>" }]);
    let mail = source(&fake);

    let (got, cursor) = drain(&mail, None).await;
    assert_eq!(got, ids(&["in1", "se1", "cl1"]));
    // One refused ask, then no folder asks again.
    let (asks, all) = header_asks(&fake);
    assert_eq!(asks, 1, "{all} delta requests");

    // A restart from the saved cursor: new mail, a new folder, and no ask for the field.
    fake.state()
        .folders
        .push(FakeFolder::new("f-new", "Receipts", None));
    fake.deliver(INBOX, "in2", "More news", "2026-11-21T09:00:00Z");
    fake.deliver(SENT, "se2", "Plan 2", "2026-11-21T10:00:00Z");
    fake.deliver("f-new", "nw1", "Receipt", "2026-11-21T11:00:00Z");
    let restarted = source(&fake);
    let (got, _) = drain(&restarted, Some(cursor)).await;
    assert_eq!(got, ids(&["in2", "se2", "nw1"]));
    let (asks, all) = header_asks(&fake);
    assert_eq!((asks, all > 0), (0, true));

    // A full sync from a new cursor tries the field once more; Graph now gives it.
    fake.state().refused_fields.clear();
    let (got, _) = drain(&restarted, None).await;
    assert_eq!(got.len(), 6);
    let (asks, all) = header_asks(&fake);
    assert_eq!(asks, all);

    // A 400 to the ask without the field is the normal error, with no third request.
    fake.state().refused_fields = vec!["internetMessageHeaders", "subject"];
    let err = source(&fake).sync(None, 10).await.unwrap_err();
    assert!(matches!(err, Error::Rejected(_)), "{err:?}");
    assert_eq!(header_asks(&fake), (1, 2));
}

/// The attachments of one message cost one download of its MIME; another message is a new
/// download, and only one message is kept.
#[tokio::test]
async fn the_attachments_of_one_message_cost_one_download() {
    let fake = FakeGraphMail::start().await;
    fake.deliver(INBOX, "m1", "Tickets", "2026-11-20T09:00:00Z");
    fake.deliver(INBOX, "m2", "More tickets", "2026-11-20T10:00:00Z");
    fake.set_mime("m1", &mime());
    fake.set_mime("m2", &mime());
    let mail = source(&fake);
    let values = |fake: &FakeGraphMail| -> Vec<String> {
        fake.take_seen()
            .into_iter()
            .filter(|s| s.path.ends_with("/$value"))
            .map(|s| s.path)
            .collect()
    };

    let progress = |_: u64, _: u64| {};
    for part in ["2", "3", "4"] {
        mail.attachment("m1", part).await.unwrap();
    }
    for part in ["2", "3"] {
        mail.fetch_attachment("m1", part, Priority::Background, &progress)
            .await
            .unwrap();
    }
    assert_eq!(values(&fake), ["/v1.0/me/messages/m1/$value"]);

    assert_eq!(mail.attachment("m2", "2").await.unwrap(), PDF);
    assert_eq!(mail.attachment("m1", "2").await.unwrap(), PDF);
    assert_eq!(
        values(&fake),
        ["/v1.0/me/messages/m2/$value", "/v1.0/me/messages/m1/$value"]
    );
}
