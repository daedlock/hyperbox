//! The Hyperbox app library: the QML module `Hyperbox` and the bridge objects it uses.
//! It imports `Hyperbox.Ui` (Theme and the components) from the hyperbox-ui crate.
//! Binaries call [`init`] before they create a QML engine.

pub mod account_setup;
mod agent_settings;
pub mod agents;
pub mod app_info;
#[cfg(target_os = "linux")]
pub mod appimage;
pub mod attachment_files;
pub mod attachment_kind;
mod booking;
mod calendar_week;
pub mod clock;
pub mod commands;
pub mod compose;
pub mod composer;
pub mod desktop_theme;
#[cfg(target_os = "linux")]
pub mod dev_launcher;
pub mod diagnostics;
#[cfg(target_os = "macos")]
pub mod dock;
pub mod fold_rule;
pub mod html;
pub mod install;
pub mod instance;
mod invitation_card;
pub mod keyring;
pub mod mail_service;
pub mod mail_theme;
pub mod mailbox;
pub mod mailboxes;
pub mod memory;
mod menu_actions;
#[cfg(target_os = "macos")]
pub mod menubar;
mod notifications;
mod outbox;
pub mod page_heights;

pub use notifications::{notify_once, send_test_notification};
pub mod plain;
pub mod platform;
pub mod qml_dev;
#[cfg(target_os = "linux")]
pub mod sandbox;
pub mod sender_photo;
pub mod service;
mod spelling;
pub mod startup;
pub mod system_setup;
pub mod themes;
pub mod thread_list_model;
pub mod thread_reader;
pub mod tray;
#[cfg(feature = "updater")]
pub mod updater;
pub mod updates;
pub mod view;
pub mod webengine;
pub mod wheel;

/// Names the app for Qt. The settings do not depend on it: every QtCore `Settings` uses the
/// profile's settings file (`AppInfo.settingsFile`).
pub fn set_identity(app: std::pin::Pin<&mut cxx_qt_lib::QGuiApplication>) {
    use cxx_qt_lib::QString;
    let mut app = app;
    app.as_mut()
        .set_organization_name(&QString::from(hyperbox_core::profile::FOLDER));
    app.as_mut()
        .set_organization_domain(&QString::from(hyperbox_core::DOMAIN));
    app.as_mut()
        .set_application_name(&QString::from(hyperbox_core::profile::FOLDER));
}

/// Names the app for the desktop: the Wayland app ID and X11 class, so the desktop matches the
/// window to the desktop entry and its icon; D-Bus activation uses the same name. Call before the
/// QGuiApplication exists: Qt registers the name with the portal while it starts.
pub fn set_desktop_identity() {
    cxx_qt_lib::QGuiApplication::set_desktop_file_name(&cxx_qt_lib::QString::from(
        hyperbox_desktop::notifications::APP_ID,
    ));
}

/// Asks Qt for the threaded render loop (docs/adr/0004): animations then advance once per display
/// refresh, on any refresh rate. Qt picks the basic loop for some drivers (the Wayland EGL plugin
/// does for NVIDIA), and the basic loop advances animations at a fixed 60 Hz. A loop the user sets
/// with `QSG_RENDER_LOOP` wins.
///
/// # Safety
/// Sets an environment variable: call it before any other thread starts.
pub unsafe fn configure_rendering() {
    if std::env::var_os("QSG_RENDER_LOOP").is_none() {
        // SAFETY: the caller promises that no other thread runs yet.
        unsafe { std::env::set_var("QSG_RENDER_LOOP", "threaded") };
    }
}

/// Sets up Qt WebEngine for the reader's HTML mail (docs/adr/0007). Call before the
/// QGuiApplication exists; the web processes start only when the first HTML message opens.
pub fn init_webengine() {
    webengine::ffi::hyperbox_app_init_webengine();
}

/// Logs wheel events when HYPERBOX_DEBUG_WHEEL is set (docs/adr/0008). Call after the
/// QGuiApplication exists.
pub fn install_wheel_debug() {
    wheel::ffi::hyperbox_app_install_wheel_debug();
}

/// Runs the event loop and returns its exit code. The QML engine and the app
/// object go first, so the windows' render threads and the web views stop before the process
/// ends: ending with them running crashed in the GPU driver (seen with web views).
pub fn exec(
    mut app: cxx::UniquePtr<cxx_qt_lib::QGuiApplication>,
    engine: cxx::UniquePtr<cxx_qt_lib::QQmlApplicationEngine>,
) -> i32 {
    let code = app.as_mut().map_or(1, |app| app.exec());
    drop(engine);
    notifications::finish();
    drop(app);
    code
}

/// Registers this crate's QML module with Qt. Call once, before a QML engine loads anything.
pub fn init() {
    hyperbox_ui::init();
    cxx_qt::init_crate!(hyperbox);
    cxx_qt::init_qml_module!("Hyperbox");
}
