//! Where Hyperbox was when it crashed or hung (`hyperbox-crash`): each run writes its loaded
//! modules to `modules-<run>.txt`, and a fatal signal writes the stack to `native-<run>.txt`
//! (`<run>` is the run's start in ms, the same key as the usage report's running mark). A panic
//! and a hang save theirs as `crash-<time>.stack` and `hang-<time>.stack` beside their text
//! reports. The text reports show each frame for a bug report; the usage report sends the
//! stack (docs/adr/0026).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hyperbox_crash::Stack;

/// How many native reports stay.
const KEPT: usize = 5;
/// A module snapshot with no native report is a run that ended cleanly or still runs (it
/// writes its snapshot again each minute): one older than this is a run that is gone.
const STALE_MODULES: Duration = Duration::from_secs(10 * 60);

static RUN: OnceLock<u64> = OnceLock::new();

/// This run's start in ms since the Unix epoch: the key of its files.
pub fn run_started() -> u64 {
    *RUN.get_or_init(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64)
    })
}

/// Writes the stack of a fatal signal from now on, and this run's module snapshot.
pub(super) fn start(dir: &Path) {
    let run = run_started();
    prune(dir);
    if let Err(e) =
        fs::create_dir_all(dir).and_then(|()| hyperbox_crash::install(&native_path(dir, run)))
    {
        log::warn!("no stacks of fatal signals: {e}");
    }
    save_modules(dir);
}

/// Writes the module snapshot again: libraries and plugins load after start.
pub(super) fn save_modules(dir: &Path) {
    if let Err(e) = hyperbox_crash::save_modules(&modules_path(dir, run_started())) {
        log::warn!("no module list for crash stacks: {e}");
    }
}

/// The clean end of a run: its module snapshot is not needed.
pub(super) fn ended(dir: &Path) {
    let _ = fs::remove_file(modules_path(dir, run_started()));
}

/// The stack of a fatal signal in the run that started at `run`, with that run's modules.
pub fn native_stack(dir: &Path, run: u64) -> Option<Stack> {
    hyperbox_crash::read_native(&native_path(dir, run), &modules_path(dir, run))
}

/// Logs a fatal signal of an earlier run, so the log shows why that run ended.
pub(super) fn note_earlier(dir: &Path) {
    for (path, _) in reports(dir, "native-", ".txt") {
        let run = run_of(&path);
        if run.is_none_or(|run| run >= run_started()) {
            continue;
        }
        let noted = path.with_extension("noted");
        if noted.exists() {
            continue;
        }
        if let Some(stack) = run.and_then(|run| native_stack(dir, run)) {
            let signal = stack.signal.and_then(hyperbox_crash::signal_name);
            log::warn!(
                "Hyperbox ended with {} since an earlier start; stack: {}\n{}",
                signal.unwrap_or("a fatal signal"),
                path.display(),
                text(&stack)
            );
        }
        let _ = fs::write(noted, "");
    }
}

/// The frames of `stack`, one line each: the address, the module and its offset, and the name
/// when this process knows one. The release binary is stripped: its frames name no function
/// until the release's symbols resolve the offsets.
pub(super) fn text(stack: &Stack) -> String {
    let mut out = String::new();
    for (i, frame) in stack.frames.iter().enumerate() {
        out += &format!("  #{i:<2} 0x{:x}", frame.addr);
        if let Some(m) = stack.module_of(frame) {
            out += &format!(" {}+0x{:x}", m.file, frame.addr - m.base);
        }
        if let Some(name) = &frame.function {
            out += &format!(" {name}");
        }
        out += "\n";
    }
    out
}

fn native_path(dir: &Path, run: u64) -> PathBuf {
    dir.join(format!("native-{run}.txt"))
}

fn modules_path(dir: &Path, run: u64) -> PathBuf {
    dir.join(format!("modules-{run}.txt"))
}

fn run_of(path: &Path) -> Option<u64> {
    let stem = path.file_stem()?.to_str()?;
    stem.split_once('-')?.1.parse().ok()
}

/// The files `<prefix>*<suffix>` in `dir`, oldest first, with their modification times.
pub(super) fn reports(dir: &Path, prefix: &str, suffix: &str) -> Vec<(PathBuf, SystemTime)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<(PathBuf, SystemTime)> = entries
        .filter_map(|e| e.ok())
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.starts_with(prefix) && name.ends_with(suffix)
        })
        .filter_map(|e| Some((e.path(), e.metadata().ok()?.modified().ok()?)))
        .collect();
    found.sort_by_key(|(path, at)| (*at, path.clone()));
    found
}

/// Keeps the [`KEPT`] newest native reports with their snapshots, and each `.stack` file whose
/// text report stays; removes the snapshots of runs that are gone.
fn prune(dir: &Path) {
    let natives = reports(dir, "native-", ".txt");
    let old = natives.len().saturating_sub(KEPT);
    for (path, _) in &natives[..old] {
        let _ = fs::remove_file(path);
        let _ = fs::remove_file(path.with_extension("noted"));
    }
    let kept: Vec<u64> = natives[old..]
        .iter()
        .filter_map(|(p, _)| run_of(p))
        .collect();
    let now = SystemTime::now();
    for (path, at) in reports(dir, "modules-", ".txt") {
        let stale = now.duration_since(at).unwrap_or_default() > STALE_MODULES;
        if stale && run_of(&path).is_none_or(|run| !kept.contains(&run)) {
            let _ = fs::remove_file(path);
        }
    }
    for prefix in ["crash-", "hang-"] {
        for (path, _) in reports(dir, prefix, ".stack") {
            if !path.with_extension("txt").exists() {
                let _ = fs::remove_file(path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_files_go_and_a_crashed_runs_files_stay() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let old = SystemTime::now() - Duration::from_secs(3600);
        let file = |name: &str, at: SystemTime| {
            let path = d.join(name);
            fs::write(&path, "x").unwrap();
            fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(at)
                .unwrap();
        };
        // A crashed run: its report and its snapshot stay.
        file("native-100.txt", old);
        file("modules-100.txt", old);
        // A clean run long gone, and a running one that writes its snapshot each minute.
        file("modules-200.txt", old);
        file("modules-300.txt", SystemTime::now());
        // A panic's stack beside its report stays; one whose report went goes.
        file("crash-1.txt", old);
        file("crash-1.stack", old);
        file("crash-2.stack", old);
        prune(d);
        let left = |name: &str| d.join(name).exists();
        assert!(left("native-100.txt") && left("modules-100.txt"));
        assert!(!left("modules-200.txt"));
        assert!(left("modules-300.txt"));
        assert!(left("crash-1.stack") && !left("crash-2.stack"));
    }
}
