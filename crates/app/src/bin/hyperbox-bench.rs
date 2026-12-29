//! Dev tool: runs the Inbox screen on the real display and measures the time between frames while
//! it scrolls 10,000 rows, opens threads, resizes the list, opens a tooltip and switches the theme.
//! Prints "BENCH <json>".
//! Usage: hyperbox-bench [rows] [scenario,scenario…] [soak options as JSON]

use cxx_qt_lib::{QByteArray, QGuiApplication, QQmlApplicationEngine, QUrl};

const DRIVER: &str = include_str!("bench.qml");

fn main() {
    if std::env::args().len() > 4 {
        eprintln!("usage: hyperbox-bench [rows] [scenario,scenario…] [soak options as JSON]");
        std::process::exit(64);
    }
    // SAFETY: no other thread exists yet.
    unsafe { hyperbox::memory::configure_heap() };
    // Engine warnings on stderr, as the app logs them; no log file.
    hyperbox::diagnostics::start_stderr();
    // The real desktop and its GPU path, as the app runs. Only the settings are kept apart, so the
    // list width the bench sets never reaches the real profile.
    // SAFETY: no other thread exists yet.
    unsafe {
        hyperbox::configure_rendering();
        hyperbox::platform::configure_controls_style(hyperbox::platform::current());
        hyperbox::platform::set_qt_env("QT_FORCE_STDERR_LOGGING", "1");
        std::env::set_var(
            "XDG_CONFIG_HOME",
            std::env::temp_dir().join("hyperbox-bench-config"),
        );
        std::env::set_var(
            "HYPERBOX_HOME",
            std::env::temp_dir().join("hyperbox-bench-home"),
        );
        // The demo mail repeated to `rows` threads (16 per copy), through the real engine.
        let rows: usize = std::env::args()
            .nth(1)
            .and_then(|r| r.parse().ok())
            .unwrap_or(10_000);
        std::env::set_var("HYPERBOX_DEMO_COPIES", rows.div_ceil(16).to_string());
    }
    // With `HYPERBOX_DATA_DIR`, a copy of real mail in place of the demo: offline, so the bench
    // never reaches a server or reads the keyring. The soak (tools/soak.py) sets
    // `HYPERBOX_BENCH_SYNC=1` with an empty folder: the Accounts it adds sync from a local IMAP
    // server, with a keyring of its own on the private bus.
    if let Some(data) = std::env::var_os("HYPERBOX_DATA_DIR").filter(|d| !d.is_empty()) {
        hyperbox::service::set_mode(hyperbox::service::Mode::Real {
            data: data.into(),
            offline: std::env::var_os("HYPERBOX_BENCH_SYNC").is_none_or(|v| v != "1"),
        });
    }
    hyperbox::init();
    let mut app = QGuiApplication::new();
    hyperbox::memory::start();
    hyperbox_ui::register_fonts();
    hyperbox::platform::current().add_bold_scripts();
    if let Some(app) = app.as_mut() {
        hyperbox::set_identity(app);
    }
    let mut engine = QQmlApplicationEngine::new();
    if let Some(mut engine) = engine.as_mut() {
        if hyperbox::qml_dev::from_source() {
            hyperbox::qml_dev::load_qml_from_source(engine.as_mut());
        }
        hyperbox::platform_qml::qobject::hyperbox_app_exit_on_failed_load(engine.as_mut());
        engine.load_data(
            &QByteArray::from(DRIVER),
            &QUrl::from("qrc:/hyperbox-bench/bench.qml"),
        );
    }
    std::process::exit(hyperbox::exec(app, engine));
}
