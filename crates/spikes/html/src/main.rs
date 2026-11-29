//! HB-019 spike: HTML mail in the stacked reader. Loads N HTML mails one of three ways, then
//! prints "SPIKE-READY <ms>" when every message has its size, waits for the driver to read memory,
//! scrolls, and prints "SPIKE <json>" with the frame intervals.
//! Usage: hyperbox-html-spike <card|thread|text> <messages>

mod webengine;

use cxx_qt_lib::{QByteArray, QGuiApplication, QQmlApplicationEngine, QUrl};

const DRIVER: &str = include_str!("spike.qml");

fn main() {
    if std::env::args().len() != 3 {
        eprintln!("usage: hyperbox-html-spike <card|thread|text> <messages>");
        std::process::exit(64);
    }
    // SAFETY: no other thread exists yet.
    unsafe {
        hyperbox::configure_rendering();
        std::env::set_var("QT_FORCE_STDERR_LOGGING", "1");
    }
    webengine::ffi::hyperbox_init_webengine();
    hyperbox::init();
    let mut app = QGuiApplication::new();
    hyperbox_ui::register_fonts();
    let mut engine = QQmlApplicationEngine::new();
    if let Some(engine) = engine.as_mut() {
        engine.load_data(
            &QByteArray::from(DRIVER),
            &QUrl::from("qrc:/hyperbox-html-spike/spike.qml"),
        );
    }
    if let Some(app) = app.as_mut() {
        std::process::exit(app.exec());
    }
}
