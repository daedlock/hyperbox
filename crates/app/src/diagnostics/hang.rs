//! Hang reports: a window that stops answering leaves no panic and no crash report, and the
//! person can only kill it. A timer on the GUI thread counts a beat each second; a watch thread
//! sees the count stop. After [`LIMIT`] it logs an error and writes `hang-<time>.txt` next to the
//! log: the version and system, and the state of each thread (a GUI thread in a futex wait
//! beside a render thread in one is a deadlock). When the window answers again, the report and
//! the log say after how long.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const PREFIX: &str = "hang-";
const SUFFIX: &str = ".txt";
/// The newest reports stay; older ones go at start.
const KEPT: usize = 5;
/// Longer than any wait the GUI thread may do on purpose.
const LIMIT: Duration = Duration::from_secs(5);
const LOOK: Duration = Duration::from_secs(1);

unsafe extern "C" {
    fn hyperbox_app_start_heartbeat();
    fn hyperbox_app_heartbeats() -> u64;
}

/// Starts the beat and the watch. Call after the QGuiApplication exists, from the GUI thread.
pub fn start(dir: PathBuf, system: String) {
    // SAFETY: the app object exists and this is the GUI thread.
    unsafe { hyperbox_app_start_heartbeat() };
    prune(&dir);
    let watch = std::thread::Builder::new()
        .name("hang-watch".into())
        .spawn(move || watch(&dir, &system));
    if let Err(e) = watch {
        log::warn!("no hang reports: {e}");
    }
}

fn beats() -> u64 {
    // SAFETY: reads an atomic counter.
    unsafe { hyperbox_app_heartbeats() }
}

fn watch(dir: &Path, system: &str) {
    // The first beat comes when the event loop runs: the QML load before it is not a hang.
    let mut seen = 0;
    let mut since = Instant::now();
    let mut report: Option<PathBuf> = None;
    loop {
        std::thread::sleep(LOOK);
        let now = beats();
        if now != seen {
            if let Some(path) = report.take() {
                let after = since.elapsed().as_secs();
                log::warn!("the window answers again after {after} s");
                let _ = append(
                    &path,
                    &format!("\nthe window answered again after {after} s\n"),
                );
            }
            seen = now;
            since = Instant::now();
            continue;
        }
        if seen == 0 || report.is_some() || since.elapsed() < LIMIT {
            continue;
        }
        let secs = since.elapsed().as_secs();
        match write(dir, system, secs) {
            Ok(path) => {
                log::error!(
                    "the window has not answered for {secs} s; hang report: {}",
                    path.display()
                );
                report = Some(path);
            }
            Err(e) => {
                log::error!("the window has not answered for {secs} s; no hang report: {e}");
                report = Some(PathBuf::new());
            }
        }
    }
}

fn write(dir: &Path, system: &str, secs: u64) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let now = jiff::Zoned::now();
    let path = dir.join(format!(
        "{PREFIX}{}{SUFFIX}",
        now.strftime("%Y%m%d-%H%M%S%.3f")
    ));
    let report = format!(
        "Hyperbox hang report\n\
         time: {}\n\
         {system}\
         the window has not answered for {secs} s\n\
         \n\
         threads (id, name, state, wait):\n{}",
        now.strftime("%Y-%m-%d %H:%M:%S%.3f %:z"),
        threads(),
    );
    append(&path, &report)?;
    Ok(path)
}

fn append(path: &Path, text: &str) -> io::Result<()> {
    if path.as_os_str().is_empty() {
        return Ok(());
    }
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?
        .write_all(text.as_bytes())
}

/// One line for each thread of this process, from `/proc/self/task`.
fn threads() -> String {
    let Ok(entries) = fs::read_dir("/proc/self/task") else {
        return "(not readable)\n".into();
    };
    let mut ids: Vec<u64> = entries
        .filter_map(|e| e.ok()?.file_name().to_str()?.parse().ok())
        .collect();
    ids.sort();
    let mut out = String::new();
    for id in ids {
        let task = Path::new("/proc/self/task").join(id.to_string());
        let read = |name: &str| {
            fs::read_to_string(task.join(name)).map_or_else(|_| "?".into(), |t| t.trim().to_owned())
        };
        out += &format!(
            "{id} {} {} {}\n",
            read("comm"),
            state(&read("stat")),
            read("wchan")
        );
    }
    out
}

/// The state letter of a `stat` line; the name before it is in parentheses and may hold spaces.
fn state(stat: &str) -> &str {
    stat.rsplit_once(") ")
        .and_then(|(_, rest)| rest.split_whitespace().next())
        .unwrap_or("?")
}

/// Removes all but the [`KEPT`] newest reports.
fn prune(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut reports: Vec<String> = entries
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|name| name.starts_with(PREFIX) && name.ends_with(SUFFIX))
        .collect();
    // The names hold the time, so they sort by it.
    reports.sort();
    let old = reports.len().saturating_sub(KEPT);
    for name in &reports[..old] {
        let _ = fs::remove_file(dir.join(name));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_state_follows_a_name_with_spaces_and_parentheses() {
        assert_eq!(state("42 (QSGRenderThread) S 1 2 3"), "S");
        assert_eq!(state("7 (Web (x) y) D 1"), "D");
        assert_eq!(state(""), "?");
    }

    #[test]
    fn this_process_lists_its_threads() {
        let text = threads();
        let me = std::process::id().to_string();
        assert!(
            text.lines().any(|l| l.starts_with(&format!("{me} "))),
            "{text}"
        );
    }
}
