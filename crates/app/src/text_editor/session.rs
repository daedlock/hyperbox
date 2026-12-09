//! One open editor: the message's text in a private file, the editor started on it, and a
//! worker that reports each save and the end. The file is the only channel: Hyperbox never
//! reads the editor's output and never sends anything.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use super::command::{self, Editor};

/// How often the worker looks at the files.
const TICK: Duration = Duration::from_millis(150);
/// A GUI editor that ends this fast without a save gave the file to a running instance.
const HANDOFF: Duration = Duration::from_millis(1200);
/// Most text Hyperbox reads back: a body larger than this is not a message.
pub const MAX_TEXT: u64 = 4 * 1024 * 1024;

/// What happened, in order: zero or more saves, at most one hand-off, then one end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The file has new text.
    Saved(String),
    /// The editor gave the file to a window that was open already and ended: Hyperbox cannot see
    /// when that window closes. Saves still arrive until `stop`.
    HandedOff,
    /// The editor closed with status 0.
    Done,
    /// The editor closed with another status (Vim's `:cq`): its text must not be used.
    Failed(i32),
    /// The editor could not start, or the terminal ended without running it.
    NotStarted(String),
    /// The file grew past `MAX_TEXT`.
    TooLarge,
}

/// A running session's switch: `stop` ends the worker, which then deletes the files.
#[derive(Clone, Default)]
pub struct Stop(Arc<AtomicBool>);

impl Stop {
    pub fn stop(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn is_stopped(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// The folder of the open files: private to the person, and emptied of files that a session
/// before a crash left behind.
pub fn folder(home: &Path) -> std::io::Result<PathBuf> {
    let dir = home.join("editor");
    fs::create_dir_all(&dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(dir)
}

/// Deletes the files of sessions that ended a day ago or more (a crash, a quit while open).
pub fn clean(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let day = Duration::from_secs(24 * 3600);
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .is_some_and(|age| age >= day);
        if old {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Writes `text` to a new private file in `dir`, starts `editor` on it and runs until the end
/// or `stop`, giving each event to `report`. The files are deleted when it returns.
pub fn run(editor: &Editor, dir: &Path, text: &str, stop: &Stop, mut report: impl FnMut(Event)) {
    let id = uuid::Uuid::new_v4().simple().to_string();
    // `.eml`: Vim and Emacs open it in their mail mode (wrapping, quote colors).
    let file = dir.join(format!("message-{id}.eml"));
    let status = dir.join(format!("message-{id}.status"));
    let cleanup = Cleanup([file.clone(), status.clone()]);
    let body = format!("{}\n", text.trim_end_matches('\n'));
    if let Err(e) = write_private(&file, &body) {
        report(Event::NotStarted(e.to_string()));
        return;
    }
    // The stamp from before the start: a fast editor may save before the first look.
    let mut seen = stamp(&file);
    let argv = command::launch(editor, &file, &status);
    let mut child = match spawn(&argv) {
        Ok(child) => child,
        Err(e) => {
            report(Event::NotStarted(e.to_string()));
            return;
        }
    };
    let started = Instant::now();
    let mut last = body;
    let mut saved = false;
    let mut process_ended = false;
    // After a hand-off only the saves are left to watch.
    let mut handed_off = false;
    loop {
        std::thread::sleep(TICK);
        if stop.is_stopped() {
            break;
        }
        let now = stamp(&file);
        if now != seen {
            seen = now;
            match read(&file) {
                Some(Ok(text)) if text != last => {
                    last = text.clone();
                    saved = true;
                    report(Event::Saved(clean_text(&text)));
                }
                Some(Err(Big)) => {
                    report(Event::TooLarge);
                    break;
                }
                _ => {}
            }
        }
        if handed_off {
            continue;
        }
        if let Some(code) = exit_status(&status) {
            // The last save may land in the same moment as the status.
            if let Some(Ok(text)) = read(&file)
                && text != last
            {
                last = text.clone();
                saved = true;
                report(Event::Saved(clean_text(&text)));
            }
            if code == 0 && editor.terminal.is_none() && !saved && started.elapsed() < HANDOFF {
                handed_off = true;
                report(Event::HandedOff);
                continue;
            }
            report(if code == 0 {
                Event::Done
            } else {
                Event::Failed(code)
            });
            break;
        }
        if !process_ended && let Ok(Some(exit)) = child.try_wait() {
            process_ended = true;
            if editor.terminal.is_some() {
                // A terminal that hands its window to a server ends at once with status 0; the
                // status file then tells the end. One that failed never runs the editor.
                if !exit.success() {
                    report(Event::NotStarted(format!("the terminal ended with {exit}")));
                    break;
                }
            } else if exit_status(&status).is_none() {
                // The wrapper always writes the status, unless something killed it.
                report(Event::Failed(exit.code().unwrap_or(-1)));
                break;
            }
        }
    }
    drop(cleanup);
    // An editor left open (Edit here instead) is reaped when it closes, never left a zombie.
    if !matches!(child.try_wait(), Ok(Some(_))) {
        let _ = std::thread::Builder::new()
            .name("text-editor-reap".into())
            .spawn(move || child.wait());
    }
}

/// Text from the editor as the composer takes it: Unix line ends and no final newline.
pub fn clean_text(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim_end_matches('\n')
        .to_string()
}

struct Big;

fn read(file: &Path) -> Option<Result<String, Big>> {
    let meta = fs::metadata(file).ok()?;
    if meta.len() > MAX_TEXT {
        return Some(Err(Big));
    }
    let bytes = fs::read(file).ok()?;
    Some(Ok(String::from_utf8_lossy(&bytes).into_owned()))
}

fn stamp(file: &Path) -> Option<(SystemTime, u64)> {
    let meta = fs::metadata(file).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

fn exit_status(status: &Path) -> Option<i32> {
    let text = fs::read_to_string(status).ok()?;
    text.trim().parse().ok()
}

fn write_private(file: &Path, text: &str) -> std::io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(file)?.write_all(text.as_bytes())
}

fn spawn(argv: &[String]) -> std::io::Result<Child> {
    let (program, args) = argv
        .split_first()
        .ok_or_else(|| std::io::Error::other("no command"))?;
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

/// Deletes the session's files when the session ends, however it ends.
struct Cleanup([PathBuf; 2]);

impl Drop for Cleanup {
    fn drop(&mut self) {
        for path in &self.0 {
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::text_editor::command::{Editor, Terminal};
    use std::os::unix::fs::PermissionsExt;
    use std::sync::mpsc;

    struct Dir(PathBuf);
    impl Dir {
        fn new() -> Self {
            let p =
                std::env::temp_dir().join(format!("hb-editor-session-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&p).unwrap();
            Self(p)
        }
        /// A program in the folder with `script` as its body (`$1`… are its arguments).
        fn program(&self, name: &str, script: &str) -> String {
            let path = self.0.join(name);
            fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            path.display().to_string()
        }
        fn files(&self) -> Vec<String> {
            let mut names: Vec<String> = fs::read_dir(&self.0)
                .unwrap()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.starts_with("message-"))
                .collect();
            names.sort();
            names
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn gui(program: String) -> Editor {
        Editor {
            argv: vec![program],
            name: "Test".into(),
            terminal: None,
            from_env: None,
        }
    }

    /// Runs a session on its own thread and gathers its events; `during` runs while it is open.
    fn events(dir: &Dir, editor: Editor, text: &str, during: impl FnOnce(&Stop)) -> Vec<Event> {
        let stop = Stop::default();
        let (tx, rx) = mpsc::channel();
        let path = dir.0.clone();
        let text = text.to_string();
        let worker_stop = stop.clone();
        let worker = std::thread::spawn(move || {
            run(&editor, &path, &text, &worker_stop, |e| tx.send(e).unwrap())
        });
        during(&stop);
        worker.join().unwrap();
        rx.try_iter().collect()
    }

    #[test]
    fn a_save_then_a_close_fills_the_text_and_ends() {
        let dir = Dir::new();
        // Reads the message, appends a line, saves, waits, closes.
        let ed = dir.program("ed", r#"grep -q "Hi Lena" "$1" || exit 9; printf 'Hi Lena,\r\nSee you.\n\n' > "$1"; sleep 0.4"#);
        let got = events(&dir, gui(ed), "Hi Lena,", |_| {});
        assert_eq!(
            got,
            [Event::Saved("Hi Lena,\nSee you.".into()), Event::Done]
        );
        assert!(
            dir.files().is_empty(),
            "the session deletes its files: {:?}",
            dir.files()
        );
    }

    #[test]
    fn an_editor_that_saves_and_quits_at_once_is_done_not_handed_off() {
        let dir = Dir::new();
        let ed = dir.program("ed", r#"printf 'fast' > "$1""#);
        let got = events(&dir, gui(ed), "x", |_| {});
        assert_eq!(got, [Event::Saved("fast".into()), Event::Done]);
    }

    #[test]
    fn an_error_exit_reports_failed_and_the_text_is_not_final() {
        let dir = Dir::new();
        let ed = dir.program("ed", r#"printf 'half written' > "$1"; sleep 0.4; exit 1"#);
        let got = events(&dir, gui(ed), "kept", |_| {});
        assert_eq!(got.last(), Some(&Event::Failed(1)));
        assert!(!got.contains(&Event::Done));
    }

    #[test]
    fn a_killed_editor_is_a_failure() {
        let dir = Dir::new();
        let ed = dir.program("ed", r#"sleep 0.3; kill -9 $$"#);
        let got = events(&dir, gui(ed), "x", |_| {});
        assert_eq!(got, [Event::Failed(137)]);
    }

    #[test]
    fn an_editor_that_hands_off_still_reports_saves_until_stop() {
        let dir = Dir::new();
        // Ends at once; a "running instance" saves later.
        let ed = dir.program(
            "ed",
            r#"(sleep 0.6; printf 'from the window' > "$1") >/dev/null 2>&1 &"#,
        );
        let got = events(&dir, gui(ed), "x", |stop| {
            std::thread::sleep(Duration::from_millis(1500));
            stop.stop();
        });
        assert_eq!(
            got,
            [Event::HandedOff, Event::Saved("from the window".into())]
        );
        assert!(dir.files().is_empty());
    }

    #[test]
    fn a_terminal_that_hands_its_window_to_a_server_still_ends_with_the_editor() {
        let dir = Dir::new();
        // The terminal runs the command in the background and ends at once, as a server does.
        let term = dir.program("term", r#"("$@") >/dev/null 2>&1 & exit 0"#);
        let ed = dir.program("ed", r#"sleep 0.5; printf 'typed' > "$1""#);
        let editor = Editor {
            argv: vec![ed],
            name: "Test".into(),
            terminal: Some(Terminal {
                name: "Term".into(),
                argv: vec![term],
            }),
            from_env: None,
        };
        let got = events(&dir, editor, "x", |_| {});
        assert_eq!(got, [Event::Saved("typed".into()), Event::Done]);
    }

    #[test]
    fn a_terminal_that_fails_never_waits_forever() {
        let dir = Dir::new();
        let term = dir.program("term", "exit 2");
        let editor = Editor {
            argv: vec!["vim".into()],
            name: "Vim".into(),
            terminal: Some(Terminal {
                name: "Term".into(),
                argv: vec![term],
            }),
            from_env: None,
        };
        let got = events(&dir, editor, "x", |_| {});
        assert!(matches!(got[..], [Event::NotStarted(_)]), "{got:?}");
    }

    #[test]
    fn stop_while_open_ends_at_once_and_deletes_the_files() {
        let dir = Dir::new();
        let ed = dir.program("ed", "sleep 5");
        let started = Instant::now();
        let got = events(&dir, gui(ed), "private text", |stop| {
            std::thread::sleep(Duration::from_millis(400));
            stop.stop();
        });
        assert!(got.is_empty(), "{got:?}");
        assert!(started.elapsed() < Duration::from_secs(2));
        assert!(dir.files().is_empty());
    }

    #[test]
    fn the_file_is_private_while_open() {
        let dir = Dir::new();
        let ed = dir.program(
            "ed",
            // It saves too: an editor that quits at once with no save has handed off.
            r#"(stat -c %a "$1" 2>/dev/null || stat -f %Lp "$1") > "$1.mode"; printf x > "$1""#,
        );
        events(&dir, gui(ed), "x", |_| {});
        let mode = fs::read_dir(&dir.0)
            .unwrap()
            .flatten()
            .find(|e| e.file_name().to_string_lossy().ends_with(".mode"))
            .unwrap();
        assert_eq!(fs::read_to_string(mode.path()).unwrap().trim(), "600");
    }

    #[test]
    fn a_huge_file_stops_the_session() {
        let dir = Dir::new();
        let ed = dir.program(
            "ed",
            r#"head -c 5000000 /dev/zero | tr '\0' a > "$1"; sleep 1"#,
        );
        let got = events(&dir, gui(ed), "x", |_| {});
        assert_eq!(got, [Event::TooLarge]);
    }

    #[test]
    fn old_files_are_cleaned_and_new_ones_kept() {
        let dir = Dir::new();
        let old = dir.0.join("message-old.eml");
        let new = dir.0.join("message-new.eml");
        fs::write(&old, "x").unwrap();
        fs::write(&new, "x").unwrap();
        let two_days = SystemTime::now() - Duration::from_secs(48 * 3600);
        fs::File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_modified(two_days)
            .unwrap();
        clean(&dir.0);
        assert!(!old.exists());
        assert!(new.exists());
    }
}
