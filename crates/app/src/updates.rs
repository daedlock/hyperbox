//! `Updates`: a QML singleton with the update state for Settings › About, the rail's More dot,
//! the More menu and the palette (artboard Updates). A worker
//! thread does the checks and downloads: Velopack for an AppImage (`updater.rs`), one request to
//! GitHub's latest release for a package install, nothing for a source build (`install.rs`).
//!
//! `state` is one of: "unsupported" (source build), "idle", "checking" (the person asked),
//! "downloading", "available" (found, not installing by itself), "ready" (downloaded, installs at
//! quit), "failed" (a check the person asked for failed), "installed" (a package manager put a
//! newer version on disk: P4). Background failures never change the state; they set
//! `lastCheckFailed`.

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
        // "appimage" (or "bundle", the macOS app), "package" or "source".
        #[qproperty(QString, kind, READ, CONSTANT)]
        #[qproperty(QString, state, READ, NOTIFY)]
        // The new version ("0.2.0"); empty when none is known.
        #[qproperty(QString, new_version, READ, NOTIFY, cxx_name = "newVersion")]
        // Its download size in bytes; 0 when unknown.
        #[qproperty(f64, new_size, READ, NOTIFY, cxx_name = "newSize")]
        // Its release date (ISO 8601, a package install only); empty when unknown.
        #[qproperty(QString, released, READ, NOTIFY)]
        // Its release notes: a JSON array of the first bullet lines.
        #[qproperty(QString, new_notes_json, READ, NOTIFY, cxx_name = "newNotesJson")]
        // 0–1 while downloading.
        #[qproperty(f64, progress, READ, NOTIFY)]
        // The last good check, ms since the epoch; 0 for never.
        #[qproperty(f64, last_checked, READ, NOTIFY, cxx_name = "lastChecked")]
        // When the next automatic check runs, ms since the epoch; 0 when none is planned.
        #[qproperty(f64, next_check, READ, NOTIFY, cxx_name = "nextCheck")]
        // The last automatic check did not finish (U9).
        #[qproperty(bool, last_check_failed, READ, NOTIFY, cxx_name = "lastCheckFailed")]
        // A ready update installs when Hyperbox quits (false: only "Restart to update" installs it).
        #[qproperty(bool, installs_on_quit, READ, NOTIFY, cxx_name = "installsOnQuit")]
        // A package install: the packager's text, the update command, the Version tag, the source.
        #[qproperty(QString, explanation, READ, CONSTANT)]
        #[qproperty(QString, command, READ, CONSTANT)]
        #[qproperty(QString, package_label, READ, CONSTANT, cxx_name = "packageLabel")]
        #[qproperty(QString, package_source, READ, CONSTANT, cxx_name = "packageSource")]
        type Updates = super::UpdatesRust;

        /// "Check for updates": a check now, with the result shown (U3).
        #[qinvokable]
        #[cxx_name = "checkNow"]
        fn check_now(self: &Updates);
        /// "Update now": download the update that was found (U15 → U4).
        #[qinvokable]
        #[cxx_name = "downloadNow"]
        fn download_now(self: &Updates);
        /// The two switches of Settings › About, and the last check that QML kept between runs.
        #[qinvokable]
        #[cxx_name = "setSettings"]
        fn set_settings(self: &Updates, check_automatically: bool, install_automatically: bool);
        #[qinvokable]
        #[cxx_name = "restoreLastChecked"]
        fn restore_last_checked(self: Pin<&mut Updates>, ms: f64);
        /// "Restart to update": the quit that follows applies the update and starts Hyperbox again.
        #[qinvokable]
        #[cxx_name = "prepareRestart"]
        fn prepare_restart(self: &Updates);
        /// A package install: read the marker again for a version the package manager installed.
        #[qinvokable]
        #[cxx_name = "refreshInstalled"]
        fn refresh_installed(self: &Updates);
    }

    impl cxx_qt::Initialize for Updates {}
    impl cxx_qt::Threading for Updates {}
}

use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::QString;

use crate::install::{self, Kind};

/// The release feed is one request; GitHub allows 60 an hour for each address.
const INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
/// The first automatic check waits for the app to settle.
const FIRST_CHECK: Duration = Duration::from_secs(10);
/// A check the person asked for shows its spinner at least this long, so the answer does not flash.
const MIN_BUSY: Duration = Duration::from_millis(600);
/// The latest release of the public repo, for package installs.
const LATEST: &str = "https://api.github.com/repos/daedlock/hyperbox/releases/latest";
/// "What's new" shows at most this many lines.
const NOTE_LINES: usize = 5;

/// "Restart to update" in a package install: start this program again after the quit (P4).
static RESTART_SELF: AtomicBool = AtomicBool::new(false);

pub struct UpdatesRust {
    kind: QString,
    state: QString,
    new_version: QString,
    new_size: f64,
    released: QString,
    new_notes_json: QString,
    progress: f64,
    last_checked: f64,
    next_check: f64,
    last_check_failed: bool,
    installs_on_quit: bool,
    explanation: QString,
    command: QString,
    package_label: QString,
    package_source: QString,
    commands: Mutex<Option<Sender<Command>>>,
}

fn kind() -> &'static Kind {
    static KIND: OnceLock<Kind> = OnceLock::new();
    KIND.get_or_init(|| {
        let marker = install::read_marker();
        install::decide(&install::Facts {
            explanation: install::UPDATE_EXPLANATION,
            marker: marker.as_deref(),
            self_update: self_updating(),
        })
    })
}

#[cfg(feature = "updater")]
fn self_updating() -> bool {
    crate::updater::active()
}
#[cfg(not(feature = "updater"))]
fn self_updating() -> bool {
    false
}

impl Default for UpdatesRust {
    fn default() -> Self {
        let q = |s: &str| QString::from(s);
        let (kind_name, package) = match kind() {
            // The DMG's bundle updates itself as the AppImage does; About names it a macOS app.
            Kind::AppImage if cfg!(target_os = "macos") => ("bundle", None),
            Kind::AppImage => ("appimage", None),
            Kind::Package(p) => ("package", Some(p)),
            Kind::Source => ("source", None),
        };
        Self {
            kind: q(kind_name),
            state: q(if kind_name == "source" {
                "unsupported"
            } else {
                "idle"
            }),
            new_version: QString::default(),
            new_size: 0.0,
            released: QString::default(),
            new_notes_json: q("[]"),
            progress: 0.0,
            last_checked: 0.0,
            next_check: 0.0,
            last_check_failed: false,
            installs_on_quit: true,
            explanation: q(package.and_then(|p| p.explanation.as_deref()).unwrap_or("")),
            command: q(package.and_then(|p| p.command.as_deref()).unwrap_or("")),
            package_label: q(package.map(|p| p.label.as_str()).unwrap_or("")),
            package_source: q(package.and_then(|p| p.source.as_deref()).unwrap_or("")),
            commands: Mutex::new(None),
        }
    }
}

enum Command {
    Check {
        asked: bool,
    },
    Download,
    Settings {
        check: bool,
        install: bool,
    },
    RefreshInstalled,
    /// The download thread ended.
    Downloaded {
        ok: bool,
    },
}

/// What the worker tells the object. Each field that is `Some` changes.
#[derive(Default)]
struct Report {
    state: Option<&'static str>,
    new_version: Option<String>,
    new_size: Option<f64>,
    released: Option<String>,
    notes: Option<Vec<String>>,
    progress: Option<f64>,
    last_checked: Option<f64>,
    next_check: Option<f64>,
    last_check_failed: Option<bool>,
    installs_on_quit: Option<bool>,
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or(0.0)
}

impl cxx_qt::Initialize for qobject::Updates {
    fn initialize(self: Pin<&mut Self>) {
        if matches!(kind(), Kind::Source) {
            return;
        }
        let (tx, rx) = mpsc::channel();
        *self
            .rust()
            .commands
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(tx.clone());
        let qt = self.qt_thread();
        let spawned = std::thread::Builder::new()
            .name("updates".into())
            .spawn(move || {
                lower_priority();
                Worker::new(qt, tx).run(rx);
            });
        if let Err(e) = spawned {
            log::warn!("no update checks: {e}");
        }
    }
}

impl qobject::Updates {
    fn send(&self, command: Command) {
        if let Some(tx) = self
            .rust()
            .commands
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            let _ = tx.send(command);
        }
    }

    fn check_now(&self) {
        self.send(Command::Check { asked: true });
    }

    fn download_now(&self) {
        self.send(Command::Download);
    }

    fn set_settings(&self, check_automatically: bool, install_automatically: bool) {
        self.send(Command::Settings {
            check: check_automatically,
            install: install_automatically,
        });
    }

    fn restore_last_checked(mut self: Pin<&mut Self>, ms: f64) {
        if ms > self.last_checked {
            self.as_mut().rust_mut().last_checked = ms;
            self.last_checked_changed();
        }
    }

    fn prepare_restart(&self) {
        match kind() {
            #[cfg(feature = "updater")]
            Kind::AppImage => crate::updater::set_on_quit(crate::updater::OnQuit::Restart),
            Kind::Package(_) => RESTART_SELF.store(true, Ordering::Relaxed),
            _ => {}
        }
    }

    fn refresh_installed(&self) {
        self.send(Command::RefreshInstalled);
    }

    fn apply(mut self: Pin<&mut Self>, report: Report) {
        macro_rules! set {
            ($field:ident, $value:expr, $signal:ident) => {
                if let Some(value) = $value {
                    self.as_mut().rust_mut().$field = value;
                    self.as_mut().$signal();
                }
            };
        }
        set!(
            new_version,
            report.new_version.map(|v| QString::from(v.as_str())),
            new_version_changed
        );
        set!(new_size, report.new_size, new_size_changed);
        set!(
            released,
            report.released.map(|v| QString::from(v.as_str())),
            released_changed
        );
        set!(
            new_notes_json,
            report
                .notes
                .map(|n| QString::from(serde_json::to_string(&n).unwrap_or_default().as_str())),
            new_notes_json_changed
        );
        set!(progress, report.progress, progress_changed);
        set!(last_checked, report.last_checked, last_checked_changed);
        set!(next_check, report.next_check, next_check_changed);
        set!(
            last_check_failed,
            report.last_check_failed,
            last_check_failed_changed
        );
        set!(
            installs_on_quit,
            report.installs_on_quit,
            installs_on_quit_changed
        );
        // Last: a new state means the facts above are current.
        set!(state, report.state.map(QString::from), state_changed);
    }
}

/// After the event loop: a package install whose "Restart to update" was pressed starts this
/// program again once this process has ended (the D-Bus name is free by then).
pub fn after_quit() {
    if !RESTART_SELF.load(Ordering::Relaxed) {
        return;
    }
    let Ok(exe) = std::env::current_exe().and_then(|e| e.canonicalize()) else {
        return;
    };
    let script = "while kill -0 \"$1\" 2>/dev/null; do sleep 0.2; done; exec \"$2\"";
    let spawned = std::process::Command::new("/bin/sh")
        .args(["-c", script, "sh", &std::process::id().to_string()])
        .arg(exe)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    if let Err(e) = spawned {
        log::error!("cannot start Hyperbox again: {e}");
    }
}

/// The mail and the window come first: this thread gets the lowest CPU priority (nice 19) and the
/// idle I/O class. Both apply to the calling thread only.
#[cfg(target_os = "linux")]
fn lower_priority() {
    // SAFETY: plain syscalls on this thread's own id.
    unsafe {
        let tid = libc::gettid() as libc::id_t;
        libc::setpriority(libc::PRIO_PROCESS, tid, 19);
        const IOPRIO_WHO_PROCESS: libc::c_long = 1;
        const IOPRIO_CLASS_IDLE: libc::c_long = 3;
        libc::syscall(
            libc::SYS_ioprio_set,
            IOPRIO_WHO_PROCESS,
            tid as libc::c_long,
            IOPRIO_CLASS_IDLE << 13,
        );
    }
}

/// The mail and the window come first: this thread joins the background class (CPU and I/O).
#[cfg(target_os = "macos")]
fn lower_priority() {
    // SAFETY: a plain call for the calling thread.
    unsafe {
        libc::setpriority(libc::PRIO_DARWIN_THREAD, 0, libc::PRIO_DARWIN_BG);
    }
}

/// A version newer than this one, from either source.
struct Found {
    version: String,
    size: u64,
    released: String,
    notes: Vec<String>,
}

struct Worker {
    qt: CxxQtThread<qobject::Updates>,
    commands: Sender<Command>,
    check_automatically: bool,
    install_automatically: bool,
    /// The person pressed "Update now": the update installs at quit whatever the switch says.
    asked_install: bool,
    /// The update is on disk (AppImage).
    downloaded: bool,
    downloading: Arc<AtomicBool>,
    found: Option<String>,
}

impl Worker {
    fn new(qt: CxxQtThread<qobject::Updates>, commands: Sender<Command>) -> Self {
        Self {
            qt,
            commands,
            check_automatically: true,
            install_automatically: true,
            asked_install: false,
            downloaded: false,
            downloading: Arc::new(AtomicBool::new(false)),
            found: None,
        }
    }

    fn report(&self, report: Report) -> bool {
        self.qt.queue(move |u| u.apply(report)).is_ok()
    }

    fn run(mut self, rx: Receiver<Command>) {
        self.start();
        let mut next = Instant::now() + FIRST_CHECK;
        loop {
            let wait = next.saturating_duration_since(Instant::now());
            let planned = if self.check_automatically {
                now_ms() + wait.as_millis() as f64
            } else {
                0.0
            };
            self.report(Report {
                next_check: Some(planned),
                ..Report::default()
            });
            match rx.recv_timeout(wait) {
                Ok(Command::Check { asked }) => self.check(asked),
                Ok(Command::Download) => {
                    self.asked_install = true;
                    self.download();
                }
                Ok(Command::Settings { check, install }) => {
                    self.settings(check, install, &mut next)
                }
                Ok(Command::RefreshInstalled) => self.refresh_installed(),
                Ok(Command::Downloaded { ok }) => self.downloaded(ok),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if self.check_automatically {
                        self.check(false);
                    }
                    self.refresh_installed();
                    next = Instant::now() + INTERVAL;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    /// An AppImage that downloaded an update in an earlier run shows it as ready at once.
    fn start(&mut self) {
        #[cfg(feature = "updater")]
        if let Some(version) = crate::updater::pending() {
            self.downloaded = true;
            self.found = Some(version.clone());
            self.report(Report {
                state: Some("ready"),
                new_version: Some(version),
                ..Report::default()
            });
        }
        self.refresh_installed();
    }

    fn settings(&mut self, check: bool, install: bool, next: &mut Instant) {
        let check_turned_on = check && !self.check_automatically;
        let install_changed = install != self.install_automatically;
        self.check_automatically = check;
        self.install_automatically = install;
        if check_turned_on {
            *next = Instant::now();
        }
        if !install_changed || !matches!(kind(), Kind::AppImage) {
            return;
        }
        self.set_on_quit();
        if self.downloaded {
            self.report(Report {
                installs_on_quit: Some(install || self.asked_install),
                ..Report::default()
            });
        } else if self.downloading.load(Ordering::Relaxed) {
            // Off during a download: it ends in the background and waits; the page shows U15.
            if !install && !self.asked_install {
                self.report(Report {
                    state: Some("available"),
                    ..Report::default()
                });
            }
        } else if install && self.found.is_some() {
            self.download();
        }
    }

    #[cfg(feature = "updater")]
    fn set_on_quit(&self) {
        use crate::updater::{OnQuit, set_on_quit};
        set_on_quit(if self.install_automatically || self.asked_install {
            OnQuit::Apply
        } else {
            OnQuit::Keep
        });
    }
    #[cfg(not(feature = "updater"))]
    fn set_on_quit(&self) {}

    fn check(&mut self, asked: bool) {
        if self.downloading.load(Ordering::Relaxed) || self.downloaded {
            return;
        }
        let started = Instant::now();
        if asked {
            self.report(Report {
                state: Some("checking"),
                ..Report::default()
            });
        }
        let result = match kind() {
            Kind::AppImage => check_appimage(),
            Kind::Package(_) => check_github(),
            Kind::Source => return,
        };
        if asked {
            std::thread::sleep(MIN_BUSY.saturating_sub(started.elapsed()));
        }
        match result {
            Ok(None) => {
                self.found = None;
                self.report(Report {
                    state: Some("idle"),
                    last_checked: Some(now_ms()),
                    last_check_failed: Some(false),
                    ..Report::default()
                });
            }
            Ok(Some(found)) => {
                self.found = Some(found.version.clone());
                let report = Report {
                    new_version: Some(found.version),
                    new_size: Some(found.size as f64),
                    released: Some(found.released),
                    notes: Some(found.notes),
                    last_checked: Some(now_ms()),
                    last_check_failed: Some(false),
                    ..Report::default()
                };
                let appimage = matches!(kind(), Kind::AppImage);
                let metered = appimage && metered();
                if appimage && self.install_automatically && !metered {
                    self.report(report);
                    self.download();
                } else {
                    self.report(Report {
                        state: Some("available"),
                        ..report
                    });
                }
            }
            Err(e) => {
                log::warn!("update check failed: {e}");
                self.report(Report {
                    state: asked.then_some("failed"),
                    last_check_failed: Some(!asked),
                    ..Report::default()
                });
            }
        }
    }

    /// The download runs on its own thread, so the switches still answer while it runs.
    fn download(&mut self) {
        if !matches!(kind(), Kind::AppImage) || self.downloading.load(Ordering::Relaxed) {
            return;
        }
        if self.downloaded {
            self.set_on_quit();
            self.report(Report {
                state: Some("ready"),
                installs_on_quit: Some(true),
                ..Report::default()
            });
            return;
        }
        self.downloading.store(true, Ordering::Relaxed);
        self.report(Report {
            state: Some("downloading"),
            progress: Some(0.0),
            ..Report::default()
        });
        let qt = self.qt.clone();
        let downloading = self.downloading.clone();
        let done = self.commands.clone();
        std::thread::spawn(move || {
            lower_priority();
            let result = download_appimage(qt);
            downloading.store(false, Ordering::Relaxed);
            if let Err(e) = &result {
                log::warn!("the download failed: {e}");
            }
            let _ = done.send(Command::Downloaded { ok: result.is_ok() });
        });
    }

    /// A download ended. Installing automatically, or asked with "Update now": ready (U5). With the
    /// switch turned off meanwhile: it waits on disk and the page keeps "available" (U15). A failed
    /// download is quiet: it shows as U9 and starts again at the next check.
    fn downloaded(&mut self, ok: bool) {
        if !ok {
            self.report(Report {
                state: Some(if self.found.is_some() && !self.install_automatically {
                    "available"
                } else {
                    "idle"
                }),
                progress: Some(0.0),
                last_check_failed: Some(true),
                ..Report::default()
            });
            return;
        }
        self.downloaded = true;
        self.set_on_quit();
        let install = self.install_automatically || self.asked_install;
        self.report(Report {
            state: Some(if install { "ready" } else { "available" }),
            progress: Some(1.0),
            installs_on_quit: Some(install),
            ..Report::default()
        });
    }

    /// P4: the package manager installed a newer version than the one running.
    fn refresh_installed(&mut self) {
        let Kind::Package(_) = kind() else { return };
        if let Some(version) = install::installed_package_version()
            && install::is_newer(&version, hyperbox_core::version())
        {
            self.report(Report {
                state: Some("installed"),
                new_version: Some(version),
                ..Report::default()
            });
        }
    }
}

#[cfg(feature = "updater")]
fn metered() -> bool {
    crate::updater::metered()
}
#[cfg(not(feature = "updater"))]
fn metered() -> bool {
    false
}

#[cfg(feature = "updater")]
fn check_appimage() -> Result<Option<Found>, String> {
    Ok(crate::updater::check()?.map(|f| Found {
        version: f.version,
        size: f.size,
        released: String::new(),
        notes: install::note_lines(&f.notes, NOTE_LINES),
    }))
}
#[cfg(not(feature = "updater"))]
fn check_appimage() -> Result<Option<Found>, String> {
    Ok(None)
}

#[cfg(feature = "updater")]
fn download_appimage(qt: CxxQtThread<qobject::Updates>) -> Result<(), String> {
    crate::updater::download(move |percent| {
        let progress = f64::from(percent.clamp(0, 100)) / 100.0;
        let _ = qt.queue(move |u| {
            u.apply(Report {
                progress: Some(progress),
                ..Report::default()
            })
        });
    })
}
#[cfg(not(feature = "updater"))]
fn download_appimage(_qt: CxxQtThread<qobject::Updates>) -> Result<(), String> {
    Err("no updater".into())
}

/// A package install: GitHub's latest release, one request. Errors carry no URL.
fn check_github() -> Result<Option<Found>, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("no runtime: {e}"))?;
    let body = runtime.block_on(async {
        let client = reqwest::Client::builder()
            .user_agent(format!("Hyperbox/{}", hyperbox_core::version()))
            .redirect(reqwest::redirect::Policy::none())
            .https_only(true)
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|_| "the HTTP client did not start".to_owned())?;
        let response = client
            .get(LATEST)
            .header("Accept", "application/vnd.github+json")
            .send()
            .await
            .map_err(|_| "GitHub did not answer".to_owned())?;
        if !response.status().is_success() {
            return Err(format!("GitHub answered {}", response.status().as_u16()));
        }
        response
            .text()
            .await
            .map_err(|_| "GitHub's answer did not arrive".to_owned())
    })?;
    latest_from_json(&body, hyperbox_core::version())
}

/// The newer release in GitHub's `releases/latest` answer, if it is newer than `current`.
fn latest_from_json(body: &str, current: &str) -> Result<Option<Found>, String> {
    #[derive(serde::Deserialize)]
    struct Release {
        tag_name: String,
        #[serde(default)]
        published_at: Option<String>,
        #[serde(default)]
        body: Option<String>,
    }
    let release: Release =
        serde_json::from_str(body).map_err(|_| "GitHub's answer is not a release".to_owned())?;
    if !install::is_newer(&release.tag_name, current) {
        return Ok(None);
    }
    Ok(Some(Found {
        version: release.tag_name.trim_start_matches('v').to_owned(),
        size: 0,
        released: release.published_at.unwrap_or_default(),
        notes: install::note_lines(release.body.as_deref().unwrap_or(""), NOTE_LINES),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_newer_release_is_found() {
        let body =
            r#"{"tag_name":"v0.2.0","published_at":"2026-11-28T10:00:00Z","body":"- One\n- Two"}"#;
        let found = latest_from_json(body, "0.1.0").unwrap().unwrap();
        assert_eq!(found.version, "0.2.0");
        assert_eq!(found.released, "2026-11-28T10:00:00Z");
        assert_eq!(found.notes, vec!["One", "Two"]);
    }

    #[test]
    fn the_same_or_older_release_is_not() {
        assert!(
            latest_from_json(r#"{"tag_name":"v0.1.0"}"#, "0.1.0")
                .unwrap()
                .is_none()
        );
        assert!(
            latest_from_json(r#"{"tag_name":"v0.0.9"}"#, "0.1.0")
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn a_release_without_notes_or_date_is_found() {
        let found = latest_from_json(r#"{"tag_name":"0.2.0","body":null}"#, "0.1.0")
            .unwrap()
            .unwrap();
        assert_eq!(found.version, "0.2.0");
        assert_eq!(found.released, "");
        assert!(found.notes.is_empty());
    }

    #[test]
    fn a_tag_that_is_not_a_version_is_not_newer() {
        assert!(
            latest_from_json(r#"{"tag_name":"nightly"}"#, "0.1.0")
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn bad_answers_are_errors_without_urls() {
        for body in ["", "{}", "<html>rate limited</html>", r#"{"tag_name":5}"#] {
            let error = latest_from_json(body, "0.1.0").err().unwrap();
            assert!(!error.contains("http"), "{error}");
        }
    }
}
