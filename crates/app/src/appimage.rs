//! Desktop integration of the AppImage (docs/adr/0017, risk 1). An AppImage installs nothing, and
//! the person can move it. Each start from an AppImage writes the desktop entry, the D-Bus service
//! file (docs/adr/0009) and the icons into the data home, with the AppImage's path. A file that is
//! already right is not written again, so a normal start writes nothing.
//!
//! The installer (`packaging/install.sh`) runs `--register`, which does only this and exits, so the
//! launcher entry is there before the first start.
//!
//! A desktop entry that another install wrote (from source, docs/install.md) has no
//! [`MARKER`] and stays: the AppImage does not take over the launcher of another binary.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use hyperbox_desktop::notifications::APP_ID;

/// The line that says the AppImage wrote this desktop entry.
const MARKER: &str = "X-Hyperbox-AppImage=true";

const DESKTOP_ENTRY: &str = include_str!("../../desktop/data/email.hyperbox.Hyperbox.desktop");

/// The AppImage's own path and its mount (`$APPIMAGE`, `$APPDIR`, set by the AppImage runtime).
pub struct AppImage {
    pub path: PathBuf,
    pub dir: PathBuf,
}

impl AppImage {
    /// `None` when this process does not run from an AppImage.
    pub fn from_env() -> Option<Self> {
        let var = |name| {
            std::env::var_os(name)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        Some(Self {
            path: var("APPIMAGE")?,
            dir: var("APPDIR")?,
        })
    }
}

/// What [`integrate`] did.
#[derive(Debug, PartialEq, Eq)]
pub enum Integration {
    /// Every file is right.
    Done,
    /// The desktop entry of another install is there; nothing was written.
    OtherInstall,
    /// A file could not be written, or the path cannot be in a desktop entry (logged).
    Failed,
}

/// Writes what is missing or out of date in `data_home`. Failures are logged; the app still runs.
pub fn integrate(app: &AppImage, data_home: &Path) -> Integration {
    let Some(path) = app.path.to_str().filter(|p| quotable(p)) else {
        eprintln!(
            "hyperbox: the AppImage's path has a character that a desktop entry cannot hold \
             (\" ` $ \\ % or a line break); move it to get a launcher entry: {}",
            app.path.display()
        );
        return Integration::Failed;
    };
    let entry = data_home.join(format!("applications/{APP_ID}.desktop"));
    if let Ok(text) = fs::read_to_string(&entry)
        && !text.lines().any(|l| l == MARKER)
    {
        return Integration::OtherInstall;
    }
    let service = format!("[D-BUS Service]\nName={APP_ID}\nExec=\"{path}\" --background\n");
    let files = [
        (
            data_home.join(format!("dbus-1/services/{APP_ID}.service")),
            service.into_bytes(),
        ),
        (entry, desktop_entry(path).into_bytes()),
    ];
    let icons = icons(&app.dir.join("usr/share/icons/hicolor"))
        .into_iter()
        .filter_map(|(rel, from)| {
            Some((
                data_home.join("icons/hicolor").join(rel),
                fs::read(from).ok()?,
            ))
        });
    // The desktop entry goes last: it is what the launcher shows, and it names the others.
    let mut outcome = Integration::Done;
    for (file, bytes) in icons.chain(files) {
        if let Err(e) = write_if_changed(&file, &bytes) {
            eprintln!("hyperbox: cannot write {}: {e}", file.display());
            outcome = Integration::Failed;
        }
    }
    outcome
}

/// The installed desktop entry with each `Exec=hyperbox` naming the AppImage.
fn desktop_entry(path: &str) -> String {
    let mut out = String::new();
    for line in DESKTOP_ENTRY.lines() {
        match line.strip_prefix("Exec=hyperbox") {
            Some(args) => out.push_str(&format!("Exec=\"{path}\"{args}")),
            None => out.push_str(line),
        }
        out.push('\n');
        if line == "[Desktop Entry]" {
            out.push_str(&format!("TryExec={path}\n{MARKER}\n"));
        }
    }
    out
}

/// A path that fits in double quotes in a desktop entry and a D-Bus service file without escapes.
fn quotable(path: &str) -> bool {
    !path.contains(['"', '`', '$', '\\', '%', '\n', '\r'])
}

/// Every file under `root`, as (path relative to `root`, full path).
fn icons(root: &Path) -> Vec<(PathBuf, PathBuf)> {
    let mut found = Vec::new();
    let mut dirs = vec![root.to_owned()];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            match entry.file_type() {
                Ok(t) if t.is_dir() => dirs.push(path),
                Ok(t) if t.is_file() => {
                    if let Ok(rel) = path.strip_prefix(root) {
                        found.push((rel.to_owned(), path));
                    }
                }
                _ => {}
            }
        }
    }
    found
}

/// Writes through a temporary file and a rename, so a cut leaves the old file or the new one.
fn write_if_changed(file: &Path, bytes: &[u8]) -> io::Result<()> {
    if fs::read(file).is_ok_and(|old| old == bytes) {
        return Ok(());
    }
    fs::create_dir_all(file.parent().expect("a file in a folder"))?;
    let tmp = file.with_extension("hyperbox-tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Setup {
        _dir: tempfile::TempDir,
        data: PathBuf,
        mount: PathBuf,
    }

    impl Setup {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let mount = dir.path().join("mount");
            let icon = mount.join(format!("usr/share/icons/hicolor/48x48/apps/{APP_ID}.png"));
            fs::create_dir_all(icon.parent().unwrap()).unwrap();
            fs::write(&icon, b"png").unwrap();
            Self {
                data: dir.path().join("data"),
                mount,
                _dir: dir,
            }
        }

        fn run(&self, path: &str) -> Integration {
            let app = AppImage {
                path: path.into(),
                dir: self.mount.clone(),
            };
            integrate(&app, &self.data)
        }

        fn read(&self, rel: &str) -> String {
            fs::read_to_string(self.data.join(rel)).unwrap_or_default()
        }

        fn entry(&self) -> String {
            self.read(&format!("applications/{APP_ID}.desktop"))
        }

        fn service(&self) -> String {
            self.read(&format!("dbus-1/services/{APP_ID}.service"))
        }
    }

    #[test]
    fn the_first_start_installs_the_launcher_files_with_the_appimage_path() {
        let s = Setup::new();
        assert_eq!(
            s.run("/home/me/Apps/Hyperbox x86_64.AppImage"),
            Integration::Done
        );
        let entry = s.entry();
        assert!(
            entry.contains("\nExec=\"/home/me/Apps/Hyperbox x86_64.AppImage\"\n"),
            "{entry}"
        );
        assert!(entry.contains("Exec=\"/home/me/Apps/Hyperbox x86_64.AppImage\" --compose"));
        assert!(entry.contains("TryExec=/home/me/Apps/Hyperbox x86_64.AppImage\n"));
        assert!(entry.contains("DBusActivatable=true"));
        assert!(!entry.contains("Exec=hyperbox"));
        assert_eq!(
            s.service(),
            format!(
                "[D-BUS Service]\nName={APP_ID}\nExec=\"/home/me/Apps/Hyperbox x86_64.AppImage\" --background\n"
            )
        );
        assert_eq!(
            s.read(&format!("icons/hicolor/48x48/apps/{APP_ID}.png")),
            "png"
        );
    }

    #[test]
    fn a_moved_appimage_updates_the_files_and_an_unmoved_one_writes_nothing() {
        let s = Setup::new();
        s.run("/opt/a/Hyperbox.AppImage");
        let entry = s.data.join(format!("applications/{APP_ID}.desktop"));
        let written = fs::metadata(&entry).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        s.run("/opt/a/Hyperbox.AppImage");
        assert_eq!(fs::metadata(&entry).unwrap().modified().unwrap(), written);

        s.run("/opt/b/Hyperbox.AppImage");
        assert!(s.entry().contains("Exec=\"/opt/b/Hyperbox.AppImage\""));
        assert!(!s.entry().contains("/opt/a/"));
        assert!(
            s.service()
                .contains("Exec=\"/opt/b/Hyperbox.AppImage\" --background")
        );
    }

    #[test]
    fn the_entry_of_another_install_stays() {
        let s = Setup::new();
        let entry = s.data.join(format!("applications/{APP_ID}.desktop"));
        fs::create_dir_all(entry.parent().unwrap()).unwrap();
        fs::write(&entry, DESKTOP_ENTRY).unwrap();
        assert_eq!(s.run("/opt/a/Hyperbox.AppImage"), Integration::OtherInstall);
        assert_eq!(s.entry(), DESKTOP_ENTRY);
        assert_eq!(s.service(), "");
    }

    #[test]
    fn a_path_a_desktop_entry_cannot_quote_installs_nothing() {
        for path in [
            "/home/me/$HOME/H.AppImage",
            "/a\"b/H.AppImage",
            "/x/100%/H.AppImage",
        ] {
            let s = Setup::new();
            assert_eq!(s.run(path), Integration::Failed, "{path}");
            assert_eq!(
                (s.entry(), s.service()),
                (String::new(), String::new()),
                "{path}"
            );
        }
    }
}
