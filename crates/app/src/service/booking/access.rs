//! The accounts' calendar access as booking gives it to the service: the keyring and Google
//! consent, and the service calls that add, renew and remove an account's access.

use std::sync::Mutex as StdMutex;

use hyperbox_auth::{SecretKind, grants};
use hyperbox_booking::model::*;
use hyperbox_booking::{Client, Failure};
use hyperbox_core::contract::BoxFuture;
use hyperbox_core::contract::model::AccountId;
use tokio::sync::oneshot;

use super::defaults::calendar_kind;
use super::{Answer, Bookings, Consent, Kind, Refusal, service};
use crate::service::calendar::ConsentError;

impl Bookings {
    /// Gives the service the calendar access of one more account (or new access after a
    /// revoked token).
    pub async fn add_access(&self, id: AccountId, consent: &dyn Consent) -> Answer<Connection> {
        let client = self.client().await;
        let connection = self.connect(&client, id, consent).await?;
        self.reload().await;
        Ok(connection)
    }

    /// Gives the service an account's access. A Google grant that the calendar refuses
    /// (revoked, or issued for an earlier Google client of Hyperbox) is removed and asked for
    /// once more in the browser. Each grant is renewed at most once: a second refusal of the
    /// same grant is the error, never a loop.
    pub(super) async fn connect(
        &self,
        client: &Client,
        account: AccountId,
        consent: &dyn Consent,
    ) -> Answer<Connection> {
        let id = account.0.to_string();
        let mut renewed = Vec::new();
        loop {
            let credential = self.access.credential(account, consent).await?;
            let failure = match client.put_connection(&id, &credential).await {
                Ok(connection) => return Ok(connection),
                Err(failure) => failure,
            };
            match refused_grant(&credential, &failure) {
                Some(dead) if !renewed.contains(&dead) => {
                    self.access.forget(account, dead).await?;
                    renewed.push(dead);
                }
                Some(_) => {
                    return Err(Refusal {
                        text: refused_text(&credential),
                        ..failure.into()
                    });
                }
                None => return Err(step_refusal(failure)),
            }
        }
    }

    /// The service forgets an account's access; its calendars leave the lists.
    pub async fn remove_access(&self, id: AccountId) -> Answer<()> {
        self.client()
            .await
            .delete_connection(&id.0.to_string())
            .await?;
        self.reload().await;
        Ok(())
    }
}

/// What the setup says when the service stops answering during "Turn on".
const NO_ANSWER: &str =
    "No answer from the booking service. Check your connection, then try again.";

/// A failed step of "Turn on" in words for the step list: one that may pass later asks to try
/// again; a refusal says what the service said.
pub(super) fn step_refusal(failure: Failure) -> Refusal {
    if failure.retries() {
        Refusal {
            text: NO_ANSWER.into(),
            field: String::new(),
            code: "unreachable".into(),
        }
    } else {
        failure.into()
    }
}

/// The Google grant that a refusal of an account's access names: the service checks each
/// grant with Google and names the one Google refused (`invalid` on `refreshToken` or
/// `readRefreshToken`).
fn refused_grant(credential: &Credential, failure: &Failure) -> Option<SecretKind> {
    let Credential::Google {
        read_refresh_token, ..
    } = credential
    else {
        return None;
    };
    if !failure.is("invalid") {
        return None;
    }
    match failure.field.as_deref()? {
        "refreshToken" => Some(SecretKind::CalendarWriteRefreshToken),
        "readRefreshToken" if read_refresh_token.is_some() => {
            Some(SecretKind::CalendarRefreshToken)
        }
        _ => None,
    }
}

/// What the setup says when Google refuses a renewed grant too: the account it is about.
fn refused_text(credential: &Credential) -> String {
    let account = match credential {
        Credential::Google { account, .. } | Credential::CalDav { account, .. } => account,
    };
    format!("Gmail · {account}: Google refused this calendar sign-in.")
}

/// The accounts' calendar access as booking gives it to the service: the app's keyring and
/// Google consent ([`Keyring`]), a fake in tests.
pub(super) trait Access: Send + Sync {
    /// An account's access now; a Google grant that is missing is asked for in the browser.
    fn credential<'a>(
        &'a self,
        id: AccountId,
        consent: &'a dyn Consent,
    ) -> BoxFuture<'a, Answer<Credential>>;

    /// Removes a Google grant that the calendar refused, so the next `credential` asks for it
    /// again.
    fn forget(&self, id: AccountId, grant: SecretKind) -> BoxFuture<'_, Answer<()>>;

    /// Stops a Google consent that waits in the browser.
    fn cancel(&self);
}

/// [`Access`] from the keyring, with Google consent in the browser.
#[derive(Default)]
pub(super) struct Keyring {
    /// A Google consent that waits in the browser.
    consent: StdMutex<Option<oneshot::Sender<()>>>,
}

impl Access for Keyring {
    fn credential<'a>(
        &'a self,
        id: AccountId,
        consent: &'a dyn Consent,
    ) -> BoxFuture<'a, Answer<Credential>> {
        Box::pin(self.load(id, consent))
    }

    fn forget(&self, id: AccountId, grant: SecretKind) -> BoxFuture<'_, Answer<()>> {
        Box::pin(async move {
            let secrets = service()
                .secrets
                .clone()
                .ok_or_else(|| Refusal::text("Booking needs the system keyring."))?;
            grants::forget(secrets.as_ref(), id, grant)
                .await
                .map_err(|_| Refusal::text("Hyperbox could not change your keyring."))
        })
    }

    fn cancel(&self) {
        if let Some(cancel) = self.consent.lock().ok().and_then(|mut c| c.take()) {
            let _ = cancel.send(());
        }
    }
}

impl Keyring {
    /// Google: the events grant and, for an account with its own calendar grant, the read
    /// grant; each is asked for in the browser when it is missing or another Google client
    /// issued it. CalDAV: the calendar home, the login name and its password.
    async fn load(&self, id: AccountId, consent: &dyn Consent) -> Answer<Credential> {
        let s = service();
        let account = s
            .account(id)
            .ok_or_else(|| Refusal::text("This account was removed."))?;
        if s.is_demo() {
            return Ok(match calendar_kind(&account) {
                Some(Kind::CalDav { url, user, .. }) => Credential::CalDav {
                    account: account.address.clone(),
                    url,
                    username: user,
                    password: "demo".into(),
                },
                _ => Credential::Google {
                    account: account.address.clone(),
                    refresh_token: "demo".into(),
                    read_refresh_token: None,
                },
            });
        }
        let secrets = s
            .secrets
            .clone()
            .ok_or_else(|| Refusal::text("Booking needs the system keyring."))?;
        match calendar_kind(&account) {
            Some(Kind::Google { own_read_grant }) => {
                let client = crate::service::calendar::oauth()
                    .map_err(|e| Refusal::text(crate::calendar_week::user_text(&e)))?;
                let client = client.client_id();
                let refresh_token = self
                    .grant(id, SecretKind::CalendarWriteRefreshToken, client, consent)
                    .await?
                    .ok_or_else(|| {
                        Refusal::text("Google did not give Hyperbox permission to add events.")
                    })?;
                // Only a grant of its own: the mail grant never leaves this computer.
                let read_refresh_token = if own_read_grant {
                    self.grant(id, SecretKind::CalendarRefreshToken, client, consent)
                        .await?
                } else {
                    None
                };
                Ok(Credential::Google {
                    account: account.address.clone(),
                    refresh_token,
                    read_refresh_token,
                })
            }
            Some(Kind::CalDav { url, user, secret }) => {
                let password = secrets
                    .load(id, secret)
                    .await
                    .ok()
                    .flatten()
                    .ok_or_else(|| Refusal::text("No password is saved for this account."))?;
                Ok(Credential::CalDav {
                    account: account.address.clone(),
                    url,
                    username: user,
                    password,
                })
            }
            None => Err(Refusal::text(format!(
                "Booking cannot use the calendar of {} yet.",
                account.address
            ))),
        }
    }

    /// A Google calendar grant of `client`, asked for in the browser when there is none.
    async fn grant(
        &self,
        id: AccountId,
        kind: SecretKind,
        client: &str,
        consent: &dyn Consent,
    ) -> Answer<Option<String>> {
        let secrets = service()
            .secrets
            .clone()
            .ok_or_else(|| Refusal::text("Booking needs the system keyring."))?;
        let load = || grants::load(secrets.as_ref(), id, kind, client);
        let unread = |_| Refusal::text("Hyperbox could not read your keyring.");
        if let Some(grant) = load().await.map_err(unread)? {
            return Ok(Some(grant));
        }
        self.ask(id, kind, consent).await?;
        load().await.map_err(unread)
    }

    /// The Google consent for one calendar grant (the browser opens).
    async fn ask(&self, id: AccountId, kind: SecretKind, consent: &dyn Consent) -> Answer<()> {
        let (cancel, cancelled) = oneshot::channel();
        if let Ok(mut open) = self.consent.lock() {
            *open = Some(cancel);
        }
        let browser = |url: &str| consent.browser(id, url);
        let result = if kind == SecretKind::CalendarRefreshToken {
            service().authorize_calendar(id, browser, cancelled).await
        } else {
            service()
                .authorize_calendar_writes(id, browser, cancelled)
                .await
        };
        if let Ok(mut open) = self.consent.lock() {
            *open = None;
        }
        match result {
            Ok(true) => Ok(()),
            Ok(false) => Err(Refusal {
                text: "Booking was not turned on.".into(),
                field: String::new(),
                code: "cancelled".into(),
            }),
            Err(ConsentError::Failed(e)) => Err(Refusal::text(crate::calendar_week::user_text(&e))),
            Err(e) => Err(Refusal::text(e.text())),
        }
    }
}
