//! `MailService` (QML singleton): the Accounts, the sync status, the demo's clock, and the user's
//! flag actions on Threads (local-first through the sync engine; archive and trash are on
//! `ThreadListModel`, which takes the row out at once). `ThreadReader`: one open Thread as JSON
//! for the reader, read off the GUI thread, with its neighbors read ahead, and read again when
//! the engine changes the store.

mod documents;
mod fixing;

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
        // `[{ id, tone, name, address, provider, server, syncWindow }]`, for the account dots and
        // Settings. `provider`: `gmail` for Google sign-in, `imap` for a password account;
        // `server`: "imap host · smtp host" for a password account,
        // else empty; `syncWindow`: days as text, or `all`. It changes when an Account is added,
        // changed or removed.
        #[qproperty(QString, accounts_json, READ, NOTIFY, cxx_name = "accountsJson")]
        // The demo's fixed "now" in ms for `Format.now`; 0 for real mail.
        #[qproperty(f64, now_ms, READ, CONSTANT, cxx_name = "nowMs")]
        // The list footer's status: "Synced just now", "Syncing…", "Offline", "Sync failed",
        // "Waiting for the server" (it failed or asked to wait; not a failure, triage.md H8),
        // "Sign-in needed".
        #[qproperty(QString, status, READ, NOTIFY)]
        // `["address", …]`: the Accounts that are offline now (their files cannot download).
        #[qproperty(QString, offline_json, READ, NOTIFY, cxx_name = "offlineJson")]
        // Each Account's sync state, for the list's loading, offline and empty states (see
        // `account_state`).
        #[qproperty(
            QString,
            account_states_json,
            READ,
            NOTIFY,
            cxx_name = "accountStatesJson"
        )]
        type MailService = super::MailServiceRust;

        /// A short message for a toast, such as an action the server refused.
        #[qsignal]
        fn notice(self: Pin<&mut MailService>, text: QString);

        /// Syncs every Account that is synced, offline or failed now, without the wait ("Check for
        /// new mail"): a person's refresh, with the IMAP full check (contract v14c).
        #[qinvokable]
        fn retry(self: &MailService);

        /// Stars the newest Message, or unstars every starred Message of the Thread.
        #[qinvokable]
        #[cxx_name = "setStarred"]
        fn set_starred(self: &MailService, thread: f64, starred: bool);
        /// Unread: the newest Message; read: every Message of the Thread.
        #[qinvokable]
        #[cxx_name = "setUnread"]
        fn set_unread(self: &MailService, thread: f64, unread: bool);

        /// Reads the target without opening it or changing its read state.
        #[qinvokable]
        #[cxx_name = "requestThreadMenu"]
        fn request_thread_menu(self: Pin<&mut MailService>, thread: f64);
        #[qsignal]
        #[cxx_name = "threadMenuReady"]
        fn thread_menu_ready(self: Pin<&mut MailService>, thread: f64, json: QString);
        /// A source of -1 adds only. The engine validates both folder IDs against the thread.
        #[qinvokable]
        #[cxx_name = "moveThread"]
        fn move_thread(self: &MailService, thread: f64, destination: f64, source: f64);
        #[qinvokable]
        #[cxx_name = "markUnreadFrom"]
        fn mark_unread_from(self: &MailService, thread: f64, message: f64);
        #[qsignal]
        #[cxx_name = "actionCompleted"]
        fn action_completed(self: Pin<&mut MailService>, text: QString);

        /// Google sign-in progress, for `addGmailAccount` (`account` -1) and
        /// `reconnectAccount` (the Account's id). `state`: `browser` (open `url` with
        /// `Qt.openUrlExternally`), `waiting`, `done`, `cancelled`, `denied`, `wrongAccount`,
        /// `duplicate`, `timedOut`, `noClient`, `badClient`, `offline`, `keyring` or `failed`.
        /// `text` is the copy; `details` the error behind `failed` and `keyring`, for "Details".
        #[qsignal]
        #[cxx_name = "googleSignIn"]
        fn google_sign_in(
            self: Pin<&mut MailService>,
            account: f64,
            state: QString,
            text: QString,
            url: QString,
            details: QString,
        );

        /// Microsoft sign-in progress, for `addMicrosoftAccount` and `confirmMicrosoftAccount`
        /// (`account` -1) and `reconnectAccount` (the Account's id). `state`: the states of
        /// `googleSignIn`, `signedIn` ("Add this account?"), and after `reconnectAccount`
        /// `refused`: the sign-in worked, but Microsoft still refused the mail (IMAP off).
        /// `done` after `reconnectAccount` waits for the first sync. `json`:
        /// `{text, url, details}`, and for `signedIn` `{address, mail, sending}` (the servers'
        /// hosts).
        #[qsignal]
        #[cxx_name = "microsoftSignIn"]
        fn microsoft_sign_in(
            self: Pin<&mut MailService>,
            account: f64,
            state: QString,
            json: QString,
        );

        /// Adds a Gmail Account through the browser; progress comes as `googleSignIn`.
        #[qinvokable]
        #[cxx_name = "addGmailAccount"]
        fn add_gmail_account(self: &MailService);
        /// Signs in with Microsoft through the browser; progress comes as `microsoftSignIn`,
        /// up to `signedIn`. Nothing is saved until `confirmMicrosoftAccount`.
        #[qinvokable]
        #[cxx_name = "addMicrosoftAccount"]
        fn add_microsoft_account(self: &MailService);
        /// "Add account" after `signedIn`: saves the Account (`microsoftSignIn` `done`).
        #[qinvokable]
        #[cxx_name = "confirmMicrosoftAccount"]
        fn confirm_microsoft_account(self: &MailService);
        /// "Use another account" or Cancel after `signedIn`: drops the sign-in, saves nothing.
        #[qinvokable]
        #[cxx_name = "discardMicrosoftSignIn"]
        fn discard_microsoft_sign_in(self: &MailService);
        /// Ends the browser sign-in that waits, Google's or Microsoft's (state `cancelled`).
        #[qinvokable]
        #[cxx_name = "cancelSignIn"]
        fn cancel_sign_in(self: &MailService);
        /// Signs an Account in again with the same Google or Microsoft account; progress comes
        /// as `googleSignIn` or `microsoftSignIn`.
        #[qinvokable]
        #[cxx_name = "reconnectAccount"]
        fn reconnect_account(self: &MailService, account: f64);

        /// Saves a new app password for a password Account that the server refused, and syncs
        /// with it at once (the account page's card, HB-223). Answers with `fixFinished`.
        #[qinvokable]
        #[cxx_name = "changePassword"]
        fn change_password(self: &MailService, account: f64, password: &QString);
        /// "Try again" on the Account's blocked services (`Engine::retry_service`; HB-226).
        /// Answers with `fixFinished`.
        #[qinvokable]
        #[cxx_name = "retryBlocked"]
        fn retry_blocked(self: &MailService, account: f64);
        /// "Trust the new certificate" of an Account on Proton Mail Bridge
        /// (`Service::trust_new_certificate`; HB-235). `fingerprint`: the certificate the card
        /// shows (`now` of `bridgeCertificatesFound`). Answers with `fixFinished`; `changed`:
        /// Bridge refused another certificate since, nothing is trusted, and the card reads
        /// the certificates again.
        #[qinvokable]
        #[cxx_name = "trustCertificate"]
        fn trust_certificate(self: &MailService, account: f64, fingerprint: &QString);
        /// "Do not trust": the block stays, and the mail view's banner goes until the next
        /// start (`declined` in `accountStatesJson`).
        #[qinvokable]
        #[cxx_name = "declineCertificate"]
        fn decline_certificate(self: Pin<&mut MailService>, account: f64);
        /// The facts of the Bridge card (`Service::bridge_certificates`). Answers with
        /// `bridgeCertificatesFound`.
        #[qinvokable]
        #[cxx_name = "bridgeCertificates"]
        fn bridge_certificates(self: &MailService, account: f64);
        /// `json`: `{ was, now, launcher }`; `was` and `now` are `{ fingerprint, validFrom }`
        /// or null.
        #[qsignal]
        #[cxx_name = "bridgeCertificatesFound"]
        fn bridge_certificates_found(self: Pin<&mut MailService>, account: f64, json: QString);
        /// Starts Proton Mail Bridge from its desktop entry ("Open Bridge").
        #[qinvokable]
        #[cxx_name = "openBridge"]
        fn open_bridge(self: &MailService);
        /// The end of `changePassword` or `retryBlocked`: `state` is `done` (it syncs again),
        /// `refused` (the provider refused again), `offline` (not checked: no network or the
        /// server failed) or `failed`; `text` says why, for `failed`.
        #[qsignal]
        #[cxx_name = "fixFinished"]
        fn fix_finished(self: Pin<&mut MailService>, account: f64, state: QString, text: QString);

        /// What the account page's Services row needs beyond `accountsJson`. Answers with
        /// `servicesReady`.
        #[qinvokable]
        #[cxx_name = "requestServices"]
        fn request_services(self: &MailService, account: f64);
        /// `json`: `{ calendars }`, the Account's calendars (0 with none or before the first
        /// calendar sync).
        #[qsignal]
        #[cxx_name = "servicesReady"]
        fn services_ready(self: Pin<&mut MailService>, account: f64, json: QString);

        /// Counts the Account's Messages in the Outbox, for the remove dialog. Answers with
        /// `unsentCounted`.
        #[qinvokable]
        #[cxx_name = "countUnsent"]
        fn count_unsent(self: &MailService, account: f64);
        #[qsignal]
        #[cxx_name = "unsentCounted"]
        fn unsent_counted(self: Pin<&mut MailService>, account: f64, count: i32);

        /// Removes the Account with its mail on this computer, its Outbox Messages and its
        /// keyring secrets. Answers with `accountRemoved`.
        #[qinvokable]
        #[cxx_name = "removeAccount"]
        fn remove_account(self: &MailService, account: f64);
        /// `error` is empty when the Account is removed, else why it is not.
        #[qsignal]
        #[cxx_name = "accountRemoved"]
        fn account_removed(self: Pin<&mut MailService>, account: f64, error: QString);

        /// Saves the Account's name and mark (1 … 8); a mark in use swaps with that Account.
        /// Answers with `accountUpdated`.
        #[qinvokable]
        #[cxx_name = "updateAccount"]
        fn update_account(self: &MailService, account: f64, name: &QString, tone: i32);
        /// `error` is empty when the change is saved, else why it is not.
        #[qsignal]
        #[cxx_name = "accountUpdated"]
        fn account_updated(self: Pin<&mut MailService>, account: f64, error: QString);

        /// Saves the sync window of every Account: days as text, or `all`. A running sync keeps
        /// its window until Hyperbox starts again. Answers with `syncWindowSaved`.
        #[qinvokable]
        #[cxx_name = "setSyncWindow"]
        fn set_sync_window(self: &MailService, window: &QString);
        /// `error` is empty when the window is saved, else why it is not.
        #[qsignal]
        #[cxx_name = "syncWindowSaved"]
        fn sync_window_saved(self: Pin<&mut MailService>, error: QString);
    }

    impl cxx_qt::Initialize for MailService {}
    impl cxx_qt::Threading for MailService {}

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        // The open Thread as JSON (see `view::Reader`); empty when none is open.
        #[qproperty(QString, json, READ, NOTIFY)]
        // The id of the Thread that `json` shows; -1 for none. It differs from the Thread asked
        // for while that one loads.
        #[qproperty(f64, shown, READ, NOTIFY)]
        // The selected thread whose first local read failed; -1 while reading or ready.
        #[qproperty(f64, failed_thread, READ, NOTIFY, cxx_name = "failedThread")]
        // Why `failedThread` did not load (old-mail.md R8): database (the store failed) or busy
        // (no answer in 10 s while a write holds the database); empty with no failure.
        #[qproperty(QString, failed_reason, READ, NOTIFY, cxx_name = "failedReason")]
        // Observe this when binding to html(): a body can change with identical header JSON.
        #[qproperty(u32, html_revision, READ, NOTIFY, cxx_name = "htmlRevision")]
        type ThreadReader = super::ThreadReaderRust;

        /// A change of identity can change reply recipients in every account.
        #[qinvokable]
        #[cxx_name = "refreshAccounts"]
        fn refresh_accounts(self: Pin<&mut ThreadReader>);

        /// Opens the Thread with this id (-1 closes the reader). A Thread read ahead with
        /// `prefetch` shows at once.
        #[qinvokable]
        fn open(self: Pin<&mut ThreadReader>, thread: f64);

        /// Tries the selected thread's failed local read again.
        #[qinvokable]
        #[cxx_name = "retryRead"]
        fn retry_read(self: Pin<&mut ThreadReader>, thread: f64);

        /// Replaces the desired visible missing bodies. warm names one collapsed card, or -1.
        #[qinvokable]
        #[cxx_name = "requestBodies"]
        fn request_bodies(self: Pin<&mut ThreadReader>, thread: f64, ids: &QString, warm: f64);

        /// A speculative request ended, including when another reader used the spare slot.
        #[qsignal]
        #[cxx_name = "preloadFinished"]
        fn preload_finished(self: Pin<&mut ThreadReader>, thread: f64, message: f64);

        /// Some expanded messages still lack their body after a fetch stopped. `kind` says why
        /// (MessageCard `bodyState`): offline, busy (the server asked to wait until `retry_at`,
        /// Unix ms), deleted (gone from the server) or failed.
        #[qsignal]
        #[cxx_name = "bodiesUnavailable"]
        fn bodies_unavailable(
            self: Pin<&mut ThreadReader>,
            thread: f64,
            ids: QString,
            kind: QString,
            retry_at: f64,
        );

        /// Reads a Thread ahead, such as the neighbors of the open one, so it opens at once.
        #[qinvokable]
        fn prefetch(self: Pin<&mut ThreadReader>, thread: f64);

        /// A readable local alternative if Chromium rejects the HTML document.
        #[qinvokable]
        #[cxx_name = "bodyAsText"]
        fn body_as_text(self: Pin<&mut ThreadReader>, message: f64) -> QString;

        /// The document a web view loads for an open Message whose `html` is true (see
        /// `html::document`); `images`: remote images may load; `look`: the theme as CSS custom
        /// properties. Empty for another Message.
        #[qinvokable]
        fn html(
            self: Pin<&mut ThreadReader>,
            message: f64,
            images: bool,
            look: &QString,
            themed: bool,
        ) -> QString;

        /// A cold page returns through this signal. A cache hit returns directly from html().
        #[qsignal]
        #[cxx_name = "htmlReady"]
        fn html_ready(
            self: Pin<&mut ThreadReader>,
            message: f64,
            images: bool,
            look: QString,
            themed: bool,
            document: QString,
        );

        #[qsignal]
        #[cxx_name = "textReady"]
        fn text_ready(self: Pin<&mut ThreadReader>, message: f64, document: QString);
    }

    impl cxx_qt::Initialize for ThreadReader {}
    impl cxx_qt::Threading for ThreadReader {}
}

use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Weak};
use std::time::{SystemTime, UNIX_EPOCH};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use hyperbox_backends::GRAPH_HOST;
use hyperbox_core::contract::model::{
    Account, AccountId, CredentialRef, FlagChanges, FolderId, Issuer, MailBackend, MessageBody,
    MessageId, ProfileId, ThreadId,
};
use hyperbox_core::contract::{Blocked, Error};
use hyperbox_core::debug_fetch;
use hyperbox_imap::{Fingerprint, ImapSettings};
use hyperbox_sync::{AccountState, Event, OutboxState, Service as EngineService, SyncPhase};
use serde_json::{Value, json};
use tokio::sync::broadcast::error::{RecvError, TryRecvError};

use crate::service::{
    BROWSER_TEXT, MICROSOFT_BROWSER_TEXT, MICROSOFT_WAITING_TEXT, Service, SignInError, SyncWindow,
    WAITING_TEXT, browser_issuer, done_text, service,
};
use crate::{html, menu_actions, view};

pub struct MailServiceRust {
    menu_sequence: u64,
    menu_requests: HashMap<ThreadId, u64>,
    accounts_json: QString,
    now_ms: f64,
    status: QString,
    offline_json: QString,
    account_states_json: QString,
}

/// The Accounts for the account dots and Settings, as JSON (see `accountsJson`).
fn accounts_text(s: &Service) -> String {
    let list: Vec<_> = s.accounts().iter().map(account_info).collect();
    serde_json::to_string(&list).unwrap_or_default()
}

/// `provider`: the profile (`google`, `microsoft`, `fastmail`, `icloud`, `yahoo`, `proton`,
/// `generic`);
/// `providerName` names a Microsoft one ("Outlook" or "Microsoft 365"), else it is empty.
/// `signIn`: the OAuth issuer of the mail grant (`google`, `microsoft`), else `password`; a
/// password Account names its servers in `server`. `mailHost` and `sendHost`: the IMAP and
/// SMTP hosts, Graph's host for an Account on Graph (empty for the Gmail API), `mailPort` and
/// `sendPort` their ports (0 for none);
/// `calendar`: it has a calendar. `help`: the profile's
/// pages (`settings`, `plans`), each a URL or null.
fn account_info(a: &Account) -> Value {
    let sign_in = match (&a.mail.credential, a.profile.issuer()) {
        (CredentialRef::OAuth { .. }, Some(issuer)) => json!(issuer),
        _ => json!("password"),
    };
    let servers = ImapSettings::from_account(a).ok();
    let hosts = match &a.mail.backend {
        MailBackend::Graph => (GRAPH_HOST.to_owned(), GRAPH_HOST.to_owned()),
        _ => servers
            .as_ref()
            .map(|s| (s.imap.host.clone(), s.smtp.host.clone()))
            .unwrap_or_default(),
    };
    let ports = servers.map_or((0, 0), |s| (s.imap.port, s.smtp.port));
    let server = if sign_in == "password" && !hosts.0.is_empty() {
        format!("{} · {}", hosts.0, hosts.1)
    } else {
        String::new()
    };
    let help = match a.profile {
        ProfileId::Microsoft => hyperbox_backends::microsoft_profile(&a.address).help,
        profile => hyperbox_providers::by_id(profile).help,
    };
    json!({
        "id": a.id.0,
        "tone": a.tone,
        "name": a.name,
        "address": a.address,
        "provider": a.profile,
        "providerName": match a.profile {
            ProfileId::Microsoft => hyperbox_backends::microsoft_profile(&a.address).name,
            _ => "",
        },
        "signIn": sign_in,
        "server": server,
        "mailHost": hosts.0,
        "sendHost": hosts.1,
        "mailPort": ports.0,
        "sendPort": ports.1,
        "calendar": a.calendar.is_some(),
        "help": { "settings": help.settings, "plans": help.plans },
        "syncWindow": SyncWindow::of(a).text(),
    })
}

impl Default for MailServiceRust {
    fn default() -> Self {
        let s = service();
        let mut since = Since::default();
        let (status, states) = state_texts(s, &mut since, now_ms());
        Self {
            menu_sequence: 0,
            menu_requests: HashMap::new(),
            accounts_json: QString::from(accounts_text(s).as_str()),
            now_ms: s.now.map_or(0.0, |t| t as f64 * 1000.0),
            status: QString::from(status),
            offline_json: QString::from("[]"),
            account_states_json: QString::from(states.as_str()),
        }
    }
}

/// The engine's state of the Account now, and whether one of its services is blocked.
fn engine_now(s: &Service, account: AccountId) -> (Option<AccountState>, bool) {
    (
        s.engine.states().remove(&account),
        !s.engine.blocked(account).is_empty(),
    )
}

/// The footer text for all Accounts: the worst state wins. An Account whose loop has not
/// reported yet (`None`) is about to sync. A server that fails or asks to wait is not
/// "Offline": only a network that is down is (triage.md H8).
fn status_text(states: &[Option<AccountState>]) -> &'static str {
    let any = |f: fn(&AccountState) -> bool| states.iter().flatten().any(f);
    if any(|s| matches!(s, AccountState::SignInNeeded)) {
        "Sign-in needed"
    } else if any(|s| matches!(s, AccountState::Offline(e) if !matches!(e, Error::Server { .. }))) {
        "Offline"
    } else if any(|s| matches!(s, AccountState::Failed(_))) {
        "Sync failed"
    } else if any(|s| matches!(s, AccountState::Offline(_))) {
        "Waiting for the server"
    } else if states.iter().any(Option::is_none) || any(|s| matches!(s, AccountState::Syncing)) {
        "Syncing…"
    } else {
        "Synced just now"
    }
}

/// When each Account's state began (Unix ms), for the next try after a server's
/// `retry_after`. The engine reports a state once, when it changes.
type Since = HashMap<AccountId, (AccountState, i64)>;

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// Why a body did not download, as MessageCard's `bodyState`, and for a server that asked to
/// wait, when the next try may start (Unix ms; else 0).
fn body_failure(error: &Error, now: i64) -> (&'static str, f64) {
    match error {
        Error::Offline(_) => ("offline", 0.0),
        Error::NotFound(_) => ("deleted", 0.0),
        Error::Server {
            retry_after: Some(seconds),
            ..
        } => (
            "busy",
            now.saturating_add(
                i64::try_from(*seconds)
                    .unwrap_or(i64::MAX)
                    .saturating_mul(1000),
            ) as f64,
        ),
        _ => ("failed", 0.0),
    }
}

/// The footer status and `accountStatesJson` for the Accounts' states now. `since` keeps the
/// time each state began; `now` is the time of this report.
fn state_texts(s: &Service, since: &mut Since, now: i64) -> (&'static str, String) {
    let mut engine = s.engine.states();
    let accounts = s.accounts();
    let mut states = Vec::with_capacity(accounts.len());
    let mut list = Vec::with_capacity(accounts.len());
    for account in &accounts {
        let state = engine.remove(&account.id);
        let began = match &state {
            Some(state) => match since.get(&account.id) {
                Some((old, at)) if old == state => *at,
                _ => {
                    since.insert(account.id, (state.clone(), now));
                    now
                }
            },
            None => now,
        };
        let blocked = s.engine.blocked(account.id);
        let mut item = account_state(account, state.as_ref(), &blocked, began);
        item["declined"] = json!(s.certificate_declined(account.id));
        item["graphSend"] = json!(graph_send(account, s.sends_through_graph(account.id)));
        item["phase"] = json!(s.engine.sync_phase(account.id).map(|phase| match phase {
            SyncPhase::Folders => "folders",
            SyncPhase::Headers => "headers",
            SyncPhase::Changes => "changes",
        }));
        list.push(item);
        states.push(state);
    }
    (status_text(&states), Value::Array(list).to_string())
}

/// The Sending row says a Microsoft Account sends through Graph since its tenant turned SMTP
/// AUTH off. Other Accounts have no other way: their blocked Outbox shows as blocked.
fn graph_send(account: &Account, switched: bool) -> bool {
    account.profile == ProfileId::Microsoft && switched
}

/// A refused Microsoft sign-in can mean IMAP is off only for an Account whose mail is on IMAP.
fn imap_may_be_off(account: &Account) -> bool {
    account.profile == ProfileId::Microsoft && matches!(account.mail.backend, MailBackend::Imap(_))
}

/// One Account's sync state, for the list: `{ id, name, tone, state, reason, retryAt,
/// retryEvery, fix, blocked }`.
/// - `state`: `syncing` (also before the loop's first report), `idle`, `offline` (no network),
///   `busy` (the server failed or asked to wait), `signIn`, `blocked` (a service waits for the
///   person, contract v14d) or `failed`.
/// - `reason`: what is wrong, in plain words, for the list's banner; empty when nothing is.
/// - `fix`: the account page's card for it (HB-238), else empty: `outlookImap` (a refused
///   Microsoft sign-in on IMAP: IMAP may be off; an Account on Graph has no IMAP switch, so it
///   shows the Microsoft Sign-in row), `fastmailPlan` (a refused Fastmail app password: the
///   plan may not allow mail apps), `adminConsent`, `bridgeCert` (Proton Mail Bridge shows a new
///   certificate, HB-235).
/// - `declined` (added by `state_texts`): the person did not trust Bridge's new certificate.
/// - `graphSend` (added by `state_texts`): a Microsoft Account sends through Graph, because its
///   tenant turned SMTP AUTH off (HB-226).
/// - `blocked`: each blocked service (`mail`, `submit`, `calendar`) with its `reason` and its
///   `help` page (a URL or null).
/// - `retryAt`: the next try in Unix ms, and `retryEvery` the wait between tries in seconds,
///   when the server said how long to wait (Gmail's quota answer); else 0. The loop tries again
///   every `retryEvery` seconds while the server says the same, without a new report.
fn account_state(
    account: &Account,
    state: Option<&AccountState>,
    blocked: &HashMap<EngineService, (Blocked, Option<String>)>,
    since_ms: i64,
) -> Value {
    let name = &account.name;
    let imap_off = imap_may_be_off(account);
    let consent = blocked
        .values()
        .any(|(reason, _)| *reason == Blocked::AdminConsent);
    let bridge = blocked
        .values()
        .any(|(reason, _)| *reason == Blocked::TrustChanged);
    let (kind, reason, wait) = match state {
        Some(AccountState::Blocked { .. } | AccountState::Idle | AccountState::Syncing)
            if bridge =>
        {
            (
                "blocked",
                format!("{name} stopped syncing: Bridge has a new certificate."),
                None,
            )
        }
        // A blocked Outbox leaves the mail syncing: it shows as the same card.
        Some(AccountState::Blocked { .. } | AccountState::Idle | AccountState::Syncing)
            if consent =>
        {
            (
                "blocked",
                format!("{name} mail is paused. Hyperbox needs your approval or your admin’s."),
                None,
            )
        }
        None | Some(AccountState::Syncing) => ("syncing", String::new(), None),
        Some(AccountState::Idle) => ("idle", String::new(), None),
        Some(AccountState::Offline(Error::Server {
            retry_after: Some(secs),
            ..
        })) => (
            "busy",
            format!("{name} asked Hyperbox to wait."),
            Some(*secs),
        ),
        Some(AccountState::Offline(Error::Server { .. })) => {
            ("busy", format!("{name} is busy."), None)
        }
        Some(AccountState::Offline(_)) => (
            "offline",
            "Offline. Changes will sync when you reconnect.".to_owned(),
            None,
        ),
        Some(AccountState::SignInNeeded) => (
            "signIn",
            match account.profile {
                ProfileId::Microsoft if imap_off => {
                    format!("{name} stopped syncing. IMAP may be off in Outlook settings.")
                }
                ProfileId::Fastmail => {
                    format!("{name} stopped syncing. Your plan may not allow mail apps.")
                }
                _ => format!("Sign in to {name} again."),
            },
            None,
        ),
        Some(AccountState::Failed(_)) => ("failed", format!("{name} could not sync."), None),
        Some(AccountState::Blocked { reason, .. }) => ("blocked", reason.to_string(), None),
    };
    let fix = match (kind, account.profile) {
        ("signIn", ProfileId::Microsoft) if imap_off => "outlookImap",
        ("signIn", ProfileId::Fastmail) if account.mail.credential == CredentialRef::Password => {
            "fastmailPlan"
        }
        ("blocked", _) if consent => "adminConsent",
        ("blocked", _) if bridge => "bridgeCert",
        _ => "",
    };
    let blocked: serde_json::Map<String, Value> = blocked
        .iter()
        .map(|(service, (reason, help))| {
            let service = match service {
                EngineService::Mail => "mail",
                EngineService::Submit => "submit",
                EngineService::Calendar => "calendar",
            };
            let reason = match reason {
                Blocked::AdminConsent => "adminConsent",
                // Microsoft accounts send through Graph instead (`graphSend`).
                Blocked::SmtpAuthOff => "smtpAuthOff",
                Blocked::TrustChanged => "trustChanged",
            };
            (service.into(), json!({ "reason": reason, "help": help }))
        })
        .collect();
    let every = wait.unwrap_or(0);
    let at = wait.map_or(0, |secs| since_ms + secs as i64 * 1000);
    json!({
        "id": account.id.0,
        "name": name,
        "tone": account.tone,
        "state": kind,
        "reason": reason,
        "retryAt": at,
        "retryEvery": every,
        "fix": fix,
        "blocked": blocked,
    })
}

impl cxx_qt::Initialize for qobject::MailService {
    fn initialize(self: Pin<&mut Self>) {
        let qt = self.qt_thread();
        let s = service();
        let mut events = s.engine.events();
        let mut accounts = s.watch_accounts();
        // An add may complete between this QObject's default snapshot and subscription.
        accounts.mark_changed();
        s.spawn(async move {
            let mut since = Since::default();
            loop {
                let event = tokio::select! {
                    changed = accounts.changed() => {
                        if changed.is_err() { return; }
                        None
                    }
                    event = events.recv() => match event {
                        Ok(event) => Some(event),
                        Err(RecvError::Lagged(_)) => None,
                        Err(RecvError::Closed) => return,
                    },
                };
                let membership_changed = event.is_none();
                let sent = match event {
                    Some(Event::ActionFailed { error, .. }) => {
                        let text = format!("Could not apply a change: {error}");
                        qt.queue(move |service| service.notice(QString::from(text.as_str())))
                    }
                    // Refresh on changes to either the configured accounts or their sync states.
                    // A sent Message can have switched its Account to Graph (no event says so).
                    Some(
                        Event::Account { .. }
                        | Event::SyncActivityChanged { .. }
                        | Event::ServiceBlocked { .. }
                        | Event::Outbox {
                            state: OutboxState::Sent,
                            ..
                        },
                    )
                    | None => {
                        let offline: Vec<String> = s
                            .engine
                            .states()
                            .iter()
                            .filter(|(_, state)| matches!(state, AccountState::Offline(_)))
                            .filter_map(|(id, _)| s.account(*id).map(|a| a.address))
                            .collect();
                        let offline = serde_json::to_string(&offline).unwrap_or_default();
                        let (text, states) = state_texts(s, &mut since, now_ms());
                        let accounts = membership_changed.then(|| accounts_text(s));
                        qt.queue(move |mut service| {
                            service.as_mut().set_status(text);
                            service.as_mut().set_offline(offline);
                            service.as_mut().set_account_states(states);
                            if let Some(accounts) = accounts {
                                service.set_accounts(accounts);
                            }
                        })
                    }
                    Some(_) => Ok(()),
                };
                if sent.is_err() {
                    return;
                }
            }
        });
    }
}

impl qobject::MailService {
    fn set_offline(mut self: Pin<&mut Self>, json: String) {
        let json = QString::from(json.as_str());
        if self.offline_json != json {
            self.as_mut().rust_mut().offline_json = json;
            self.offline_json_changed();
        }
    }

    fn set_accounts(mut self: Pin<&mut Self>, json: String) {
        let json = QString::from(json.as_str());
        if self.accounts_json != json {
            self.as_mut().rust_mut().accounts_json = json;
            self.accounts_json_changed();
        }
    }

    fn set_account_states(mut self: Pin<&mut Self>, json: String) {
        let json = QString::from(json.as_str());
        if self.account_states_json != json {
            self.as_mut().rust_mut().account_states_json = json;
            self.account_states_json_changed();
        }
    }

    fn retry(&self) {
        let s = service();
        for (account, state) in s.engine.states() {
            // "Check for new mail" is a person's refresh: a synced account also syncs now, with
            // the IMAP full check (contract v14c). A running round keeps the wake for one more
            // round, which does the full check if this one is past it. Sign-in and Blocked wait
            // for their own action.
            if matches!(
                state,
                AccountState::Idle
                    | AccountState::Syncing
                    | AccountState::Offline(_)
                    | AccountState::Failed(_)
            ) {
                s.engine.wake(account);
            }
        }
    }

    fn set_status(mut self: Pin<&mut Self>, text: &str) {
        let text = QString::from(text);
        if self.status != text {
            self.as_mut().rust_mut().status = text;
            self.status_changed();
        }
    }

    fn set_starred(&self, thread: f64, starred: bool) {
        self.run(thread, move |s, id| async move {
            let messages = s.engine.read(move |store| store.thread(id)).await?;
            let targets: Vec<_> = if starred {
                messages.last().map(|(m, _)| m.id).into_iter().collect()
            } else {
                messages
                    .iter()
                    .filter(|(m, _)| m.flags.starred)
                    .map(|(m, _)| m.id)
                    .collect()
            };
            for message in targets {
                let changes = FlagChanges {
                    starred: Some(starred),
                    ..FlagChanges::default()
                };
                s.engine.set_flags(message, changes).await?;
            }
            Ok(())
        });
    }

    fn set_unread(&self, thread: f64, unread: bool) {
        self.run(thread, move |s, id| async move {
            let messages = s.engine.read(move |store| store.thread(id)).await?;
            let targets: Vec<_> = if unread {
                messages.last().map(|(m, _)| m.id).into_iter().collect()
            } else {
                messages
                    .iter()
                    .filter(|(m, _)| !m.flags.seen)
                    .map(|(m, _)| m.id)
                    .collect()
            };
            for message in targets {
                let changes = FlagChanges {
                    seen: Some(!unread),
                    ..FlagChanges::default()
                };
                s.engine.set_flags(message, changes).await?;
            }
            Ok(())
        });
    }

    fn request_thread_menu(mut self: Pin<&mut Self>, thread: f64) {
        let id = ThreadId(thread as i64);
        let sequence = self.menu_sequence.wrapping_add(1);
        {
            let mut rust = self.as_mut().rust_mut();
            rust.menu_sequence = sequence;
            rust.menu_requests.insert(id, sequence);
        }
        let s = service();
        let qt = self.qt_thread();
        s.spawn(async move {
            let accounts = s.accounts();
            let result = s
                .read(move |store| menu_actions::context(store, id, &accounts))
                .await;
            let _ = qt.queue(move |mut service| {
                if service.menu_requests.get(&id) != Some(&sequence) {
                    return;
                }
                service.as_mut().rust_mut().menu_requests.remove(&id);
                let context = match result {
                    Ok(context) => context,
                    Err(e) => {
                        service
                            .as_mut()
                            .notice(QString::from(e.to_string().as_str()));
                        Value::Null
                    }
                };
                service.thread_menu_ready(thread, QString::from(context.to_string().as_str()));
            });
        });
    }

    fn move_thread(&self, thread: f64, destination: f64, source: f64) {
        let qt = self.qt_thread();
        self.run(thread, move |s, id| async move {
            let target = FolderId(destination as i64);
            let name = s
                .read(move |store| menu_actions::destination_name(store, id, target))
                .await?;
            // Choosing the source again must never remove it.
            let remove = (source > 0.0 && source != destination).then_some(FolderId(source as i64));
            s.engine
                .move_to(id, vec![target], remove.into_iter().collect())
                .await?;
            let _ = qt.queue(move |service| {
                service.action_completed(QString::from(format!("Moved to {name}").as_str()))
            });
            Ok(())
        });
    }

    fn mark_unread_from(&self, thread: f64, message: f64) {
        let qt = self.qt_thread();
        self.run(thread, move |s, id| async move {
            let targets = s
                .read(move |store| {
                    menu_actions::unread_targets(&store.thread(id)?, MessageId(message as i64))
                })
                .await?;
            for target in targets {
                s.engine
                    .set_flags(
                        target,
                        FlagChanges {
                            seen: Some(false),
                            ..Default::default()
                        },
                    )
                    .await?;
            }
            let _ = qt.queue(|service| {
                service.action_completed(QString::from("Marked as unread from here"))
            });
            Ok(())
        });
    }

    fn add_gmail_account(&self) {
        self.run_google_sign_in(None);
    }

    fn add_microsoft_account(&self) {
        self.run_microsoft_sign_in(None);
    }

    fn confirm_microsoft_account(&self) {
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

    fn discard_microsoft_sign_in(&self) {
        service().discard_microsoft_sign_in();
    }

    fn cancel_sign_in(&self) {
        service().cancel_sign_in();
    }

    fn reconnect_account(&self, account: f64) {
        if account < 0.0 {
            return;
        }
        let id = AccountId(account as i64);
        match service().account(id).as_ref().and_then(browser_issuer) {
            Some(Issuer::Google) => self.run_google_sign_in(Some(id)),
            Some(Issuer::Microsoft) => self.run_microsoft_sign_in(Some(id)),
            // Its browser sign-in waits for its artboard (HB-233 design).
            Some(Issuer::Fastmail) | None => {}
        }
    }

    fn change_password(&self, account: f64, password: &QString) {
        let id = AccountId(account as i64);
        let password = crate::account_setup::secret(password);
        self.fix(account, move |s| async move {
            s.change_password(id, &password).await
        });
    }

    fn retry_blocked(&self, account: f64) {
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

    fn trust_certificate(&self, account: f64, fingerprint: &QString) {
        let id = AccountId(account as i64);
        let shown = Fingerprint::parse(&fingerprint.to_string());
        self.fix(account, move |s| async move {
            let shown = shown.ok_or_else(|| Error::Invalid("No certificate to trust.".into()))?;
            s.trust_new_certificate(id, shown).await
        });
    }

    fn decline_certificate(self: Pin<&mut Self>, account: f64) {
        let s = service();
        s.decline_new_certificate(AccountId(account as i64));
        let (_, states) = state_texts(s, &mut Since::default(), now_ms());
        self.set_account_states(states);
    }

    fn bridge_certificates(&self, account: f64) {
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

    fn open_bridge(&self) {
        service().open_bridge();
    }

    /// Runs a fix of the account page and answers with `fixFinished` when the Account has
    /// answered (see [`fixing::answer`]).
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
                    let answer =
                        fixing::answer(&mut events, id, fixing::ANSWER_LIMIT, || engine_now(s, id))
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

    fn request_services(&self, account: f64) {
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

    fn count_unsent(&self, account: f64) {
        let qt = self.qt_thread();
        let s = service();
        let id = AccountId(account as i64);
        s.spawn(async move {
            let count = match s.engine.outbox().await {
                Ok(items) => items.iter().filter(|i| i.account == id).count() as i32,
                Err(e) => {
                    eprintln!("hyperbox: the outbox did not load: {e}");
                    0
                }
            };
            let _ = qt.queue(move |service| service.unsent_counted(account, count));
        });
    }

    fn remove_account(&self, account: f64) {
        let qt = self.qt_thread();
        let s = service();
        let id = AccountId(account as i64);
        s.spawn(async move {
            let _ = match s.remove_account(id).await {
                Ok(_) => {
                    let mut since = Since::default();
                    let (text, states) = state_texts(s, &mut since, now_ms());
                    qt.queue(move |mut service| {
                        service.as_mut().set_status(text);
                        service.as_mut().set_account_states(states);
                        service.account_removed(account, QString::default());
                    })
                }
                Err(e) => {
                    let text = e.to_string();
                    qt.queue(move |service| {
                        service.account_removed(account, QString::from(text.as_str()))
                    })
                }
            };
        });
    }

    fn update_account(&self, account: f64, name: &QString, tone: i32) {
        let qt = self.qt_thread();
        let s = service();
        let id = AccountId(account as i64);
        let name = name.to_string();
        let tone = u8::try_from(tone).unwrap_or(0);
        s.spawn(async move {
            let error = match s.update_account(id, &name, tone).await {
                Ok(()) => String::new(),
                Err(e) => e.to_string(),
            };
            let _ = qt.queue(move |service| {
                service.account_updated(account, QString::from(error.as_str()));
            });
        });
    }

    fn set_sync_window(&self, window: &QString) {
        let qt = self.qt_thread();
        let s = service();
        let window = SyncWindow::parse(&window.to_string());
        s.spawn(async move {
            let error = match window {
                Some(window) => s.set_sync_window(window).await.err(),
                None => Some(Error::Invalid("This sync window is not valid.".into())),
            }
            .map_or_else(String::new, |e| e.to_string());
            let _ = qt.queue(move |service| {
                service.sync_window_saved(QString::from(error.as_str()));
            });
        });
    }

    /// Runs a Google sign-in on the mail runtime (a new Account, or `again` for one) and
    /// reports each step with `googleSignIn`. A sign-in that a newer one replaced says nothing.
    /// The sign-in starts here on the GUI thread, so a `cancelGmailSignIn` right after counts.
    fn run_google_sign_in(&self, again: Option<AccountId>) {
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
            None => Box::pin(s.add_gmail_account(browser)),
            Some(account) => Box::pin(s.reconnect(account, browser)),
        };
        s.spawn(async move {
            match sign_in.await {
                Ok(account) => report(
                    "done",
                    done_text(&account, again.is_some()),
                    String::new(),
                    String::new(),
                ),
                Err(SignInError::Replaced) => {}
                Err(e) => report(e.state(), e.text(), String::new(), e.details()),
            }
        });
    }

    /// Runs a Microsoft sign-in on the mail runtime (a new Account up to `signedIn`, or `again`
    /// for one up to `done`) and reports each step with `microsoftSignIn`. A sign-in that a
    /// newer one replaced says nothing. It starts here on the GUI thread, so a `cancelSignIn`
    /// right after counts.
    fn run_microsoft_sign_in(&self, again: Option<AccountId>) {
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
                let sign_in = s.sign_in_with_microsoft(browser);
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
                                        format!("{} is syncing again.", signed_in.name),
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

    /// Runs an action on the mail runtime; a failure becomes a `notice`.
    fn run<F, Fut>(&self, thread: f64, action: F)
    where
        F: FnOnce(&'static Service, ThreadId) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = hyperbox_core::contract::Result<()>> + Send + 'static,
    {
        if thread < 0.0 {
            return;
        }
        let id = ThreadId(thread as i64);
        let qt = self.qt_thread();
        let s = service();
        s.spawn(async move {
            if let Err(e) = action(s, id).await {
                let text = e.to_string();
                let _ = qt.queue(move |service| service.notice(QString::from(text.as_str())));
            }
        });
    }
}

/// The `json` of a `microsoftSignIn` step: its copy, the sign-in page and the error details.
fn sign_in_json(text: String, url: &str, details: &str) -> String {
    json!({ "text": text, "url": url, "details": details }).to_string()
}

/// Threads read ahead and kept, at most this many.
const READ_AHEAD: usize = 8;
/// How long the open thread's read may take before the reader says Hyperbox is busy (R8).
const READ_PATIENCE: std::time::Duration = std::time::Duration::from_secs(10);
const SNAPSHOT_BYTES: usize = 32 * 1024 * 1024;

pub struct ThreadReaderRust {
    json: QString,
    shown: f64,
    failed_thread: f64,
    failed_reason: QString,
    thread: Option<ThreadId>,
    /// Dropping an entry cancels that transfer when a card leaves the viewport or thread.
    fetching: HashMap<MessageId, BodyRequest>,
    /// Store changes seen while a particular thread was being read.
    reading: HashMap<ThreadId, ChangedAccounts>,
    /// Least recently used first. A dirty snapshot can still be displayed while SQLite refreshes it.
    cache: VecDeque<Read>,
    shown_account: Option<AccountId>,
    html: Arc<HashMap<i64, Arc<MessageBody>>>,
    html_revision: u32,
    documents: documents::Documents,
}

struct BodyRequest {
    _cancel: tokio::sync::oneshot::Sender<()>,
    expanded: bool,
}

#[derive(Default)]
struct ChangedAccounts {
    accounts: HashSet<AccountId>,
    all: bool,
}

impl ChangedAccounts {
    fn includes(&self, account: AccountId) -> bool {
        self.all || self.accounts.contains(&account)
    }
}

/// The JSON and raw HTML are shared on a cache hit. The HTML policy and theme are applied
/// separately by html() for the current view.
#[derive(Clone)]
struct Read {
    id: ThreadId,
    account: AccountId,
    dirty: bool,
    bytes: usize,
    json: QString,
    html: Arc<HashMap<i64, Arc<MessageBody>>>,
}

impl Default for ThreadReaderRust {
    fn default() -> Self {
        Self {
            json: QString::default(),
            shown: -1.0,
            failed_thread: -1.0,
            failed_reason: QString::default(),
            thread: None,
            fetching: HashMap::new(),
            reading: HashMap::new(),
            cache: VecDeque::new(),
            shown_account: None,
            html: Arc::default(),
            html_revision: 0,
            documents: documents::Documents::default(),
        }
    }
}

impl cxx_qt::Initialize for qobject::ThreadReader {
    fn initialize(self: Pin<&mut Self>) {
        let qt = self.qt_thread();
        let s = service();
        let mut events = s.engine.events();
        s.spawn(async move {
            loop {
                let mut changes = ChangedAccounts::default();
                match events.recv().await {
                    Ok(Event::ThreadsChanged { account }) => {
                        changes.accounts.insert(account);
                    }
                    Err(RecvError::Lagged(_)) => changes.all = true,
                    Ok(_) => continue,
                    Err(RecvError::Closed) => return,
                }
                tokio::time::sleep(Service::SETTLE).await;
                loop {
                    match events.try_recv() {
                        Ok(Event::ThreadsChanged { account }) => {
                            changes.accounts.insert(account);
                        }
                        Ok(_) => {}
                        Err(TryRecvError::Lagged(_)) => changes.all = true,
                        Err(TryRecvError::Empty | TryRecvError::Closed) => break,
                    }
                }
                if qt.queue(move |reader| reader.changed(changes)).is_err() {
                    return;
                }
            }
        });
    }
}

impl qobject::ThreadReader {
    fn open(mut self: Pin<&mut Self>, thread: f64) {
        let id = (thread >= 0.0).then_some(ThreadId(thread as i64));
        if self.thread == id {
            return;
        }
        self.as_mut().rust_mut().fetching.clear();
        self.as_mut().rust_mut().thread = id;
        self.as_mut().mark_read_failure(-1.0, "");
        let Some(id) = id else {
            self.show(None);
            return;
        };
        if let Some(index) = self.cache.iter().position(|r| r.id == id) {
            let read = self.as_mut().rust_mut().cache.remove(index).unwrap();
            if service().has_account(read.account) {
                let dirty = read.dirty;
                self.as_mut().rust_mut().cache.push_back(read.clone());
                self.as_mut().show(Some(&read));
                if !dirty {
                    return;
                }
            }
        }
        self.as_mut().read(id);
        self.watch_read(id);
    }

    /// `reason` says why (`failedReason`); -1 clears the failure.
    fn mark_read_failure(mut self: Pin<&mut Self>, id: f64, reason: &str) {
        let reason = QString::from(reason);
        if self.failed_reason != reason {
            self.as_mut().rust_mut().failed_reason = reason;
            self.as_mut().failed_reason_changed();
        }
        if self.failed_thread != id {
            self.as_mut().rust_mut().failed_thread = id;
            self.failed_thread_changed();
        }
    }

    /// The open thread's read that does not answer in [`READ_PATIENCE`] (a write holds the
    /// database) shows as "busy" (old-mail.md R8); the read goes on and shows the thread when it
    /// answers. The wait belongs to the open thread.
    fn watch_read(self: Pin<&mut Self>, id: ThreadId) {
        let qt = self.qt_thread();
        service().spawn(async move {
            tokio::time::sleep(READ_PATIENCE).await;
            let _ = qt.queue(move |mut reader| {
                if reader.thread == Some(id)
                    && reader.reading.contains_key(&id)
                    && reader.shown != id.0 as f64
                    && reader.failed_thread != id.0 as f64
                {
                    reader.as_mut().mark_read_failure(id.0 as f64, "busy");
                }
            });
        });
    }

    fn retry_read(mut self: Pin<&mut Self>, thread: f64) {
        let id = ThreadId(thread as i64);
        if self.thread == Some(id) && self.failed_thread == thread {
            self.as_mut().mark_read_failure(-1.0, "");
            self.as_mut().read(id);
            self.watch_read(id);
        }
    }

    fn request_bodies(mut self: Pin<&mut Self>, thread: f64, ids: &QString, warm: f64) {
        let thread = ThreadId(thread as i64);
        if self.thread != Some(thread) || self.shown != thread.0 as f64 {
            return;
        }
        let Ok(ids) = serde_json::from_str::<Vec<MessageId>>(&ids.to_string()) else {
            return;
        };
        let warm = (warm >= 0.0).then_some(MessageId(warm as i64));
        self.as_mut().rust_mut().fetching.retain(|id, request| {
            request.expanded = ids.contains(id);
            request.expanded || warm == Some(*id)
        });
        for id in ids.into_iter().chain(warm) {
            if !self.fetching.contains_key(&id) {
                self.as_mut().start_body(thread, id, warm != Some(id));
            }
        }
    }

    fn start_body(mut self: Pin<&mut Self>, thread: ThreadId, id: MessageId, expanded: bool) {
        let (cancel, mut cancelled) = tokio::sync::oneshot::channel();
        self.as_mut().rust_mut().fetching.insert(
            id,
            BodyRequest {
                _cancel: cancel,
                expanded,
            },
        );
        let qt = self.qt_thread();
        let s = service();
        let tag = debug_fetch::Tag::of(id.0);
        let asked = std::time::Instant::now();
        if debug_fetch::on() {
            let what = if expanded { "expanded" } else { "warm" };
            debug_fetch::stage(tag, &format!("app: request from the reader ({what})"), None);
        }
        s.spawn(async move {
            let result = tokio::select! {
                biased;
                _ = &mut cancelled => {
                    debug_fetch::stage(tag, "app: request left the screen", Some(asked.elapsed()));
                    return;
                }
                result = async {
                    if expanded {
                        s.engine.fetch_expanded_bodies(thread, &[id]).await.map(|()| true)
                    } else {
                        s.engine.preload_visible_body(thread, id).await
                    }
                } => result,
            };
            let _ = qt.queue(move |mut reader| {
                // A request can leave the screen and return before this queued callback runs.
                if !matches!(
                    cancelled.try_recv(),
                    Err(tokio::sync::oneshot::error::TryRecvError::Empty)
                ) {
                    return;
                }
                let Some(request) = reader.as_mut().rust_mut().fetching.remove(&id) else {
                    return;
                };
                if debug_fetch::on() {
                    let answer = match &result {
                        Ok(_) => "done",
                        Err(error) => body_failure(error, 0).0,
                    };
                    let what = format!("app: answer to the reader ({answer})");
                    debug_fetch::stage(tag, &what, Some(asked.elapsed()));
                }
                if !request.expanded {
                    reader
                        .as_mut()
                        .preload_finished(thread.0 as f64, id.0 as f64);
                    return;
                }
                match result {
                    Ok(false) => reader.as_mut().start_body(thread, id, true),
                    Err(error) => {
                        let (kind, retry_at) = body_failure(&error, now_ms());
                        reader.as_mut().bodies_unavailable(
                            thread.0 as f64,
                            QString::from(json!([id]).to_string().as_str()),
                            QString::from(kind),
                            retry_at,
                        );
                    }
                    Ok(true) => {}
                }
            });
        });
    }

    fn prefetch(self: Pin<&mut Self>, thread: f64) {
        let id = ThreadId(thread as i64);
        if thread >= 0.0 && self.thread != Some(id) && !self.cache.iter().any(|r| r.id == id) {
            self.read(id);
        }
    }

    fn refresh_accounts(self: Pin<&mut Self>) {
        self.changed(ChangedAccounts {
            all: true,
            ..Default::default()
        });
    }

    fn changed(mut self: Pin<&mut Self>, changes: ChangedAccounts) {
        let s = service();
        {
            let mut rust = self.as_mut().rust_mut();
            rust.cache.retain_mut(|read| {
                if changes.includes(read.account) {
                    read.dirty = true;
                    return s.has_account(read.account);
                }
                true
            });
            for pending in rust.reading.values_mut() {
                pending.all |= changes.all;
                pending.accounts.extend(&changes.accounts);
            }
        }
        if let Some(id) = self.thread {
            let shown = self.shown == id.0 as f64;
            if shown
                && self
                    .shown_account
                    .is_some_and(|account| !s.has_account(account))
            {
                self.as_mut().show(None);
            }
            if self.failed_thread != id.0 as f64
                && (!shown
                    || self
                        .shown_account
                        .is_none_or(|account| changes.includes(account)))
            {
                self.read(id);
            }
        }
    }

    /// Share a read started by the neighboring-row prefetch, foreground open, or refresh.
    fn read(mut self: Pin<&mut Self>, id: ThreadId) {
        if self.reading.contains_key(&id) {
            return;
        }
        self.as_mut()
            .rust_mut()
            .reading
            .insert(id, ChangedAccounts::default());
        let previous = self
            .cache
            .iter()
            .find(|read| read.id == id)
            .map(|read| read.html.clone())
            .or_else(|| (self.shown == id.0 as f64).then(|| self.html.clone()));
        let qt = self.qt_thread();
        let s = service();
        s.spawn(async move {
            let result = s
                .read(move |store| {
                    let messages = store.thread(id)?;
                    let account = messages
                        .first()
                        .and_then(|(m, _)| s.account(m.account))
                        .ok_or_else(|| Error::NotFound("Thread account".into()))?;
                    let folders = store.folders(account.id)?;
                    let accounts = s.accounts();
                    let own: Vec<_> = accounts.iter().map(|a| a.address.as_str()).collect();
                    let json =
                        serde_json::to_string(&view::reader(&messages, &account, &folders, &own))
                            .map_err(|e| Error::Invalid(e.to_string()))?;
                    let parts: HashMap<_, _> = messages
                        .into_iter()
                        .filter(|(_, body)| html::renders(body))
                        .map(|(m, body)| {
                            let cached = previous.as_ref().and_then(|parts| parts.get(&m.id.0));
                            let value = cached
                                .filter(|old| old.as_ref() == &body)
                                .cloned()
                                .unwrap_or_else(|| Arc::new(body));
                            (m.id.0, value)
                        })
                        .collect();
                    let html = previous
                        .filter(|old| {
                            old.len() == parts.len()
                                && parts.iter().all(|(id, body)| {
                                    old.get(id).is_some_and(|cached| Arc::ptr_eq(cached, body))
                                })
                        })
                        .unwrap_or_else(|| Arc::new(parts));
                    Ok((account.id, json, html))
                })
                .await;
            let _ = qt.queue(move |mut reader| {
                let pending = reader
                    .as_mut()
                    .rust_mut()
                    .reading
                    .remove(&id)
                    .unwrap_or_default();
                let selected = reader.thread == Some(id);
                let (account, json, html) = match result {
                    Ok(snapshot) if s.has_account(snapshot.0) => snapshot,
                    failure => {
                        let gone = matches!(failure, Ok(_) | Err(Error::NotFound(_)));
                        if gone {
                            reader
                                .as_mut()
                                .rust_mut()
                                .cache
                                .retain(|read| read.id != id);
                        } else if let Err(error) = failure {
                            eprintln!("hyperbox: could not read thread {}: {error}", id.0);
                        }
                        if selected {
                            let warm = !gone
                                && reader.shown == id.0 as f64
                                && reader
                                    .shown_account
                                    .is_some_and(|account| s.has_account(account));
                            if !warm {
                                reader.as_mut().show(None);
                                reader.mark_read_failure(id.0 as f64, "database");
                            }
                        }
                        return;
                    }
                };
                let dirty = pending.includes(account);
                let json = QString::from(json.as_str());
                let bytes = json.len() as usize * 2
                    + html
                        .values()
                        .map(|body| {
                            body.html.as_ref().map_or(0, String::len)
                                + body.text.as_ref().map_or(0, String::len)
                        })
                        .sum::<usize>();
                let read = Read {
                    id,
                    account,
                    dirty,
                    bytes,
                    json,
                    html,
                };
                {
                    let mut rust = reader.as_mut().rust_mut();
                    rust.cache.retain(|r| r.id != id);
                    // An oversized thread can be displayed without retaining another copy on leave.
                    if bytes <= SNAPSHOT_BYTES {
                        let mut used = bytes + rust.cache.iter().map(|r| r.bytes).sum::<usize>();
                        while used > SNAPSHOT_BYTES || rust.cache.len() >= READ_AHEAD {
                            used -= rust.cache.pop_front().unwrap().bytes;
                        }
                        if selected {
                            rust.cache.push_back(read.clone());
                        } else {
                            rust.cache.push_front(read.clone());
                        }
                    }
                }
                if selected {
                    reader.as_mut().mark_read_failure(-1.0, "");
                    reader.as_mut().show(Some(&read));
                    if dirty {
                        reader.read(id);
                    }
                }
            });
        });
    }

    fn show(mut self: Pin<&mut Self>, read: Option<&Read>) {
        let shown = read.map_or(-1.0, |r| r.id.0 as f64);
        let json = read.map(|r| r.json.clone()).unwrap_or_default();
        let html = read.map(|r| Arc::clone(&r.html)).unwrap_or_default();
        let changed_html =
            !(Arc::ptr_eq(&self.html, &html) || self.html.is_empty() && html.is_empty());
        let changed_json = self.json != json;
        let changed_thread = self.shown != shown;
        {
            let mut rust = self.as_mut().rust_mut();
            rust.shown = shown;
            rust.shown_account = read.map(|r| r.account);
            rust.json = json;
            rust.documents.retain_pending(&html);
            rust.html = html;
            if changed_html {
                rust.html_revision = rust.html_revision.wrapping_add(1);
            }
        }
        if changed_json {
            self.as_mut().json_changed();
        }
        if changed_thread {
            self.as_mut().shown_changed();
        }
        if changed_html {
            self.html_revision_changed();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyperbox_core::contract::model::{MailBackend, ProfileId};

    #[test]
    fn a_body_failure_says_what_the_card_shows() {
        let server = |retry_after| Error::Server {
            message: "x".into(),
            retry_after,
        };
        assert_eq!(
            body_failure(&Error::Offline("x".into()), 5),
            ("offline", 0.0)
        );
        assert_eq!(
            body_failure(&Error::NotFound("x".into()), 5),
            ("deleted", 0.0)
        );
        assert_eq!(body_failure(&server(Some(60)), 1_000), ("busy", 61_000.0));
        assert_eq!(body_failure(&server(None), 5), ("failed", 0.0));
        assert_eq!(body_failure(&Error::Auth("x".into()), 5), ("failed", 0.0));
    }

    fn gmail() -> Account {
        Account {
            id: AccountId(7),
            ..crate::service::gmail_api_account("someone@example.com", "Gmail", 1)
        }
    }

    /// Settings names each profile, and offers the sign-in each Account uses.
    #[test]
    fn account_info_names_the_profile_and_the_sign_in() {
        let info = account_info(&gmail());
        assert_eq!(
            (&info["provider"], &info["signIn"], &info["server"]),
            (&json!("google"), &json!("google"), &json!(""))
        );
        let google_imap =
            crate::service::google_account("someone@example.com".into(), "Work".into(), 2);
        let info = account_info(&google_imap);
        assert_eq!(
            (&info["provider"], &info["signIn"], &info["server"]),
            (&json!("google"), &json!("google"), &json!(""))
        );

        let mut password = google_imap.clone();
        password.mail.credential = CredentialRef::Password;
        let info = account_info(&password);
        assert_eq!(
            (&info["provider"], &info["signIn"]),
            (&json!("google"), &json!("password"))
        );
        assert_eq!(info["server"], "imap.gmail.com · smtp.gmail.com");
        for (profile, name) in [
            (ProfileId::Google, "google"),
            (ProfileId::Microsoft, "microsoft"),
            (ProfileId::Fastmail, "fastmail"),
            (ProfileId::Icloud, "icloud"),
            (ProfileId::Yahoo, "yahoo"),
            (ProfileId::Proton, "proton"),
            (ProfileId::Generic, "generic"),
        ] {
            let info = account_info(&Account {
                profile,
                ..password.clone()
            });
            assert_eq!(
                (&info["provider"], &info["signIn"]),
                (&json!(name), &json!("password"))
            );
        }
        let microsoft = Account {
            profile: ProfileId::Microsoft,
            ..google_imap
        };
        assert_eq!(account_info(&microsoft)["signIn"], "microsoft");
        // An Account saved without servers names none.
        let mut empty = password;
        if let MailBackend::Imap(imap) = &mut empty.mail.backend {
            imap.port = 0;
        }
        assert_eq!(account_info(&empty)["server"], "");
    }

    #[test]
    fn a_quota_wait_says_when_the_next_try_is() {
        let quota = AccountState::Offline(Error::Server {
            message: "Gmail answered 429".into(),
            retry_after: Some(60),
        });
        let entry = account_state(&gmail(), Some(&quota), &HashMap::new(), 1_000);
        assert_eq!(entry["state"], "busy");
        assert_eq!(entry["reason"], "Gmail asked Hyperbox to wait.");
        assert_eq!(entry["retryAt"], 61_000);
        assert_eq!(entry["retryEvery"], 60);
        // The server's own words (with its status line) never reach the banner.
        assert!(!entry.to_string().contains("429"));
    }

    #[test]
    fn each_state_has_its_words() {
        let a = gmail();
        let state = |s: Option<AccountState>| account_state(&a, s.as_ref(), &HashMap::new(), 0);
        let no_network = state(Some(AccountState::Offline(Error::Offline("x".into()))));
        assert_eq!(
            no_network["reason"],
            "Offline. Changes will sync when you reconnect."
        );
        assert_eq!(no_network["retryAt"], 0);
        let busy = state(Some(AccountState::Offline(Error::Server {
            message: "x".into(),
            retry_after: None,
        })));
        assert_eq!(busy["state"], "busy");
        assert_eq!(busy["reason"], "Gmail is busy.");
        assert_eq!(no_network["state"], "offline");
        assert_eq!(state(None)["state"], "syncing");
        assert_eq!(state(Some(AccountState::Idle))["reason"], "");
        assert_eq!(state(Some(AccountState::SignInNeeded))["state"], "signIn");
        let failed = state(Some(AccountState::Failed(Error::Storage("x".into()))));
        assert_eq!(failed["state"], "failed");
        assert_eq!(failed["reason"], "Gmail could not sync.");
        assert_eq!(failed["fix"], "");
    }

    /// An Outlook.com Account as a sign-in before HB-258 saved it: mail and sending on IMAP
    /// and SMTP.
    fn outlook_on_imap() -> Account {
        let address = "you@outlook.com";
        let (mail, submit) =
            hyperbox_backends::microsoft_settings(address).services(CredentialRef::OAuth {
                grant: hyperbox_core::contract::model::GrantId::Mail,
            });
        Account {
            id: AccountId(3),
            mail,
            submit,
            ..crate::service::microsoft_account(address.into(), "Outlook".into(), 3)
        }
    }

    /// The cards of HB-238: a refused Outlook or Fastmail sign-in names its likely cause, and
    /// an approval that is missing pauses the mail with neutral words, whichever service the
    /// engine blocked. Other refusals keep the general words and no card.
    #[test]
    fn each_card_has_its_state() {
        let outlook = outlook_on_imap();
        let signed_out = account_state(
            &outlook,
            Some(&AccountState::SignInNeeded),
            &HashMap::new(),
            0,
        );
        assert_eq!(
            (&signed_out["state"], &signed_out["fix"]),
            (&json!("signIn"), &json!("outlookImap"))
        );
        assert_eq!(
            signed_out["reason"],
            "Outlook stopped syncing. IMAP may be off in Outlook settings."
        );
        // HB-258: an Account on Graph has no IMAP switch: no "turn on IMAP" card, and the
        // account page's Microsoft Sign-in row asks for a new sign-in.
        let on_graph = Account {
            id: AccountId(3),
            ..crate::service::microsoft_account("you@outlook.com".into(), "Outlook".into(), 3)
        };
        let signed_out = account_state(
            &on_graph,
            Some(&AccountState::SignInNeeded),
            &HashMap::new(),
            0,
        );
        assert_eq!(
            (&signed_out["state"], &signed_out["fix"]),
            (&json!("signIn"), &json!(""))
        );
        assert_eq!(signed_out["reason"], "Sign in to Outlook again.");

        let mut fastmail = gmail();
        fastmail.name = "Fastmail".into();
        fastmail.profile = ProfileId::Fastmail;
        fastmail.mail.credential = CredentialRef::Password;
        let refused = account_state(
            &fastmail,
            Some(&AccountState::SignInNeeded),
            &HashMap::new(),
            0,
        );
        assert_eq!(refused["fix"], "fastmailPlan");
        assert_eq!(
            refused["reason"],
            "Fastmail stopped syncing. Your plan may not allow mail apps."
        );
        let gmail_refused = account_state(
            &gmail(),
            Some(&AccountState::SignInNeeded),
            &HashMap::new(),
            0,
        );
        assert_eq!(
            (&gmail_refused["reason"], &gmail_refused["fix"]),
            (&json!("Sign in to Gmail again."), &json!(""))
        );

        // Bridge's new certificate blocks mail, or only the Outbox (mail still syncs).
        let proton = Account {
            name: "Proton".into(),
            profile: ProfileId::Proton,
            ..fastmail.clone()
        };
        let trust = (Blocked::TrustChanged, None);
        let changed = AccountState::Blocked {
            reason: Blocked::TrustChanged,
            help: None,
        };
        for (state, service) in [
            (&changed, EngineService::Mail),
            (&AccountState::Idle, EngineService::Submit),
        ] {
            let blocked = HashMap::from([(service, trust.clone())]);
            let entry = account_state(&proton, Some(state), &blocked, 0);
            assert_eq!(
                (&entry["state"], &entry["fix"]),
                (&json!("blocked"), &json!("bridgeCert"))
            );
            assert_eq!(
                entry["reason"],
                "Proton stopped syncing: Bridge has a new certificate."
            );
        }

        let page = "https://login.microsoftonline.com/organizations/adminconsent?client_id=x";
        let consent = (Blocked::AdminConsent, Some(page.to_owned()));
        let mail = HashMap::from([(EngineService::Mail, consent.clone())]);
        let blocked = AccountState::Blocked {
            reason: Blocked::AdminConsent,
            help: Some(page.into()),
        };
        let work = Account {
            name: "Work".into(),
            ..outlook
        };
        let entry = account_state(&work, Some(&blocked), &mail, 0);
        assert_eq!(
            (&entry["state"], &entry["fix"]),
            (&json!("blocked"), &json!("adminConsent"))
        );
        assert_eq!(
            entry["reason"],
            "Work mail is paused. Hyperbox needs your approval or your admin’s."
        );
        assert_eq!(
            entry["blocked"],
            json!({ "mail": { "reason": "adminConsent", "help": page } })
        );
        // Only the Outbox is blocked: the mail syncs, the card shows.
        let submit = HashMap::from([(EngineService::Submit, consent)]);
        let entry = account_state(&work, Some(&AccountState::Idle), &submit, 0);
        assert_eq!(
            (&entry["state"], &entry["fix"]),
            (&json!("blocked"), &json!("adminConsent"))
        );
        assert_eq!(entry["blocked"]["submit"]["help"], page);
        assert_eq!(entry["blocked"].as_object().map(|b| b.len()), Some(1));
    }

    /// Only a Microsoft Account sends through Graph after SMTP AUTH went off; another
    /// Account's switch never says so (its blocked Outbox shows as blocked).
    #[test]
    fn only_microsoft_says_it_sends_through_graph() {
        assert!(graph_send(&outlook_on_imap(), true));
        assert!(!graph_send(&outlook_on_imap(), false));
        assert!(!graph_send(&gmail(), true));
    }

    /// The account page's Services row and help card read the hosts and the profile's pages.
    #[test]
    fn account_info_has_the_hosts_and_the_help_pages() {
        let info = account_info(&outlook_on_imap());
        assert_eq!(info["mailHost"], "outlook.office365.com");
        let outlook =
            crate::service::microsoft_account("you@outlook.com".into(), "Outlook".into(), 3);
        let info = account_info(&outlook);
        assert_eq!(
            (&info["mailHost"], &info["sendHost"]),
            (&json!("graph.microsoft.com"), &json!("graph.microsoft.com"))
        );
        // A Microsoft sign-in saves the Graph calendar (HB-230).
        assert_eq!(info["calendar"], true);
        assert!(
            info["help"]["settings"]
                .as_str()
                .is_some_and(|u| u.starts_with("https://"))
        );
        let mut fastmail = gmail();
        fastmail.profile = ProfileId::Fastmail;
        assert_eq!(
            info_plans(&fastmail),
            json!("https://www.fastmail.com/pricing/")
        );
        assert_eq!(info_plans(&gmail()), Value::Null);
    }

    fn info_plans(account: &Account) -> Value {
        account_info(account)["help"]["plans"].clone()
    }

    #[test]
    fn the_footer_shows_the_worst_state() {
        let offline = AccountState::Offline(Error::Offline("x".into()));
        let failed = AccountState::Failed(Error::Storage("x".into()));
        assert_eq!(status_text(&[]), "Synced just now");
        assert_eq!(status_text(&[None, Some(AccountState::Idle)]), "Syncing…");
        assert_eq!(status_text(&[Some(failed.clone()), None]), "Sync failed");
        assert_eq!(
            status_text(&[Some(failed.clone()), Some(offline.clone())]),
            "Offline"
        );
        let busy = AccountState::Offline(Error::Server {
            message: "x".into(),
            retry_after: Some(60),
        });
        assert_eq!(
            status_text(&[Some(busy.clone()), Some(AccountState::Idle)]),
            "Waiting for the server"
        );
        assert_eq!(
            status_text(&[Some(busy.clone()), Some(failed)]),
            "Sync failed"
        );
        assert_eq!(status_text(&[Some(busy), Some(offline)]), "Offline");
        assert_eq!(
            status_text(&[Some(AccountState::SignInNeeded), Some(AccountState::Idle)]),
            "Sign-in needed"
        );
    }
}
