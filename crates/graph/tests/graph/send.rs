use std::time::Duration;

use hyperbox_conformance::gmail::FakeToken;
use hyperbox_conformance::graph::{CALENDAR_ONLY_TOKEN, FakeGraph, TOKEN};
use hyperbox_core::contract;
use hyperbox_graph::{Blocked, Error, Graph, ServerKept};

use crate::{client, client_with};

/// A reply with an attachment, as the composer builds it: every byte must arrive as it is.
fn message(attachment: &[u8]) -> Vec<u8> {
    let mut raw = b"From: Lina <lina@example.com>\r\n\
To: Sam <sam@example.com>\r\n\
Subject: =?utf-8?q?Caf=C3=A9_plan?=\r\n\
Message-ID: <hb-204-1@example.com>\r\n\
In-Reply-To: <thread-1@example.com>\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"b1\"\r\n\
\r\n\
--b1\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
See you at the caf\xc3\xa9.\r\n\
--b1\r\n\
Content-Type: application/octet-stream; name=\"plan.bin\"\r\n\
Content-Transfer-Encoding: binary\r\n\
\r\n"
        .to_vec();
    raw.extend_from_slice(attachment);
    raw.extend_from_slice(b"\r\n--b1--\r\n");
    raw
}

fn only(err: Error) -> contract::Error {
    err
}

fn too_large() -> contract::Error {
    contract::Error::Rejected("message too large to send through Microsoft".into())
}

#[tokio::test]
async fn a_mime_message_goes_out_unchanged_and_the_server_keeps_the_copy() {
    let fake = FakeGraph::start().await;
    let raw = message(&(0..=255).collect::<Vec<u8>>());

    let sent = client(&fake).send_mime(&raw).await.unwrap();

    assert_eq!(sent, ServerKept);
    assert_eq!(fake.state().sent, [raw]);
    let seen = fake.take_seen();
    assert_eq!(seen.len(), 1);
    assert_eq!(
        (seen[0].method.as_str(), seen[0].path.as_str()),
        ("POST", "/v1.0/me/sendMail")
    );
}

#[tokio::test]
async fn an_answer_cut_after_202_is_sent() {
    let fake = FakeGraph::start().await;
    let origin = fake.cut_after_status(202, &[]).await;
    let raw = message(b"x");

    let sent = Graph::routed(FakeToken::new(TOKEN), &origin)
        .unwrap()
        .send_mime(&raw)
        .await
        .unwrap();

    assert_eq!(sent, ServerKept);
    assert_eq!(fake.state().sent, [raw]);
    assert_eq!(fake.take_seen().len(), 1);
}

#[tokio::test]
async fn a_close_before_the_status_line_is_unconfirmed_and_never_sent_again() {
    let fake = FakeGraph::start().await;
    let origin = fake.close_before_status().await;
    let raw = message(b"x");

    let err = Graph::routed(FakeToken::new(TOKEN), &origin)
        .unwrap()
        .send_mime(&raw)
        .await
        .unwrap_err();

    assert_eq!(only(err), contract::Error::SendUnconfirmed);
    assert_eq!(fake.state().sent, [raw]);
    assert_eq!(fake.take_seen().len(), 1);
}

#[tokio::test]
async fn a_busy_503_cut_after_its_headers_is_unconfirmed_and_never_sent_again() {
    let fake = FakeGraph::start().await;
    let origin = fake.cut_after_status(503, &[("Retry-After", "1")]).await;

    let err = Graph::routed(FakeToken::new(TOKEN), &origin)
        .unwrap()
        .send_mime(&message(b"x"))
        .await
        .unwrap_err();

    assert_eq!(only(err), contract::Error::SendUnconfirmed);
    assert_eq!(fake.take_seen().len(), 1);
    assert!(fake.state().sent.is_empty());
}

#[tokio::test]
async fn a_cut_503_is_unconfirmed_and_never_sent_again() {
    let fake = FakeGraph::start().await;
    let origin = fake.cut_after_status(503, &[]).await;

    let err = Graph::routed(FakeToken::new(TOKEN), &origin)
        .unwrap()
        .send_mime(&message(b"x"))
        .await
        .unwrap_err();

    assert_eq!(only(err), contract::Error::SendUnconfirmed);
    assert_eq!(fake.take_seen().len(), 1);
}

#[tokio::test]
async fn a_5xx_is_unconfirmed_and_never_sent_again() {
    // A 503 without `Retry-After` can come from a gateway after Graph took the message.
    for (status, wait) in [
        (500, Some("1")),
        (502, Some("1")),
        (504, Some("1")),
        (503, None),
    ] {
        let fake = FakeGraph::start().await;
        fake.fault(status, wait, None);

        let err = client(&fake).send_mime(&message(b"x")).await.unwrap_err();

        assert_eq!(only(err), contract::Error::SendUnconfirmed, "{status}");
        assert_eq!(fake.take_seen().len(), 1, "{status}");
    }
}

#[tokio::test]
async fn a_token_without_mail_send_needs_admin_consent() {
    let fake = FakeGraph::start().await;
    let graph = client_with(&fake, FakeToken::new(CALENDAR_ONLY_TOKEN));

    let err = graph.send_mime(&message(b"x")).await.unwrap_err();

    assert_eq!(
        err,
        Error::Blocked {
            reason: Blocked::AdminConsent,
            help: None,
        }
    );
    assert!(fake.state().sent.is_empty());
}

#[tokio::test]
async fn a_429_names_its_wait_and_holds_the_next_send() {
    let fake = FakeGraph::start().await;
    fake.fault(429, Some("2"), Some("ApplicationThrottled"));
    let graph = client(&fake);

    let err = graph.send_mime(&message(b"x")).await.unwrap_err();
    graph.send_mime(&message(b"y")).await.unwrap();

    assert_eq!(
        only(err),
        contract::Error::Server {
            message: "Microsoft Graph answered 429 Too Many Requests (ApplicationThrottled)".into(),
            retry_after: Some(2),
        }
    );
    assert_eq!(fake.state().sent, [message(b"y")]);
    let seen = fake.take_seen();
    let waited = seen[1].arrived.duration_since(seen[0].arrived);
    assert!(waited >= Duration::from_millis(1900), "{waited:?}");
}

#[tokio::test]
async fn a_503_is_busy_and_can_be_sent_again() {
    let fake = FakeGraph::start().await;
    fake.fault(503, Some("1"), None);

    let err = client(&fake).send_mime(&message(b"x")).await.unwrap_err();

    assert!(
        matches!(
            only(err),
            contract::Error::Server {
                retry_after: Some(1),
                ..
            }
        ),
        "a 503 with Retry-After is not SendUnconfirmed"
    );
}

#[tokio::test]
async fn a_message_over_the_limit_is_refused_before_any_request() {
    let fake = FakeGraph::start().await;
    let graph = client(&fake);
    // Base64 makes 3 bytes 4: 3,000,000 bytes are Graph's 4,000,000-byte request.
    let largest = vec![b'a'; 3_000_000];
    let larger = vec![b'a'; 3_000_001];

    graph.send_mime(&largest).await.unwrap();
    let err = only(graph.send_mime(&larger).await.unwrap_err());

    // The Outbox shows this text: Graph never saw the message, so it does not say "refused".
    assert_eq!(
        err.to_string(),
        "This message is too large to send through Microsoft (4 MB at most). It was not sent."
    );
    assert!(!err.is_transient());
    assert_eq!(fake.state().sent, [largest]);
    assert_eq!(fake.take_seen().len(), 1);
}

#[tokio::test]
async fn graph_refusals_are_rejected() {
    let fake = FakeGraph::start().await;
    fake.fault(413, None, Some("RequestEntityTooLarge"));
    fake.fault(400, None, Some("ErrorMimeContentInvalidBase64String"));
    let graph = client(&fake);

    let large = graph.send_mime(&message(b"x")).await.unwrap_err();
    let bad = graph.send_mime(&message(b"x")).await.unwrap_err();

    assert_eq!(only(large), too_large());
    assert_eq!(
        only(bad),
        contract::Error::Rejected(
            "Microsoft Graph answered 400 Bad Request (ErrorMimeContentInvalidBase64String)".into()
        )
    );
    assert!(fake.state().sent.is_empty());
}

#[tokio::test]
async fn a_refused_token_is_refreshed_and_the_message_sent_once() {
    let fake = FakeGraph::start().await;
    let token = FakeToken::rotating(&["stale-token", TOKEN]);

    client_with(&fake, token.clone())
        .send_mime(&message(b"x"))
        .await
        .unwrap();

    assert_eq!(fake.state().sent, [message(b"x")]);
    assert_eq!(fake.take_seen().len(), 2);
    assert_eq!(token.invalidated(), ["stale-token"]);
}

/// The engine's view (contract v14a): Exchange keeps the copy in Sent Items and names no id; a
/// token without `Mail.Send` is the admin-consent block, and a lost answer stays unconfirmed.
#[tokio::test]
async fn as_the_accounts_submission_graph_keeps_the_sent_copy() {
    use hyperbox_core::contract::source::{MailSubmission, SentCopy};

    let fake = FakeGraph::start().await;
    let raw = message(b"x");
    let sent = MailSubmission::send(&client(&fake), &raw, Some("thread-1")).await;
    assert_eq!(sent, Ok(SentCopy::ServerKept(None)));
    assert_eq!(fake.state().sent, std::slice::from_ref(&raw));

    let graph = client_with(&fake, FakeToken::new(CALENDAR_ONLY_TOKEN));
    assert_eq!(
        MailSubmission::send(&graph, &raw, None).await,
        Err(contract::Error::Blocked {
            reason: contract::Blocked::AdminConsent,
            help: None
        })
    );
    let origin = fake.close_before_status().await;
    let graph = Graph::routed(FakeToken::new(TOKEN), &origin).unwrap();
    assert_eq!(
        MailSubmission::send(&graph, &raw, None).await,
        Err(contract::Error::SendUnconfirmed)
    );
}
