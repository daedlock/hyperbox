//! The account page's fixes: a new app password, "Try again" on a blocked service, and a
//! Microsoft or Fastmail sign-in again. Each one waits for the Account's next answer, so the card
//! can say whether the fix worked.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use cxx_qt::Threading;
use cxx_qt_lib::QString;
use hyperbox_core::contract::model::{AccountId, Issuer};
use hyperbox_core::contract::{Blocked, Error};
use hyperbox_imap::Fingerprint;
use hyperbox_sync::{AccountState, Event, OutboxState, SyncPhase};
use serde_json::json;
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::RecvError;
use tokio::time::{Instant, timeout_at};

use super::account_state::{Since, engine_now, state_texts};
use super::{now_ms, qobject};
use crate::service::{Service, browser_issuer, service};

/// The longest a fix waits for the Account's answer.
pub const ANSWER_LIMIT: Duration = Duration::from_secs(60);

/// What the Account answered after a fix (`fixFinished`'s `state`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// It syncs again.
    Works,
    /// The provider refused again: the sign-in, the password or the approval is still missing.
    Refused,
    /// No network, or the server failed: the fix is not checked yet.
    Offline,
    /// Another failure, or no answer in time.
    Failed,
}

impl Answer {
    pub fn name(self) -> &'static str {
        match self {
            Answer::Works => "done",
            Answer::Refused => "refused",
            Answer::Offline => "offline",
            Answer::Failed => "failed",
        }
    }
}

/// Waits for the Account's first answer after a fix, from `events` (subscribed before the fix
/// started). `now` gives the engine's state of the Account and whether one of its services is
/// still blocked; it decides after missed events and at the `limit`. A first sync can take longer
/// than the `limit`: it works when its `phase` is past the folders, because the server has answered
/// then.
pub async fn answer(
    events: &mut Receiver<Event>,
    account: AccountId,
    limit: Duration,
    now: impl Fn() -> (Option<AccountState>, bool),
    phase: impl Fn() -> Option<SyncPhase>,
) -> Answer {
    let deadline = Instant::now() + limit;
    loop {
        let event = match timeout_at(deadline, events.recv()).await {
            Err(_) => {
                let (state, blocked) = now();
                return match state.as_ref().and_then(of_state) {
                    Some(Answer::Works) if blocked => Answer::Refused,
                    Some(answer) => answer,
                    // Not `Folders`: some sources connect without a request to the server.
                    None if !blocked
                        && matches!(phase(), Some(SyncPhase::Headers | SyncPhase::Changes)) =>
                    {
                        Answer::Works
                    }
                    None => Answer::Failed,
                };
            }
            Ok(Err(RecvError::Closed)) => return Answer::Failed,
            // The missed events may be from before the fix: only a working Account is sure.
            Ok(Err(RecvError::Lagged(_))) => match now() {
                (Some(AccountState::Idle), false) => return Answer::Works,
                _ => continue,
            },
            Ok(Ok(event)) => event,
        };
        match event {
            Event::Account { account: a, state } if a == account => match of_state(&state) {
                // A service that stays blocked answers with its own event.
                Some(Answer::Works) if now().1 => {}
                Some(answer) => return answer,
                None => {}
            },
            Event::ServiceBlocked { account: a, .. } if a == account => return Answer::Refused,
            // Only the Outbox was blocked: a sent Message is the answer.
            Event::Outbox {
                account: a,
                state: OutboxState::Sent,
                ..
            } if a == account && !now().1 => return Answer::Works,
            _ => {}
        }
    }
}

fn of_state(state: &AccountState) -> Option<Answer> {
    match state {
        AccountState::Syncing => None,
        AccountState::Idle => Some(Answer::Works),
        AccountState::SignInNeeded | AccountState::Blocked { .. } => Some(Answer::Refused),
        AccountState::Offline(_) => Some(Answer::Offline),
        AccountState::Failed(_) => Some(Answer::Failed),
    }
}

impl qobject::MailService {
    pub(super) fn reconnect_account(&self, account: f64) {
        if account < 0.0 {
            return;
        }
        let id = AccountId(account as i64);
        match service().account(id).as_ref().and_then(browser_issuer) {
            Some(Issuer::Google) => self.run_google_sign_in(Some(id), None),
            Some(Issuer::Microsoft) => self.run_microsoft_sign_in(Some(id), None),
            Some(Issuer::Fastmail) => self.run_fastmail_sign_in(Some(id), None),
            None => {}
        }
    }

    pub(super) fn change_password(&self, account: f64, password: &QString) {
        let id = AccountId(account as i64);
        let password = crate::account_setup::secret(password);
        self.fix(account, move |s| async move {
            s.change_password(id, &password).await
        });
    }

    pub(super) fn retry_blocked(&self, account: f64) {
        let id = AccountId(account as i64);
        self.fix(account, move |s| async move {
            let blocked = s.engine.blocked(id);
            // Not blocked any more (a new start forgets blocks): a sync is the check.
            if blocked.is_empty() {
                s.engine.wake(id);
            }
            for service in blocked.into_keys() {
                s.engine.retry_service(id, service);
            }
            Ok(())
        });
    }

    pub(super) fn trust_certificate(&self, account: f64, fingerprint: &QString) {
        let id = AccountId(account as i64);
        let shown = Fingerprint::parse(&fingerprint.to_string());
        self.fix(account, move |s| async move {
            let shown = shown.ok_or_else(|| Error::Invalid("No certificate to trust.".into()))?;
            s.trust_new_certificate(id, shown).await
        });
    }

    pub(super) fn decline_certificate(self: Pin<&mut Self>, account: f64) {
        let s = service();
        s.decline_new_certificate(AccountId(account as i64));
        let (_, states) = state_texts(s, &mut Since::default(), now_ms());
        self.set_account_states(states);
    }

    pub(super) fn bridge_certificates(&self, account: f64) {
        let qt = self.qt_thread();
        let s = service();
        let id = AccountId(account as i64);
        s.spawn(async move {
            let json = s.bridge_certificates(id).await.to_string();
            let _ = qt.queue(move |service| {
                service.bridge_certificates_found(account, QString::from(json.as_str()))
            });
        });
    }

    pub(super) fn open_bridge(&self) {
        service().open_bridge();
    }

    /// Runs a fix of the account page and answers with `fixFinished` when the Account has
    /// answered (see [`answer`]).
    fn fix<F, Fut>(&self, account: f64, start: F)
    where
        F: FnOnce(&'static Service) -> Fut + Send + 'static,
        Fut: Future<Output = Result<(), Error>> + Send + 'static,
    {
        let qt = self.qt_thread();
        let s = service();
        let id = AccountId(account as i64);
        // Before the fix starts, so its first answer is not missed.
        let mut events = s.engine.events();
        s.spawn(async move {
            let (state, text) = match start(s).await {
                Ok(()) => {
                    let answer = answer(
                        &mut events,
                        id,
                        ANSWER_LIMIT,
                        || engine_now(s, id),
                        || s.engine.sync_phase(id),
                    )
                    .await;
                    (answer.name(), String::new())
                }
                Err(Error::Blocked {
                    reason: Blocked::TrustChanged,
                    ..
                }) => ("changed", String::new()),
                Err(e) => ("failed", e.to_string()),
            };
            let _ = qt.queue(move |service| {
                service.fix_finished(account, QString::from(state), QString::from(text.as_str()))
            });
        });
    }

    pub(super) fn request_services(&self, account: f64) {
        let qt = self.qt_thread();
        let s = service();
        let id = AccountId(account as i64);
        s.spawn(async move {
            let calendars = s
                .engine
                .read(move |store| store.calendar_cursors(id))
                .await
                .map_or(0, |cursors| cursors.len());
            let json = json!({ "calendars": calendars }).to_string();
            let _ = qt.queue(move |service| {
                service.services_ready(account, QString::from(json.as_str()))
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyperbox_conformance::engine::{gmail_account, run_for, setup};
    use hyperbox_conformance::mail::{Fake, Script, gmail_folders};
    use hyperbox_core::contract::{Blocked, Error};
    use hyperbox_sync::{OutboxId, Service};
    use tokio::sync::broadcast;

    const ME: AccountId = AccountId(3);
    const OTHER: AccountId = AccountId(4);

    fn state(account: AccountId, state: AccountState) -> Event {
        Event::Account { account, state }
    }
    fn blocked(account: AccountId) -> Event {
        Event::ServiceBlocked {
            account,
            service: Service::Mail,
            reason: Blocked::AdminConsent,
            help: None,
        }
    }

    /// Runs `answer` over `sent` (then a closed channel) with the engine's `now`.
    async fn answer_to(sent: Vec<Event>, now: (Option<AccountState>, bool)) -> Answer {
        let (tx, mut rx) = broadcast::channel(8);
        for event in sent {
            tx.send(event).expect("a receiver");
        }
        drop(tx);
        answer(
            &mut rx,
            ME,
            Duration::from_secs(5),
            move || now.clone(),
            || None,
        )
        .await
    }

    #[tokio::test]
    async fn the_first_settled_state_of_the_account_is_the_answer() {
        let idle = (Some(AccountState::Idle), false);
        // Another Account's states and the round's Syncing are not answers.
        let works = answer_to(
            vec![
                state(OTHER, AccountState::SignInNeeded),
                state(ME, AccountState::Syncing),
                state(ME, AccountState::Idle),
            ],
            idle.clone(),
        )
        .await;
        assert_eq!(works, Answer::Works);
        let refused = answer_to(
            vec![
                state(ME, AccountState::Syncing),
                state(ME, AccountState::SignInNeeded),
            ],
            idle.clone(),
        )
        .await;
        assert_eq!(refused, Answer::Refused);
        let offline = AccountState::Offline(Error::Offline("x".into()));
        assert_eq!(
            answer_to(vec![state(ME, offline)], idle.clone()).await,
            Answer::Offline
        );
        let failed = AccountState::Failed(Error::Storage("x".into()));
        assert_eq!(
            answer_to(vec![state(ME, failed)], idle).await,
            Answer::Failed
        );
    }

    /// "Try again" on a blocked service: blocked again is refused, even with no state change
    /// (Blocked to Blocked sends no `Account` event); an Idle while a service stays blocked is
    /// not the answer.
    #[tokio::test]
    async fn a_service_blocked_again_is_refused() {
        let still = (Some(AccountState::Idle), true);
        assert_eq!(
            answer_to(vec![blocked(OTHER), blocked(ME)], still.clone()).await,
            Answer::Refused
        );
        assert_eq!(
            answer_to(
                vec![state(ME, AccountState::Idle), blocked(ME)],
                still.clone()
            )
            .await,
            Answer::Refused
        );
        let sent = Event::Outbox {
            id: OutboxId(1),
            account: ME,
            state: OutboxState::Sent,
        };
        assert_eq!(
            answer_to(vec![sent], (Some(AccountState::Idle), false)).await,
            Answer::Works
        );
    }

    #[tokio::test]
    async fn with_no_answer_in_time_the_engine_state_decides() {
        let (_tx, mut rx) = broadcast::channel::<Event>(8);
        let syncing = || Some(AccountState::Syncing);
        for (now, phase, expected) in [
            ((Some(AccountState::Idle), false), None, Answer::Works),
            ((Some(AccountState::Idle), true), None, Answer::Refused),
            ((syncing(), false), None, Answer::Failed),
            ((syncing(), false), Some(SyncPhase::Folders), Answer::Failed),
            ((syncing(), false), Some(SyncPhase::Headers), Answer::Works),
            ((syncing(), false), Some(SyncPhase::Changes), Answer::Works),
            ((syncing(), true), Some(SyncPhase::Changes), Answer::Failed),
            ((None, false), None, Answer::Failed),
        ] {
            let limit = Duration::from_millis(20);
            let got = answer(&mut rx, ME, limit, move || now.clone(), || phase).await;
            assert_eq!(got, expected);
        }
    }

    /// Missed events can be from before the fix: only a working Account ends the wait.
    #[tokio::test]
    async fn after_missed_events_only_a_working_account_answers() {
        let (tx, mut rx) = broadcast::channel(1);
        tx.send(state(ME, AccountState::Syncing))
            .expect("a receiver");
        tx.send(state(ME, AccountState::Syncing))
            .expect("a receiver");
        let refused = answer(
            &mut rx,
            ME,
            Duration::from_millis(20),
            || (Some(AccountState::SignInNeeded), false),
            || None,
        )
        .await;
        // Not answered at the lag: the limit decided.
        assert_eq!(refused, Answer::Refused);
        tx.send(state(ME, AccountState::Syncing))
            .expect("a receiver");
        tx.send(state(ME, AccountState::Syncing))
            .expect("a receiver");
        let works = answer(
            &mut rx,
            ME,
            Duration::from_millis(20),
            || (Some(AccountState::Idle), false),
            || None,
        )
        .await;
        assert_eq!(works, Answer::Works);
    }

    /// The answer of an account with a refused password, after a fix and with a server that is slow
    /// as `slow` says. The sync still runs at the limit.
    async fn answer_of_a_long_sync(slow: impl FnOnce(&mut Script)) -> Answer {
        let fake = Fake::new(gmail_folders());
        fake.script().down = Some(Error::Auth("the password is wrong".into()));
        let t = setup(gmail_account(), fake.clone()).await;
        t.start();
        run_for(1).await;
        let state = || t.engine.account_state(t.account);
        assert_eq!(state(), Some(AccountState::SignInNeeded));

        fake.script().down = None;
        slow(&mut fake.script());
        let mut events = t.engine.events();
        t.engine.wake(t.account);
        let now = || (state(), false);
        let phase = || t.engine.sync_phase(t.account);
        let got = answer(&mut events, t.account, ANSWER_LIMIT, now, phase).await;
        assert_eq!(state(), Some(AccountState::Syncing));
        got
    }

    /// The new password works and the first sync takes longer than the limit: the server has
    /// answered, so the answer is not that it failed.
    #[tokio::test(start_paused = true)]
    async fn a_sync_that_still_runs_at_the_limit_works() {
        let got = answer_of_a_long_sync(|s| s.sync_delay = Some(ANSWER_LIMIT * 2)).await;
        assert_eq!(got, Answer::Works);
    }

    /// `connect` of Gmail's API and of Outlook asks the server nothing, so a sync that waits for
    /// the folders is no sign that the server let the account in.
    #[tokio::test(start_paused = true)]
    async fn a_server_that_does_not_answer_is_not_a_fix_that_works() {
        let got = answer_of_a_long_sync(|s| s.folders_delay = Some(ANSWER_LIMIT * 2)).await;
        assert_eq!(got, Answer::Failed);
    }
}
