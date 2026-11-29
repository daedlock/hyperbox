//! A Microsoft account sends over SMTP and, once its tenant turned SMTP AUTH off, through
//! Graph's `sendMail` (docs/adr/0016 D3, D4).
//!
//! - The switch is `Blocked::SmtpAuthOff` from the primary only. SMTP gives it to AUTH, before
//!   MAIL FROM, so the message cannot have gone out, and the same message goes to the secondary
//!   at once. Any other answer of the primary, `SendUnconfirmed` too, is the answer: a message
//!   that may have gone out is never sent a second way.
//! - After the switch every message goes to the secondary until the process ends. Nothing is
//!   saved: the next start tries SMTP again, so an admin who turns SMTP AUTH back on is seen.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use hyperbox_core::contract::source::{MailSubmission, SentCopy};
use hyperbox_core::contract::{Blocked, BoxFuture, Error, Result};

use crate::consent::Consent;

pub(crate) struct FallbackSubmission {
    pub(crate) primary: Arc<dyn MailSubmission>,
    pub(crate) secondary: Arc<dyn MailSubmission>,
    /// The primary said SMTP AUTH is off; shared by every build of the Account in this
    /// process.
    pub(crate) smtp_off: Arc<AtomicBool>,
    /// What fixes a secondary that needs consent.
    pub(crate) consent: Consent,
}

impl FallbackSubmission {
    async fn submit(&self, raw: &[u8], thread: Option<&str>) -> Result<SentCopy> {
        if !self.smtp_off.load(Ordering::Relaxed) {
            match self.primary.send(raw, thread).await {
                Err(Error::Blocked {
                    reason: Blocked::SmtpAuthOff,
                    ..
                }) => self.smtp_off.store(true, Ordering::Relaxed),
                answer => return answer,
            }
        }
        self.secondary
            .send(raw, thread)
            .await
            .map_err(|error| self.consent.explain(error))
    }
}

impl MailSubmission for FallbackSubmission {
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
