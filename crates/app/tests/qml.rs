//! Runs each tst_*.qml in crates/ui/tests (the kit) and crates/app/tests/qml (the app) in hyperbox-capture. A test passes when it loads and
//! prints nothing: a failed check, a QML error and a QML warning all print to stderr.
//! A test whose first lines are `// env: KEY=VALUE` runs with those variables, such as
//! `HYPERBOX_DEMO_STATE=busy` for the demo in one sync state; `// args: --background` runs the
//! host with that flag of the app (AppInfo reads the arguments). `// serial` runs a test alone.
//! `// nightly` marks a test of speed: it depends on the machine's load, so it runs only with
//! `HYPERBOX_QML_NIGHTLY=1` (the nightly run, `hb.py qmltest --nightly`). `// quarantine: <why>`
//! marks a test that fails on some machines for a known reason: its failure fails no run.

use std::fs::File;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// A test process that runs longer than this is killed and fails. capture.qml's own 15 s limit is
/// a QML Timer: a layout loop that never leaves the GUI thread's polish pass starves it, and the
/// process then ran for 31 minutes in CI. The slowest test takes 17 s alone on CI's 2 CPUs.
const TEST_LIMIT: Duration = Duration::from_secs(90);

/// Lines the test environment causes, not the test: the offscreen platform cannot raise a window
/// (AddAccount asks when Google answers), nor pass on size hints (Main's minimum width changes
/// when the shell loads, after the window shows: the store opens on the worker).
const ENVIRONMENT: [&str; 3] = [
    // Qt still built an item in the background (an asynchronous Loader) when the test ended and
    // its window went. A slow machine builds longer; the app drops the item in the same way.
    "Object or context destroyed during incubation",
    "This plugin does not support raise()",
    "This plugin does not support propagateSizeHints()",
];

/// Tests at once: they mostly wait on timers and animations, not the CPU, and one at a time the
/// suite took 25 minutes on 16 cores at a load of 3. Half the cores, at most 8;
/// `HYPERBOX_QML_JOBS` sets it (1: one at a time). A test marked `// serial` runs alone, after
/// the rest: it times motion on the wall clock, and other tests' load would make it late.
fn jobs() -> usize {
    std::env::var("HYPERBOX_QML_JOBS")
        .ok()
        .and_then(|j| j.parse().ok())
        .unwrap_or_else(|| {
            let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
            (cores / 2).clamp(1, 8)
        })
}

/// Each test on its own D-Bus session where the machine has one (as `tools/hb.py`): tests that
/// run at once must not share the app's bus names, nor reach the desktop's.
fn private_bus(root: &Path) -> Option<Vec<String>> {
    let config = root.join("../../tools/dbus/session.conf");
    let found = Command::new("dbus-run-session")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    (found && config.exists()).then(|| {
        vec![
            "dbus-run-session".into(),
            format!("--config-file={}", config.display()),
            "--".into(),
        ]
    })
}

fn directives(source: &str) -> Vec<&str> {
    source
        .lines()
        .map_while(|l| l.strip_prefix("// "))
        .collect()
}

/// Runs one test; the failure text, or `None` when it passed.
fn run(test: &Path, bus: Option<&[String]>) -> Option<String> {
    let source = std::fs::read_to_string(test).expect("readable test");
    let directives = directives(&source);
    let env: Vec<(&str, &str)> = directives
        .iter()
        .filter_map(|l| l.strip_prefix("env: "))
        .filter_map(|kv| kv.trim().split_once('='))
        .collect();
    let args: Vec<&str> = directives
        .iter()
        .filter_map(|l| l.strip_prefix("args: "))
        .flat_map(str::split_whitespace)
        .collect();
    // Window restore and appearance tests write settings and must start with a fresh profile.
    let scratch = tempfile::tempdir().expect("isolated capture profile");
    // To a file, not a pipe: nothing reads it while the test runs, and a full pipe would block it.
    let log = scratch.path().join("stderr.log");
    let capture = env!("CARGO_BIN_EXE_hyperbox-capture");
    let mut command = match bus {
        Some([program, rest @ ..]) => {
            let mut c = Command::new(program);
            c.args(rest).arg(capture);
            c
        }
        _ => Command::new(capture),
    };
    let mut run = command
        // Errors only, as the logger printed before the log file: the app's info and warning
        // lines (a private bus has no tray or keyring) are not test failures.
        .env("RUST_LOG", "error")
        .envs(env)
        .env("TMPDIR", scratch.path())
        .arg(format!(
            "file://{}",
            test.canonicalize().expect("test path").display()
        ))
        // A normal window: popups (tooltips) stay inside the window, so a tiny one would move them.
        .args([
            scratch.path().join("out.png").as_os_str(),
            "1280".as_ref(),
            "800".as_ref(),
        ])
        .args(&args)
        // The app's own info lines (Main.qml says which System theme it uses) are not
        // failures; checks fail with console.error, and Qt warnings still print.
        .env("QT_LOGGING_RULES", "qml.info=false")
        .stdout(Stdio::null())
        .stderr(File::create(&log).expect("stderr log"))
        .spawn()
        .expect("hyperbox-capture runs");
    let start = Instant::now();
    let status = loop {
        if let Some(status) = run.try_wait().expect("hyperbox-capture state") {
            break Some(status);
        }
        if start.elapsed() > TEST_LIMIT {
            let _ = run.kill();
            let _ = run.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let stderr = std::fs::read(&log).expect("stderr log");
    let stderr: Vec<_> = String::from_utf8_lossy(&stderr)
        .lines()
        .filter(|l| {
            let l = l.trim();
            !l.is_empty() && !ENVIRONMENT.iter().any(|e| l.contains(e))
        })
        .map(String::from)
        .collect();
    let stderr = stderr.join("\n");
    println!(
        "{}  {}  {:.1} s",
        if status.is_some_and(|s| s.success()) && stderr.is_empty() {
            "pass"
        } else {
            "FAIL"
        },
        test.file_name().unwrap_or_default().display(),
        start.elapsed().as_secs_f64()
    );
    match status {
        None => Some(format!(
            "{}:\nkilled: still running after {} s\n{stderr}",
            test.display(),
            TEST_LIMIT.as_secs()
        )),
        Some(status) if !status.success() || !stderr.is_empty() => {
            Some(format!("{}:\n{stderr}", test.display()))
        }
        Some(_) => None,
    }
}

#[test]
fn qml_tests() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut tests = Vec::new();
    for dir in [root.join("../ui/tests"), root.join("tests/qml")] {
        let found: Vec<_> = std::fs::read_dir(&dir)
            .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
            .map(|e| e.expect("readable entry").path())
            .filter(|p| {
                p.file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with("tst_"))
            })
            .collect();
        assert!(!found.is_empty(), "no tst_*.qml in {}", dir.display());
        tests.extend(found);
    }
    tests.sort();
    let nightly = std::env::var_os("HYPERBOX_QML_NIGHTLY").is_some();
    let marks = |t: &Path| {
        let source = std::fs::read_to_string(t).expect("readable test");
        let marks = directives(&source);
        (marks.contains(&"serial"), marks.contains(&"nightly"))
    };
    tests.retain(|t| nightly || !marks(t).1);
    let (serial, shared): (Vec<_>, Vec<_>) = tests.into_iter().partition(|t| marks(t).0);

    let bus = private_bus(root);
    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..jobs() {
            s.spawn(|| {
                while let Some(test) = shared.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if let Some(failure) = run(test, bus.as_deref()) {
                        failures.lock().expect("failures").push(failure);
                    }
                }
            });
        }
    });
    let mut failures = failures.into_inner().expect("failures");
    failures.extend(serial.iter().filter_map(|t| run(t, bus.as_deref())));
    // A test marked `// quarantine: <why>` fails on some machines for a known reason
    // (docs/ci.md): its failure prints, and fails nothing, until it is fixed.
    let (quarantined, failures): (Vec<_>, Vec<_>) = failures.into_iter().partition(|f| {
        let path = f.split(":\n").next().unwrap_or_default();
        std::fs::read_to_string(path)
            .is_ok_and(|s| directives(&s).iter().any(|d| d.starts_with("quarantine")))
    });
    for failure in &quarantined {
        println!("QUARANTINED {failure}");
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
