use hyperbox_conformance::suite::{self, MailFixture};
use hyperbox_core::contract::{
    BoxFuture, Result,
    model::Account,
    source::{MailSource, MailSubmission, TokenSource},
};
use hyperbox_gmail::GmailSource;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tokio::sync::Notify;
use wiremock::MockServer;

#[derive(Default)]
struct Gate {
    entered: Notify,
    used: AtomicBool,
}
impl TokenSource for Gate {
    fn access_token(&self) -> BoxFuture<'_, Result<String>> {
        Box::pin(async move {
            if !self.used.swap(true, Ordering::SeqCst) {
                self.entered.notify_one();
                std::future::pending::<()>().await;
            }
            Ok("test-token".into())
        })
    }
    fn invalidate(&self, _: &str) {}
}
struct Fixture {
    cut: Arc<AtomicBool>,
    expired: Arc<AtomicBool>,
    server: MockServer,
    gate: Arc<Gate>,
    source: Arc<GmailSource>,
}
async fn build() -> Fixture {
    let server = MockServer::start().await;
    let gate = Arc::new(Gate::default());
    let source = Arc::new(GmailSource::new(gate.clone(), &server.uri()).unwrap());
    Fixture {
        cut: Arc::default(),
        expired: Arc::default(),
        server,
        gate,
        source,
    }
}
impl MailFixture for Fixture {
    fn refused_source(&self) -> Arc<dyn MailSource> {
        Arc::new(
            GmailSource::new(
                hyperbox_conformance::gmail::FakeToken::new("refused"),
                &self.server.uri(),
            )
            .unwrap(),
        )
    }
    fn ids(&self) -> Vec<String> {
        (1..=4).map(|i| format!("m{i}")).collect()
    }
    fn ids_after_sweep(&self) -> Vec<String> {
        ["m1", "m3", "m4"].map(String::from).to_vec()
    }
    async fn expire_and_remove_two(&self) {
        self.expired.store(true, Ordering::SeqCst);
    }
    fn cut_next_fetch(&self) -> Box<dyn Fn() + Send + Sync> {
        let cut = self.cut.clone();
        Box::new(move || cut.store(true, Ordering::SeqCst))
    }
    async fn seed(&self) {
        use serde_json::json;
        use wiremock::{Mock, Request, ResponseTemplate, matchers::method};
        self.gate.used.store(true, Ordering::SeqCst);
        let cut = self.cut.clone();
        let expired = self.expired.clone();
        let respond = move |req: &Request| {
            if req.headers.get("Authorization").unwrap() == "Bearer refused" {
                return ResponseTemplate::new(401);
            }
            let expired = expired.load(Ordering::SeqCst);
            if req.url.path().contains("/messages/") && cut.swap(false, Ordering::SeqCst) {
                return ResponseTemplate::new(503);
            }
            let body = match req.url.path().rsplit('/').next().unwrap() {
                "labels" => json!({"labels":[{"id":"INBOX","name":"Inbox"}]}),
                "profile" => {
                    json!({"historyId":if expired{"20"}else{"10"},"messagesTotal":4,"emailAddress":"me@example.com"})
                }
                "history"
                    if expired
                        && req
                            .url
                            .query_pairs()
                            .any(|(k, v)| k == "startHistoryId" && v == "10") =>
                {
                    return ResponseTemplate::new(404);
                }
                "history" => json!({"historyId":if expired{"20"}else{"10"}}),
                "messages" if req.url.query_pairs().any(|(k, _)| k == "labelIds") => {
                    json!({"messages":[{"id":"m4","threadId":"m4"}]})
                }
                "messages" => {
                    let n = req
                        .url
                        .query_pairs()
                        .find(|(k, _)| k == "pageToken")
                        .map(|(_, v)| v.parse::<u8>().unwrap())
                        .unwrap_or(if expired { 3 } else { 1 });
                    let mut result =
                        json!({"messages":[{"id":format!("m{n}"),"threadId":format!("m{n}")}]});
                    if n < 4 {
                        result["nextPageToken"] = json!((n + 1).to_string());
                    }
                    result
                }
                id @ ("m1" | "m2" | "m3" | "m4") => json!({
                    "id":id,"threadId":id,"labelIds":if id=="m4"{vec!["INBOX"]}else{vec![]},
                    "internalDate":"1794391200000","sizeEstimate":100,
                    "payload":{"headers":[{"name":"From","value":"me@example.com"},{"name":"Subject","value":id},
                        {"name":"Message-ID","value":format!("<{id}@example.com>")}]}
                }),
                _ => return ResponseTemplate::new(404),
            };
            ResponseTemplate::new(200).set_body_json(body)
        };
        Mock::given(method("GET"))
            .respond_with(respond)
            .mount(&self.server)
            .await;
    }
    fn account(&self) -> Account {
        hyperbox_conformance::engine::gmail_account()
    }
    fn source(&self) -> Arc<dyn MailSource> {
        self.source.clone()
    }
    fn submission(&self) -> Arc<dyn MailSubmission> {
        self.source.clone()
    }
    async fn at_gate(&self) {
        self.gate.entered.notified().await;
    }
    async fn read_started(&self) -> bool {
        self.server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .any(|r| r.url.path().ends_with("/labels"))
    }
    async fn attempts(&self) -> usize {
        self.server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .filter(|r| r.url.path().ends_with("/messages/send"))
            .count()
    }
}
suite::mail!(build);
