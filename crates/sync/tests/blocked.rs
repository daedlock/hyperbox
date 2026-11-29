//! A blocked service (contract v14d): it pauses alone, the poll and a wake never retry it, and
//! `Engine::retry_service` runs it once at once.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hyperbox_conformance::engine::*;
use hyperbox_conformance::mail::*;
use hyperbox_conformance::store::file_store;
use hyperbox_core::contract::calendar::*;
use hyperbox_core::contract::model::{Address, Draft};
use hyperbox_core::contract::query::Query;
use hyperbox_core::contract::session::Session;
use hyperbox_core::contract::{Blocked, BoxFuture, Error, Result};
use hyperbox_sync::{AccountState, DEFAULT_POLL, DEFAULT_UNDO_WINDOW, Engine, Event, Service};

const HELP: &str = "https://login.example.com/adminconsent?client_id=c";

fn blocked() -> Error {
    Error::Blocked {
        reason: Blocked::AdminConsent,
        help: Some(HELP.into()),
    }
}

fn blocked_state() -> AccountState {
    AccountState::Blocked {
        reason: Blocked::AdminConsent,
        help: Some(HELP.into()),
    }
}

fn draft() -> Draft {
    Draft {
        to: vec![Address {
            name: None,
            email: "lina@example.com".into(),
        }],
        subject: "Hello".into(),
        text: "Hello.".into(),
        ..Draft::default()
    }
}

/// One calendar with no events. `failure` fails every refresh.
#[derive(Default)]
struct Calendar {
    failure: Mutex<Option<Error>>,
    refreshes: AtomicUsize,
}

impl Calendar {
    fn refreshes(&self) -> usize {
        self.refreshes.load(Ordering::SeqCst)
    }
}

impl CalendarSource for Calendar {
    fn capabilities(&self) -> CalendarCapabilities {
        CalendarCapabilities {
            scheduling: Scheduling::None,
            conferences: vec![],
            poll: Duration::from_secs(120),
            writes: true,
        }
    }

    fn calendars(&self) -> BoxFuture<'_, Result<Vec<CalendarInfo>>> {
        Box::pin(async {
            self.refreshes.fetch_add(1, Ordering::SeqCst);
            if let Some(error) = self.failure.lock().unwrap().clone() {
                return Err(error);
            }
            Ok(vec![CalendarInfo {
                remote_id: "home".into(),
                name: "Home".into(),
                primary: true,
                writable: true,
                ..Default::default()
            }])
        })
    }

    fn changes<'a>(
        &'a self,
        _: &'a str,
        _: &'a CalendarRange,
        _: Option<&'a CalendarCursor>,
    ) -> BoxFuture<'a, Result<CalendarPage>> {
        Box::pin(async {
            Ok(CalendarPage {
                objects: vec![],
                skipped: 0,
                items: vec![],
                removed: vec![],
                cursor: CalendarCursor("c".into()),
                more: false,
                coverage: Coverage::Window,
            })
        })
    }
}

/// The calls of `fake` other than `send`: what the mail service asked.
fn mail_calls(fake: &Fake) -> usize {
    fake.script()
        .calls
        .iter()
        .filter(|(name, _)| *name != "send")
        .count()
}

fn send_calls(fake: &Fake) -> usize {
    fake.script()
        .calls
        .iter()
        .filter(|(name, _)| *name == "send")
        .count()
}

fn blocked_events(events: &[Event]) -> Vec<Service> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::ServiceBlocked {
                service,
                reason: Blocked::AdminConsent,
                help: Some(help),
                ..
            } if help == HELP => Some(*service),
            _ => None,
        })
        .collect()
}

fn calendar_states(events: &[Event]) -> Vec<AccountState> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::CalendarState { state, .. } => Some(state.clone()),
            _ => None,
        })
        .collect()
}

/// An Account whose mail, submission and calendar are three parts.
struct Parts {
    mail: Arc<Fake>,
    submit: Arc<Fake>,
    calendar: Arc<Calendar>,
}

impl Parts {
    fn new() -> Self {
        let mail = Fake::new(gmail_folders());
        mail.page(vec![inbox(1)], "c1", false);
        Self {
            mail,
            submit: Fake::new(gmail_folders()),
            calendar: Arc::default(),
        }
    }

    fn session(&self) -> Session {
        Session {
            mail: self.mail.clone(),
            submit: self.submit.clone(),
            calendar: Some(self.calendar.clone()),
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_blocked_mail_service_keeps_the_calendar_and_the_outbox_running() {
    let parts = Parts::new();
    parts.mail.script().down = Some(blocked());
    let mut t = setup(gmail_account(), parts.mail.clone()).await;
    t.engine
        .start(t.account, parts.session(), DEFAULT_POLL)
        .unwrap();
    run_for(1).await;

    let events = t.events();
    assert_eq!(blocked_events(&events), [Service::Mail]);
    assert_eq!(t.engine.account_state(t.account), Some(blocked_state()));
    assert_eq!(
        t.engine.blocked(t.account).get(&Service::Mail),
        Some(&(Blocked::AdminConsent, Some(HELP.into())))
    );
    assert_eq!(calendar_states(&events).last(), Some(&AccountState::Idle));

    // The calendar polls on, and the Outbox sends.
    t.engine.send(t.account, draft(), None, None).await.unwrap();
    run_for(300).await;
    assert!(
        parts.calendar.refreshes() >= 3,
        "{}",
        parts.calendar.refreshes()
    );
    assert_eq!(parts.submit.script().sent.len(), 1);
    assert_eq!(t.engine.account_state(t.account), Some(blocked_state()));
}

#[tokio::test(start_paused = true)]
async fn a_blocked_service_is_never_retried_on_the_poll_or_a_wake() {
    let parts = Parts::new();
    parts.mail.script().down = Some(blocked());
    *parts.calendar.failure.lock().unwrap() = Some(blocked());
    let mut t = setup(gmail_account(), parts.mail.clone()).await;
    t.engine
        .start(t.account, parts.session(), DEFAULT_POLL)
        .unwrap();
    run_for(1).await;
    let mut services = blocked_events(&t.events());
    services.sort_by_key(|s| format!("{s:?}"));
    assert_eq!(services, [Service::Calendar, Service::Mail]);
    let (mail, calendar) = (mail_calls(&parts.mail), parts.calendar.refreshes());
    assert_eq!((mail, calendar), (1, 1));

    for _ in 0..5 {
        t.engine.wake(t.account);
        t.engine.sync_calendar(t.account);
        run_for(20 * 60).await;
    }
    assert_eq!(mail_calls(&parts.mail), mail);
    assert_eq!(parts.calendar.refreshes(), calendar);
    assert!(blocked_events(&t.events()).is_empty());
    assert_eq!(t.engine.account_state(t.account), Some(blocked_state()));
}

#[tokio::test(start_paused = true)]
async fn retry_service_after_the_admin_consents_clears_the_state() {
    let parts = Parts::new();
    parts.mail.script().down = Some(blocked());
    *parts.calendar.failure.lock().unwrap() = Some(blocked());
    let mut t = setup(gmail_account(), parts.mail.clone()).await;
    t.engine
        .start(t.account, parts.session(), DEFAULT_POLL)
        .unwrap();
    run_for(1).await;
    t.events();

    // Not yet: one try, blocked again.
    t.engine.retry_service(t.account, Service::Mail);
    run_for(1).await;
    assert_eq!(mail_calls(&parts.mail), 2);
    assert_eq!(blocked_events(&t.events()), [Service::Mail]);
    assert_eq!(t.engine.account_state(t.account), Some(blocked_state()));

    // The admin allowed it.
    parts.mail.script().down = None;
    *parts.calendar.failure.lock().unwrap() = None;
    t.engine.retry_service(t.account, Service::Mail);
    run_for(1).await;
    assert_eq!(t.engine.account_state(t.account), Some(AccountState::Idle));
    assert_eq!(t.threads(Query::default()).await.len(), 1);
    assert!(!t.engine.blocked(t.account).contains_key(&Service::Mail));
    // The calendar still waits for its own retry.
    assert_eq!(parts.calendar.refreshes(), 1);
    assert!(t.engine.blocked(t.account).contains_key(&Service::Calendar));

    t.engine.retry_service(t.account, Service::Calendar);
    run_for(1).await;
    assert_eq!(parts.calendar.refreshes(), 2);
    assert_eq!(
        calendar_states(&t.events()).last(),
        Some(&AccountState::Idle)
    );
    assert!(t.engine.blocked(t.account).is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_blocked_submission_keeps_the_message_queued_and_the_mail_syncing() {
    let parts = Parts::new();
    parts.submit.script().down = Some(blocked());
    let mut t = setup(gmail_account(), parts.mail.clone()).await;
    t.engine
        .start(t.account, parts.session(), DEFAULT_POLL)
        .unwrap();
    let id = t.engine.send(t.account, draft(), None, None).await.unwrap();
    run_for(DEFAULT_UNDO_WINDOW.as_secs() + 1).await;
    assert_eq!(blocked_events(&t.events()), [Service::Submit]);
    assert_eq!(send_calls(&parts.submit), 1);

    // Never sent again by itself; the mail syncs on.
    let synced = mail_calls(&parts.mail);
    run_for(20 * 60).await;
    assert_eq!(send_calls(&parts.submit), 1);
    assert!(mail_calls(&parts.mail) > synced);
    assert_eq!(t.engine.account_state(t.account), Some(AccountState::Idle));
    let outbox = t.engine.outbox().await.unwrap();
    assert_eq!(outbox.len(), 1);
    assert_eq!(outbox[0].state, hyperbox_sync::OutboxState::Queued);

    parts.submit.script().down = None;
    t.engine.retry_service(t.account, Service::Submit);
    run_for(1).await;
    assert_eq!(parts.submit.script().sent.len(), 1);
    assert!(t.events().iter().any(|e| matches!(
        e,
        Event::Outbox { id: sent, state: hyperbox_sync::OutboxState::Sent, .. } if *sent == id
    )));
}

/// The block lives in memory: a new engine tries the service once at its start, so an admin
/// who allowed Hyperbox while it was closed needs no click.
#[tokio::test(start_paused = true)]
async fn a_new_engine_tries_a_blocked_service_once() {
    let dir = tempfile::tempdir().unwrap();
    let queue = dir.path().join("queue.sqlite3");
    let parts = Parts::new();
    parts.mail.script().down = Some(blocked());
    let engine = Engine::open(file_store(&dir), &queue, DEFAULT_UNDO_WINDOW)
        .await
        .unwrap();
    let account = engine.add_account(gmail_account()).await.unwrap();
    engine
        .start(account, parts.session(), DEFAULT_POLL)
        .unwrap();
    run_for(1).await;
    assert_eq!(engine.account_state(account), Some(blocked_state()));
    engine.shutdown().await;
    drop(engine);

    // Still blocked: one try, then it waits again.
    let engine = Engine::open(file_store(&dir), &queue, DEFAULT_UNDO_WINDOW)
        .await
        .unwrap();
    engine
        .start(account, parts.session(), DEFAULT_POLL)
        .unwrap();
    run_for(20 * 60).await;
    assert_eq!(mail_calls(&parts.mail), 2);
    assert_eq!(engine.account_state(account), Some(blocked_state()));
    engine.shutdown().await;
    drop(engine);

    // Allowed while Hyperbox was closed: the next start syncs.
    parts.mail.script().down = None;
    let engine = Engine::open(file_store(&dir), &queue, DEFAULT_UNDO_WINDOW)
        .await
        .unwrap();
    engine
        .start(account, parts.session(), DEFAULT_POLL)
        .unwrap();
    run_for(1).await;
    assert_eq!(engine.account_state(account), Some(AccountState::Idle));
    assert!(engine.blocked(account).is_empty());
}
