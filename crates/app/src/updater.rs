//! Updates of the AppImage through Velopack (docs/adr/0017). Only an AppImage that `vpk pack`
//! made has an install context (`usr/bin/UpdateNix`, `usr/bin/sq.version`, `$APPIMAGE`); a
//! source build or the AUR package has none, and then nothing here does anything.
//!
//! A worker thread asks the release feed for a new version at start and then every few hours,
//! and downloads it into Velopack's packages folder. The new AppImage replaces the old one when
//! the app quits; if the app did not quit cleanly, the next start applies it first. A failure
//! is one line on stderr: it never stops the app or asks the person anything. The thread runs at
//! the lowest CPU and I/O priority, and no download starts on a metered connection.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use velopack::sources::{AutoSource, GithubSource, UpdateSource};
use velopack::{UpdateCheck, UpdateManager, VelopackApp};

/// The public repo whose GitHub releases hold the packages and the `releases.linux.json` feed.
const FEED: &str = "https://github.com/daedlock/hyperbox";
/// Another feed (a folder or a URL), to test an update before a release.
const FEED_OVERRIDE: &str = "HYPERBOX_UPDATE_FEED";
/// The release feed is one request; GitHub allows 60 an hour for each address.
const INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
/// After a download waited for a connection that is not metered.
const METERED_RETRY: Duration = Duration::from_secs(10 * 60);

static MANAGER: OnceLock<UpdateManager> = OnceLock::new();
static METERED: AtomicBool = AtomicBool::new(false);

/// The desktop's network portal says whether the connection is metered (`service.rs`).
pub fn set_metered(metered: bool) {
    METERED.store(metered, Ordering::Relaxed);
}

/// The first call in `main()`, before any thread exists. Runs Velopack's install and update
/// hooks (they exit the process), and applies an update that the last run downloaded but did
/// not apply (the app then starts again in its new version).
pub fn startup() {
    let manager = match std::env::var(FEED_OVERRIDE) {
        Ok(feed) if !feed.is_empty() => new_manager(AutoSource::new(&feed)),
        _ => new_manager(GithubSource::new(FEED, None, false)),
    };
    let Some(manager) = manager else {
        return;
    };
    VelopackApp::build().run();
    let _ = MANAGER.set(manager);
}

/// `None` when this process has no Velopack install context.
fn new_manager(source: impl UpdateSource + 'static) -> Option<UpdateManager> {
    UpdateManager::new(source, None, None).ok()
}

/// Starts the worker thread that checks the feed and downloads a new version.
pub fn watch() {
    let Some(manager) = MANAGER.get() else {
        return;
    };
    let spawned = thread::Builder::new()
        .name("updater".into())
        .spawn(move || {
            lower_priority();
            loop {
                let waited = check(manager) == Checked::WaitsForUnmetered;
                thread::sleep(if waited { METERED_RETRY } else { INTERVAL });
            }
        });
    if let Err(e) = spawned {
        eprintln!("hyperbox: no update checks: {e}");
    }
}

/// The mail and the window come first: this thread gets the lowest CPU priority (nice 19) and the
/// idle I/O class. Both apply to the calling thread only.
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

#[derive(PartialEq)]
enum Checked {
    Done,
    WaitsForUnmetered,
}

fn check(manager: &UpdateManager) -> Checked {
    let update = match manager.check_for_updates() {
        Ok(UpdateCheck::UpdateAvailable(update)) => update,
        Ok(UpdateCheck::NoUpdateAvailable | UpdateCheck::RemoteIsEmpty) => return Checked::Done,
        Err(e) => {
            eprintln!("hyperbox: update check failed: {e}");
            return Checked::Done;
        }
    };
    if METERED.load(Ordering::Relaxed) {
        return Checked::WaitsForUnmetered;
    }
    let version = &update.TargetFullRelease.Version;
    match manager.download_updates(&update, None) {
        Ok(()) => {
            eprintln!("hyperbox: Hyperbox {version} is downloaded; it applies when Hyperbox quits")
        }
        Err(e) => eprintln!("hyperbox: download of Hyperbox {version} failed: {e}"),
    }
    Checked::Done
}

/// Called as the app quits: a downloaded version replaces the AppImage once this process ends.
/// Velopack's updater waits for this process, then swaps the file; it does not start the app.
pub fn apply_on_quit() {
    let Some(manager) = MANAGER.get() else {
        return;
    };
    let Some(update) = manager.get_update_pending_restart() else {
        return;
    };
    if let Err(e) = manager.wait_exit_then_apply_updates(&update, true, false, Vec::<String>::new())
    {
        eprintln!("hyperbox: cannot apply Hyperbox {}: {e}", update.Version);
    }
}
