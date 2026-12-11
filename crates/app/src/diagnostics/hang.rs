//! Hang reports: a window that stops answering leaves no panic and no crash report, and the
//! person can only kill it. A watch thread asks the GUI thread a question each second (a call
//! posted to its event loop) and sees the answer not come. A timer beat on the GUI thread is not
//! a measure: macOS App Nap holds a hidden app's timers back for many seconds, and the watch's
//! own sleep wakes with them, so an idle window looked hung (the stack then showed the first
//! late timer). After [`LIMIT`] without an answer it logs an error and writes `hang-<time>.txt` next to the
//! log: the version and system, the GUI thread's stack (asked with a signal, `hyperbox_crash`)
//! and the state of each thread (`hyperbox_desktop::info::threads`; a GUI thread in a futex wait
//! beside a render thread in one is a deadlock). The stack is also saved as `hang-<time>.stack`.
//! When the window answers again, the report and the log say after how long, and the usage
//! report sends the hang with its stack; a stack still there at the next start is a hang that
//! never ended (the person ended the app).

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use hyperbox_crash::{Kind, Stack};

const PREFIX: &str = "hang-";
const SUFFIX: &str = ".txt";
/// The newest reports stay; older ones go at start.
const KEPT: usize = 5;
/// Longer than any wait the GUI thread may do on purpose.
const LIMIT: Duration = Duration::from_secs(5);
const LOOK: Duration = Duration::from_secs(1);
/// How long the GUI thread has to answer the stack signal.
const SAMPLE_WAIT: Duration = Duration::from_millis(500);
/// The module snapshot is written again this often (in checks): plugins load after start.
const MODULES_EVERY: u32 = 60;

unsafe extern "C" {
    fn hyperbox_app_start_answers();
    fn hyperbox_app_ask(question: u64);
    fn hyperbox_app_answered() -> u64;
}

/// Starts the answers and the watch. Call after the QGuiApplication exists, from the GUI thread.
pub fn start(dir: PathBuf, system: String) {
    // SAFETY: the app object exists and this is the GUI thread.
    unsafe { hyperbox_app_start_answers() };
    prune(&dir);
    let watch = std::thread::Builder::new()
        .name("hang-watch".into())
        .spawn(move || watch(&dir, &system));
    if let Err(e) = watch {
        log::warn!("no hang reports: {e}");
    }
}

fn ask(question: u64) {
    // SAFETY: posts a call to the GUI thread's object, or does nothing once it is gone.
    unsafe { hyperbox_app_ask(question) }
}

fn answered() -> u64 {
    // SAFETY: reads an atomic counter.
    unsafe { hyperbox_app_answered() }
}

fn watch(dir: &Path, system: &str) {
    let mut asked = 0;
    let mut since = Instant::now();
    let mut report: Option<PathBuf> = None;
    let mut looks = 0u32;
    loop {
        std::thread::sleep(LOOK);
        looks = looks.wrapping_add(1);
        if looks.is_multiple_of(MODULES_EVERY) {
            super::stacks::save_modules(dir);
        }
        if answered() == asked {
            if let Some(path) = report.take() {
                let after = since.elapsed().as_secs();
                log::warn!("the window answers again after {after} s");
                let stack = path.with_extension("stack");
                hyperbox_analytics::record(hyperbox_analytics::Event::Hang {
                    seconds: after,
                    screen: crate::analytics::current_screen(),
                    stack: Stack::load(&stack).map(hyperbox_analytics::StackReport::new),
                });
                // Sent: a stack left at the next start is a hang that never ended.
                let _ = fs::remove_file(stack);
                let _ = append(
                    &path,
                    &format!("\nthe window answered again after {after} s\n"),
                );
            }
            asked += 1;
            since = Instant::now();
            ask(asked);
            continue;
        }
        // The first answer comes when the event loop runs: the QML load before it is not a hang.
        if asked == 1 || report.is_some() || since.elapsed() < LIMIT {
            continue;
        }
        let secs = since.elapsed().as_secs();
        // Asked first, so the stack is the one of the hang, not of a later recovery.
        let stack = hyperbox_crash::sample(SAMPLE_WAIT)
            .map(|frames| Stack::live(Kind::Hang, true, None, &frames));
        match write(dir, system, secs, stack.as_ref()) {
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

fn write(dir: &Path, system: &str, secs: u64, stack: Option<&Stack>) -> io::Result<PathBuf> {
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
         GUI thread:\n{}\n\
         threads (id, name, state, wait):\n{}",
        now.strftime("%Y-%m-%d %H:%M:%S%.3f %:z"),
        stack.map_or_else(|| "  (it did not answer)\n".into(), super::stacks::text),
        hyperbox_desktop::info::threads(),
    );
    append(&path, &report)?;
    if let Some(stack) = stack {
        stack.save(&path.with_extension("stack"))?;
    }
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
