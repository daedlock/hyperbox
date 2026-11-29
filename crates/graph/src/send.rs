//! Mail submission (docs/adr/0016 D3): `POST /me/sendMail` with the whole RFC 5322 message in
//! base64 (`Content-Type: text/plain`, Graph's MIME send): the submission of an account whose
//! mail is on Graph (`GraphMail`, P-26d1), and of a Microsoft 365 account on IMAP whose tenant
//! turned SMTP AUTH off (`Graph`). The message goes out as the composer built it: headers,
//! Message-ID, attachments. Exchange saves the one sent copy in Sent Items itself ("This
//! method saves the message in the Sent Items folder", user-sendmail, checked 2026-11-20), so
//! the engine appends none.
//!
//! - Graph takes at most about 4 MB per request (413 above it), and base64 makes the message a
//!   third larger. A larger message goes through a hidden draft, its largest attachments added
//!   one by one, then `send` (`GraphMail` only, `mail/outgoing.rs`, HB-247): that needs
//!   `Mail.ReadWrite`, which the fallback client `Graph` has not, so `Graph` refuses it before
//!   any request.
//! - A send is never sent again after Graph may have taken it: a 5xx, or an answer cut before
//!   or after a non-2xx status line, is `SendUnconfirmed` (the HTTP form of HB-076's SMTP
//!   rule). Only a whole 503 with `Retry-After` is "busy, not taken" (`Server`); its answer
//!   cut after the headers is `SendUnconfirmed` too. Only a whole 401, which one token refresh
//!   repairs, sends it a second time.
//! - A 202 status line is Graph's "accepted": an answer cut after it is a success, so the
//!   person never sends a delivered message again.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hyperbox_core::contract::source::{MailSubmission, SentCopy};
use hyperbox_core::contract::{self, BoxFuture};
use reqwest::Method;

use crate::api::{Api, Body, Request};
use crate::error::{self, Asked, Result};
use crate::split;
use crate::{Graph, GraphMail};

/// Graph's request limit for `sendMail` ("4 MB"; taken as 4,000,000 bytes to stay under it
/// whichever megabyte Microsoft means).
pub(crate) const MAX_REQUEST: usize = 4_000_000;

/// Where the sent copy is: Exchange saved it in the mailbox's Sent Items, and `sendMail` names
/// no id. The adapter reports `SentCopy::ServerKept(None)` (docs/adr/0016 D3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServerKept;

/// A message of `len` bytes fits one request in base64.
fn fits(len: usize) -> bool {
    base64::encoded_len(len, true).is_some_and(|len| len <= MAX_REQUEST)
}

/// Sends `raw`, a whole RFC 5322 message, unchanged, on the mailbox's `api`.
async fn send_mime(api: &Api, raw: &[u8]) -> Result<ServerKept> {
    if !fits(raw.len()) {
        return Err(error::too_large_to_send());
    }
    let url = api.url(&["me", "sendMail"]);
    let request = Request {
        body: Some(Body::Mime(STANDARD.encode(raw))),
        asked: Asked::Send,
        ..Request::write(Method::POST, url, None)
    };
    let answer = api.send(&request).await?;
    if answer.status.is_success() {
        return Ok(ServerKept);
    }
    Err(api.failure(&answer, Asked::Send).await)
}

/// The engine's view: Graph has no thread to keep, so `thread` is not used. A token without
/// `Mail.Send` is `Blocked(AdminConsent)` with no `help`: the caller knows the admin-consent
/// page of its client.
fn submitted(sent: Result<ServerKept>) -> contract::Result<SentCopy> {
    sent.map(|ServerKept| SentCopy::ServerKept(None))
}

impl Graph {
    /// Sends `raw`, a whole RFC 5322 message, unchanged.
    pub async fn send_mime(&self, raw: &[u8]) -> Result<ServerKept> {
        send_mime(&self.api, raw).await
    }
}

/// The account's submission through Graph when its mail is on IMAP (docs/adr/0016 D3):
/// `hyperbox-backends` uses it for a Microsoft account whose tenant turned SMTP AUTH off.
impl MailSubmission for Graph {
    fn send<'a>(
        &'a self,
        raw: &'a [u8],
        _thread: Option<&'a str>,
    ) -> BoxFuture<'a, contract::Result<SentCopy>> {
        Box::pin(async move { submitted(send_mime(&self.api, raw).await) })
    }
}

impl GraphMail {
    /// Sends `raw` in one `sendMail` when it fits, else through a hidden draft.
    async fn send_any(&self, raw: &[u8]) -> Result<ServerKept> {
        if fits(raw.len()) {
            return send_mime(self.api(), raw).await;
        }
        let split = split::split(raw, fits).ok_or_else(error::body_too_large_to_send)?;
        let message_id = split.message_id.clone().ok_or_else(error::no_message_id)?;
        self.send_large(&split, &message_id).await
    }
}

/// The submission of an account whose mail is on Graph (`SubmitBackend::Graph`): the same
/// request on the mail source's own client and the mailbox's shared limit.
impl MailSubmission for GraphMail {
    fn send<'a>(
        &'a self,
        raw: &'a [u8],
        _thread: Option<&'a str>,
    ) -> BoxFuture<'a, contract::Result<SentCopy>> {
        Box::pin(async move { submitted(self.send_any(raw).await) })
    }
}
