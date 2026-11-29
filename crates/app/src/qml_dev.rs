//! QML live preview with Qt's `qmlpreview` tool (HB-111). Debug builds only: `qmlpreview` starts
//! the app with `-qmljsdebugger=…`, and then the app reads its QML from the source folders, so an
//! edited file shows in the running app without a build. Run `qmlpreview target/debug/hyperbox --demo`.

use std::path::Path;

use cxx_qt_lib::{QQmlApplicationEngine, QString};

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qqmlapplicationengine.h");
        type QQmlApplicationEngine = cxx_qt_lib::QQmlApplicationEngine;
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;

        include!("qml_dev.h");
        fn hyperbox_app_enable_qml_debugging();
        fn hyperbox_app_load_qml_from_source(
            engine: Pin<&mut QQmlApplicationEngine>,
            app_dir: &QString,
            ui_dir: &QString,
        );
    }
}

/// True when `qmlpreview` (or another QML debug client) started this debug build.
pub fn requested() -> bool {
    cfg!(debug_assertions) && std::env::args().any(|a| a.starts_with("-qmljsdebugger="))
}

/// True when this debug build reads its QML from the source tree: under `qmlpreview`, or with
/// `HYPERBOX_QML_SOURCE=1`. A QML edit then needs a restart, not a cargo build (a QML change
/// reruns qmlcachegen on every file of the module).
pub fn from_source() -> bool {
    requested()
        || cfg!(debug_assertions)
            && hyperbox_core::env::var_os("HYPERBOX_QML_SOURCE").is_some_and(|v| v == "1")
}

/// Lets Qt start the debug services that `-qmljsdebugger` names. Call before the
/// QGuiApplication exists.
pub fn enable_debugging() {
    ffi::hyperbox_app_enable_qml_debugging();
}

/// Makes `engine` read the QML of `Hyperbox` and `Hyperbox.Ui` from this source tree. Call before
/// the engine loads anything.
pub fn load_qml_from_source(engine: std::pin::Pin<&mut QQmlApplicationEngine>) {
    let app = Path::new(env!("CARGO_MANIFEST_DIR"));
    let ui = app.with_file_name("ui");
    ffi::hyperbox_app_load_qml_from_source(
        engine,
        &QString::from(app.to_string_lossy().as_ref()),
        &QString::from(ui.to_string_lossy().as_ref()),
    );
}
