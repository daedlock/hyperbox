//! The move from the name before the rename, Hushbox, to Hyperbox (2026-11-28): the mail data
//! folder, Qt's settings file, the OAuth client files, the caches, and what the old app ID
//! `dev.hushbox.Hushbox` installed (the start-at-login entry, the desktop entry, the D-Bus
//! service file and the icons).
//! The keyring's secrets move in [`crate::keyring`].
//!
//! [`run`] runs at each start of the app, before anything opens a store, reads a setting or a
//! secret. A step that finds nothing to move does nothing, so the next start finishes a move that
//! was cut. Each step is one rename in one file system: a cut leaves the old place or the new one,
//! never half of each. A step that fails leaves the old place, which the app keeps using (the mail
//! data) or still reads (the client files, the palette file): nothing is lost.
//!
//! Nothing moves while a Hushbox still runs: it holds the instance lock on its data folder
//! ([`crate::instance`]), and this start hands its launch over to it.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The app ID before the rename.
const LEGACY_APP_ID: &str = "dev.hushbox.Hushbox";

/// The XDG base folders.
#[derive(Debug, Clone)]
pub struct Folders {
    pub data_home: PathBuf,
    pub config_home: PathBuf,
    pub cache_home: PathBuf,
}

impl Folders {
    /// `$XDG_DATA_HOME`, `$XDG_CONFIG_HOME` and `$XDG_CACHE_HOME`, or their places in `$HOME`.
    pub fn from_env() -> Self {
        Self {
            data_home: base("XDG_DATA_HOME", ".local/share"),
            config_home: base("XDG_CONFIG_HOME", ".config"),
            cache_home: base("XDG_CACHE_HOME", ".cache"),
        }
    }

    /// The mail data folder: `Hyperbox` in the data home.
    pub fn data(&self) -> PathBuf {
        self.data_home.join("Hyperbox")
    }

    fn legacy_data(&self) -> PathBuf {
        self.data_home.join("Hushbox")
    }
}

fn base(var: &str, in_home: &str) -> PathBuf {
    std::env::var_os(var)
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(in_home)))
        .unwrap_or_else(std::env::temp_dir)
}

/// Moves the folders of the old name, and returns the mail data folder to use: the new one, or
/// the old one when it did not move (a Hushbox runs, or the rename failed). `data`: the mail data
/// moves too; the demo and a chosen data folder (`HYPERBOX_DATA_DIR`) leave it.
pub fn run(folders: &Folders, data: bool) -> PathBuf {
    let (old, new) = (folders.legacy_data(), folders.data());
    let moved = match hold(&old, &new) {
        Hold::Keep => {
            eprintln!(
                "hyperbox: Hushbox still runs: quit it, then start Hyperbox again to move its data"
            );
            return old;
        }
        Hold::Nothing => true,
        // The lock is held until the folder has its new name.
        Hold::Held(_lock) if data => step("the mail data", &old, &new).is_ok(),
        Hold::Held(_) => false,
    };
    move_settings(folders);
    if !moved {
        return old;
    }
    // Qt's own folder in it (QStandardPaths::AppDataLocation): organization/application.
    let _ = step("Qt's data", &new.join("Hushbox"), &new.join("Hyperbox"));
    new
}

/// Every step but the mail data folder: the moves that need no lock.
fn move_settings(folders: &Folders) {
    let config = &folders.config_home;
    // QSettings: $XDG_CONFIG_HOME/<organization>/<application>.conf.
    let qt = config.join("Hushbox");
    let settings = config.join("Hyperbox").join("Hyperbox.conf");
    let _ = step("the settings", &qt.join("Hushbox.conf"), &settings);
    if exists(&settings) {
        // Only an empty folder goes (also after a start cut before this): a matugen of the old
        // name may still write its palette there.
        let _ = fs::remove_dir(&qt);
    }
    let _ = step(
        "the sign-in client files",
        &config.join("hushbox"),
        &config.join("hyperbox"),
    );
    let cache = &folders.cache_home;
    if step("the cache", &cache.join("Hushbox"), &cache.join("Hyperbox")).is_ok() {
        let new = cache.join("Hyperbox");
        let _ = step("Qt's cache", &new.join("Hushbox"), &new.join("Hyperbox"));
    }
    remove_autostart(&config.join("autostart"));
    remove_installed(&folders.data_home);
}

/// What [`hold`] found.
enum Hold {
    /// There is no old data folder, or the new one exists already.
    Nothing,
    /// The instance lock of the old data folder, held by this start.
    Held(File),
    /// The old data folder stays: a Hushbox holds its lock, or it cannot be locked.
    Keep,
}

/// Takes the instance lock of the old data folder when it has to move. Another start that moves
/// it holds the lock for one rename only, so a lock held longer than a short wait is a Hushbox's.
fn hold(old: &Path, new: &Path) -> Hold {
    let deadline = Instant::now() + Duration::from_millis(200);
    loop {
        if exists(new) || !exists(old) {
            return Hold::Nothing;
        }
        let dir = match File::open(old) {
            Ok(dir) => dir,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => {
                eprintln!("hyperbox: cannot open the Hushbox data folder: {e}");
                return Hold::Keep;
            }
        };
        match dir.try_lock() {
            // The other start may have moved it while this one waited: the lock is then on the
            // new folder, and the next turn finds nothing to move.
            Ok(()) if exists(new) => continue,
            Ok(()) => return Hold::Held(dir),
            Err(fs::TryLockError::WouldBlock) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(fs::TryLockError::WouldBlock) => return Hold::Keep,
            Err(fs::TryLockError::Error(e)) => {
                eprintln!("hyperbox: cannot lock the Hushbox data folder: {e}");
                return Hold::Keep;
            }
        }
    }
}

/// Renames `old` to `new` when only `old` exists (a file, a folder or a link). `Ok(true)`: it
/// moved; `Ok(false)`: nothing to move; `Err`: it stays, and the error was printed.
fn step(what: &str, old: &Path, new: &Path) -> Result<bool, ()> {
    if exists(new) || !exists(old) {
        return Ok(false);
    }
    let moved = new
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::rename(old, new));
    match moved {
        Ok(()) => {
            eprintln!("hyperbox: moved {what} from the Hushbox name");
            Ok(true)
        }
        Err(e) => {
            eprintln!("hyperbox: {what} keeps the Hushbox name: {e}");
            Err(())
        }
    }
}

/// The start-at-login entry that the desktop's Background portal wrote for the old app ID: it
/// starts the old binary. The app asks the portal again under the new ID at each start
/// (`requestBackground` in Main.qml), so the person's choice stays. An entry the portal did not
/// write (no `X-XDP-Autostart` line of the old ID) is the person's own, and stays.
fn remove_autostart(autostart: &Path) {
    let file = autostart.join(format!("{LEGACY_APP_ID}.desktop"));
    let Ok(text) = fs::read_to_string(&file) else {
        return;
    };
    let portal = text
        .lines()
        .any(|l| l.trim() == format!("X-XDP-Autostart={LEGACY_APP_ID}"));
    if portal {
        match fs::remove_file(&file) {
            Ok(()) => eprintln!("hyperbox: removed Hushbox's start at login"),
            Err(e) => eprintln!("hyperbox: Hushbox's start at login stays: {e}"),
        }
    }
}

/// The desktop entry, the D-Bus service file and the icons of the old app ID, installed in the
/// data home by hand (README "Desktop notifications"): they launch the old binary, and a launcher
/// would show the app twice. They go once the desktop entry of the new ID is installed there;
/// until then they may be the only way to start the app, and stay.
fn remove_installed(data_home: &Path) {
    let entry = |id: &str| data_home.join("applications").join(format!("{id}.desktop"));
    if !exists(&entry(hyperbox_desktop::notifications::APP_ID)) {
        return;
    }
    let icons = fs::read_dir(data_home.join("icons/hicolor"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|size| {
            size.path()
                .join("apps")
                .join(format!("{LEGACY_APP_ID}.png"))
        });
    let old = [
        entry(LEGACY_APP_ID),
        data_home
            .join("dbus-1/services")
            .join(format!("{LEGACY_APP_ID}.service")),
    ];
    for file in old.into_iter().chain(icons).filter(|f| exists(f)) {
        match fs::remove_file(&file) {
            Ok(()) => eprintln!("hyperbox: removed Hushbox's {}", file.display()),
            Err(e) => eprintln!("hyperbox: Hushbox's {} stays: {e}", file.display()),
        }
    }
}

fn exists(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    /// A home of its own: the person's real folders are never touched.
    struct Home {
        _dir: tempfile::TempDir,
        folders: Folders,
    }

    impl Home {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let folders = Folders {
                data_home: dir.path().join("data"),
                config_home: dir.path().join("config"),
                cache_home: dir.path().join("cache"),
            };
            Self { _dir: dir, folders }
        }

        fn write(&self, path: &Path, text: &str, mode: u32) {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
        }

        fn data(&self) -> &Path {
            &self.folders.data_home
        }

        fn config(&self) -> &Path {
            &self.folders.config_home
        }

        fn cache(&self) -> &Path {
            &self.folders.cache_home
        }

        /// Everything Hushbox left: mail data, settings, client files, caches, a login entry.
        fn hushbox(&self) {
            self.write(&self.data().join("Hushbox/mail.sqlite"), "mail", 0o644);
            self.write(
                &self.data().join("Hushbox/attachments/7/a.pdf"),
                "pdf",
                0o600,
            );
            self.write(
                &self.data().join("Hushbox/Hushbox/QtWebEngine/x"),
                "web",
                0o600,
            );
            self.write(
                &self.config().join("Hushbox/Hushbox.conf"),
                "[window]",
                0o644,
            );
            self.write(&self.config().join("hushbox/google.env"), "ID=x", 0o600);
            self.write(&self.config().join("hushbox/microsoft.env"), "ID=y", 0o600);
            self.write(&self.cache().join("Hushbox/Hushbox/qmlcache/q"), "q", 0o644);
            self.write(
                &self.config().join(format!("autostart/{LEGACY_APP_ID}.desktop")),
                &format!("[Desktop Entry]\nExec=/x/hushbox --background\nX-XDP-Autostart={LEGACY_APP_ID}\n"),
                0o644,
            );
        }

        /// Everything is in its new place, with its content and its mode.
        fn assert_moved(&self) {
            let read = |p: PathBuf| fs::read_to_string(&p).unwrap_or_else(|e| panic!("{p:?}: {e}"));
            let mode = |p: PathBuf| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(read(self.data().join("Hyperbox/mail.sqlite")), "mail");
            assert_eq!(
                read(self.data().join("Hyperbox/attachments/7/a.pdf")),
                "pdf"
            );
            assert_eq!(
                read(self.data().join("Hyperbox/Hyperbox/QtWebEngine/x")),
                "web"
            );
            assert_eq!(
                read(self.config().join("Hyperbox/Hyperbox.conf")),
                "[window]"
            );
            assert_eq!(read(self.config().join("hyperbox/google.env")), "ID=x");
            assert_eq!(mode(self.config().join("hyperbox/google.env")), 0o600);
            assert_eq!(mode(self.config().join("hyperbox/microsoft.env")), 0o600);
            assert_eq!(read(self.cache().join("Hyperbox/Hyperbox/qmlcache/q")), "q");
            for old in [
                self.data().join("Hushbox"),
                self.config().join("Hushbox"),
                self.config().join("hushbox"),
                self.cache().join("Hushbox"),
                self.config()
                    .join(format!("autostart/{LEGACY_APP_ID}.desktop")),
            ] {
                assert!(!exists(&old), "{old:?} is still there");
            }
        }
    }

    #[test]
    fn moves_everything_hushbox_left() {
        let home = Home::new();
        home.hushbox();
        assert_eq!(run(&home.folders, true), home.folders.data());
        home.assert_moved();
        // The next start finds nothing to do.
        assert_eq!(run(&home.folders, true), home.folders.data());
        home.assert_moved();
    }

    #[test]
    fn a_first_install_uses_the_new_folder_and_makes_nothing() {
        let home = Home::new();
        assert_eq!(run(&home.folders, true), home.folders.data());
        assert!(!exists(home.data()) && !exists(home.config()) && !exists(home.cache()));
    }

    /// Hushbox runs: it holds the lock on its data folder. Nothing moves, not even its settings,
    /// which it still writes; this start uses the old folder and hands over to it.
    #[test]
    fn nothing_moves_while_hushbox_runs() {
        let home = Home::new();
        home.hushbox();
        let running = File::open(home.data().join("Hushbox")).unwrap();
        running.try_lock().unwrap();
        assert_eq!(run(&home.folders, true), home.data().join("Hushbox"));
        assert!(exists(&home.data().join("Hushbox/mail.sqlite")));
        assert!(exists(&home.config().join("Hushbox/Hushbox.conf")));
        assert!(!exists(&home.data().join("Hyperbox")));
        assert!(!exists(&home.config().join("Hyperbox")));
        drop(running);
        assert_eq!(run(&home.folders, true), home.folders.data());
        home.assert_moved();
    }

    /// The demo and a chosen data folder leave the mail data where it is; the rest moves.
    #[test]
    fn without_data_the_mail_data_stays() {
        let home = Home::new();
        home.hushbox();
        assert_eq!(run(&home.folders, false), home.data().join("Hushbox"));
        assert!(exists(&home.data().join("Hushbox/mail.sqlite")));
        assert!(exists(&home.config().join("Hyperbox/Hyperbox.conf")));
        assert!(exists(&home.config().join("hyperbox/google.env")));
        // A later start of the app moves it.
        assert_eq!(run(&home.folders, true), home.folders.data());
        home.assert_moved();
    }

    /// A start cut after any of its steps: the next start finishes the move.
    #[test]
    fn a_start_cut_after_any_step_is_finished_by_the_next() {
        let steps: [&dyn Fn(&Home); 4] = [
            &|h| {
                fs::rename(h.data().join("Hushbox"), h.data().join("Hyperbox")).unwrap();
            },
            &|h| {
                fs::create_dir_all(h.config().join("Hyperbox")).unwrap();
            },
            &|h| {
                fs::create_dir_all(h.config().join("Hyperbox")).unwrap();
                fs::rename(
                    h.config().join("Hushbox/Hushbox.conf"),
                    h.config().join("Hyperbox/Hyperbox.conf"),
                )
                .unwrap();
            },
            &|h| {
                fs::rename(h.cache().join("Hushbox"), h.cache().join("Hyperbox")).unwrap();
            },
        ];
        for done in steps {
            let home = Home::new();
            home.hushbox();
            done(&home);
            assert_eq!(run(&home.folders, true), home.folders.data());
            home.assert_moved();
        }
    }

    /// A new place that exists already wins: it is never overwritten, and the old one stays.
    #[test]
    fn an_existing_new_place_is_never_overwritten() {
        let home = Home::new();
        home.hushbox();
        home.write(&home.data().join("Hyperbox/mail.sqlite"), "newer", 0o644);
        home.write(&home.config().join("hyperbox/google.env"), "ID=new", 0o600);
        home.write(
            &home.config().join("Hyperbox/Hyperbox.conf"),
            "[new]",
            0o644,
        );
        assert_eq!(run(&home.folders, true), home.folders.data());
        assert_eq!(
            fs::read_to_string(home.config().join("Hyperbox/Hyperbox.conf")).unwrap(),
            "[new]"
        );
        assert!(exists(&home.config().join("Hushbox/Hushbox.conf")));
        assert_eq!(
            fs::read_to_string(home.data().join("Hyperbox/mail.sqlite")).unwrap(),
            "newer"
        );
        assert_eq!(
            fs::read_to_string(home.data().join("Hushbox/mail.sqlite")).unwrap(),
            "mail"
        );
        assert_eq!(
            fs::read_to_string(home.config().join("hyperbox/google.env")).unwrap(),
            "ID=new"
        );
        assert!(exists(&home.config().join("hushbox/google.env")));
    }

    /// A rename that fails keeps the old folder in use.
    #[test]
    fn a_failed_move_keeps_the_old_folder() {
        let home = Home::new();
        home.hushbox();
        // The data home cannot take a new entry.
        fs::set_permissions(home.data(), fs::Permissions::from_mode(0o500)).unwrap();
        if fs::write(home.data().join("probe"), "").is_ok() {
            // Root (the CI container) writes anyway: no rename can fail here.
            return;
        }
        let data = run(&home.folders, true);
        fs::set_permissions(home.data(), fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(data, home.data().join("Hushbox"));
        assert!(exists(&home.data().join("Hushbox/mail.sqlite")));
    }

    /// A palette file next to the settings keeps the old folder; the settings move.
    #[test]
    fn the_old_settings_folder_stays_while_it_holds_other_files() {
        let home = Home::new();
        home.hushbox();
        home.write(&home.config().join("Hushbox/material.json"), "{}", 0o644);
        run(&home.folders, true);
        assert!(exists(&home.config().join("Hyperbox/Hyperbox.conf")));
        assert!(exists(&home.config().join("Hushbox/material.json")));
    }

    /// The old ID's desktop entry, D-Bus service file and icons go once the new ID's entry is
    /// installed; before that they stay. Other apps' files stay.
    #[test]
    fn the_old_launcher_files_go_once_the_new_ones_are_installed() {
        let home = Home::new();
        let data = home.data().to_owned();
        let old = [
            data.join(format!("applications/{LEGACY_APP_ID}.desktop")),
            data.join(format!("dbus-1/services/{LEGACY_APP_ID}.service")),
            data.join(format!("icons/hicolor/48x48/apps/{LEGACY_APP_ID}.png")),
            data.join(format!("icons/hicolor/96x96/apps/{LEGACY_APP_ID}.png")),
        ];
        let other = data.join("icons/hicolor/48x48/apps/org.example.Other.png");
        for file in old.iter().chain([&other]) {
            home.write(file, "x", 0o644);
        }
        run(&home.folders, true);
        assert!(
            old.iter().all(|f| exists(f)),
            "nothing new is installed yet"
        );
        let new = hyperbox_desktop::notifications::APP_ID;
        home.write(
            &data.join(format!("applications/{new}.desktop")),
            "x",
            0o644,
        );
        run(&home.folders, true);
        for file in &old {
            assert!(!exists(file), "{file:?} is still there");
        }
        assert!(exists(&other));
        assert!(exists(&data.join(format!("applications/{new}.desktop"))));
    }

    /// Only the portal's entry for the old ID goes; the person's own entry stays.
    #[test]
    fn only_the_portals_login_entry_goes() {
        let home = Home::new();
        let entry = home
            .config()
            .join(format!("autostart/{LEGACY_APP_ID}.desktop"));
        home.write(
            &entry,
            "[Desktop Entry]\nExec=hushbox --background\n",
            0o644,
        );
        run(&home.folders, true);
        assert!(exists(&entry));
    }
}
