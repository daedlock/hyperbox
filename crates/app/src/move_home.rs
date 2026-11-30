//! The one-time move of a profile's files into its home folder ([`profile::home`]). Before
//! 2026-11-30 they were in the XDG folders: the mail data in `$XDG_DATA_HOME/<folder>`, the
//! settings in `$XDG_CONFIG_HOME/<folder>/<folder>.conf`, and, shared by every profile, the OAuth
//! client files in `$XDG_CONFIG_HOME/hyperbox/` (or `Hyperbox/`) and the Material palette in
//! `$XDG_CONFIG_HOME/Hyperbox/material.json`.
//!
//! Each file or folder moves with one rename, so it is in the old place or in the new one, never
//! in both or in parts. The mail store (`mail.sqlite`) moves last: a home with it is moved, and a
//! start that was cut off before it moves the rest again. The move never replaces a file: when a
//! name is in both places it stops and says so. It removes only old folders that it left empty.
//! The release app moves the shared files; another profile copies them, so the release app still
//! finds them.

use std::fmt;
use std::fs::{self, DirBuilder, File};
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use hyperbox_core::profile;

/// The mail store: the last file to move, and the sign that the move is done.
const STORE: &str = "mail.sqlite";

/// Where a profile's files were.
#[derive(Debug, Clone)]
pub struct Old {
    /// The mail data folder: every entry in it moves into the home.
    pub data: PathBuf,
    /// The settings file of this profile.
    pub settings: PathBuf,
    /// The files every profile used: (old file, name in the home).
    pub shared: Vec<(PathBuf, &'static str)>,
}

impl Old {
    /// The old places of this profile, from `$XDG_DATA_HOME` and `$XDG_CONFIG_HOME` (or their
    /// places in `$HOME`). `None` when they are not absolute paths.
    pub fn of_this_profile() -> Option<Self> {
        let xdg = |var: &str, in_home: &str| {
            std::env::var_os(var)
                .map(PathBuf::from)
                .filter(|d| d.is_absolute())
                .or_else(|| {
                    std::env::var_os("HOME")
                        .map(|h| PathBuf::from(h).join(in_home))
                        .filter(|d| d.is_absolute())
                })
        };
        Some(Self::in_folders(
            &xdg("XDG_DATA_HOME", ".local/share")?,
            &xdg("XDG_CONFIG_HOME", ".config")?,
        ))
    }

    fn in_folders(data_home: &Path, config: &Path) -> Self {
        let folder = profile::FOLDER;
        let client = |name: &'static str| {
            // The old lookup read `hyperbox/` first, then `Hyperbox/`.
            let lower = config.join("hyperbox").join(name);
            let upper = config.join("Hyperbox").join(name);
            let file = if upper.symlink_metadata().is_ok() && lower.symlink_metadata().is_err() {
                upper
            } else {
                lower
            };
            (file, name)
        };
        Self {
            data: data_home.join(folder),
            settings: config.join(folder).join(format!("{folder}.conf")),
            shared: vec![
                client(hyperbox_auth::GOOGLE.client_file),
                client(hyperbox_auth::MICROSOFT.client_file),
                (
                    config.join("Hyperbox").join("material.json"),
                    "material.json",
                ),
            ],
        }
    }
}

/// What to do with the shared files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shared {
    Move,
    Copy,
}

impl Shared {
    /// The release app moves them; a dev profile copies them.
    pub fn of_this_profile() -> Self {
        if profile::RELEASE {
            Shared::Move
        } else {
            Shared::Copy
        }
    }
}

/// Why the files did not move. The old files are all still there, or already in the home.
#[derive(Debug)]
pub enum MoveError {
    /// A Hyperbox from before the move runs and holds the old data folder.
    Running {
        old: PathBuf,
    },
    /// The same name is in both places.
    Both {
        old: PathBuf,
        new: PathBuf,
    },
    Io {
        path: PathBuf,
        error: io::Error,
    },
}

impl fmt::Display for MoveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let home = profile::home();
        match self {
            MoveError::Running { old } => write!(
                f,
                "Another Hyperbox uses {}. Quit it, then open Hyperbox again: Hyperbox then moves \
                 its files to {}.",
                old.display(),
                home.display()
            ),
            MoveError::Both { old, new } => write!(
                f,
                "{} and {} both exist, so Hyperbox did not move its files to {}. Keep one of \
                 them, then open Hyperbox again.",
                old.display(),
                new.display(),
                home.display()
            ),
            MoveError::Io { path, error } => write!(
                f,
                "Hyperbox could not move {} to {}: {error}. Hyperbox removed nothing.",
                path.display(),
                home.display()
            ),
        }
    }
}

impl std::error::Error for MoveError {}

/// Moves the profile's files from `old` into `home` when they are not there yet. `true` when
/// something moved. Run it before anything opens the home.
pub fn move_home(old: &Old, home: &Path, shared: Shared) -> Result<bool, MoveError> {
    run(old, home, shared, &mut || Ok(()))
}

/// [`move_home`], with `step` called before each change on disk (a test stops it there).
fn run(
    old: &Old,
    home: &Path,
    shared: Shared,
    step: &mut dyn FnMut() -> io::Result<()>,
) -> Result<bool, MoveError> {
    let io = |path: &Path| {
        let path = path.to_owned();
        move |error| MoveError::Io { path, error }
    };
    let exists = |p: &Path| p.symlink_metadata().is_ok();
    if exists(&home.join(STORE)) {
        if exists(&old.data.join(STORE)) {
            eprintln!(
                "hyperbox: {} is not used: the mail is in {}",
                old.data.display(),
                home.display()
            );
        }
        return Ok(false);
    }
    let entries = match fs::read_dir(&old.data) {
        Ok(dir) => {
            let mut names = dir
                .map(|e| e.map(|e| e.file_name()))
                .collect::<io::Result<Vec<_>>>()
                .map_err(io(&old.data))?;
            // The store last: its place says whether the move is done.
            names.sort_by_key(|n| n.as_os_str() == STORE);
            names
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(io(&old.data)(e)),
    };
    let mut files = vec![(old.settings.clone(), "settings.conf", Shared::Move)];
    files.extend(
        old.shared
            .iter()
            .map(|(src, name)| (src.clone(), *name, shared)),
    );
    files.retain(|(src, ..)| exists(src));
    if entries.is_empty() && files.is_empty() {
        return Ok(false);
    }
    // The lock of the running app (`Instance`): no Hyperbox from before the move may write
    // while its files move.
    let _lock = if entries.is_empty() {
        None
    } else {
        let dir = File::open(&old.data).map_err(io(&old.data))?;
        match dir.try_lock() {
            Ok(()) => Some(dir),
            Err(fs::TryLockError::WouldBlock) => {
                return Err(MoveError::Running {
                    old: old.data.clone(),
                });
            }
            Err(fs::TryLockError::Error(e)) => return Err(io(&old.data)(e)),
        }
    };
    if !exists(home) {
        step().map_err(io(home))?;
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(home)
            .map_err(io(home))?;
    }
    for (src, name, how) in &files {
        let dst = home.join(name);
        if exists(&dst) {
            if *how == Shared::Copy {
                continue;
            }
            return Err(MoveError::Both {
                old: src.clone(),
                new: dst,
            });
        }
        match how {
            Shared::Move => {
                step().map_err(io(src))?;
                fs::rename(src, &dst).map_err(io(src))?;
            }
            Shared::Copy => {
                // Copied beside its place first, so a cut-off copy is never taken as the file.
                let part = home.join(format!("{name}.part"));
                step().map_err(io(src))?;
                fs::copy(src, &part).map_err(io(src))?;
                step().map_err(io(src))?;
                fs::rename(&part, &dst).map_err(io(src))?;
            }
        }
    }
    for name in &entries {
        let (src, dst) = (old.data.join(name), home.join(name));
        if exists(&dst) {
            return Err(MoveError::Both { old: src, new: dst });
        }
        // Each rename is on disk before the store moves.
        if name.as_os_str() == STORE {
            sync(home).map_err(io(home))?;
        }
        step().map_err(io(&src))?;
        fs::rename(&src, &dst).map_err(io(&src))?;
    }
    sync(home).map_err(io(home))?;
    let mut emptied = vec![old.data.clone()];
    emptied.extend(
        files
            .iter()
            .filter(|(.., how)| *how == Shared::Move)
            .filter_map(|(src, ..)| src.parent().map(Path::to_owned)),
    );
    for dir in emptied {
        // Fails, and keeps the folder, when anything is still in it.
        let _ = fs::remove_dir(dir);
    }
    Ok(true)
}

fn sync(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::os::unix::fs::PermissionsExt;

    /// An old profile as a build from before the move left it.
    struct Setup {
        _root: tempfile::TempDir,
        old: Old,
        home: PathBuf,
        root: PathBuf,
    }

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn setup() -> Setup {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_owned();
        let (data, config) = (root.join("share"), root.join("config"));
        let old = Old::in_folders(&data, &config);
        write(&old.data.join(STORE), "store");
        write(&old.data.join("mail.sqlite-wal"), "wal");
        write(&old.data.join("queue.sqlite"), "queue");
        write(&old.data.join("booking.json"), "booking");
        write(&old.data.join("attachments/1/a.pdf"), "pdf");
        write(&old.data.join("cache/avatars/avatars.sqlite3"), "avatars");
        write(&old.settings, "[appearance]\ntheme=dark\n");
        write(&config.join("hyperbox/google.env"), "google");
        fs::set_permissions(
            config.join("hyperbox/google.env"),
            fs::Permissions::from_mode(0o600),
        )
        .unwrap();
        write(&config.join("Hyperbox/microsoft.env"), "microsoft");
        write(&config.join("Hyperbox/material.json"), "{}");
        // Not Hyperbox's: it stays where it is.
        write(&config.join("hyperbox/google.env.bak"), "backup");
        // Again: it picks the client folder that has the file.
        let old = Old::in_folders(&data, &config);
        Setup {
            home: root.join("home/.hyperbox"),
            _root: dir,
            old,
            root,
        }
    }

    /// Every file under `dir` and its text, by path from `dir`.
    fn tree(dir: &Path) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        let mut todo = vec![dir.to_owned()];
        while let Some(d) = todo.pop() {
            let Ok(entries) = fs::read_dir(&d) else {
                continue;
            };
            for e in entries {
                let path = e.unwrap().path();
                if path.is_dir() {
                    todo.push(path);
                } else {
                    let rel = path.strip_prefix(dir).unwrap().display().to_string();
                    out.insert(rel, fs::read_to_string(&path).unwrap());
                }
            }
        }
        out
    }

    fn moved_home() -> BTreeMap<String, String> {
        [
            (STORE, "store"),
            ("mail.sqlite-wal", "wal"),
            ("queue.sqlite", "queue"),
            ("booking.json", "booking"),
            ("attachments/1/a.pdf", "pdf"),
            ("cache/avatars/avatars.sqlite3", "avatars"),
            ("settings.conf", "[appearance]\ntheme=dark\n"),
            ("google.env", "google"),
            ("microsoft.env", "microsoft"),
            ("material.json", "{}"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect()
    }

    #[test]
    fn every_file_moves_into_the_home_and_the_empty_old_folders_go() {
        let s = setup();
        assert!(move_home(&s.old, &s.home, Shared::Move).unwrap());
        assert_eq!(tree(&s.home), moved_home());
        assert_eq!(
            fs::metadata(&s.home).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(s.home.join("google.env"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        assert!(!s.old.data.exists());
        assert!(!s.old.settings.parent().unwrap().exists());
        assert!(!s.root.join("config/Hyperbox").exists());
        // Not Hyperbox's file stays, and so does its folder.
        assert_eq!(
            tree(&s.root.join("config")),
            BTreeMap::from([("hyperbox/google.env.bak".into(), "backup".into())])
        );
        // A second start finds the store in the home and moves nothing.
        assert!(!move_home(&s.old, &s.home, Shared::Move).unwrap());
    }

    #[test]
    fn a_dev_profile_copies_the_shared_files() {
        let s = setup();
        assert!(move_home(&s.old, &s.home, Shared::Copy).unwrap());
        assert_eq!(tree(&s.home), moved_home());
        for (src, _) in &s.old.shared {
            assert!(src.exists(), "{} stays for the release app", src.display());
        }
    }

    #[test]
    fn a_move_cut_off_at_any_step_ends_the_same_on_the_next_start() {
        let steps = {
            let s = setup();
            let mut n = 0;
            run(&s.old, &s.home, Shared::Copy, &mut || {
                n += 1;
                Ok(())
            })
            .unwrap();
            n
        };
        assert!(steps > 10, "{steps} steps");
        for how in [Shared::Move, Shared::Copy] {
            for stop in 0..steps {
                let s = setup();
                let mut n = 0;
                let cut = run(&s.old, &s.home, how, &mut || {
                    n += 1;
                    if n > stop {
                        Err(io::Error::other("power cut"))
                    } else {
                        Ok(())
                    }
                });
                // A step past the last one of a move (Move has fewer) lets it end.
                if let Err(e) = cut {
                    assert!(matches!(e, MoveError::Io { .. }), "{e:?}");
                    // Nothing is lost while it waits: each file is in one of the places.
                    let mut both = tree(&s.home);
                    both.extend(tree(&s.old.data));
                    assert_eq!(both.get(STORE).map(String::as_str), Some("store"));
                    assert_eq!(both.get("mail.sqlite-wal").map(String::as_str), Some("wal"));
                    // The store moves at the last step, so a cut-off move never has it.
                    assert!(!tree(&s.home).contains_key(STORE));
                }
                move_home(&s.old, &s.home, how).unwrap();
                assert_eq!(tree(&s.home), moved_home(), "{how:?}, cut at step {stop}");
                assert!(!s.home.join("google.env.part").exists());
            }
        }
    }

    #[test]
    fn a_name_in_both_places_stops_the_move() {
        let s = setup();
        write(&s.home.join("settings.conf"), "[appearance]\ntheme=light\n");
        match move_home(&s.old, &s.home, Shared::Move) {
            Err(MoveError::Both { old, new }) => {
                assert_eq!(
                    (old, new),
                    (s.old.settings.clone(), s.home.join("settings.conf"))
                );
            }
            other => panic!("expected Both, got {other:?}"),
        }
        assert_eq!(
            tree(&s.old.data).get(STORE).map(String::as_str),
            Some("store")
        );
        assert_eq!(
            fs::read_to_string(&s.old.settings).unwrap(),
            "[appearance]\ntheme=dark\n"
        );
    }

    #[test]
    fn a_running_hyperbox_from_before_stops_the_move() {
        let s = setup();
        let running = File::open(&s.old.data).unwrap();
        running.lock().unwrap();
        assert!(matches!(
            move_home(&s.old, &s.home, Shared::Move),
            Err(MoveError::Running { .. })
        ));
        assert!(!s.home.exists());
        drop(running);
        assert!(move_home(&s.old, &s.home, Shared::Move).unwrap());
    }

    #[test]
    fn a_new_profile_has_nothing_to_move() {
        let dir = tempfile::tempdir().unwrap();
        let old = Old::in_folders(&dir.path().join("share"), &dir.path().join("config"));
        let home = dir.path().join(".hyperbox");
        assert!(!move_home(&old, &home, Shared::Move).unwrap());
        assert!(!home.exists());
    }

    #[test]
    fn old_folders_that_an_older_build_made_again_are_not_used() {
        let s = setup();
        move_home(&s.old, &s.home, Shared::Move).unwrap();
        write(&s.old.data.join(STORE), "newer");
        assert!(!move_home(&s.old, &s.home, Shared::Move).unwrap());
        assert_eq!(fs::read_to_string(s.home.join(STORE)).unwrap(), "store");
        assert_eq!(fs::read_to_string(s.old.data.join(STORE)).unwrap(), "newer");
    }
}
