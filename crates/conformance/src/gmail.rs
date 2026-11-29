//! A local fake Gmail API (wiremock) and a `GmailSource` on it. No network, no real tokens.

use std::sync::{Arc, Mutex};

use hyperbox_core::contract::source::TokenSource;
use hyperbox_core::contract::{BoxFuture, Error, Result};
use hyperbox_gmail::GmailSource;
use wiremock::MockServer;

pub const TOKEN: &str = "fake-token";

/// Gives `tokens[n]` after `n` invalidations (the last one after that), and records them.
pub struct FakeToken {
    tokens: Result<Vec<String>>,
    invalidated: Mutex<Vec<String>>,
}

impl FakeToken {
    pub fn new(token: &str) -> Arc<Self> {
        Self::rotating(&[token])
    }

    pub fn rotating(tokens: &[&str]) -> Arc<Self> {
        Self::with(Ok(tokens.iter().map(|t| t.to_string()).collect()))
    }

    pub fn failing(err: Error) -> Arc<Self> {
        Self::with(Err(err))
    }

    fn with(tokens: Result<Vec<String>>) -> Arc<Self> {
        Arc::new(Self {
            tokens,
            invalidated: Mutex::default(),
        })
    }

    pub fn invalidated(&self) -> Vec<String> {
        self.invalidated.lock().unwrap().clone()
    }
}

impl TokenSource for FakeToken {
    fn access_token(&self) -> BoxFuture<'_, Result<String>> {
        let n = self.invalidated.lock().unwrap().len();
        let token = self
            .tokens
            .clone()
            .map(|tokens| tokens[n.min(tokens.len() - 1)].clone());
        Box::pin(async move { token })
    }

    fn invalidate(&self, token: &str) {
        self.invalidated.lock().unwrap().push(token.to_owned());
    }
}

pub async fn fake_gmail() -> (MockServer, GmailSource) {
    let server = MockServer::start().await;
    let token = FakeToken::new(TOKEN);
    // A trailing slash on the base URL must not matter.
    let source = GmailSource::new(token, &format!("{}/", server.uri())).unwrap();
    (server, source)
}
