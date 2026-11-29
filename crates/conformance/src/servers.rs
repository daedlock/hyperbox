//! What ties the fake servers to `ImapSource` and `SmtpSubmission`: the connection mode, the
//! credentials, the settings, and fixture mail. Every address is example.com; every secret is
//! a test value.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use hyperbox_core::contract::source::TokenSource;
use hyperbox_core::contract::{BoxFuture, Error, Result};
use hyperbox_imap::{
    Credentials, ImapSettings, ImapSource, PasswordSource, Sasl, Security, Server, SmtpSubmission,
};

use crate::tls::Tls;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Tls,
    StartTls,
}

pub struct Password(pub &'static str);

impl PasswordSource for Password {
    fn password(&self) -> BoxFuture<'_, Result<String>> {
        Box::pin(async move { Ok(self.0.to_owned()) })
    }
}

/// Gives its tokens in order: an invalidated token is dropped, the next one comes after it.
#[derive(Default)]
pub struct Tokens {
    pub tokens: Mutex<Vec<&'static str>>,
    pub invalidated: Mutex<Vec<String>>,
    pub asked: Mutex<usize>,
}

impl Tokens {
    pub fn new(tokens: &[&'static str]) -> Arc<Self> {
        Arc::new(Self {
            tokens: Mutex::new(tokens.to_vec()),
            ..Self::default()
        })
    }
}

impl TokenSource for Tokens {
    fn access_token(&self) -> BoxFuture<'_, Result<String>> {
        *self.asked.lock().unwrap() += 1;
        let token = self.tokens.lock().unwrap().first().copied();
        Box::pin(async move {
            token
                .map(str::to_owned)
                .ok_or(Error::Auth("no token".into()))
        })
    }

    fn invalidate(&self, token: &str) {
        self.invalidated.lock().unwrap().push(token.to_owned());
        let mut tokens = self.tokens.lock().unwrap();
        if tokens.first() == Some(&token) {
            tokens.remove(0);
        }
    }
}

pub fn password(p: &'static str) -> Credentials {
    Credentials::Password(Arc::new(Password(p)))
}

/// One token that stays the same after it is invalidated.
pub fn token(t: &'static str) -> Credentials {
    Credentials::OAuth(Tokens::new(&[t, t]), Sasl::XOAuth2)
}

/// The same, with OAUTHBEARER (RFC 7628).
pub fn bearer(t: &'static str) -> Credentials {
    Credentials::OAuth(Tokens::new(&[t, t]), Sasl::OAuthBearer)
}

fn server(address: SocketAddr, mode: Mode) -> Server {
    Server {
        host: "localhost".into(),
        port: address.port(),
        security: match mode {
            Mode::Tls => Security::Tls,
            Mode::StartTls => Security::StartTls,
        },
    }
}

pub fn settings(imap: (SocketAddr, Mode), smtp: (SocketAddr, Mode)) -> ImapSettings {
    ImapSettings {
        imap: server(imap.0, imap.1),
        smtp: server(smtp.0, smtp.1),
        user: crate::imap::USER.into(),
        sent_copy: true,
    }
}

/// A source for the fake servers, trusting only the test certificate.
pub fn source(settings: ImapSettings, credentials: Credentials, tls: &Tls) -> ImapSource {
    ImapSource::with_tls(settings, credentials, tls.client.clone())
}

/// The SMTP submission of `settings` for the fake servers, trusting only the test certificate.
pub fn submission(settings: &ImapSettings, credentials: Credentials, tls: &Tls) -> SmtpSubmission {
    SmtpSubmission::with_tls(settings, credentials, tls.client.clone())
}

/// A port where nothing listens.
pub fn closed_port() -> SocketAddr {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap()
}

/// A small message with `\n` line ends (the fake IMAP server stores CRLF).
pub fn message(id: &str, subject: &str) -> String {
    format!(
        "From: Omar <omar@example.com>\n\
         To: Lina <lina@example.com>\n\
         Subject: {subject}\n\
         Message-ID: <{id}>\n\
         Date: Mon, 9 Nov 2026 10:00:00 +0000\n\
         \n\
         {subject} body\n"
    )
}
