//! A Google account sends over smtp.gmail.com, but Gmail relays an alias through the alias's
//! own SMTP server (`sendAs.smtpMsa`) only for mail its own sending gets: the web, the apps and
//! the API. Mail for such an alias that goes over smtp.gmail.com leaves Google's servers
//! unsigned for the alias's domain, and a DMARC policy of `reject` bounces it.
//!
//! - Mail from the account's own address, or from an alias Gmail sends itself, goes over SMTP
//!   as before.
//! - Mail from an alias with its own server goes through `users.messages.send`. Gmail keeps the
//!   Sent copy.
//! - Gmail's send-as list is read on the first alias send and kept for a while. A From address
//!   that is not in the kept list reads it again: an alias added a minute ago is seen.
//! - A list that cannot be read fails the send with that error (the Outbox retries it), never
//!   falls back to SMTP: that copy would bounce.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use hyperbox_core::contract::source::{MailSubmission, SentCopy};
use hyperbox_core::contract::{BoxFuture, Result};
use hyperbox_gmail::{GmailSource, SendAs};
use tokio::sync::Mutex;

/// How long a read send-as list holds.
const KEEP: Duration = Duration::from_secs(10 * 60);

/// The addresses Gmail sends from, read at `read`: lowercase address → own server.
struct Known {
    read: Instant,
    own_server: HashMap<String, bool>,
}

pub(crate) struct AliasRelaySubmission {
    pub(crate) smtp: Arc<dyn MailSubmission>,
    pub(crate) gmail: Arc<dyn SendAsSource>,
    /// The account's own address; its mail never asks Gmail's list.
    pub(crate) address: String,
    known: Mutex<Option<Known>>,
}

/// Gmail's send-as list and its sending: [`GmailSource`], or a fake in tests.
pub(crate) trait SendAsSource: MailSubmission {
    fn send_as(&self) -> BoxFuture<'_, Result<Vec<SendAs>>>;
}

impl SendAsSource for GmailSource {
    fn send_as(&self) -> BoxFuture<'_, Result<Vec<SendAs>>> {
        Box::pin(GmailSource::send_as(self))
    }
}

impl AliasRelaySubmission {
    pub(crate) fn new(
        smtp: Arc<dyn MailSubmission>,
        gmail: Arc<dyn SendAsSource>,
        address: &str,
    ) -> Self {
        Self {
            smtp,
            gmail,
            address: address.to_owned(),
            known: Mutex::new(None),
        }
    }

    async fn submit(&self, raw: &[u8], thread: Option<&str>) -> Result<SentCopy> {
        let from = hyperbox_imap::from_address(raw).map(|a| a.to_ascii_lowercase());
        let alias = from.filter(|f| !f.eq_ignore_ascii_case(&self.address));
        match alias {
            Some(alias) if self.own_server(&alias).await? => {
                let thread = thread.and_then(api_thread);
                self.gmail.send(raw, thread.as_deref()).await
            }
            _ => self.smtp.send(raw, thread).await,
        }
    }

    /// Whether Gmail relays `alias` through its own server; reads the list when it is old or
    /// does not know `alias`.
    async fn own_server(&self, alias: &str) -> Result<bool> {
        let mut known = self.known.lock().await;
        if let Some(k) = known.as_ref()
            && k.read.elapsed() < KEEP
            && let Some(own) = k.own_server.get(alias)
        {
            return Ok(*own);
        }
        let list = self.gmail.send_as().await?;
        let k = known.insert(Known {
            read: Instant::now(),
            own_server: list
                .into_iter()
                .map(|s| (s.address.to_ascii_lowercase(), s.own_server))
                .collect(),
        });
        Ok(k.own_server.get(alias).copied().unwrap_or(false))
    }
}

/// IMAP gives Gmail's thread id in decimal (X-GM-THRID); the API names it in hex.
fn api_thread(imap: &str) -> Option<String> {
    imap.parse::<u64>().ok().map(|id| format!("{id:x}"))
}

impl MailSubmission for AliasRelaySubmission {
    fn send<'a>(
        &'a self,
        raw: &'a [u8],
        thread: Option<&'a str>,
    ) -> BoxFuture<'a, Result<SentCopy>> {
        Box::pin(self.submit(raw, thread))
    }
}

#[cfg(test)]
mod tests;
