//! Usage analytics in the app (docs/adr/0026): the start of `hyperbox-analytics` with this
//! install's facts, the crash mark, and `Analytics`, the QML singleton that the screens count
//! features through and that the switch in Settings › General drives.
//!
//! Only a release build of the release app sends: a debug build never does, whatever its profile,
//! and neither does the demo.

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
        /// The switch: on unless the person turned it off.
        #[qproperty(bool, enabled, READ, NOTIFY)]
        /// `HYPERBOX_NO_ANALYTICS=1` or `DO_NOT_TRACK=1` is set: nothing is sent, and the switch
        /// stays off.
        #[qproperty(bool, blocked, READ, CONSTANT)]
        type Analytics = super::AnalyticsRust;

        /// Turns analytics on or off; `place` is where the switch is: "onboarding" or "settings".
        #[qinvokable]
        #[cxx_name = "setEnabled"]
        fn switch(self: Pin<&mut Analytics>, on: bool, place: &QString);

        /// Counts one use of a feature (`schema.json` names them), reached by `via`: "click",
        /// "key", "palette", "menu" or "gesture". An unknown name counts nothing.
        #[qinvokable]
        fn count(self: &Analytics, feature: &QString, via: &QString);

        /// Counts one opening of a Settings page.
        #[qinvokable]
        #[cxx_name = "settingsPage"]
        fn settings_page(self: &Analytics, page: &QString);

        /// A calendar view a person chose (`day`, `week`, `month`).
        #[qinvokable]
        #[cxx_name = "calendarView"]
        fn calendar_view(self: &Analytics, view: &QString, via: &QString);

        /// Every setting's value, as a JSON object (UsageSettings.qml): only the names and values
        /// that `hyperbox_analytics::Setting` lists go on.
        #[qinvokable]
        fn settings(self: &Analytics, json: &QString);

        /// A step of the first run, with the account's provider when it has one.
        #[qinvokable]
        fn step(self: &Analytics, step: &QString, provider: &QString);

        /// A page of account setup showed (AddAccount's `step`); `first_run` says it is the first
        /// run's setup, not one from Settings.
        #[qinvokable]
        #[cxx_name = "setupPage"]
        fn setup_page(self: &Analytics, step: &QString, provider: &QString, first_run: bool);

        /// A page of account setup showed a problem: its `kind` (or a sign-in's `state`), and
        /// the server (`imap`, `smtp`) when a test failed.
        #[qinvokable]
        #[cxx_name = "setupFailed"]
        fn setup_failed(
            self: &Analytics,
            step: &QString,
            kind: &QString,
            side: &QString,
            provider: &QString,
            first_run: bool,
        );

        /// The first frame is on show, at this device pixel ratio.
        #[qinvokable]
        fn started(self: &Analytics, scale: f64);

        /// A mail page could not be laid out, and its text shows instead. Call once per message.
        #[qinvokable]
        #[cxx_name = "renderFallback"]
        fn render_fallback(self: &Analytics);

        /// What is on show now ("mail", "calendar", "settings", "compose", "booking"), for a
        /// hang or a crash; a change goes out as `app.screen.viewed`.
        #[qinvokable]
        fn screen(self: &Analytics, screen: &QString);

        /// The main window was shown again or hidden (closed to the tray or the menu bar).
        #[qinvokable]
        #[cxx_name = "windowShown"]
        fn window_shown(self: &Analytics, shown: bool);
    }
}

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;
use hyperbox_analytics::{
    Active, Analytics as Service, Arch, Common, Config, Count, Desktop, Detail, ErrorKind, Event,
    Feature, Gpu, HttpTransport, Install, Mailbox, Page, Provider, Screen, Session, Settings,
    Setup, SetupPage, SetupReason, SetupSide, SourcePlace, StackReport, Started, Step, SyncKind,
    Transport, UpdateStage, UpdateStep, Version, Via, View, Where,
};
use hyperbox_core::profile;
use hyperbox_crash::Stack;

/// The file that says this run has not ended cleanly yet.
const RUNNING: &str = "analytics-running";
/// The version of the last run, to see an installed update.
const LAST_VERSION: &str = "analytics-version";
/// The version an update at quit was to install: still the old version at the next start, the
/// install failed.
const UPDATE_APPLYING: &str = "analytics-update-applying";

static START: OnceLock<Instant> = OnceLock::new();
static FIRST_RUN: AtomicBool = AtomicBool::new(false);
static SCREEN: AtomicU8 = AtomicU8::new(u8::MAX);
static STARTED_MS: OnceLock<u64> = OnceLock::new();

/// Starts the analytics, when this build sends them. Call once in `main`, for the real profile
/// only, after this process became its primary instance. It only reads the switch and starts the
/// analytics thread: the files, the crash check and the system facts are read there.
pub fn start() {
    START.get_or_init(Instant::now);
    // A debug build (`cargo run`, `hb.py run`) is a developer's: it never sends, also with
    // `HYPERBOX_PROFILE=release`.
    let sends = profile::RELEASE && !cfg!(debug_assertions);
    if !sends || blocked() {
        return;
    }
    // Hyperbox writes its settings file on the first run's first change: none yet is a first run.
    FIRST_RUN.store(!profile::settings_file().exists(), Ordering::Relaxed);
    let service = Service::start(Config {
        dir: profile::home(),
        setup: Box::new(setup),
        active: Box::new(|| Box::pin(active())),
        tick: Box::new(mark_running),
    });
    hyperbox_analytics::install(service);
    crate::service::when_started(|service| {
        if !service.is_demo() {
            service.spawn(watch_mail(service));
        }
    });
}

/// The start's work on the analytics thread: a crash or an update since the last run, this run's
/// mark, the install's facts and the HTTP client.
fn setup() -> Setup {
    let home = profile::home();
    let mut events: Vec<Event> = crashed_before(&home).into_iter().collect();
    // A new version since the last run: an update was installed.
    let version = hyperbox_core::version();
    let last = fs::read_to_string(home.join(LAST_VERSION)).ok();
    if last.as_deref().is_some_and(|v| v.trim() != version) {
        events.push(Event::Update {
            step: UpdateStep::Installed,
            to_version: Version::parse(version),
            stage: None,
        });
    }
    let _ = fs::write(home.join(LAST_VERSION), version);
    events.extend(update_not_installed(&home, version));
    // The same key as the run's crash files (`diagnostics::stacks`).
    let _ = STARTED_MS.set(crate::diagnostics::run_started());
    mark_running();
    let transport = HttpTransport::new().map(|t| Box::new(t) as Box<dyn Transport>);
    if transport.is_none() {
        log::warn!("analytics: no HTTP client");
    }
    Setup {
        common: common(),
        transport,
        events,
    }
}

/// An update at quit failed: the version it was to install is still in the mark, and this run is
/// not that version. Reads the mark once and removes it.
fn update_not_installed(home: &Path, version: &str) -> Option<Event> {
    let path = home.join(UPDATE_APPLYING);
    let target = fs::read_to_string(&path).ok()?;
    let _ = fs::remove_file(&path);
    let target = target.trim();
    (target != version).then(|| Event::Update {
        step: UpdateStep::Failed,
        to_version: Version::parse(target),
        stage: Some(UpdateStage::Install),
    })
}

/// The app is about to quit and install `version` (`updater::apply_on_quit`, after
/// [`quit`]): the next start tells whether it did.
pub fn update_applying(version: &str) {
    if hyperbox_analytics::global().is_some_and(Service::enabled) {
        let _ = fs::write(profile::home().join(UPDATE_APPLYING), version);
    }
}

/// Counts one use of `feature`, reached by `via`. Only a channel send: safe on any thread.
pub fn used(feature: Feature, via: Via) {
    hyperbox_analytics::record(Event::FeatureUsed {
        feature,
        via,
        detail: None,
    });
}

/// This fork sends no usage data, no crash and no hang report: the analytics never start, and
/// the switch in Settings › General stays off. Upstream has `true` here.
const BUILD_SENDS: bool = false;

/// The build says no ([`BUILD_SENDS`]), or the person's environment does:
/// `HYPERBOX_NO_ANALYTICS=1`, or the common `DO_NOT_TRACK=1`. The app then sends nothing at
/// all, not even `app.settings.usage_data.disabled`.
fn blocked() -> bool {
    if !BUILD_SENDS {
        return true;
    }
    ["HYPERBOX_NO_ANALYTICS", "DO_NOT_TRACK"]
        .iter()
        .any(|name| std::env::var_os(name).is_some_and(|v| v == "1"))
}

/// The clean end of a run: `app.quit`, then what waits goes out (for at most 2 s; the rest waits
/// for the next start), then the mark goes; the analytics thread writes no mark after its quit.
pub fn quit() {
    if let Some(analytics) = hyperbox_analytics::global() {
        analytics.record(Event::AppQuit {
            ran_s: START.get().map_or(0, |s| s.elapsed().as_secs()),
            screen: current_screen(),
        });
        analytics.quit();
    }
    let _ = fs::remove_file(profile::home().join(RUNNING));
}

/// The mark of a running app, written at start and each minute on the analytics thread: when it
/// started, when it last ran and what was on show. Still there at the next start, it is a crash.
fn mark_running() {
    let started = STARTED_MS.get().copied().unwrap_or_else(now_ms);
    let screen = current_screen().map_or("other", Screen::as_str);
    let _ = fs::write(
        profile::home().join(RUNNING),
        format!("{started} {} {screen}", now_ms()),
    );
}

/// What is on show, for a hang report.
pub fn current_screen() -> Option<Screen> {
    Screen::ALL
        .get(SCREEN.load(Ordering::Relaxed) as usize)
        .copied()
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// A crash of the last run: its mark is still there. The place and the stack come from what the
/// run left: a panic report, else the stack of a fatal signal, else a hang that never ended
/// (the person ended the app).
fn crashed_before(home: &Path) -> Option<Event> {
    let mark = fs::read_to_string(home.join(RUNNING)).ok()?;
    let (started, alive, screen) = read_mark(&mark)?;
    let logs = profile::logs();
    let report = newest_report(&logs, "crash-", ".txt", started);
    let native = crate::diagnostics::native_stack(&logs, started);
    let hang =
        newest_report(&logs, "hang-", ".stack", started).and_then(|(_, path)| Stack::load(&path));
    let (ended, panic_at, stack) = match report {
        Some((at, path)) => (
            Some(at),
            fs::read_to_string(&path)
                .ok()
                .as_deref()
                .and_then(panic_place),
            Stack::load(&path.with_extension("stack")).or(native),
        ),
        // No panic: the time of the signal, else the last minute the app marked (a kill, a
        // power cut).
        None => (
            native.as_ref().map(|s| s.at).or(alive),
            None,
            native.or(hang),
        ),
    };
    Some(Event::Crash {
        ran_s: ended.map(|at| at.saturating_sub(started) / 1000),
        screen,
        panic_at,
        stack: stack.map(StackReport::new),
    })
}

/// The running mark: `started [alive screen]` (an older mark holds the start only).
fn read_mark(text: &str) -> Option<(u64, Option<u64>, Option<Screen>)> {
    let mut parts = text.split_whitespace();
    let started = parts.next()?.parse().ok()?;
    let alive = parts.next().and_then(|v| v.parse().ok());
    let screen = parts.next().and_then(Screen::parse);
    Some((started, alive, screen))
}

/// The newest `<prefix>*<suffix>` written after `since` (ms), with its time.
fn newest_report(dir: &Path, prefix: &str, suffix: &str, since: u64) -> Option<(u64, PathBuf)> {
    let mut reports: Vec<(u64, PathBuf)> = fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.starts_with(prefix) && name.ends_with(suffix)
        })
        .filter_map(|e| {
            let modified = e.metadata().ok()?.modified().ok()?;
            let ms = modified.duration_since(UNIX_EPOCH).ok()?.as_millis() as u64;
            (ms >= since).then(|| (ms, e.path()))
        })
        .collect();
    reports.sort();
    reports.pop()
}

/// The `at:` line of a panic report (`crates/app/src/service.rs:120:9`), as a place in our
/// source; a panic in a dependency gives none.
fn panic_place(report: &str) -> Option<SourcePlace> {
    let at = report.lines().find_map(|l| l.strip_prefix("at: "))?;
    let mut parts = at.rsplitn(3, ':');
    let _column = parts.next()?;
    let line = parts.next()?.parse().ok()?;
    SourcePlace::of(parts.next()?, line)
}

fn common() -> Common {
    let platform = crate::platform::current();
    let install = match crate::install::kind() {
        crate::install::Kind::SelfUpdating => platform.analytics_install(),
        crate::install::Kind::Package(p) if p.label.contains("AUR") => Install::Aur,
        crate::install::Kind::Package(_) => Install::Package,
        crate::install::Kind::Source => Install::Source,
    };
    let version = hyperbox_core::version();
    Common {
        version: Version::parse(version),
        os: platform.analytics_os(),
        os_version: hyperbox_desktop::info::os_version(),
        arch: Arch::parse(std::env::consts::ARCH).unwrap_or(Arch::Other),
        install,
        internal: internal(
            version,
            std::env::var_os("HYPERBOX_ANALYTICS_INTERNAL").is_some_and(|v| v == "1"),
        ),
    }
}

/// The team's own install: `HYPERBOX_ANALYTICS_INTERNAL=1`, or a test build. A release version is
/// plain `x.y.z`; a build with a pre-release part (`0.0.4-windows.1`, `0.0.1-dev`) is one the team
/// made by hand to test, which no person installs.
fn internal(version: &str, marked: bool) -> bool {
    marked || version.contains('-')
}

/// Reads the desktop and the GPU (files): it runs on the analytics thread.
fn started_event(scale: f64, start_ms: u64) -> Event {
    let (desktop, session) = hyperbox_desktop::info::desktop_session();
    let desktop = desktop.to_lowercase();
    let desktop = [
        ("kde", Desktop::Kde),
        ("gnome", Desktop::Gnome),
        ("hyprland", Desktop::Hyprland),
        ("sway", Desktop::Sway),
        ("xfce", Desktop::Xfce),
        ("cinnamon", Desktop::Cinnamon),
        ("aqua", Desktop::Macos),
        ("windows", Desktop::Windows),
    ]
    .into_iter()
    .find_map(|(name, d)| desktop.contains(name).then_some(d))
    .unwrap_or(Desktop::Other);
    let session = match session.as_str() {
        "x11" => Session::X11,
        "cocoa" => Session::Macos,
        "windows" => Session::Windows,
        _ => Session::Wayland,
    };
    let gpu = hyperbox_desktop::info::gpu_vendor()
        .and_then(Gpu::parse)
        .unwrap_or(Gpu::Other);
    Event::AppStarted(Started {
        first_run: FIRST_RUN.load(Ordering::Relaxed),
        start_ms,
        desktop,
        session,
        scale,
        gpu,
    })
}

/// Accounts added and removed, sync errors by kind, the length of each full sync, and send
/// failures, from the mail engine's events. A change of the accounts, and the first full sync of
/// an account added in this run, send `app.active` again: its counts and mailbox size change.
async fn watch_mail(service: &'static crate::service::Service) {
    use std::collections::HashSet;

    use hyperbox_analytics::ActiveTrigger;
    use hyperbox_sync::{AccountState, Event as Sync};
    use tokio::sync::broadcast::error::RecvError;

    let mut events = service.engine.events();
    let mut accounts = service.watch_accounts();
    let provider_of = |id| service.account(id).map(|a| Provider::of(a.profile));
    let mut known: HashMap<_, Provider> = accounts
        .borrow()
        .values()
        .map(|a| (a.id, Provider::of(a.profile)))
        .collect();
    // When each account's round began, and whether it brought mail in a full sync.
    let mut rounds: HashMap<_, (Instant, bool)> = HashMap::new();
    let mut first_sync_told = false;
    // Accounts added in this run whose first full sync has not ended yet.
    let mut new_accounts = HashSet::new();
    // Outbox Messages whose passing failure went out: a Message offline for an hour fails at
    // every round.
    let mut retry_told = HashSet::new();
    loop {
        tokio::select! {
            changed = accounts.changed() => {
                if changed.is_err() {
                    return;
                }
                let now: HashMap<_, Provider> =
                    accounts.borrow().values().map(|a| (a.id, Provider::of(a.profile))).collect();
                let mut changed = false;
                for (id, provider) in &now {
                    if !known.contains_key(id) {
                        changed = true;
                        new_accounts.insert(*id);
                        hyperbox_analytics::record(Event::AccountAdded(*provider));
                        if FIRST_RUN.load(Ordering::Relaxed) && known.is_empty() {
                            hyperbox_analytics::record(Event::OnboardingStep {
                                step: Step::SignedIn,
                                provider: Some(*provider),
                                brand: Some(*provider),
                            });
                        }
                    }
                }
                for (id, provider) in &known {
                    if !now.contains_key(id) {
                        changed = true;
                        new_accounts.remove(id);
                        hyperbox_analytics::record(Event::AccountRemoved(*provider));
                    }
                }
                if changed {
                    hyperbox_analytics::refresh_active(ActiveTrigger::Accounts);
                }
                known = now;
            }
            event = events.recv() => {
                let event = match event {
                    Ok(event) => event,
                    Err(RecvError::Lagged(_)) => continue,
                    Err(RecvError::Closed) => return,
                };
                match event {
                    Sync::Account { account, state } => {
                        let Some(provider) = provider_of(account) else { continue };
                        let kind = match &state {
                            AccountState::Syncing => {
                                rounds.entry(account).or_insert((Instant::now(), false));
                                None
                            }
                            AccountState::Idle => {
                                if let Some((began, true)) = rounds.remove(&account) {
                                    hyperbox_analytics::record(Event::SyncDone {
                                        provider,
                                        kind: SyncKind::Full,
                                        ms: began.elapsed().as_millis() as u64,
                                    });
                                    if new_accounts.remove(&account) {
                                        hyperbox_analytics::refresh_active(ActiveTrigger::FirstSync);
                                    }
                                    if FIRST_RUN.load(Ordering::Relaxed) && !first_sync_told {
                                        first_sync_told = true;
                                        hyperbox_analytics::record(Event::OnboardingStep {
                                            step: Step::FirstSyncDone,
                                            provider: Some(provider),
                                            brand: Some(provider),
                                        });
                                    }
                                }
                                None
                            }
                            AccountState::Offline(e) | AccountState::Failed(e) => Some(ErrorKind::of(e)),
                            AccountState::SignInNeeded => Some(ErrorKind::Auth),
                            AccountState::Blocked { .. } => Some(ErrorKind::Blocked),
                        };
                        if let Some(kind) = kind {
                            rounds.remove(&account);
                            hyperbox_analytics::count(Count::SyncError { provider, kind });
                        }
                    }
                    Sync::SyncProgress { account, .. } => {
                        rounds.entry(account).or_insert((Instant::now(), false)).1 = true;
                    }
                    Sync::SendFailed { account, outbox, error, retrying } => {
                        if retrying && !retry_told.insert(outbox) {
                            continue;
                        }
                        if let Some(provider) = provider_of(account) {
                            hyperbox_analytics::record(Event::SendFailed {
                                provider,
                                kind: Some(ErrorKind::of(&error)),
                                retry: retrying,
                            });
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

/// The day's facts: the accounts by provider, the mailbox's size, the memory.
async fn active() -> Active {
    let (tx, rx) = tokio::sync::oneshot::channel();
    crate::service::when_started(move |service| {
        service.spawn(async move {
            let accounts = service
                .accounts()
                .into_iter()
                .map(|a| Provider::of(a.profile))
                .collect();
            let messages = service.store_read(|store| store.message_count()).await;
            let _ = tx.send((accounts, messages.and_then(|r| r.ok())));
        });
    });
    // The store may still be opening: the facts it gives wait for the next day.
    let (accounts, messages): (Vec<Provider>, _) = rx.await.unwrap_or_default();
    Active {
        // With no account, the store's 0 messages is no mailbox.
        mailbox: messages.filter(|_| !accounts.is_empty()).map(Mailbox::of),
        accounts,
        memory_mb: crate::platform::current().memory_mb(),
        // The analytics service sets why it goes.
        ..Active::default()
    }
}

pub struct AnalyticsRust {
    enabled: bool,
    blocked: bool,
}

impl Default for AnalyticsRust {
    fn default() -> Self {
        let blocked = blocked();
        Self {
            enabled: !blocked && hyperbox_analytics::global().is_none_or(Service::enabled),
            blocked,
        }
    }
}

/// A first-run step's `provider` and `brand` from what the screen gives. "Other provider" is
/// `imap` at the click, whose brand is not known yet; the address lookup's answer is the brand,
/// and keeps `imap` as the provider, so the chosen and found steps line up.
fn step_providers(step: Step, given: Option<Provider>) -> (Option<Provider>, Option<Provider>) {
    match step {
        Step::ProviderFound => (Some(Provider::Imap), given),
        Step::ProviderChosen => (given, given.filter(|p| *p != Provider::Imap)),
        _ => (given, given),
    }
}

fn setup_place(first_run: bool) -> Where {
    if first_run {
        Where::Onboarding
    } else {
        Where::Settings
    }
}

impl qobject::Analytics {
    fn switch(mut self: Pin<&mut Self>, on: bool, place: &QString) {
        if self.blocked {
            return;
        }
        let place = Where::parse(&place.to_string()).unwrap_or(Where::Settings);
        if let Some(analytics) = hyperbox_analytics::global() {
            analytics.set_enabled(on, place);
        }
        if self.enabled != on {
            self.as_mut().rust_mut().enabled = on;
            self.as_mut().enabled_changed();
        }
    }

    fn count(&self, feature: &QString, via: &QString) {
        let (Some(feature), Some(via)) = (
            Feature::parse(&feature.to_string()),
            Via::parse(&via.to_string()),
        ) else {
            return;
        };
        hyperbox_analytics::record(Event::FeatureUsed {
            feature,
            via,
            detail: None,
        });
        static FIRST_MAIL: AtomicBool = AtomicBool::new(false);
        if feature == Feature::ThreadOpen
            && FIRST_RUN.load(Ordering::Relaxed)
            && !FIRST_MAIL.swap(true, Ordering::Relaxed)
        {
            hyperbox_analytics::record(Event::OnboardingStep {
                step: Step::FirstMailOpened,
                provider: None,
                brand: None,
            });
        }
    }

    fn settings_page(&self, page: &QString) {
        if let Some(page) = Page::parse(&page.to_string().to_lowercase()) {
            hyperbox_analytics::record(Event::FeatureUsed {
                feature: Feature::SettingsPage,
                via: Via::Settings,
                detail: Some(Detail::Page(page)),
            });
        }
    }

    fn calendar_view(&self, view: &QString, via: &QString) {
        if let (Some(view), Some(via)) =
            (View::parse(&view.to_string()), Via::parse(&via.to_string()))
        {
            hyperbox_analytics::record(Event::FeatureUsed {
                feature: Feature::CalendarView,
                via,
                detail: Some(Detail::View(view)),
            });
        }
    }

    fn settings(&self, json: &QString) {
        if let Some(analytics) = hyperbox_analytics::global() {
            analytics.settings(Settings::parse(&json.to_string()));
        }
    }

    fn step(&self, step: &QString, provider: &QString) {
        if let Some(step) = Step::parse(&step.to_string()) {
            let (provider, brand) = step_providers(step, Provider::parse(&provider.to_string()));
            hyperbox_analytics::record(Event::OnboardingStep {
                step,
                provider,
                brand,
            });
        }
    }

    fn setup_page(&self, step: &QString, provider: &QString, first_run: bool) {
        if let Some(page) = SetupPage::of_step(&step.to_string()) {
            hyperbox_analytics::record(Event::SetupPageShown {
                page,
                provider: Provider::parse(&provider.to_string()),
                place: setup_place(first_run),
            });
        }
    }

    fn setup_failed(
        &self,
        step: &QString,
        kind: &QString,
        side: &QString,
        provider: &QString,
        first_run: bool,
    ) {
        if let Some(page) = SetupPage::of_step(&step.to_string()) {
            hyperbox_analytics::record(Event::SetupFailed {
                page,
                reason: SetupReason::of_kind(&kind.to_string()),
                side: SetupSide::parse(&side.to_string()),
                provider: Provider::parse(&provider.to_string()),
                place: setup_place(first_run),
            });
        }
    }

    fn started(&self, scale: f64) {
        static ONCE: AtomicBool = AtomicBool::new(false);
        if ONCE.swap(true, Ordering::Relaxed) {
            return;
        }
        let Some(start) = START.get() else {
            return;
        };
        // In the log with or without analytics, so the two starts can be compared.
        let start_ms = start.elapsed().as_millis() as u64;
        log::info!("first frame {start_ms} ms after the analytics start");
        if let Some(analytics) = hyperbox_analytics::global() {
            analytics.record_with(move || started_event(scale, start_ms));
        }
    }

    fn render_fallback(&self) {
        hyperbox_analytics::count(Count::RenderFallback);
    }

    fn screen(&self, screen: &QString) {
        let screen = Screen::parse(&screen.to_string());
        if let Some(screen) = screen {
            hyperbox_crash::crumb(screen.crumb());
        }
        let index = screen
            .and_then(|s| Screen::ALL.iter().position(|x| *x == s))
            .map_or(u8::MAX, |i| i as u8);
        if SCREEN.swap(index, Ordering::Relaxed) != index
            && let Some(screen) = screen
        {
            hyperbox_analytics::record(Event::ScreenViewed(screen));
        }
    }

    fn window_shown(&self, shown: bool) {
        hyperbox_analytics::record(Event::WindowShown(shown));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_running_mark_gives_the_start_the_last_minute_and_the_screen() {
        assert_eq!(
            read_mark("1000 61000 calendar"),
            Some((1000, Some(61000), Some(Screen::Calendar)))
        );
        assert_eq!(read_mark("1000"), Some((1000, None, None)));
        assert_eq!(read_mark("1000 x nope"), Some((1000, None, None)));
        assert_eq!(read_mark(""), None);
    }

    #[test]
    fn an_update_that_did_not_install_is_told_once() {
        let home = std::env::temp_dir().join(format!("hb-update-mark-{}", std::process::id()));
        fs::create_dir_all(&home).unwrap();
        assert_eq!(update_not_installed(&home, "0.1.40"), None, "no mark");
        fs::write(home.join(UPDATE_APPLYING), "0.1.41").unwrap();
        assert_eq!(
            update_not_installed(&home, "0.1.40"),
            Some(Event::Update {
                step: UpdateStep::Failed,
                to_version: Version::parse("0.1.41"),
                stage: Some(UpdateStage::Install),
            })
        );
        assert_eq!(update_not_installed(&home, "0.1.40"), None, "told once");
        // It installed: the new version runs, and the mark goes with no event.
        fs::write(home.join(UPDATE_APPLYING), "0.1.41").unwrap();
        assert_eq!(update_not_installed(&home, "0.1.41"), None);
        assert!(!home.join(UPDATE_APPLYING).exists());
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn other_provider_gets_its_brand_from_the_lookup() {
        use Provider::*;
        assert_eq!(
            step_providers(Step::ProviderChosen, Some(Gmail)),
            (Some(Gmail), Some(Gmail))
        );
        assert_eq!(
            step_providers(Step::ProviderChosen, Some(Imap)),
            (Some(Imap), None)
        );
        assert_eq!(
            step_providers(Step::ProviderFound, Some(Icloud)),
            (Some(Imap), Some(Icloud))
        );
        assert_eq!(step_providers(Step::Started, None), (None, None));
    }

    #[test]
    fn the_memory_of_this_process_is_known() {
        assert!(
            crate::platform::current()
                .memory_mb()
                .is_some_and(|mb| mb > 0),
            "Linux reads PSS, macOS the footprint, Windows the private working set"
        );
    }

    #[test]
    fn a_test_build_is_the_teams_own() {
        assert!(!internal("0.1.61", false));
        assert!(internal("0.1.61", true));
        assert!(internal("0.0.4-windows.1", false));
        assert!(internal("0.0.1-dev", false));
    }

    #[test]
    fn a_panic_place_is_read_only_from_our_source() {
        let report =
            "Hyperbox crash report\ntime: x\npanic: boom\nat: crates/app/src/service.rs:120:9\n";
        assert_eq!(
            panic_place(report),
            SourcePlace::of("crates/app/src/service.rs", 120)
        );
        let theirs = "at: /home/me/.cargo/registry/src/x/lib.rs:4:2\n";
        assert_eq!(panic_place(theirs), None);
        assert_eq!(panic_place("no place\n"), None);
    }
}
