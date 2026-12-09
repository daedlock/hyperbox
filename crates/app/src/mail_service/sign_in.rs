//! The sign-in steps of the account setup: a new Gmail or Microsoft Account, and a sign-in
//! again for one. Each step goes to QML with `googleSignIn` or `microsoftSignIn`.

use std::future::Future;
use std::pin::Pin;
use std::time::UNIX_EPOCH;

use cxx_qt::Threading;
use cxx_qt_lib::QString;
use hyperbox_core::contract::model::{Account, AccountId, Issuer};
use hyperbox_core::contract::{Blocked, Error};
use serde_json::json;

use super::account_state::{engine_now, imap_may_be_off};
use super::{fixing, qobject};
use crate::service::{
    BROWSER_TEXT, MICROSOFT_BROWSER_TEXT, MICROSOFT_WAITING_TEXT, SignInError, WAITING_TEXT,
    done_text, service,
};

impl qobject::MailService {
    pub(super) fn add_gmail_account(&self, hint: &QString) {
        let hint = hint.to_string().trim().to_owned();
        self.run_google_sign_in(None, (!hint.is_empty()).then_some(hint));
    }

    pub(super) fn add_microsoft_account(&self, hint: &QString) {
        let hint = hint.to_string().trim().to_owned();
        self.run_microsoft_sign_in(None, (!hint.is_empty()).then_some(hint));
    }

    pub(super) fn confirm_microsoft_account(&self) {
        let qt = self.qt_thread();
        let s = service();
        s.spawn(async move {
            let (state, json) = match s.add_microsoft_account().await {
                Ok(account) => ("done", sign_in_json(done_text(&account, false), "", "")),
                Err(e) => (
                    e.state(),
                    sign_in_json(e.text_for(Issuer::Microsoft), "", &e.details()),
                ),
            };
            let _ = qt.queue(move |service| {
                service.microsoft_sign_in(-1.0, QString::from(state), QString::from(json.as_str()))
            });
        });
    }

    pub(super) fn discard_microsoft_sign_in(&self) {
        service().discard_microsoft_sign_in();
    }

    pub(super) fn cancel_sign_in(&self) {
        service().cancel_sign_in();
    }

    /// Runs a Google sign-in on the mail runtime (a new Account, or `again` for one) and
    /// reports each step with `googleSignIn`. A sign-in that a newer one replaced says nothing.
    /// The sign-in starts here on the GUI thread, so a `cancelGmailSignIn` right after counts.
    pub(super) fn run_google_sign_in(&self, again: Option<AccountId>, hint: Option<String>) {
        let qt = self.qt_thread();
        let s = service();
        let id = again.map_or(-1.0, |a| a.0 as f64);
        let report = move |state: &'static str, text: String, url: String, details: String| {
            let _ = qt.queue(move |service| {
                service.google_sign_in(
                    id,
                    QString::from(state),
                    QString::from(text.as_str()),
                    QString::from(url.as_str()),
                    QString::from(details.as_str()),
                )
            });
        };
        let browser = {
            let report = report.clone();
            move |url: &str| {
                report("browser", BROWSER_TEXT.into(), url.into(), String::new());
                report("waiting", WAITING_TEXT.into(), String::new(), String::new());
            }
        };
        type SignIn = Pin<Box<dyn Future<Output = Result<Account, SignInError>> + Send>>;
        let sign_in: SignIn = match again {
            None => Box::pin(s.add_gmail_account(hint, browser)),
            Some(account) => Box::pin(s.reconnect(account, browser)),
        };
        s.spawn(async move {
            match sign_in.await {
                Ok(account) => {
                    let ends = s
                        .grant_end(account.id)
                        .and_then(|end| end.duration_since(UNIX_EPOCH).ok())
                        .map(|end| end.as_millis() as u64);
                    report(
                        "done",
                        done_text(&account, again.is_some()),
                        String::new(),
                        json!({ "id": account.id.0, "ends": ends }).to_string(),
                    );
                    // The name, aliases and signatures Gmail has; the person can set them too.
                    if again.is_none()
                        && let Err(e) = s.import_gmail_identities(account.id).await
                    {
                        log::warn!("Gmail's send-as addresses did not load: {e}");
                    }
                }
                Err(SignInError::Replaced) => {}
                // The client ID, for the admin who can trust the app (it is in every sign-in
                // link, so it is no secret).
                Err(e @ SignInError::AdminPolicy(_)) => {
                    report(e.state(), e.text(), String::new(), s.google_client_id())
                }
                Err(e) => report(e.state(), e.text(), String::new(), e.details()),
            }
        });
    }

    /// Runs a Microsoft sign-in on the mail runtime (a new Account up to `signedIn`, or `again`
    /// for one up to `done`) and reports each step with `microsoftSignIn`. A sign-in that a
    /// newer one replaced says nothing. It starts here on the GUI thread, so a `cancelSignIn`
    /// right after counts.
    pub(super) fn run_microsoft_sign_in(&self, again: Option<AccountId>, hint: Option<String>) {
        let qt = self.qt_thread();
        let s = service();
        let id = again.map_or(-1.0, |a| a.0 as f64);
        let report = move |state: &'static str, json: String| {
            let _ = qt.queue(move |service| {
                service.microsoft_sign_in(id, QString::from(state), QString::from(json.as_str()))
            });
        };
        let browser = {
            let report = report.clone();
            move |url: &str| {
                report(
                    "browser",
                    sign_in_json(MICROSOFT_BROWSER_TEXT.into(), url, ""),
                );
                report(
                    "waiting",
                    sign_in_json(MICROSOFT_WAITING_TEXT.into(), "", ""),
                );
            }
        };
        let failed = move |e: SignInError| {
            (
                e.state(),
                sign_in_json(e.text_for(Issuer::Microsoft), "", &e.details()),
            )
        };
        type Step = Pin<Box<dyn Future<Output = Option<(&'static str, String)>> + Send>>;
        let step: Step = match again {
            None => {
                let sign_in = s.sign_in_with_microsoft(hint, browser);
                Box::pin(async move {
                    match sign_in.await {
                        Ok(signed_in) => Some((
                            "signedIn",
                            json!({
                                "address": signed_in.address,
                                "mail": signed_in.mail,
                                "sending": signed_in.sending,
                            })
                            .to_string(),
                        )),
                        Err(SignInError::Replaced) => None,
                        Err(e) => Some(failed(e)),
                    }
                })
            }
            Some(account) => {
                // Before the sign-in wakes the loop, so the first sync's answer is not missed.
                let mut events = s.engine.events();
                let sign_in = s.reconnect(account, browser);
                Box::pin(async move {
                    match sign_in.await {
                        // Microsoft signs in even when IMAP is off: the first sync says
                        // whether the mail works (FixOutlookImap, or the Sign-in row on Graph).
                        Ok(signed_in) => {
                            // A new sign-in can carry the approval a blocked service waits for:
                            // the wake does not retry those.
                            for service in s.engine.blocked(account).into_keys() {
                                s.engine.retry_service(account, service);
                            }
                            let answer =
                                fixing::answer(&mut events, account, fixing::ANSWER_LIMIT, || {
                                    engine_now(s, account)
                                })
                                .await;
                            Some(match answer {
                                // An Account on Graph has no IMAP card to say it: Microsoft
                                // refused the mail of the new sign-in.
                                fixing::Answer::Refused
                                    if s.engine.blocked(account).is_empty()
                                        && !s
                                            .account(account)
                                            .is_some_and(|a| imap_may_be_off(&a)) =>
                                {
                                    failed(SignInError::Denied(String::new()))
                                }
                                fixing::Answer::Refused => {
                                    ("refused", sign_in_json(String::new(), "", ""))
                                }
                                fixing::Answer::Works => (
                                    "done",
                                    sign_in_json(
                                        format!("{} is syncing again", signed_in.name),
                                        "",
                                        "",
                                    ),
                                ),
                                fixing::Answer::Offline | fixing::Answer::Failed => {
                                    ("done", sign_in_json(done_text(&signed_in, true), "", ""))
                                }
                            })
                        }
                        Err(SignInError::Replaced) => None,
                        // "Need admin approval" on an Account that waits for that approval:
                        // its card (FixAdminConsent) has the admin page and says it.
                        Err(SignInError::Failed(Error::Blocked {
                            reason: Blocked::AdminConsent,
                            ..
                        })) if s
                            .engine
                            .blocked(account)
                            .values()
                            .any(|(reason, _)| *reason == Blocked::AdminConsent) =>
                        {
                            Some(("refused", sign_in_json(String::new(), "", "")))
                        }
                        Err(e) => Some(failed(e)),
                    }
                })
            }
        };
        s.spawn(async move {
            if let Some((state, json)) = step.await {
                report(state, json);
            }
        });
    }
}

/// The `json` of a `microsoftSignIn` step: its copy, the sign-in page and the error details.
fn sign_in_json(text: String, url: &str, details: &str) -> String {
    json!({ "text": text, "url": url, "details": details }).to_string()
}
