//! A CalDAV calendar built from the Account record, on the conformance fake and the real
//! engine: a scoped password failure pauses the calendar alone (ADR 0016 D4), and a refresh
//! saves every calendar with its name and the server's events (HB-191).

use std::sync::Arc;
use std::time::Duration;

use hyperbox_auth::{MemorySecrets, SecretKind, Secrets};
use hyperbox_backends::Backends;
use hyperbox_conformance::caldav::{FakeCalDav, PASSWORD};
use hyperbox_conformance::engine::{Setup, imap_account, setup_on, with_calendar};
use hyperbox_conformance::mail::{Fake, imap_folders};
use hyperbox_conformance::store::file_store;
use hyperbox_core::contract::calendar::CalendarSource;
use hyperbox_core::contract::model::{
    Account, CalendarBackend, CredentialRef, Endpoint, MailBackend, ProfileId, Security,
    ServiceConfig,
};
use hyperbox_store::SqliteStore;
use hyperbox_sync::{AccountState, Event};
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::RecvError;

const USER: &str = "lina@fastmail.com";
const CALDAV: &str = "caldav.fastmail.com";
const HOME: &str = "https://caldav.fastmail.com/dav/calendars/user/lina@fastmail.com/";
const PERSONAL: &str = "/dav/calendars/user/lina@fastmail.com/personal/";
/// The mail loop polls this often, so a test sees it go on.
const MAIL_POLL: Duration = Duration::from_secs(1);
const WAIT: Duration = Duration::from_secs(30);

/// A Fastmail record: IMAP with the account password, the calendar with its own app password.
fn fastmail() -> Account {
    let mut account = imap_account();
    account.address = USER.into();
    account.profile = ProfileId::Fastmail;
    account.mail.backend = MailBackend::Imap(Endpoint {
        host: "imap.fastmail.com".into(),
        port: 993,
        security: Security::Tls,
        user: USER.into(),
    });
    account.calendar = Some(ServiceConfig::new(
        CalendarBackend::CalDav {
            home_set: HOME.into(),
        },
        CredentialRef::CalendarPassword,
    ));
    account
}

struct World {
    t: Setup,
    caldav: Arc<FakeCalDav>,
    secrets: Arc<MemorySecrets>,
    backends: Backends,
    account: Account,
    dir: tempfile::TempDir,
}

/// The engine on a file store with the Fastmail record; the mail part is the scripted fake,
/// the calendar part is what `Backends` builds from the record.
async fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let mail = Fake::new(imap_folders());
    let t = setup_on(fastmail(), mail, file_store(&dir)).await;
    let account = Account {
        id: t.account,
        ..fastmail()
    };
    let caldav = Arc::new(FakeCalDav::fastmail(USER).await);
    let secrets = Arc::new(MemorySecrets::new());
    let secrets_dyn: Arc<dyn Secrets> = secrets.clone();
    let backends = Backends::new(Some(secrets_dyn), None).with_caldav_net(caldav.clone());
    World {
        t,
        caldav,
        secrets,
        backends,
        account,
        dir,
    }
}

impl World {
    async fn secret(&self, kind: SecretKind, value: &str) {
        self.secrets
            .store(self.t.account, kind, value)
            .await
            .unwrap();
    }

    fn calendar(&self) -> Arc<dyn CalendarSource> {
        self.backends
            .calendar(&self.account)
            .expect("a CalDAV part")
    }

    fn store(&self) -> SqliteStore {
        SqliteStore::open(self.dir.path().join("mail.sqlite3")).unwrap()
    }
}

/// The events up to and including the first one `want` takes.
async fn until(events: &mut Receiver<Event>, want: impl Fn(&Event) -> bool) -> Vec<Event> {
    let mut seen = Vec::new();
    tokio::time::timeout(WAIT, async {
        loop {
            match events.recv().await {
                Ok(event) => {
                    let done = want(&event);
                    seen.push(event);
                    if done {
                        return;
                    }
                }
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => panic!("the engine stopped"),
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("no such event in {WAIT:?}: {seen:?}"));
    seen
}

fn calendar_state(event: &Event, want: &AccountState) -> bool {
    matches!(event, Event::CalendarState { state, .. } if state == want)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_calendar_password_pauses_the_calendar_alone_and_mail_keeps_syncing() {
    let mut w = world().await;
    w.secret(SecretKind::Password, "mail-password").await;
    w.secret(SecretKind::CalendarPassword, "revoked-app-password")
        .await;
    let mail = w.t.fake.clone();
    w.t.engine
        .start(
            w.t.account,
            with_calendar(mail.clone(), Some(w.calendar())),
            MAIL_POLL,
        )
        .unwrap();

    let seen = until(&mut w.t.events, |e| {
        calendar_state(e, &AccountState::SignInNeeded)
    })
    .await;
    let syncs = mail.calls("sync").len();
    let more = tokio::time::timeout(WAIT, async {
        while mail.calls("sync").len() < syncs + 2 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await;
    assert!(
        more.is_ok(),
        "mail stopped syncing after the calendar paused"
    );
    let mut later = Vec::new();
    while let Ok(event) = w.t.events.try_recv() {
        later.push(event);
    }
    for event in seen.iter().chain(&later) {
        assert!(
            !matches!(
                event,
                Event::Account {
                    state: AccountState::SignInNeeded | AccountState::Failed(_),
                    ..
                }
            ),
            "mail paused: {event:?}"
        );
    }
    // The calendar sent its password once, and waits for sign-in instead of asking again.
    assert_eq!(w.caldav.authorizations(CALDAV).await, [true]);

    // A new app password and the person's retry: the calendar lists again and is fine.
    w.secret(SecretKind::CalendarPassword, PASSWORD).await;
    w.t.engine.sync_calendar(w.t.account);
    until(&mut w.t.events, |e| calendar_state(e, &AccountState::Idle)).await;
    let requests = w.caldav.requests(CALDAV).await;
    assert!(requests[1].starts_with("PROPFIND"), "{requests:?}");
}

fn stored(store: &SqliteStore) -> (Vec<String>, Vec<String>, Option<String>) {
    use hyperbox_core::contract::store::Store;
    let calendars = store.calendars().unwrap();
    let account = calendars.first().map(|c| c.account);
    let events = store
        .calendar_events(i64::MIN, i64::MAX, "0000-01-01", "9999-12-31")
        .unwrap()
        .into_iter()
        .map(|(_, e)| e.title)
        .collect();
    let cursor = account.and_then(|a| {
        store
            .calendar_cursors(a)
            .unwrap()
            .get(PERSONAL)
            .map(|c| c.0.clone())
    });
    (
        calendars.into_iter().map(|c| c.name).collect(),
        events,
        cursor,
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn a_caldav_refresh_saves_the_calendars_and_their_events() {
    let mut w = world().await;
    w.secret(SecretKind::Password, "mail-password").await;
    w.secret(SecretKind::CalendarPassword, PASSWORD).await;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    let tomorrow = i64::try_from(now.as_millis()).unwrap() + 86_400_000;
    w.caldav.edit(CALDAV, "personal/", |c| {
        c.put_event("lunch", "Lunch", tomorrow)
    });
    w.t.engine
        .start(
            w.t.account,
            with_calendar(w.t.fake.clone(), Some(w.calendar())),
            MAIL_POLL,
        )
        .unwrap();
    until(&mut w.t.events, |e| calendar_state(e, &AccountState::Idle)).await;
    let (mut names, events, cursor) = stored(&w.store());
    names.sort();
    // The task list is left out; the calendars without events are kept with their names.
    assert_eq!(names, ["Holidays", "Personal & family", "Shared"]);
    assert_eq!(events, ["Lunch"]);
    assert!(cursor.is_some_and(|c| c.starts_with("caldav1:")));
}
