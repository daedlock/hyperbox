//! Dev tool: renders one QML item offscreen and saves it as a PNG.
//! Usage: hyperbox-capture <source-url> <out.png> <width> <height> [theme]

use cxx_qt_lib::{QByteArray, QGuiApplication, QQmlApplicationEngine, QUrl};

const DRIVER: &str = include_str!("capture.qml");

fn main() {
    // `qmlprofiler` adds `-qmljsdebugger=…`: the QML profile of a driver (debug builds).
    let profiled = hyperbox::qml_dev::requested();
    let args = std::env::args().filter(|a| !a.starts_with("-qmljsdebugger="));
    if !(5..=6).contains(&args.count()) {
        eprintln!("usage: hyperbox-capture <source-url> <out.png> <width> <height> [theme]");
        std::process::exit(64);
    }
    // Engine warnings on stderr, as the app logs them; no log file.
    hyperbox::diagnostics::start_stderr();
    // Same pixels on every machine: no desktop window, no scaling, no desktop theme. The offscreen
    // platform falls back to the software renderer, which cannot draw shaders; force the GPU
    // renderer that the app uses on Linux. Qt logs go to stderr, not the journal.
    // SAFETY: no other thread exists yet.
    unsafe {
        // `HYPERBOX_CAPTURE_PLATFORM=wayland` runs on a real compositor instead, such as a headless
        // Weston: web views then composite on the GPU, as in the app (`configure_chromium`). The
        // offscreen platform runs Chromium without GPU compositing, and its page sizes and
        // frames differ.
        let platform =
            std::env::var("HYPERBOX_CAPTURE_PLATFORM").unwrap_or_else(|_| "offscreen".into());
        if platform != "offscreen" {
            hyperbox::webengine::configure_chromium();
        }
        std::env::set_var("QT_QPA_PLATFORM", platform);
        std::env::set_var("QT_QUICK_BACKEND", "rhi");
        std::env::set_var("QSG_RHI_BACKEND", "opengl");
        std::env::set_var("QT_FORCE_STDERR_LOGGING", "1");
        // `HYPERBOX_CAPTURE_SCALE=1.6` runs at a desktop scale: sizes in device px (a web view's
        // texture) differ from the logical ones only then.
        let scale = std::env::var("HYPERBOX_CAPTURE_SCALE").unwrap_or_else(|_| "1".into());
        std::env::set_var("QT_SCALE_FACTOR", scale);
        // Times the same on every machine (capture.qml also sets the date format's locale);
        // `HYPERBOX_CAPTURE_TZ` names another zone (the Booking app artboards are in Berlin).
        let zone = std::env::var("HYPERBOX_CAPTURE_TZ").unwrap_or_else(|_| "UTC".into());
        std::env::set_var("TZ", zone);
        std::env::set_var("QT_ENABLE_HIGHDPI_SCALING", "0");
        std::env::remove_var("QT_QPA_PLATFORMTHEME");
        // Settings the captured QML writes go to a throwaway home, never the real profile, and
        // the desktop's own settings (kdeglobals) are not read.
        std::env::set_var(
            "XDG_CONFIG_HOME",
            std::env::temp_dir().join("hyperbox-capture-config"),
        );
        std::env::set_var(
            "HYPERBOX_HOME",
            std::env::temp_dir().join("hyperbox-capture-home"),
        );
    }
    // With `HYPERBOX_DATA_DIR`, a copy of real mail in place of the demo: always offline, so a
    // driver never reaches a server or reads the keyring.
    if let Some(data) = std::env::var_os("HYPERBOX_DATA_DIR").filter(|d| !d.is_empty()) {
        hyperbox::service::set_mode(hyperbox::service::Mode::Real {
            data: data.into(),
            offline: true,
        });
    }
    if profiled {
        hyperbox::qml_dev::enable_debugging();
    }
    hyperbox::init_webengine();
    hyperbox::init();
    let mut app = QGuiApplication::new();
    hyperbox_ui::register_fonts();
    hyperbox::install_wheel_debug();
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
            &QUrl::from("qrc:/hyperbox-capture/capture.qml"),
        );
    }
    std::process::exit(hyperbox::exec(app, engine));
}
