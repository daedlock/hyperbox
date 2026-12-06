//! Runs each tst_*.qml in crates/ui/tests (the kit) and crates/app/tests/qml (the app) in hyperbox-capture. A test passes when it loads and
//! prints nothing: a failed check, a QML error and a QML warning all print to stderr.
//! A test whose first lines are `// env: KEY=VALUE` runs with those variables, such as
//! `HYPERBOX_DEMO_STATE=busy` for the demo in one sync state; `// args: --background` runs the
//! host with that flag of the app (AppInfo reads the arguments).

use std::fs::File;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// A test process that runs longer than this is killed and fails. capture.qml's own 15 s limit is
/// a QML Timer: a layout loop that never leaves the GUI thread's polish pass starves it, and the
/// process then ran for 31 minutes in CI. The slowest test takes 17 s alone on CI's 2 CPUs.
const TEST_LIMIT: Duration = Duration::from_secs(90);

/// Lines the test environment causes, not the test: the offscreen platform cannot raise a window
/// (AddAccount asks when Google answers), nor pass on size hints (Main's minimum width changes
/// when the shell loads, after the window shows: the store opens on the worker).
const ENVIRONMENT: [&str; 2] = [
    "This plugin does not support raise()",
    "This plugin does not support propagateSizeHints()",
];

#[test]
fn qml_tests() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = std::env::temp_dir().join(format!("hyperbox-qml-test-{}.png", std::process::id()));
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

    let mut failures = Vec::new();
    for test in &tests {
        let source = std::fs::read_to_string(test).expect("readable test");
        let directives: Vec<&str> = source
            .lines()
            .map_while(|l| l.strip_prefix("// "))
            .collect();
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
        let mut run = Command::new(env!("CARGO_BIN_EXE_hyperbox-capture"))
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
            .args([out.as_os_str(), "1280".as_ref(), "800".as_ref()])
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
        match status {
            None => failures.push(format!(
                "{}:\nkilled: still running after {} s\n{stderr}",
                test.display(),
                TEST_LIMIT.as_secs()
            )),
            Some(status) if !status.success() || !stderr.is_empty() => {
                failures.push(format!("{}:\n{stderr}", test.display()))
            }
            Some(_) => {}
        }
    }
    let _ = std::fs::remove_file(&out);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
