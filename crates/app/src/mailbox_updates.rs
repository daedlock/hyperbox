//! `MailboxUpdates` (QML singleton): the version of each mailbox in the person's own Cloudflare
//! account (docs/adr/0031), so that the app can say that an update is there. Only the account's page
//! starts the update, with a token (`cloudflare_setup.rs`).
//!
//! Hyperbox asks each mailbox when it starts, when an account is added, and once a day. A mailbox that
//! does not answer, or does not work, is asked again in an hour. The demo asks nobody.
//!
//! The answer also says if the mailbox has a calendar. The first time that it does, the account gets
//! that calendar: also when another computer did the update.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        // `[{ account, version, works, asking, update }]`, by account id. `version`: the last one that
        // the mailbox said, or null; `works`: false when that version does not open the mail, for
        // example after an update that was interrupted; `asking`: Hyperbox asks it now; `update`:
        // this Hyperbox has a newer one.
        #[qproperty(QString, mailboxes_json, READ, NOTIFY, cxx_name = "mailboxesJson")]
        // The version of a mailbox that this Hyperbox has.
        #[qproperty(i32, version, READ, CONSTANT)]
        type MailboxUpdates = super::MailboxUpdatesRust;

        /// Asks the mailbox of this account now.
        #[qinvokable]
        fn look(self: &MailboxUpdates, account: f64);
    }

    impl cxx_qt::Initialize for MailboxUpdates {}
    impl cxx_qt::Threading for MailboxUpdates {}
}

use std::collections::{BTreeMap, HashSet};
use std::pin::Pin;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use hyperbox_caldav::Quirks;
use hyperbox_cloudflare::{Installed, built_version, calendar_home, installed_version, is_mailbox};
use hyperbox_core::contract::model::{Account, AccountId, MailBackend};
use serde_json::{Value, json};
use tokio::sync::Notify;
use tokio::time::Instant;

use crate::account_setup::caldav_discovered;
use crate::service::{NewCalendar, Service, service};

const HOUR: Duration = Duration::from_secs(3600);
const DAY: Duration = Duration::from_secs(24 * 3600);

/// The accounts to ask now, whatever the last answer was.
static ASKED: Mutex<Vec<AccountId>> = Mutex::new(Vec::new());
static WAKE: Notify = Notify::const_new();

/// The URL of the JMAP session of a mailbox on Cloudflare; `None` for each other account.
pub(crate) fn session(account: &Account) -> Option<&str> {
    match &account.mail.backend {
        MailBackend::Jmap { session } if is_mailbox(session) => Some(session),
        _ => None,
    }
}

/// In the settings of an account whose mailbox is being deleted.
const ENDING: &str = "mailbox_ending";

/// The person started to delete the mailbox of this account, and it cannot be kept any more. Only the
/// marks on Cloudflare say it to the engine, and no read without a token sees them.
pub(crate) fn is_ending(account: &Account) -> bool {
    account.settings[ENDING] == Value::Bool(true)
}

/// The account's settings with its [`is_ending`].
pub(crate) fn with_ending(settings: &Value, ending: bool) -> Value {
    with(settings, ENDING, ending)
}

/// The calendar of the mailbox with this session, when its version has one. It opens with the password
/// of the mail.
pub(crate) fn calendar(session: &str, version: u32) -> Option<NewCalendar> {
    Some(NewCalendar {
        home_set: calendar_home(session, version)?,
        discovered: caldav_discovered(&Quirks::default()),
        password: None,
    })
}

/// In the settings of an account whose mailbox had a calendar when Hyperbox asked.
const CALENDAR_GIVEN: &str = "mailbox_calendar";

/// Hyperbox gave the account the calendar of its mailbox, or the account had a calendar already.
pub(crate) fn gave_calendar(account: &Account) -> bool {
    account.settings[CALENDAR_GIVEN] == Value::Bool(true)
}

/// The account's settings with its [`gave_calendar`].
pub(crate) fn with_calendar_given(settings: &Value) -> Value {
    with(settings, CALENDAR_GIVEN, true)
}

fn with(settings: &Value, key: &str, on: bool) -> Value {
    let mut map = settings.as_object().cloned().unwrap_or_default();
    if on {
        map.insert(key.into(), Value::Bool(true));
    } else {
        map.remove(key);
    }
    Value::Object(map)
}

/// The mailbox of this account can have another version now.
pub(crate) fn look(account: AccountId) {
    let mut asked = ASKED.lock().unwrap_or_else(PoisonError::into_inner);
    asked.push(account);
    WAKE.notify_one();
}

pub struct MailboxUpdatesRust {
    mailboxes_json: QString,
    version: i32,
}

impl Default for MailboxUpdatesRust {
    fn default() -> Self {
        Self {
            mailboxes_json: QString::from("[]"),
            version: i32::try_from(built_version()).unwrap_or(i32::MAX),
        }
    }
}

impl cxx_qt::Initialize for qobject::MailboxUpdates {
    fn initialize(self: Pin<&mut Self>) {
        let qt = self.qt_thread();
        let service = service();
        service.spawn(async move {
            let mut accounts = service.watch_accounts();
            let mut looks = Looks::default();
            loop {
                let asked =
                    std::mem::take(&mut *ASKED.lock().unwrap_or_else(PoisonError::into_inner));
                let ask = |account: Account| async move {
                    let id = account.id;
                    let said = installed(service, account).await;
                    connect_calendar(service, id, said).await;
                    said
                };
                let tell = |json: Value| {
                    let _ = qt.queue(move |updates| updates.hear(&json));
                };
                looks.round(&service.accounts(), &asked, ask, tell).await;
                tokio::select! {
                    changed = accounts.changed() => if changed.is_err() { return },
                    () = WAKE.notified() => {}
                    () = tokio::time::sleep(HOUR) => {}
                }
            }
        });
    }
}

impl qobject::MailboxUpdates {
    fn look(&self, account: f64) {
        look(AccountId(account as i64));
    }

    fn hear(mut self: Pin<&mut Self>, json: &Value) {
        let text = QString::from(json.to_string().as_str());
        if self.mailboxes_json != text {
            self.as_mut().rust_mut().mailboxes_json = text;
            self.mailboxes_json_changed();
        }
    }
}

/// The version that the mailbox says, or `None` when nobody knows it now.
async fn installed(service: &Service, account: Account) -> Option<Installed> {
    // The mailbox of the demo's stage has an update.
    if service.is_demo() {
        return Some(Installed {
            version: built_version() - 1,
            works: true,
        });
    }
    if !service.desktop_enabled() {
        return None;
    }
    let password = match service.password(account.id).await {
        Ok(password) => password?,
        Err(e) => {
            log::info!("a mailbox was not asked for its version: {e}");
            return None;
        }
    };
    let said = installed_version(session(&account)?, &account.address, &password).await;
    match said {
        None => log::info!("a mailbox did not say its version"),
        Some(said) if !said.works => log::warn!("a mailbox does not open its mail"),
        Some(_) => {}
    }
    said
}

/// The account gets the calendar that its mailbox has, now that the mailbox said its version.
async fn connect_calendar(service: &Service, id: AccountId, said: Option<Installed>) {
    if let Some(said) = said.filter(|said| said.works)
        && let Err(e) = service.connect_mailbox_calendar(id, said.version).await
    {
        log::warn!("the calendar of a mailbox was not connected: {e}");
    }
}

/// What the mailboxes said, by account id.
#[derive(Default)]
struct Looks(BTreeMap<i64, Look>);

struct Look {
    said: Option<Installed>,
    asking: bool,
    /// The next time to ask, whether or not the last one had an answer.
    next: Instant,
}

impl Looks {
    /// Asks the mailboxes in `accounts` whose time has come, or that are in `asked`. `tell` hears the
    /// list before and after.
    async fn round<F: Future<Output = Option<Installed>>>(
        &mut self,
        accounts: &[Account],
        asked: &[AccountId],
        ask: impl Fn(Account) -> F,
        tell: impl Fn(Value),
    ) {
        let mailboxes: Vec<&Account> = accounts.iter().filter(|a| session(a).is_some()).collect();
        let there: HashSet<i64> = mailboxes.iter().map(|a| a.id.0).collect();
        self.0.retain(|id, _| there.contains(id));
        let now = Instant::now();
        let mut due = Vec::new();
        for account in mailboxes {
            let look = self.0.entry(account.id.0).or_insert(Look {
                said: None,
                asking: false,
                next: now,
            });
            look.asking = look.next <= now || asked.contains(&account.id);
            if look.asking {
                due.push(account.clone());
            }
        }
        tell(self.json());
        for account in due {
            let id = account.id.0;
            let said = ask(account).await;
            let works = said.is_some_and(|said| said.works);
            if let Some(look) = self.0.get_mut(&id) {
                look.asking = false;
                look.next = Instant::now() + if works { DAY } else { HOUR };
                // Without an answer, the last one is still the best that Hyperbox knows.
                look.said = said.or(look.said);
            }
            tell(self.json());
        }
    }

    fn json(&self) -> Value {
        let list = self.0.iter().map(|(id, look)| {
            json!({
                "account": id,
                "version": look.said.map(|said| said.version),
                "works": look.said.is_none_or(|said| said.works),
                "asking": look.asking,
                "update": look.said.is_some_and(|said| said.version < built_version()),
            })
        });
        list.collect()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use hyperbox_core::contract::model::{CredentialRef, ServiceConfig};
    use hyperbox_demo::demo_accounts;

    use super::*;
    use crate::service::{quiet_jmap_account, real_service};

    /// The first two accounts are mailboxes on Cloudflare.
    fn accounts() -> Vec<Account> {
        let mut accounts = demo_accounts();
        for (n, account) in accounts.iter_mut().take(2).enumerate() {
            let session =
                format!("https://hyperbox-mail-0123456789a{n}.lina.workers.dev/.well-known/jmap");
            account.id = AccountId(n as i64 + 1);
            account.mail =
                ServiceConfig::new(MailBackend::Jmap { session }, CredentialRef::Password);
        }
        assert!(accounts.len() > 2, "one account of another provider");
        accounts
    }

    #[tokio::test(start_paused = true)]
    async fn each_mailbox_is_asked_once_a_day_and_one_that_does_not_work_each_hour() {
        let accounts = accounts();
        let (first, second) = (accounts[0].id, accounts[1].id);
        let answers = Cell::new((Some(1), true));
        let asked = RefCell::new(Vec::new());
        let ask = |account: Account| {
            asked.borrow_mut().push(account.id);
            let (version, works) = answers.get();
            let said = version.map(|version| Installed { version, works });
            async move { said }
        };
        let last = RefCell::new(Value::Null);
        let tell = |json| *last.borrow_mut() = json;
        let mut looks = Looks::default();
        let of_first = |key: &str| last.borrow()[0][key].clone();

        looks.round(&accounts, &[], ask, tell).await;
        assert_eq!(asked.take(), [first, second], "no other account");
        assert_eq!(of_first("update"), json!(true));
        looks.round(&accounts, &[], ask, tell).await;
        assert!(asked.take().is_empty(), "not again on the same day");
        looks.round(&accounts, &[second], ask, tell).await;
        assert_eq!(asked.take(), [second], "but when somebody asks");

        // A version that does not open its mail, then no answer: the last one still counts.
        tokio::time::advance(DAY).await;
        for (answer, works) in [
            ((Some(built_version()), false), false),
            ((None, true), false),
        ] {
            answers.set(answer);
            looks.round(&accounts, &[], ask, tell).await;
            assert_eq!(asked.take().len(), 2);
            assert_eq!(of_first("version"), json!(built_version()));
            assert_eq!(of_first("works"), json!(works));
            assert_eq!(of_first("update"), json!(false));
            tokio::time::advance(HOUR).await;
        }
        looks.round(&accounts[1..], &[], ask, tell).await;
        assert_eq!(last.borrow().as_array().unwrap().len(), 1);
    }

    /// The update can come from another computer: this one hears of it when it asks for the version.
    #[tokio::test]
    async fn an_account_gets_the_calendar_when_its_mailbox_says_that_it_has_one() {
        let dir = tempfile::tempdir().unwrap();
        let service = tokio::task::spawn_blocking(move || {
            let secrets = std::sync::Arc::new(hyperbox_auth::MemorySecrets::new());
            (real_service(dir.path(), secrets), dir)
        });
        let (service, _dir) = service.await.unwrap();
        let session = "https://hyperbox-mail-0123456789ab.lina.workers.dev/.well-known/jmap";
        let id = quiet_jmap_account(&service, "me@example.com", session, "a-password").await;
        let said = |version, works| Some(Installed { version, works });
        for nothing in [None, said(1, true), said(2, true), said(3, false)] {
            connect_calendar(&service, id, nothing).await;
            assert_eq!(service.account(id).unwrap().calendar, None, "{nothing:?}");
        }
        connect_calendar(&service, id, said(3, true)).await;
        assert!(service.account(id).unwrap().calendar.is_some());
        // The runtime of the service cannot end inside of this one.
        tokio::task::spawn_blocking(move || drop(service))
            .await
            .unwrap();
    }

    #[test]
    fn the_end_of_a_mailbox_leaves_the_other_settings() {
        let mut account = accounts().remove(0);
        account.settings = json!({ "sync_days": 30 });
        assert!(!is_ending(&account));
        account.settings = with_ending(&account.settings, true);
        assert!(is_ending(&account));
        assert_eq!(account.settings["sync_days"], 30);
        account.settings = with_ending(&account.settings, false);
        assert_eq!(account.settings, json!({ "sync_days": 30 }));
    }
}
