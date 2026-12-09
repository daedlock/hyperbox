//! Which way each From address goes, how long Gmail's send-as list holds, and the API send
//! against the fake Gmail server.

use std::sync::Mutex as StdMutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE;
use hyperbox_conformance::gmail::fake_gmail;
use hyperbox_core::contract::Error;
use serde_json::json;
use wiremock::matchers::{body_json, method, path};
use wiremock::{Mock, ResponseTemplate};

use super::*;

const ACCOUNT: &str = "someone@example.com";
const RELAYED: &str = "me@example.org";
const PLAIN: &str = "help@example.com";

fn raw(from: &str) -> Vec<u8> {
    format!(
        "From: Someone <{from}>\r\nTo: sam@example.com\r\nMessage-ID: <a1@example.org>\r\n\
         Subject: Plans\r\n\r\nSee you there.\r\n"
    )
    .into_bytes()
}

fn entry(address: &str, primary: bool, own_server: bool) -> SendAs {
    SendAs {
        address: address.into(),
        name: String::new(),
        primary,
        signature: String::new(),
        own_server,
    }
}

/// Records each send; answers with `copy`.
struct Recorder {
    sends: StdMutex<Vec<(Vec<u8>, Option<String>)>>,
    copy: SentCopy,
}

impl Recorder {
    fn new(copy: SentCopy) -> Arc<Self> {
        Arc::new(Self {
            sends: StdMutex::default(),
            copy,
        })
    }

    fn threads(&self) -> Vec<Option<String>> {
        self.sends
            .lock()
            .unwrap()
            .iter()
            .map(|s| s.1.clone())
            .collect()
    }
}

impl MailSubmission for Recorder {
    fn send<'a>(
        &'a self,
        raw: &'a [u8],
        thread: Option<&'a str>,
    ) -> BoxFuture<'a, Result<SentCopy>> {
        self.sends
            .lock()
            .unwrap()
            .push((raw.to_vec(), thread.map(str::to_owned)));
        let copy = self.copy.clone();
        Box::pin(async move { Ok(copy) })
    }
}

/// Gmail's send-as list, read from `lists` in turn (the last one stays), and its sending.
struct FakeGmail {
    lists: Vec<Result<Vec<SendAs>>>,
    reads: AtomicUsize,
    sent: Arc<Recorder>,
}

impl FakeGmail {
    fn new(lists: Vec<Result<Vec<SendAs>>>) -> Arc<Self> {
        Arc::new(Self {
            lists,
            reads: AtomicUsize::new(0),
            sent: Recorder::new(SentCopy::ServerKept(Some("m1".into()))),
        })
    }

    fn reads(&self) -> usize {
        self.reads.load(Ordering::Relaxed)
    }
}

impl MailSubmission for FakeGmail {
    fn send<'a>(
        &'a self,
        raw: &'a [u8],
        thread: Option<&'a str>,
    ) -> BoxFuture<'a, Result<SentCopy>> {
        self.sent.send(raw, thread)
    }
}

impl SendAsSource for FakeGmail {
    fn send_as(&self) -> BoxFuture<'_, Result<Vec<SendAs>>> {
        let turn = self.reads.fetch_add(1, Ordering::Relaxed);
        let list = self.lists[turn.min(self.lists.len() - 1)].clone();
        Box::pin(async move { list })
    }
}

fn aliases() -> Vec<SendAs> {
    vec![
        entry(ACCOUNT, true, false),
        entry(RELAYED, false, true),
        entry(PLAIN, false, false),
    ]
}

fn router(gmail: &Arc<FakeGmail>) -> (AliasRelaySubmission, Arc<Recorder>) {
    let smtp = Recorder::new(SentCopy::ServerKept(None));
    let router = AliasRelaySubmission::new(smtp.clone(), gmail.clone(), ACCOUNT);
    (router, smtp)
}

#[tokio::test]
async fn the_accounts_own_address_goes_over_smtp_without_reading_the_list() {
    let gmail = FakeGmail::new(vec![Ok(aliases())]);
    let (router, smtp) = router(&gmail);

    let copy = router
        .send(&raw("Someone@Example.com"), Some("1"))
        .await
        .unwrap();

    assert_eq!(copy, SentCopy::ServerKept(None));
    assert_eq!(smtp.threads(), [Some("1".to_owned())]);
    assert_eq!(gmail.reads(), 0);
    assert!(gmail.sent.threads().is_empty());
}

#[tokio::test]
async fn an_alias_with_its_own_server_goes_through_gmail_with_the_thread_in_hex() {
    let gmail = FakeGmail::new(vec![Ok(aliases())]);
    let (router, smtp) = router(&gmail);

    let copy = router
        .send(&raw(RELAYED), Some("1884102370472673562"))
        .await
        .unwrap();

    assert_eq!(copy, SentCopy::ServerKept(Some("m1".into())));
    assert_eq!(gmail.sent.threads(), [Some("1a25ad1fa07ec11a".to_owned())]);
    assert_eq!(gmail.sent.sends.lock().unwrap()[0].0, raw(RELAYED));
    assert!(smtp.threads().is_empty());
}

#[tokio::test]
async fn an_alias_gmail_sends_itself_goes_over_smtp() {
    let gmail = FakeGmail::new(vec![Ok(aliases())]);
    let (router, smtp) = router(&gmail);

    router.send(&raw(PLAIN), None).await.unwrap();

    assert_eq!(smtp.threads(), [None]);
    assert!(gmail.sent.threads().is_empty());
}

#[tokio::test]
async fn the_list_is_read_once_and_again_for_an_address_it_does_not_know() {
    let gmail = FakeGmail::new(vec![
        Ok(aliases()),
        Ok([aliases(), vec![entry("new@example.org", false, true)]].concat()),
    ]);
    let (router, smtp) = router(&gmail);

    router.send(&raw(RELAYED), None).await.unwrap();
    router.send(&raw(PLAIN), None).await.unwrap();
    router.send(&raw(RELAYED), None).await.unwrap();
    assert_eq!(gmail.reads(), 1);

    router.send(&raw("new@example.org"), None).await.unwrap();
    assert_eq!(gmail.reads(), 2);
    assert_eq!(gmail.sent.threads().len(), 3);
    assert_eq!(smtp.threads().len(), 1);
}

#[tokio::test]
async fn a_list_that_cannot_be_read_fails_the_send_and_never_falls_back_to_smtp() {
    let gmail = FakeGmail::new(vec![Err(Error::Offline("no route".into())), Ok(aliases())]);
    let (router, smtp) = router(&gmail);

    let err = router.send(&raw(RELAYED), None).await.unwrap_err();
    assert!(matches!(err, Error::Offline(_)), "{err:?}");
    assert!(smtp.threads().is_empty());
    assert!(gmail.sent.threads().is_empty());

    // The Outbox's retry reads the list again and sends once.
    router.send(&raw(RELAYED), None).await.unwrap();
    assert_eq!(gmail.sent.threads().len(), 1);
    assert!(smtp.threads().is_empty());
}

#[tokio::test]
async fn a_message_without_a_from_address_goes_over_smtp() {
    let gmail = FakeGmail::new(vec![Ok(aliases())]);
    let (router, smtp) = router(&gmail);

    router
        .send(b"To: sam@example.com\r\n\r\nNo sender.\r\n", None)
        .await
        .unwrap();

    assert_eq!(smtp.threads(), [None]);
    assert_eq!(gmail.reads(), 0);
}

#[test]
fn a_thread_id_that_is_not_a_decimal_number_is_left_out() {
    assert_eq!(
        api_thread("1884102370472673562").as_deref(),
        Some("1a25ad1fa07ec11a")
    );
    assert_eq!(api_thread("1a25ad1fa07ec11a"), None);
    assert_eq!(api_thread(""), None);
}

/// The real `GmailSource` behind the router: Gmail's list with `smtpMsa`, then
/// `messages.send` with the raw message and the thread in hex.
#[tokio::test]
async fn the_api_send_reaches_gmail() {
    let (server, gmail) = fake_gmail().await;
    Mock::given(method("GET"))
        .and(path("/gmail/v1/users/me/settings/sendAs"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "sendAs": [
            { "sendAsEmail": ACCOUNT, "isPrimary": true },
            { "sendAsEmail": RELAYED, "verificationStatus": "accepted",
              "smtpMsa": { "host": "smtp.example.net", "port": 465 } },
        ]})))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/gmail/v1/users/me/messages/send"))
        .and(body_json(json!({
            "raw": URL_SAFE.encode(raw(RELAYED)),
            "threadId": "1a25ad1fa07ec11a",
        })))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "id": "m9", "threadId": "1a25ad1fa07ec11a" })),
        )
        .expect(1)
        .mount(&server)
        .await;
    let smtp = Recorder::new(SentCopy::ServerKept(None));
    let router = AliasRelaySubmission::new(smtp.clone(), Arc::new(gmail), ACCOUNT);

    let copy = router
        .send(&raw(RELAYED), Some("1884102370472673562"))
        .await
        .unwrap();

    assert_eq!(copy, SentCopy::ServerKept(Some("m9".into())));
    assert!(smtp.threads().is_empty());
}
