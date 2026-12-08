//! Crash reports: a panic writes `crash-<time>.txt` next to the log files (the message, the
//! place, a backtrace, the stack with its modules, the version and the system) and the stack as
//! `crash-<time>.stack`, then Rust's default hook runs. The next start says in the log which
//! reports are new. docs/adr/0018 says why a panic on the GUI thread still stops the app; a
//! panic on another thread ends only that thread or task, and the usage report sends it at once
//! (docs/adr/0026).

use std::cell::RefCell;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::panic::{self, PanicHookInfo};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use hyperbox_crash::{Kind, Stack};

use super::logger;
use super::redact::redact;

const PREFIX: &str = "crash-";
const SUFFIX: &str = ".txt";
/// The newest reports stay; older ones go at start.
const KEPT: usize = 5;
/// The name of the newest report that a start already logged.
const NOTED: &str = "crash-noted";
/// A panic this soon after another on the same thread follows from it (cxx's guard that stops
/// a panic at the C++ boundary, a destructor that panics during the unwind): same report.
const FOLLOWS: Duration = Duration::from_secs(1);

thread_local! {
    /// This thread's last report and when it was written.
    static LAST: RefCell<Option<(PathBuf, Instant)>> = const { RefCell::new(None) };
}

/// Writes a report for each panic into `dir`. `system` is the version and system text.
pub fn install_hook(dir: PathBuf, system: String) {
    let default = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        let written = write(&dir, &system, info);
        // A panic inside the logger holds its lock: only the default hook speaks then.
        if !logger::writing() {
            match written {
                Ok(path) => log::error!(
                    "panic at {}: {}; crash report: {}",
                    location(info),
                    message(info),
                    path.display()
                ),
                Err(e) => log::error!("panic at {}; no crash report: {e}", location(info)),
            }
        }
        default(info);
    }));
}

fn write(dir: &Path, system: &str, info: &PanicHookInfo) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let now = jiff::Zoned::now();
    let follows = LAST.with_borrow(|last| {
        last.as_ref()
            .filter(|(_, at)| at.elapsed() < FOLLOWS)
            .map(|(path, _)| path.clone())
    });
    let (path, report) = match follows {
        Some(path) => {
            let report = format!(
                "\nthen, during the unwind:\npanic: {}\nat: {}\n",
                message(info),
                location(info)
            );
            (path, report)
        }
        None => {
            let path = dir.join(format!(
                "{PREFIX}{}{SUFFIX}",
                now.strftime("%Y%m%d-%H%M%S%.3f")
            ));
            let stack = stack(info);
            if let Some(stack) = &stack {
                let _ = stack.save(&path.with_extension("stack"));
                if !stack.gui_thread {
                    hyperbox_analytics::record(hyperbox_analytics::Event::Panicked(
                        hyperbox_analytics::StackReport::new(stack.clone()),
                    ));
                }
            }
            let report = format!(
                "Hyperbox crash report\n\
                 time: {}\n\
                 {system}\
                 thread: {}\n\
                 panic: {}\n\
                 at: {}\n\
                 \n\
                 backtrace:\n{}\n\
                 stack:\n{}",
                now.strftime("%Y-%m-%d %H:%M:%S%.3f %:z"),
                std::thread::current().name().unwrap_or("unnamed"),
                message(info),
                location(info),
                redact(&std::backtrace::Backtrace::force_capture().to_string()),
                stack.as_ref().map(super::stacks::text).unwrap_or_default(),
            );
            (path, report)
        }
    };
    LAST.set(Some((path.clone(), Instant::now())));
    // Two panics of two threads in the same millisecond share the file.
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)?
        .write_all(report.as_bytes())?;
    Ok(path)
}

/// This thread's stack, with the panic's text only when it is static text in the code (a
/// formatted one, such as an `unwrap` of an error, can hold mail data). None for a panic inside
/// the capture itself.
fn stack(info: &PanicHookInfo) -> Option<Stack> {
    thread_local! {
        static CAPTURING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    if CAPTURING.replace(true) {
        return None;
    }
    let text = info.payload().downcast_ref::<&'static str>().copied();
    // The two innermost frames are the unwinder's call and the capture.
    let stack = hyperbox_crash::capture(Kind::Panic, hyperbox_crash::on_watched_thread(), text, 2);
    CAPTURING.set(false);
    Some(stack)
}

fn message(info: &PanicHookInfo) -> String {
    let payload = info.payload();
    let text = payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("(no message)");
    redact(text)
}

fn location(info: &PanicHookInfo) -> String {
    info.location()
        .map_or_else(|| "an unknown place".into(), |l| redact(&l.to_string()))
}

/// Logs the reports that came after the last start, and removes all but the [`KEPT`] newest.
pub fn note_earlier(dir: &Path) {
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
    for name in reports.drain(..old) {
        let _ = fs::remove_file(dir.join(name));
    }
    let noted = fs::read_to_string(dir.join(NOTED)).unwrap_or_default();
    let new = new_since(&reports, noted.trim());
    if let Some(newest) = new.last() {
        log::warn!(
            "Hyperbox stopped or had a panic since the last start: {} new crash report(s), the newest is {}",
            new.len(),
            dir.join(newest).display()
        );
        if let Err(e) = fs::write(dir.join(NOTED), newest) {
            log::warn!("the crash reports stay marked as new: {e}");
        }
    }
}

/// The sorted `reports` after `noted`.
fn new_since<'a>(reports: &'a [String], noted: &str) -> &'a [String] {
    let first = reports.partition_point(|name| name.as_str() <= noted);
    &reports[first..]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_reports_after_the_noted_one_are_new() {
        let reports: Vec<String> = [
            "crash-20261101-090000.000.txt",
            "crash-20261130-120000.500.txt",
        ]
        .map(String::from)
        .into();
        assert_eq!(new_since(&reports, ""), &reports[..]);
        assert_eq!(new_since(&reports, &reports[0]), &reports[1..]);
        assert!(new_since(&reports, &reports[1]).is_empty());
    }
}
