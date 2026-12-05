//! Dev tool: runs the Inbox screen on the real display and measures the time between frames while
//! it scrolls 10,000 rows, opens threads, resizes the list, opens a tooltip and switches the theme.
//! Prints "BENCH <json>".
//! Usage: hyperbox-bench [rows] [scenario,scenario…]

use cxx_qt_lib::{QByteArray, QGuiApplication, QQmlApplicationEngine, QUrl};

const DRIVER: &str = include_str!("bench.qml");

fn main() {
    if std::env::args().len() > 3 {
        eprintln!("usage: hyperbox-bench [rows] [scenario,scenario…]");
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
        hyperbox::webengine::configure_chromium();
        std::env::set_var("QT_FORCE_STDERR_LOGGING", "1");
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
    // With `HYPERBOX_DATA_DIR`, a copy of real mail in place of the demo: always offline, so the
    // bench never reaches a server or reads the keyring.
    if let Some(data) = std::env::var_os("HYPERBOX_DATA_DIR").filter(|d| !d.is_empty()) {
        hyperbox::service::set_mode(hyperbox::service::Mode::Real {
            data: data.into(),
            offline: true,
        });
    }
    hyperbox::init_webengine();
    hyperbox::init();
    let mut app = QGuiApplication::new();
    hyperbox_ui::register_fonts();
    if let Some(app) = app.as_mut() {
        hyperbox::set_identity(app);
    }
    let mut engine = QQmlApplicationEngine::new();
    if let Some(mut engine) = engine.as_mut() {
        if hyperbox::qml_dev::from_source() {
            hyperbox::qml_dev::load_qml_from_source(engine.as_mut());
        }
        engine.load_data(
            &QByteArray::from(DRIVER),
            &QUrl::from("qrc:/hyperbox-bench/bench.qml"),
        );
    }
    std::process::exit(hyperbox::exec(app, engine));
}
