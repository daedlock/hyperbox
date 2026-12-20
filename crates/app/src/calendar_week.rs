//! The week snapshot is queried and packed off the GUI thread, only when the calendar is open.
// QML passes the event fields as separate arguments to the bridge.
#![allow(clippy::too_many_arguments)]
mod ahead;
pub(crate) mod colors;
mod conflict;
pub(crate) mod demo;
pub(crate) mod invitation;
pub(crate) mod mutations;
mod range;
mod workspace_draft;
#[cfg(test)]
pub(crate) use range::read as read_week;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(QString, initial_date, READ, CONSTANT, cxx_name = "initialDate")]
        #[qproperty(QString, week_json, READ, NOTIFY, cxx_name = "weekJson")]
        #[qproperty(bool, loading, READ, NOTIFY)]
        #[qproperty(QString, error, READ, NOTIFY)]
        #[qproperty(bool, online_mode, READ, CONSTANT, cxx_name = "onlineMode")]
        type CalendarWeekModel = super::CalendarWeekModelRust;

        #[qinvokable]
        #[cxx_name = "saveWorkspaceDraft"]
        fn save_workspace_draft(
            self: Pin<&mut CalendarWeekModel>,
            calendar: QString,
            json: QString,
        );
        #[qinvokable]
        #[cxx_name = "readWorkspaceDraft"]
        fn read_workspace_draft(self: Pin<&mut CalendarWeekModel>);
        #[qsignal]
        #[cxx_name = "workspaceDraftSaved"]
        fn workspace_draft_saved(self: Pin<&mut CalendarWeekModel>, ok: bool, clearing: bool);
        #[qsignal]
        #[cxx_name = "workspaceDraftRead"]
        fn workspace_draft_read(self: Pin<&mut CalendarWeekModel>, json: QString, ok: bool);

        #[qinvokable]
        #[cxx_name = "newEventId"]
        fn new_event_id(&self) -> QString;
        #[qinvokable]
        #[cxx_name = "createEvent"]
        fn create_event(
            self: Pin<&mut CalendarWeekModel>,
            key: QString,
            title: QString,
            start: f64,
            end: f64,
            request: QString,
            guests: QString,
            meet: bool,
        );
        #[qinvokable]
        #[cxx_name = "createRecurringEvent"]
        fn create_recurring_event(
            self: Pin<&mut CalendarWeekModel>,
            key: QString,
            title: QString,
            start: f64,
            end: f64,
            request: QString,
            guests: QString,
            meet: bool,
            recurrence: QString,
        );
        #[qinvokable]
        #[cxx_name = "createAllDayEvent"]
        fn create_all_day_event(
            self: Pin<&mut CalendarWeekModel>,
            key: QString,
            title: QString,
            start_date: QString,
            end_date: QString,
            request: QString,
            guests: QString,
            meet: bool,
            recurrence: QString,
        );
        #[qinvokable]
        #[cxx_name = "actOnEvent"]
        fn act_on_event(
            self: Pin<&mut CalendarWeekModel>,
            key: QString,
            etag: QString,
            action: QString,
            scope: QString,
            request: QString,
        );
        #[qinvokable]
        #[cxx_name = "updateEvent"]
        fn update_event(self: Pin<&mut CalendarWeekModel>, draft: QString, request: QString);
        #[qsignal]
        #[cxx_name = "eventCreated"]
        fn event_created(
            self: Pin<&mut CalendarWeekModel>,
            request: QString,
            error: QString,
            uncertain: bool,
        );
        /// A queued change was refused and rolled back (`request` and the later changes of
        /// the same event). `message` is for people.
        #[qsignal]
        #[cxx_name = "eventActionFailed"]
        fn event_action_failed(
            self: Pin<&mut CalendarWeekModel>,
            request: QString,
            message: QString,
        );
        /// The event changed on another device: its copy replaced the queued change.
        #[qsignal]
        #[cxx_name = "eventChangedElsewhere"]
        fn event_changed_elsewhere(
            self: Pin<&mut CalendarWeekModel>,
            request: QString,
            message: QString,
        );
        /// "Keep mine" on the conflict of the object `uid` of the calendar "c:N".
        #[qinvokable]
        #[cxx_name = "keepMine"]
        fn keep_mine(
            self: Pin<&mut CalendarWeekModel>,
            calendar: QString,
            uid: QString,
            request: QString,
        );
        /// "Use <Provider>'s": the provider's copy at once. For 6 seconds `undoProvider` with
        /// the same `request` puts the person's copy back and keeps it (`keep` names that).
        #[qinvokable]
        #[cxx_name = "useProvider"]
        fn use_provider(
            self: Pin<&mut CalendarWeekModel>,
            calendar: QString,
            uid: QString,
            request: QString,
        );
        #[qinvokable]
        #[cxx_name = "undoProvider"]
        fn undo_provider(self: Pin<&mut CalendarWeekModel>, request: QString, keep: QString);
        /// A conflict choice moved on: `state` is "keeping" (queued), "keptOffline" (queued,
        /// the account is offline), "kept" (the provider took it), "taken" (the provider's copy
        /// shows), "undone", "conflict" (the provider has a newer copy again) or "failed";
        /// `message` says why for the last two.
        #[qsignal]
        #[cxx_name = "conflictChoice"]
        fn conflict_choice(
            self: Pin<&mut CalendarWeekModel>,
            request: QString,
            state: QString,
            message: QString,
        );
        /// A change met a newer provider copy of the object `uid` of the calendar "c:N": the
        /// person's copy is kept and the week shows the conflict.
        #[qsignal]
        #[cxx_name = "conflictFound"]
        fn conflict_found(self: Pin<&mut CalendarWeekModel>, calendar: QString, uid: QString);
        #[qsignal]
        #[cxx_name = "meetCreationFailed"]
        fn meet_creation_failed(self: Pin<&mut CalendarWeekModel>);
        #[qsignal]
        #[cxx_name = "writeConsentChanged"]
        fn write_consent_changed(
            self: Pin<&mut CalendarWeekModel>,
            request: QString,
            waiting: bool,
        );
        #[qinvokable]
        #[cxx_name = "loadMonth"]
        fn load_month(
            self: Pin<&mut CalendarWeekModel>,
            start: QString,
            scope: QString,
            hidden: QString,
        );
        /// Asks Google for the calendar of a Google account (`a:<id>`) in the browser. Answers
        /// with `calendarStatus`: "authorizing", then "connected", "cancelled", "wrongAccount"
        /// (the message is the address chosen on Google's page) or "consentFailed" with its
        /// message.
        #[qinvokable]
        #[cxx_name = "connectCalendar"]
        fn connect_calendar(self: Pin<&mut CalendarWeekModel>, key: QString);
        /// Turns on the CalDAV calendar of an IMAP account (`a:<id>`) with its mail password,
        /// or with `password` when it is not empty (the calendar's own app password). Answers
        /// with `calendarStatus`: "connecting", then "connected", "password" (the password did
        /// not open the calendar; the message is empty for the mail password), "noCalendar" or
        /// "connectFailed" with its message.
        #[qinvokable]
        #[cxx_name = "connectCaldav"]
        fn connect_caldav(self: Pin<&mut CalendarWeekModel>, key: QString, password: QString);
        #[qinvokable]
        #[cxx_name = "cancelConsent"]
        fn cancel_consent(self: Pin<&mut CalendarWeekModel>);
        #[qinvokable]
        #[cxx_name = "refreshWeek"]
        fn refresh_week(self: Pin<&mut CalendarWeekModel>, start: QString, key: QString);
        #[qsignal]
        #[cxx_name = "refreshFinished"]
        fn refresh_finished(
            self: Pin<&mut CalendarWeekModel>,
            key: QString,
            start: QString,
            state: QString,
            message: QString,
            retry_after_seconds: f64,
        );
        #[qsignal]
        #[cxx_name = "calendarStatus"]
        fn calendar_status(
            self: Pin<&mut CalendarWeekModel>,
            key: QString,
            state: QString,
            message: QString,
        );
        #[qsignal]
        #[cxx_name = "openConsent"]
        fn open_consent(self: Pin<&mut CalendarWeekModel>, url: QString);

        /// The theme's grounds as `#rrggbb` (`canvas`, `surface`, `surface-hover`,
        /// `cal-off-hours`): the calendar colors are made for them. `accounts`: `acct-5` …
        /// `acct-12` as `#rrggbb`, separated by spaces: an account in one of those colors makes
        /// its calendars' colors from it. QML calls it at start and on every theme change; the
        /// range is laid out again.
        #[qinvokable]
        #[cxx_name = "setTheme"]
        fn set_theme(
            self: Pin<&mut CalendarWeekModel>,
            canvas: QString,
            surface: QString,
            surface_hover: QString,
            off_hours: QString,
            accounts: QString,
        );
        /// The person's color for a calendar ("c:N"): "server", "account" or the index of a
        /// hue. It is kept on this computer only.
        #[qinvokable]
        #[cxx_name = "setCalendarColor"]
        fn set_calendar_color(
            self: Pin<&mut CalendarWeekModel>,
            calendar: QString,
            choice: QString,
        );

        #[qinvokable]
        #[cxx_name = "loadWeek"]
        fn load_week(
            self: Pin<&mut CalendarWeekModel>,
            start: QString,
            scope: QString,
            hidden: QString,
        );

        /// Lays out a range ("yyyy-MM-dd"; mode "day", "week" or "month") off the GUI thread
        /// and keeps it for `cachedRange`; `rangeReady` follows.
        #[qinvokable]
        fn prefetch(
            self: Pin<&mut CalendarWeekModel>,
            start: QString,
            mode: QString,
            scope: QString,
            hidden_json: QString,
        );
        /// The kept layout in the shape of `weekJson`, or "" when it is not ready or stale.
        #[qinvokable]
        #[cxx_name = "cachedRange"]
        fn cached_range(
            self: Pin<&mut CalendarWeekModel>,
            start: QString,
            mode: QString,
            scope: QString,
            hidden_json: QString,
        ) -> QString;
        #[qsignal]
        #[cxx_name = "rangeReady"]
        fn range_ready(self: Pin<&mut CalendarWeekModel>, start: QString, mode: QString);
    }
    impl cxx_qt::Threading for CalendarWeekModel {}
}

use crate::service::{
    calendar::{ConsentError, Refresh, connected},
    service,
};
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use hyperbox_core::contract::{Error, model::AccountId};
use hyperbox_sync::{AccountState, CalendarOutcome, Event};
use std::{
    collections::{HashMap, HashSet},
    pin::Pin,
};
use tokio::sync::oneshot;

/// How long "Use <Provider>'s" can be undone: the toast's life (owner 2026-11-19).
const UNDO_TIME: std::time::Duration = std::time::Duration::from_secs(6);

const WRITE_PERMISSION: &str = "Google Calendar needs permission to save your changes.";

fn account_id(key: &str) -> Option<AccountId> {
    key.strip_prefix("a:")?.parse().ok().map(AccountId)
}

/// Text for people: the message alone, never the contract's prefix ("refused by the server:")
/// and never SQLite's own words.
pub(crate) fn user_text(error: &Error) -> String {
    match error {
        Error::Auth(m)
        | Error::Offline(m)
        | Error::Rejected(m)
        | Error::NotFound(m)
        | Error::Invalid(m)
        | Error::Server { message: m, .. } => m.clone(),
        Error::Storage(_) | Error::Parse(_) => {
            "Hyperbox could not read or save its calendar data. Try again.".into()
        }
        Error::CursorExpired(_) => "Google Calendar must refresh this week again.".into(),
        Error::SendUnconfirmed | Error::Blocked { .. } => error.to_string(),
    }
}

/// The refresh result for QML: `(state, message, retry after seconds)`. "superseded": a newer
/// refresh or a save finished first; QML shows nothing and does not back off.
fn refresh_state(result: hyperbox_core::contract::Result<Refresh>) -> (&'static str, String, u64) {
    match result {
        Ok(Refresh::Synced { failed }) if failed.is_empty() => ("synced", String::new(), 0),
        Ok(Refresh::Synced { failed }) => (
            "partial",
            format!(
                "Some calendars could not be refreshed: {}. Their saved events are shown.",
                failed.join(", ")
            ),
            0,
        ),
        Ok(Refresh::Superseded) => ("superseded", String::new(), 0),
        Err(Error::Auth(_)) => (
            "expired",
            "Google Calendar needs permission again.".into(),
            0,
        ),
        Err(Error::Offline(_)) => (
            "offline",
            "Google Calendar is offline. Your saved events are available.".into(),
            0,
        ),
        Err(Error::Server {
            message,
            retry_after,
        }) => ("retrying", message, retry_after.unwrap_or(0)),
        Err(error) => ("failed", user_text(&error), 0),
    }
}

/// The engine's calendar state as a refresh result (`refresh_state`).
fn sync_state(state: AccountState) -> (&'static str, String, u64) {
    refresh_state(match state {
        AccountState::Syncing => return ("syncing", String::new(), 0),
        AccountState::Idle => Ok(Refresh::Synced { failed: Vec::new() }),
        AccountState::SignInNeeded => Err(Error::Auth(String::new())),
        AccountState::Offline(error) | AccountState::Failed(error) => Err(error),
        // Until the account error cards show Blocked, it shows as a failed refresh.
        AccountState::Blocked { reason, help } => Err(Error::Blocked { reason, help }),
    })
}

/// How a CalDAV connection ended, for `calendarStatus`. Nothing here retries: a server that
/// failed for now says so and the person tries again; a refused password or a missing calendar
/// asks for something else.
fn caldav_status(
    result: hyperbox_core::contract::Result<()>,
    typed: bool,
    provider: &str,
) -> (&'static str, String) {
    match result {
        Ok(()) => ("connected", String::new()),
        Err(Error::Auth(_)) if typed => (
            "password",
            "This app password did not open the calendar. Check it and try again.".into(),
        ),
        Err(Error::Auth(_)) => ("password", String::new()),
        Err(Error::Offline(_)) => (
            "connectFailed",
            "Hyperbox is offline. Connect to the internet to continue.".into(),
        ),
        Err(Error::Server { .. }) => (
            "connectFailed",
            format!("{provider} did not answer. Try again in a moment."),
        ),
        Err(Error::Storage(_)) => (
            "connectFailed",
            "Hyperbox could not save the calendar. Try again.".into(),
        ),
        Err(_) => ("noCalendar", String::new()),
    }
}

/// A week the engine's window does not hold: it is read on demand (docs/adr/0011).
fn outside_window(start: &str) -> bool {
    use jiff::ToSpan;
    let now = jiff::Timestamp::now().as_millisecond();
    let (Ok(window), Ok(first)) = (
        hyperbox_sync::calendar_window(now),
        start.parse::<jiff::civil::Date>(),
    ) else {
        return true;
    };
    let Ok(end) = first.checked_add(7.days()) else {
        return true;
    };
    first.to_string() < window.start_date || end.to_string() > window.end_date
}

pub struct CalendarWeekModelRust {
    initial_date: QString,
    week_json: QString,
    error: QString,
    loading: bool,
    online_mode: bool,
    draft_queue: Option<tokio::sync::mpsc::UnboundedSender<workspace_draft::Command>>,
    generation: u64,
    consent_generation: u64,
    refreshes: HashMap<AccountId, tokio::task::AbortHandle>,
    /// An open Google sign-in (read or write permission); `None` otherwise.
    consent: Option<oneshot::Sender<()>>,
    /// Accounts whose CalDAV calendar is being turned on.
    connecting: HashSet<AccountId>,
    task: Option<tokio::task::AbortHandle>,
    /// The last range read, to show queue results.
    shown: Option<ahead::Key>,
    /// Changes queued here: sign-in for them may open the browser at once.
    requested: HashSet<String>,
    /// Accounts whose queued changes wait for the event write permission.
    needs_writes: HashSet<AccountId>,
    /// "Keep mine" requests that wait for the engine; true once the person heard that their
    /// account is offline.
    keeping: HashMap<String, bool>,
    /// The person's copies of the conflicts that "Use <Provider>'s" replaced, for 6 seconds.
    taken: HashMap<String, (i64, String, hyperbox_core::contract::calendar::Conflict)>,
    /// Accounts whose last calendar state was offline.
    offline: HashSet<AccountId>,
    /// Weeks outside the engine's window already read on demand, per account.
    outside: HashSet<(AccountId, String)>,
    engine_events: Option<tokio::task::AbortHandle>,
    ahead: ahead::Ahead,
    /// The theme's grounds from `setTheme`, as the layout key holds them.
    theme: String,
}

impl Default for CalendarWeekModelRust {
    fn default() -> Self {
        let initial = if service().is_demo() {
            "2026-11-12".to_owned()
        } else {
            jiff::Zoned::now().date().to_string()
        };
        Self {
            initial_date: QString::from(initial.as_str()),
            week_json: QString::from("{}"),
            error: QString::default(),
            loading: false,
            online_mode: service().desktop_enabled(),
            draft_queue: None,
            generation: 0,
            consent_generation: 0,
            refreshes: HashMap::new(),
            consent: None,
            connecting: HashSet::new(),
            task: None,
            shown: None,
            requested: HashSet::new(),
            needs_writes: HashSet::new(),
            keeping: HashMap::new(),
            taken: HashMap::new(),
            offline: HashSet::new(),
            outside: HashSet::new(),
            engine_events: None,
            ahead: ahead::Ahead::default(),
            theme: String::new(),
        }
    }
}

impl Drop for CalendarWeekModelRust {
    fn drop(&mut self) {
        for task in self.refreshes.values() {
            task.abort();
        }
        if let Some(task) = self.task.take() {
            task.abort();
        }
        if let Some(task) = self.engine_events.take() {
            task.abort();
        }
    }
}

impl qobject::CalendarWeekModel {
    fn new_event_id(&self) -> QString {
        QString::from(uuid::Uuid::new_v4().simple().to_string().as_str())
    }

    fn create_event(
        self: Pin<&mut Self>,
        key: QString,
        title: QString,
        start: f64,
        end: f64,
        request: QString,
        guests: QString,
        meet: bool,
    ) {
        self.create_recurring_event(
            key,
            title,
            start,
            end,
            request,
            guests,
            meet,
            QString::default(),
        );
    }

    fn create_recurring_event(
        self: Pin<&mut Self>,
        key: QString,
        title: QString,
        start: f64,
        end: f64,
        request: QString,
        guests: QString,
        meet: bool,
        recurrence: QString,
    ) {
        let span = mutations::Span::Times {
            start: start as i64,
            end: end as i64,
        };
        self.create(key, title, span, request, guests, meet, recurrence);
    }

    /// An all-day event from `start_date` to `end_date`, the day after its last (YYYY-MM-DD).
    fn create_all_day_event(
        self: Pin<&mut Self>,
        key: QString,
        title: QString,
        start_date: QString,
        end_date: QString,
        request: QString,
        guests: QString,
        meet: bool,
        recurrence: QString,
    ) {
        let span = mutations::Span::Days {
            start: start_date.to_string(),
            end: end_date.to_string(),
        };
        self.create(key, title, span, request, guests, meet, recurrence);
    }

    #[allow(clippy::too_many_arguments)]
    fn create(
        self: Pin<&mut Self>,
        key: QString,
        title: QString,
        span: mutations::Span,
        request: QString,
        guests: QString,
        meet: bool,
        recurrence: QString,
    ) {
        crate::analytics::used(
            hyperbox_analytics::Feature::EventCreate,
            hyperbox_analytics::Via::Calendar,
        );
        if meet {
            crate::analytics::used(
                hyperbox_analytics::Feature::MeetLink,
                hyperbox_analytics::Via::Calendar,
            );
        }
        let draft = mutations::Draft {
            recurrence: recurrence.to_string(),
            title: title.to_string(),
            span,
            guests: guests.to_string(),
            meet,
            request: request.to_string(),
        };
        self.write_event(
            request.to_string(),
            mutations::create(key.to_string(), draft),
        );
    }

    fn act_on_event(
        self: Pin<&mut Self>,
        key: QString,
        etag: QString,
        action: QString,
        scope: QString,
        request: QString,
    ) {
        let (key, etag, action, scope, request) = (
            key.to_string(),
            etag.to_string(),
            action.to_string(),
            scope.to_string(),
            request.to_string(),
        );
        self.write_event(
            request.clone(),
            mutations::act(key, etag, action, scope, request),
        );
    }

    fn update_event(self: Pin<&mut Self>, draft: QString, request: QString) {
        let draft = draft.to_string();
        let id = request.to_string();
        self.write_event(id.clone(), async move {
            let edit = serde_json::from_str(&draft)
                .map_err(|_| Error::Invalid("Invalid event details.".into()))?;
            mutations::update(edit, id).await
        });
    }

    fn keep_mine(mut self: Pin<&mut Self>, calendar: QString, uid: QString, request: QString) {
        self.as_mut().listen_to_engine();
        let request = request.to_string();
        self.as_mut()
            .rust_mut()
            .keeping
            .insert(request.clone(), false);
        let qt = self.qt_thread();
        let work = mutations::keep(calendar.to_string(), uid.to_string(), request.clone());
        service().spawn(async move {
            let result = work.await;
            let _ = qt.queue(move |mut model| {
                let state = match result {
                    Ok(Some(account)) if model.offline.contains(&account) => {
                        model
                            .as_mut()
                            .rust_mut()
                            .keeping
                            .insert(request.clone(), true);
                        Ok("keptOffline")
                    }
                    Ok(_) => Ok("keeping"),
                    Err(error) => {
                        model.as_mut().rust_mut().keeping.remove(&request);
                        Err(user_text(&error))
                    }
                };
                model.as_mut().conflict_result(&request, state);
                model.reload();
            });
        });
    }

    fn use_provider(self: Pin<&mut Self>, calendar: QString, uid: QString, request: QString) {
        let request = request.to_string();
        let qt = self.qt_thread();
        let work = mutations::use_provider(calendar.to_string(), uid.to_string());
        service().spawn(async move {
            let result = work.await;
            let _ = qt.queue(move |mut model| {
                let state = match result {
                    Ok(taken) => {
                        model
                            .as_mut()
                            .rust_mut()
                            .taken
                            .insert(request.clone(), taken);
                        Ok("taken")
                    }
                    Err(error) => Err(user_text(&error)),
                };
                model.as_mut().conflict_result(&request, state);
                model.as_mut().forget_after(request);
                model.reload();
            });
        });
    }

    /// The undo of "Use <Provider>'s" lasts as long as its toast.
    fn forget_after(self: Pin<&mut Self>, request: String) {
        let qt = self.qt_thread();
        service().spawn(async move {
            tokio::time::sleep(UNDO_TIME).await;
            let _ = qt.queue(move |mut model| {
                model.as_mut().rust_mut().taken.remove(&request);
            });
        });
    }

    fn undo_provider(mut self: Pin<&mut Self>, request: QString, keep: QString) {
        let request = request.to_string();
        let Some((calendar, uid, copies)) = self.as_mut().rust_mut().taken.remove(&request) else {
            return;
        };
        self.as_mut().listen_to_engine();
        let keep = keep.to_string();
        self.as_mut().rust_mut().keeping.insert(keep.clone(), false);
        let qt = self.qt_thread();
        service().spawn(async move {
            let result = mutations::reopen(calendar, uid, copies, keep.clone()).await;
            let _ = qt.queue(move |mut model| {
                let state = result.map(|()| "undone").map_err(|error| user_text(&error));
                if state.is_err() {
                    model.as_mut().rust_mut().keeping.remove(&keep);
                }
                model.as_mut().conflict_result(&request, state);
                model.reload();
            });
        });
    }

    fn conflict_result(self: Pin<&mut Self>, request: &str, state: Result<&str, String>) {
        let (state, message) = match state {
            Ok(state) => (state, String::new()),
            Err(message) => ("failed", message),
        };
        self.conflict_choice(
            QString::from(request),
            QString::from(state),
            QString::from(message.as_str()),
        );
    }

    /// Queues a change: `eventCreated` follows at once with the result of the local checks.
    /// Sending, retries and sign-in happen in the engine (`Event::CalendarAction`).
    fn write_event(
        mut self: Pin<&mut Self>,
        request: String,
        work: impl std::future::Future<Output = hyperbox_core::contract::Result<()>> + Send + 'static,
    ) {
        self.as_mut().listen_to_engine();
        self.as_mut().rust_mut().requested.insert(request.clone());
        let qt = self.qt_thread();
        service().spawn(async move {
            let error = match work.await {
                Ok(()) => String::new(),
                Err(Error::Invalid(m) | Error::Rejected(m) | Error::NotFound(m)) => m,
                Err(e) => {
                    log::error!("a calendar change was not saved: {e}");
                    "Could not save this change. Try again.".into()
                }
            };
            let _ = qt.queue(move |model| {
                model.event_created(
                    QString::from(request.as_str()),
                    QString::from(error.as_str()),
                    false,
                );
            });
        });
    }

    /// Shows what the engine did: new calendar data, the state of each account's calendar,
    /// and refusals and conflicts for a toast.
    fn listen_to_engine(mut self: Pin<&mut Self>) {
        if self.engine_events.is_some() {
            return;
        }
        let svc = service();
        let mut events = svc.engine.events();
        let qt = self.qt_thread();
        let task = svc.spawn(async move {
            loop {
                let event = match events.recv().await {
                    Ok(
                        event @ (Event::CalendarChanged { .. }
                        | Event::CalendarState { .. }
                        | Event::CalendarAction { .. }
                        | Event::CalendarConflict { .. }),
                    ) => event,
                    Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => return,
                };
                if qt.queue(move |model| model.engine_event(event)).is_err() {
                    return;
                }
            }
        });
        self.as_mut().rust_mut().engine_events = Some(task);
    }

    fn engine_event(mut self: Pin<&mut Self>, event: Event) {
        match event {
            Event::CalendarChanged { .. } => {
                // The engine wrote on its own connection: layouts made before are stale.
                service().calendar_changed();
                self.as_mut().rust_mut().ahead.clear();
            }
            Event::CalendarConflict { calendar, uid, .. } => {
                self.as_mut().conflict_found(
                    QString::from(format!("c:{calendar}").as_str()),
                    QString::from(uid.as_str()),
                );
            }
            Event::CalendarState { account, state } => {
                if matches!(state, AccountState::Offline(_)) {
                    self.as_mut().rust_mut().offline.insert(account);
                } else if matches!(state, AccountState::Idle) {
                    self.as_mut().rust_mut().offline.remove(&account);
                }
                // An account without a connected calendar shows the setup, not a notice.
                if !service().account(account).is_some_and(|a| connected(&a)) {
                    return;
                }
                let (state, message, retry_after) = sync_state(state);
                self.as_mut().refresh_finished(
                    QString::from(format!("a:{}", account.0).as_str()),
                    QString::default(),
                    QString::from(state),
                    QString::from(message.as_str()),
                    retry_after as f64,
                );
                return;
            }
            Event::CalendarAction { account, outcome } => {
                if !self.as_mut().action_outcome(account, outcome) {
                    return;
                }
            }
            _ => return,
        }
        self.reload();
    }

    /// Shows a queued change's end. False when the range need not be read again.
    fn action_outcome(
        mut self: Pin<&mut Self>,
        account: AccountId,
        outcome: CalendarOutcome,
    ) -> bool {
        match outcome {
            CalendarOutcome::Sent { request, .. } if self.keeping.contains_key(&request) => {
                if self.as_mut().rust_mut().keeping.remove(&request) == Some(false) {
                    self.as_mut().conflict_result(&request, Ok("kept"));
                }
            }
            CalendarOutcome::Failed { requests, message }
                if requests
                    .first()
                    .is_some_and(|r| self.keeping.contains_key(r)) =>
            {
                self.as_mut().rust_mut().keeping.remove(&requests[0]);
                self.as_mut().conflict_result(&requests[0], Err(message));
            }
            CalendarOutcome::Conflict { requests, .. }
                if requests
                    .first()
                    .is_some_and(|r| self.keeping.contains_key(r)) =>
            {
                self.as_mut().rust_mut().keeping.remove(&requests[0]);
                self.as_mut().conflict_result(&requests[0], Ok("conflict"));
            }
            CalendarOutcome::Sent {
                request,
                meet_failed,
            } => {
                self.as_mut().rust_mut().requested.remove(&request);
                if meet_failed {
                    self.as_mut().meet_creation_failed();
                }
            }
            CalendarOutcome::Failed { requests, message } => {
                if let Some(first) = requests.first() {
                    self.as_mut().event_action_failed(
                        QString::from(first.as_str()),
                        QString::from(message.as_str()),
                    );
                }
            }
            CalendarOutcome::Conflict { requests, message } => {
                if let Some(first) = requests.first() {
                    self.as_mut().event_changed_elsewhere(
                        QString::from(first.as_str()),
                        QString::from(message.as_str()),
                    );
                }
            }
            // The change stays queued and shown: nothing to read again.
            CalendarOutcome::Waiting { request, message } => {
                self.as_mut().event_action_failed(
                    QString::from(request.as_str()),
                    QString::from(message.as_str()),
                );
                return false;
            }
            CalendarOutcome::NeedsSignIn { request, message } => {
                self.as_mut().rust_mut().needs_writes.insert(account);
                if self.consent.is_none() && self.requested.contains(&request) {
                    self.as_mut().allow_writes(account, Some(request));
                } else {
                    self.as_mut().calendar_status(
                        QString::from(format!("a:{}", account.0).as_str()),
                        QString::from("consentFailed"),
                        QString::from(format!("{WRITE_PERMISSION} {message}.").as_str()),
                    );
                }
                return false;
            }
        }
        true
    }

    fn reload(mut self: Pin<&mut Self>) {
        if let Some(key) = self.shown.clone() {
            self.as_mut().load_range(key);
        }
    }

    /// Asks Google for the event write permission; the account's queued changes go after it.
    fn allow_writes(mut self: Pin<&mut Self>, id: AccountId, request: Option<String>) {
        let key = format!("a:{}", id.0);
        self.as_mut().rust_mut().consent_generation += 1;
        let generation = self.consent_generation;
        let (cancel, cancelled) = oneshot::channel();
        self.as_mut().rust_mut().consent = Some(cancel);
        self.as_mut().calendar_status(
            QString::from(key.as_str()),
            QString::from("authorizing"),
            QString::default(),
        );
        let qt = self.qt_thread();
        let browser_qt = self.qt_thread();
        let waiting = request.clone();
        service().spawn(async move {
            let result = service()
                .authorize_calendar_writes(
                    id,
                    move |url| {
                        let url = url.to_owned();
                        let _ = browser_qt.queue(move |mut model| {
                            if model.consent_generation == generation && model.consent.is_some() {
                                if let Some(request) = &waiting {
                                    model.as_mut().write_consent_changed(
                                        QString::from(request.as_str()),
                                        true,
                                    );
                                }
                                model.open_consent(QString::from(url.as_str()));
                            }
                        });
                    },
                    cancelled,
                )
                .await;
            let _ = qt.queue(move |mut model| {
                if let Some(request) = &request {
                    model
                        .as_mut()
                        .write_consent_changed(QString::from(request.as_str()), false);
                }
                if model.consent_generation != generation {
                    return;
                }
                model.as_mut().rust_mut().consent = None;
                let (state, text) = match result {
                    Ok(true) => {
                        model.as_mut().rust_mut().needs_writes.remove(&id);
                        ("connected", String::new())
                    }
                    Ok(false) => ("consentFailed", WRITE_PERMISSION.to_owned()),
                    Err(e) => {
                        log::warn!("calendar write permission failed: {e}");
                        ("consentFailed", e.text())
                    }
                };
                model.calendar_status(
                    QString::from(key.as_str()),
                    QString::from(state),
                    QString::from(text.as_str()),
                );
            });
        });
    }

    fn connect_calendar(mut self: Pin<&mut Self>, key: QString) {
        let key = key.to_string();
        let Some(id) = account_id(&key) else { return };
        if self.consent.is_some() {
            return;
        }
        if self.needs_writes.contains(&id) {
            self.allow_writes(id, None);
            return;
        }
        self.as_mut().rust_mut().consent_generation += 1;
        let generation = self.consent_generation;
        let (cancel, cancelled) = oneshot::channel();
        self.as_mut().rust_mut().consent = Some(cancel);
        self.as_mut().calendar_status(
            QString::from(key.as_str()),
            QString::from("authorizing"),
            QString::default(),
        );
        let qt = self.qt_thread();
        let browser_qt = self.qt_thread();
        service().spawn(async move {
            let result = service()
                .authorize_calendar(
                    id,
                    move |url| {
                        let url = url.to_owned();
                        let _ = browser_qt.queue(move |model| {
                            if model.consent_generation == generation && model.consent.is_some() {
                                model.open_consent(QString::from(url.as_str()));
                            }
                        });
                    },
                    cancelled,
                )
                .await;
            let _ = qt.queue(move |mut model| {
                if model.consent_generation != generation {
                    return;
                }
                model.as_mut().rust_mut().consent = None;
                let (state, text) = match result {
                    Ok(true) => ("connected", String::new()),
                    Ok(false) => ("cancelled", String::new()),
                    // The page names the account's own address next to the chosen one.
                    Err(ConsentError::WrongAccount { got, .. }) => ("wrongAccount", got),
                    Err(e) => ("consentFailed", e.text()),
                };
                model.calendar_status(
                    QString::from(key.as_str()),
                    QString::from(state),
                    QString::from(text.as_str()),
                );
            });
        });
    }

    fn connect_caldav(mut self: Pin<&mut Self>, key: QString, password: QString) {
        let key = key.to_string();
        let Some(id) = account_id(&key) else { return };
        if !self.as_mut().rust_mut().connecting.insert(id) {
            return;
        }
        let password = crate::account_setup::secret(&password);
        let own = (!password.is_empty()).then_some(password);
        let typed = own.is_some();
        self.as_mut().calendar_status(
            QString::from(key.as_str()),
            QString::from("connecting"),
            QString::default(),
        );
        let qt = self.qt_thread();
        service().spawn(async move {
            let result = service().connect_caldav_calendar(id, own).await;
            let provider = service()
                .account(id)
                .map(|a| hyperbox_providers::of_account(&a).name)
                .filter(|name| !name.is_empty())
                .unwrap_or("The server");
            let (state, text) = caldav_status(result, typed, provider);
            let _ = qt.queue(move |mut model| {
                model.as_mut().rust_mut().connecting.remove(&id);
                model.calendar_status(
                    QString::from(key.as_str()),
                    QString::from(state),
                    QString::from(text.as_str()),
                );
            });
        });
    }

    fn cancel_consent(mut self: Pin<&mut Self>) {
        if let Some(cancel) = self.as_mut().rust_mut().consent.take() {
            let _ = cancel.send(());
        }
    }

    /// Syncs the account's calendar now (not its mail): the engine syncs its window; a week
    /// outside the window is read on demand.
    fn refresh_week(mut self: Pin<&mut Self>, start: QString, key: QString) {
        let key = key.to_string();
        let Some(id) = account_id(&key) else { return };
        let start = start.to_string();
        self.as_mut().listen_to_engine();
        if !outside_window(&start) {
            service().engine.sync_calendar(id);
            return;
        }
        if self.refreshes.contains_key(&id) {
            return;
        }
        self.as_mut().rust_mut().outside.insert((id, start.clone()));
        self.as_mut().refresh_finished(
            QString::from(key.as_str()),
            QString::from(start.as_str()),
            QString::from("syncing"),
            QString::default(),
            0.0,
        );
        let qt = self.qt_thread();
        let task = service().spawn(async move {
            let (state, message, retry_after) =
                refresh_state(service().refresh_calendar(id, &start).await);
            let _ = qt.queue(move |mut model| {
                model.as_mut().rust_mut().refreshes.remove(&id);
                if matches!(state, "synced" | "partial") {
                    model.as_mut().rust_mut().ahead.clear();
                }
                model.refresh_finished(
                    QString::from(key.as_str()),
                    QString::from(start.as_str()),
                    QString::from(state),
                    QString::from(message.as_str()),
                    retry_after as f64,
                );
            });
        });
        self.as_mut().rust_mut().refreshes.insert(id, task);
    }

    /// Reads the weeks of `key` that the engine's window does not hold, once each, one at a time
    /// per account: each read that lands reloads the range and asks for the next week.
    fn read_outside(mut self: Pin<&mut Self>, key: &ahead::Key) {
        if !self.online_mode {
            return;
        }
        let accounts: Vec<AccountId> = service()
            .accounts()
            .into_iter()
            .filter(connected)
            .map(|a| a.id)
            .collect();
        for start in key.weeks().into_iter().filter(|w| outside_window(w)) {
            for &id in &accounts {
                if !self.outside.contains(&(id, start.clone())) {
                    self.as_mut().refresh_week(
                        QString::from(start.as_str()),
                        QString::from(format!("a:{}", id.0).as_str()),
                    );
                }
            }
        }
    }

    fn load_week(self: Pin<&mut Self>, start: QString, scope: QString, hidden: QString) {
        let key = ahead::Key::new(&start, "week", &scope, &hidden, &self.theme);
        self.load_range(key);
    }
    fn load_month(self: Pin<&mut Self>, start: QString, scope: QString, hidden: QString) {
        let key = ahead::Key::new(&start, "month", &scope, &hidden, &self.theme);
        self.load_range(key);
    }
    fn set_theme(
        mut self: Pin<&mut Self>,
        canvas: QString,
        surface: QString,
        surface_hover: QString,
        off_hours: QString,
        accounts: QString,
    ) {
        let theme = [canvas, surface, surface_hover, off_hours, accounts]
            .map(|c| c.to_string())
            .join(" ")
            .trim()
            .to_string();
        if theme == self.theme {
            return;
        }
        self.as_mut().rust_mut().theme = theme.clone();
        if let Some(key) = self.shown.clone() {
            self.as_mut().load_range(key.with_theme(theme));
        }
    }

    fn set_calendar_color(self: Pin<&mut Self>, calendar: QString, choice: QString) {
        use hyperbox_store::calendar::CalendarPick;
        let Some(id) = calendar
            .to_string()
            .strip_prefix("c:")
            .and_then(|n| n.parse::<i64>().ok())
        else {
            return;
        };
        let pick = match choice.to_string().as_str() {
            "server" => None,
            "account" => Some(CalendarPick::Account),
            hue => match hue.parse().ok().and_then(colors::pick_color) {
                Some(color) => Some(CalendarPick::Color(color)),
                None => return,
            },
        };
        let qt = self.qt_thread();
        service().spawn(async move {
            let saved = service()
                .calendar_write(move |store| store.set_calendar_pick(id, pick.as_ref()))
                .await;
            if let Err(e) = saved {
                log::warn!("a calendar color was not saved: {e}");
            }
            // The write made every layout stale; the range shows what the store holds.
            let _ = qt.queue(|model| model.reload());
        });
    }

    fn load_range(mut self: Pin<&mut Self>, key: ahead::Key) {
        self.as_mut().listen_to_engine();
        self.as_mut().read_outside(&key);
        self.as_mut().rust_mut().shown = Some(key.clone());
        let qt = self.qt_thread();
        self.as_mut().rust_mut().generation += 1;
        let generation = self.generation;
        if let Some(task) = self.as_mut().rust_mut().task.take() {
            task.abort();
        }
        if !self.loading {
            self.as_mut().rust_mut().loading = true;
            self.as_mut().loading_changed();
        }
        let task = service().spawn(async move {
            let (epoch, value) = ahead::layout(key.clone()).await;
            let _ = qt.queue(move |mut model| {
                if model.generation != generation {
                    return;
                }
                let (json, error) = match value {
                    Ok(json) => {
                        let shown = QString::from(json.as_str());
                        model.as_mut().rust_mut().ahead.put(key, epoch, json);
                        (shown, QString::default())
                    }
                    Err(e) => {
                        log::warn!("calendar week could not be read: {e}");
                        (
                            QString::from("{}"),
                            QString::from("Could not load this week."),
                        )
                    }
                };
                if model.week_json != json {
                    model.as_mut().rust_mut().week_json = json;
                    model.as_mut().week_json_changed();
                }
                if model.error != error {
                    model.as_mut().rust_mut().error = error;
                    model.as_mut().error_changed();
                }
                model.as_mut().rust_mut().loading = false;
                model.loading_changed();
            });
        });
        self.as_mut().rust_mut().task = Some(task);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each failure of a CalDAV connection asks the person for the right next step, and no
    /// state retries by itself: a refused password asks for one (the mail password's refusal
    /// with no text, a typed one's with its own), offline and a server failure offer Try again,
    /// a missing calendar offers nothing.
    #[test]
    fn each_caldav_failure_names_its_state() {
        let cases = [
            (Ok(()), false, ("connected", "")),
            (Err(Error::Auth("401".into())), false, ("password", "")),
            (
                Err(Error::Auth("401".into())),
                true,
                (
                    "password",
                    "This app password did not open the calendar. Check it and try again.",
                ),
            ),
            (
                Err(Error::Offline("refused".into())),
                false,
                (
                    "connectFailed",
                    "Hyperbox is offline. Connect to the internet to continue.",
                ),
            ),
            (
                Err(Error::Server {
                    message: "503 from https://caldav.example/".into(),
                    retry_after: None,
                }),
                false,
                (
                    "connectFailed",
                    "Fastmail did not answer. Try again in a moment.",
                ),
            ),
            (
                Err(Error::Storage("keyring locked".into())),
                true,
                (
                    "connectFailed",
                    "Hyperbox could not save the calendar. Try again.",
                ),
            ),
            (
                Err(Error::NotFound("none".into())),
                false,
                ("noCalendar", ""),
            ),
            (
                Err(Error::Rejected("403".into())),
                false,
                ("noCalendar", ""),
            ),
        ];
        for (result, typed, (state, text)) in cases {
            let what = format!("{result:?}");
            assert_eq!(
                caldav_status(result, typed, "Fastmail"),
                (state, text.to_owned()),
                "{what}"
            );
        }
    }
}
