//! Desktop integration of the AppImage (docs/adr/0017, risk 1). An AppImage installs nothing, and
//! the person can move it. Each start from an AppImage writes the desktop entry, the D-Bus service
//! file (docs/adr/0009) and the icons into the data home, with the AppImage's path. A file that is
//! already right is not written again, so a normal start writes nothing.
//!
//! The installer (`packaging/install.sh`) runs `--register`, which does only this and e"$@"its, so the
//! launcher entry is there before the first start.
//!
//! A desktop entry that another install wrote (from source, docs/install.md) has no
//! [`MARKER`] and stays: the AppImage does not take over the launcher of another binary.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use hyperbox_core::profile;
use hyperbox_desktop::notifications::APP_ID;

/// The line that says the AppImage wrote this desktop entry.
const MARKER: &str = "X-Hyperbox-AppImage=true";

const DESKTOP_ENTRY: &str =
    include_str!("../../../../desktop/data/email.hyperbox.Hyperbox.desktop");

/// The AppImage's own path and its mount (`$APPIMAGE`, `$APPDIR`, set by the AppImage runtime).
pub struct AppImage {
    pub path: PathBuf,
    pub dir: PathBuf,
}

impl AppImage {
    /// `None` when this process does not run from an AppImage. A program that another AppImage
    /// started inherits that one's variables, so the running program must be inside `$APPDIR`.
    pub fn from_env() -> Option<Self> {
        let var = |name| {
            std::env::var_os(name)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let app = Self {
            path: var("APPIMAGE")?,
            dir: var("APPDIR")?,
        };
        let exe = std::env::current_exe().ok()?;
        exe.starts_with(&app.dir).then_some(app)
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
    let icons = icons(&app.dir.join("usr/share/icons/hicolor"))
        .into_iter()
        .filter_map(|(rel, from)| Some((rel, fs::read(from).ok()?)));
    install(&app.path, icons, data_home)
}

/// Installs the launcher files of the program at `path` in `data_home`: the desktop entry, the
/// D-Bus service file and `icons` (paths relative to `icons/hicolor`). The AppImage and a dev
/// profile (`dev_launcher`) use it.
pub fn install(
    path: &Path,
    icons: impl Iterator<Item = (PathBuf, Vec<u8>)>,
    data_home: &Path,
) -> Integration {
    let Some(path) = path.to_str().filter(|p| quotable(p)) else {
        log::warn!(
            "the program's path has a character that a desktop entry cannot hold \
             (\" ` $ \\ % or a line break); move it to get a launcher entry: {}",
            path.display()
        );
        return Integration::Failed;
    };
    let entry = data_home.join(format!("applications/{APP_ID}.desktop"));
    if let Ok(text) = fs::read_to_string(&entry)
        && !ours(&text, path)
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
    let icons = icons.map(|(rel, bytes)| (data_home.join("icons/hicolor").join(rel), bytes));
    // The desktop entry goes last: it is what the launcher shows, and it names the others.
    let mut outcome = Integration::Done;
    let mut changed = false;
    for (file, bytes) in icons.chain(files) {
        match write_if_changed(&file, &bytes) {
            Ok(wrote) => changed |= wrote,
            Err(e) => {
                log::warn!("cannot write {}: {e}", file.display());
                outcome = Integration::Failed;
            }
        }
    }
    if changed {
        index_handlers(data_home.join("applications"));
    }
    outcome
}

/// `xdg-open` finds the app for a `hyperbox:` link in the folder's `mimeinfo.cache`, which
/// `update-desktop-database` writes. Best effort, off this thread: without the tool, desktops
/// that read the entries themselves (GIO, the portal) still find it.
fn index_handlers(applications: PathBuf) {
    std::thread::spawn(move || {
        let _ = std::process::Command::new("update-desktop-database")
            .arg(&applications)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    });
}

/// An entry that this AppImage wrote: it has the [`MARKER`], or it names the AppImage (a tool that
/// edits desktop entries may drop the marker, and then `DBusActivatable` too).
fn ours(entry: &str, path: &str) -> bool {
    entry
        .lines()
        .any(|l| l == MARKER || l == format!("TryExec={path}"))
        || entry.contains(&format!("\"{path}\""))
}

/// The installed desktop entry, with each `Exec=hyperbox` naming the program, and the profile's
/// icon. A dev profile's name says which profile it is ("Hyperbox (Devel)").
///
/// A launcher that ignores `DBusActivatable` runs `Exec`. Starting the AppImage (mount, load,
/// find the running Hyperbox, hand over) takes seconds, so `Exec` asks the running Hyperbox over
/// D-Bus first (`gapplication`, about 3 ms; the bus starts Hyperbox with the service file when it
/// does not run) and starts the AppImage only when that fails, also when `gapplication` is
/// missing. The script is one double-quoted argument: desktop entries quote only with `"`, and
/// in it `"` and `$` are `\\"` and `\\$` (the string escape, then the quoting escape). The path is
/// `$0`, so it needs no quoting in the script. A link (`%u`, a `mailto:` link) comes after the
/// path, as `x`: `gapplication launch` sends it in `Open`, and the AppImage takes it as an
/// argument.
fn desktop_entry(path: &str) -> String {
    let mut out = String::new();
    for line in DESKTOP_ENTRY.lines() {
        match line.strip_prefix("Exec=hyperbox") {
            Some(args) => {
                let (args, link) = match args.strip_suffix(" %u") {
                    Some(args) => (args, " %u"),
                    None => (args, ""),
                };
                let links = if link.is_empty() {
                    ""
                } else {
                    " \\\\\"\\\\$@\\\\\""
                };
                let bus = match args {
                    "" => Some(format!("launch {APP_ID}{links}")),
                    " --compose" => Some(format!("action {APP_ID} compose")),
                    _ => None,
                };
                out.push_str(&match bus {
                    Some(bus) => format!(
                        "Exec=sh -c \"gapplication {bus} 2>/dev/null || exec \\\\\"\\\\$0\\\\\"{args}{links}\" \"{path}\"{link}"
                    ),
                    None => format!("Exec=\"{path}\"{args}{link}"),
                });
            }
            None if line == "Name=Hyperbox" && !profile::RELEASE => {
                out.push_str(&format!("Name=Hyperbox ({})", profile::NAME));
            }
            None if line.starts_with("Icon=") => out.push_str(&format!("Icon={APP_ID}")),
            // A dev profile opens with its own scheme, so a sign-in page brings back the build
            // that opened it.
            None if line.starts_with("MimeType=") => out.push_str(&line.replace(
                "x-scheme-handler/hyperbox;",
                &format!("x-scheme-handler/{};", profile::URL_SCHEME),
            )),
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
/// `true` when it wrote.
fn write_if_changed(file: &Path, bytes: &[u8]) -> io::Result<bool> {
    if fs::read(file).is_ok_and(|old| old == bytes) {
        return Ok(false);
    }
    fs::create_dir_all(file.parent().expect("a file in a folder"))?;
    let tmp = file.with_extension("hyperbox-tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, file)?;
    Ok(true)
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
        let app = "\"/home/me/Apps/Hyperbox x86_64.AppImage\"";
        assert!(
            entry.contains(&format!(
                "\nExec=sh -c \"gapplication launch {APP_ID} \\\\\"\\\\$@\\\\\" 2>/dev/null || exec \\\\\"\\\\$0\\\\\" \\\\\"\\\\$@\\\\\"\" {app} %u\n"
            )),
            "{entry}"
        );
        // Mail links, and this profile's own scheme (the sign-in pages' "Open Hyperbox").
        assert!(
            entry.contains(&format!(
                "\nMimeType=x-scheme-handler/mailto;x-scheme-handler/{};\n",
                profile::URL_SCHEME
            )),
            "{entry}"
        );
        assert!(entry.contains(&format!(
            "\nExec=sh -c \"gapplication action {APP_ID} compose 2>/dev/null || exec \\\\\"\\\\$0\\\\\" --compose\" {app}\n"
        )));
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
        assert!(s.entry().contains("\" \"/opt/b/Hyperbox.AppImage\"\n"));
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
    fn an_entry_that_a_tool_rewrote_is_written_again() {
        let s = Setup::new();
        s.run("/opt/a/Hyperbox.AppImage");
        let entry = s.data.join(format!("applications/{APP_ID}.desktop"));
        let edited = s
            .entry()
            .lines()
            .filter(|l| *l != MARKER && *l != "DBusActivatable=true")
            .collect::<Vec<_>>()
            .join("\n");
        fs::write(&entry, edited).unwrap();
        fs::write(
            s.data.join(format!("dbus-1/services/{APP_ID}.service")),
            "[D-BUS Service]\nExec=/home/me/.local/bin/hyperbox --background\n",
        )
        .unwrap();
        assert_eq!(s.run("/opt/a/Hyperbox.AppImage"), Integration::Done);
        assert!(s.entry().contains("\nDBusActivatable=true\n"));
        assert!(s.entry().contains(&format!("\n{MARKER}\n")));
        assert!(
            s.service()
                .contains("Exec=\"/opt/a/Hyperbox.AppImage\" --background")
        );
    }

    /// The arguments of an `Exec` value as the desktop entry spec reads them: the string escapes,
    /// then the quoting. It fails on what the spec does not allow (GLib rejects the entry).
    fn exec_argv(value: &str) -> Vec<String> {
        let mut text = String::new();
        let mut chars = value.chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => match chars.next() {
                    Some('\\') => text.push('\\'),
                    Some('s') => text.push(' '),
                    other => panic!("not a string escape: \\{other:?} in {value}"),
                },
                c => text.push(c),
            }
        }
        let (mut args, mut arg, mut quoted, mut started) = (vec![], String::new(), false, false);
        let mut chars = text.chars();
        while let Some(c) = chars.next() {
            match (quoted, c) {
                (true, '"') => quoted = false,
                (true, '\\') => match chars.next() {
                    Some(c @ ('"' | '`' | '$' | '\\')) => arg.push(c),
                    other => panic!("not a quoting escape: \\{other:?} in {value}"),
                },
                (true, '`' | '$') => panic!("unescaped {c} in a quoted argument: {value}"),
                (true, c) => arg.push(c),
                (false, '"') => (quoted, started) = (true, true),
                (false, ' ') if started => {
                    args.push(std::mem::take(&mut arg));
                    started = false;
                }
                (false, ' ') => {}
                (false, c) => {
                    arg.push(c);
                    started = true;
                }
            }
        }
        assert!(!quoted, "an open quote: {value}");
        if started {
            args.push(arg);
        }
        args
    }

    /// Runs each `Exec` of the entry with a fake `gapplication` (or none) and a fake AppImage, in
    /// an environment with only a private PATH: no session bus, so no real Hyperbox is reached.
    #[test]
    fn exec_asks_the_running_hyperbox_first_and_falls_back_to_the_appimage() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let script = |path: &Path, body: &str| {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        };
        let log = dir.path().join("log");
        let app = dir.path().join("My Apps/Hyperbox.AppImage");
        script(
            &app,
            &format!("echo \"appimage $*\" >> '{}'", log.display()),
        );
        let entry = desktop_entry(app.to_str().unwrap());
        let execs: Vec<&str> = entry
            .lines()
            .filter_map(|l| l.strip_prefix("Exec="))
            .collect();
        assert_eq!(execs.len(), 2, "{entry}");

        // A launcher puts the link in place of `%u`, or leaves `%u` out without one.
        let link = "mailto:sam@example.com?subject=Plans%20$HOME&body=a%0Ab";
        let runs = [(execs[0], Some(link)), (execs[0], None), (execs[1], None)];
        let fallback = [
            format!("appimage {link}"),
            "appimage ".to_owned(),
            "appimage --compose".to_owned(),
        ];
        for (gapplication, expected) in [
            (
                Some("exit 0"),
                [
                    format!("gapplication launch {APP_ID} {link}"),
                    format!("gapplication launch {APP_ID}"),
                    format!("gapplication action {APP_ID} compose"),
                ],
            ),
            (Some("exit 1"), fallback.clone()),
            (None, fallback.clone()),
        ] {
            let bin = tempfile::tempdir().unwrap();
            std::os::unix::fs::symlink("/bin/sh", bin.path().join("sh")).unwrap();
            if let Some(body) = gapplication {
                let body = format!("echo \"gapplication $*\" >> '{}'; {body}", log.display());
                script(&bin.path().join("gapplication"), &body);
            }
            for ((exec, link), expected) in runs.iter().zip(expected) {
                let _ = fs::remove_file(&log);
                let argv: Vec<String> = exec_argv(exec)
                    .into_iter()
                    .filter_map(|arg| match arg.as_str() {
                        "%u" => link.map(str::to_owned),
                        _ => Some(arg),
                    })
                    .collect();
                let status = std::process::Command::new(&argv[0])
                    .args(&argv[1..])
                    .env_clear()
                    .env("PATH", bin.path())
                    .status()
                    .unwrap();
                assert!(status.success(), "{exec}");
                let ran = fs::read_to_string(&log).unwrap();
                assert_eq!(
                    ran.lines().last(),
                    Some(expected.as_str()),
                    "{exec}: {ran:?}"
                );
                assert_eq!(
                    ran.lines().count(),
                    1 + usize::from(gapplication == Some("exit 1"))
                );
            }
        }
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
