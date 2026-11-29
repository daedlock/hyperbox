//! A Graph call refused for want of consent (403 `ErrorAccessDenied`: a send whose token has
//! no `Mail.Send`, a mail sync or a calendar read the tenant did not approve). Graph names no
//! page, so the account's kind says what fixes it (HB-226 L1):
//!
//! - A work or school account (Microsoft 365): its admin may have to approve Hyperbox, so the
//!   call is `Blocked(AdminConsent)` with the admin-consent page of the client. The card also
//!   offers "Sign in again".
//! - A personal account (Outlook.com) has no admin: a new sign-in that allows sending fixes a
//!   send, so the send is `Auth`; a refused sync stays `Blocked` with no page.
//!
//! The kind is the `tid` of the account's newest `id_token` (HB-265): a personal account on any
//! address (its own domain, gmail.com) is personal. Before a token says it, the address does.

use std::sync::Arc;

use hyperbox_core::contract::source::{MailSubmission, SentCopy};
use hyperbox_core::contract::{Blocked, BoxFuture, Error, Result};
use hyperbox_providers::MICROSOFT_365;

use crate::google::AccountTokens;
use crate::microsoft_profile;

/// What fixes a refused consent for one account.
#[derive(Clone)]
pub(crate) struct Consent {
    /// The admin-consent page, when the client has one.
    admin: Option<String>,
    /// Whether the account is a personal one, asked when a call is refused.
    personal: Arc<dyn Fn() -> bool + Send + Sync>,
}

impl Consent {
    /// A Microsoft account's fix: by the `tid` of its tokens, else by the profile of its
    /// address.
    pub(crate) fn of(
        address: &str,
        admin: Option<String>,
        tokens: Option<Arc<AccountTokens>>,
    ) -> Self {
        let by_address = microsoft_profile(address).key != MICROSOFT_365.key;
        Self {
            admin,
            personal: Arc::new(move || {
                tokens
                    .as_ref()
                    .and_then(|t| t.personal())
                    .unwrap_or(by_address)
            }),
        }
    }

    /// A fix that does not change: for tests.
    #[cfg(test)]
    pub(crate) fn fixed(personal: bool, admin: Option<String>) -> Self {
        Self {
            admin,
            personal: Arc::new(move || personal),
        }
    }

    /// The admin-consent page, for a work or school account only.
    pub(crate) fn page(&self) -> Option<String> {
        if (self.personal)() {
            None
        } else {
            self.admin.clone()
        }
    }

    /// `error`, with what fixes it when it is a refused consent that names no page.
    pub(crate) fn explain(&self, error: Error) -> Error {
        match error {
            Error::Blocked {
                reason: Blocked::AdminConsent,
                ..
            } if (self.personal)() => Error::Auth(
                "Microsoft did not let Hyperbox send mail. Sign in again and allow it.".into(),
            ),
            Error::Blocked {
                reason: Blocked::AdminConsent,
                help: None,
            } => Error::Blocked {
                reason: Blocked::AdminConsent,
                help: self.admin.clone(),
            },
            error => error,
        }
    }
}

/// The submission of an account whose mail is on Graph, with [`Consent::explain`] on its
/// answers.
pub(crate) struct GraphSubmission {
    pub(crate) inner: Arc<dyn MailSubmission>,
    pub(crate) consent: Consent,
}

impl MailSubmission for GraphSubmission {
    fn send<'a>(
        &'a self,
        raw: &'a [u8],
        thread: Option<&'a str>,
    ) -> BoxFuture<'a, Result<SentCopy>> {
        Box::pin(async move {
            self.inner
                .send(raw, thread)
                .await
                .map_err(|error| self.consent.explain(error))
        })
    }
}
