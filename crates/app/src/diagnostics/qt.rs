//! Qt's messages in the app's log: Qt, QML (binding errors, TypeErrors), Qt WebEngine and
//! Chromium warnings. Without this they went only to the journal, and the log file had nothing
//! about a broken page or a frozen web view. The target is `qt`, so `RUST_LOG=qt=debug` shows
//! Qt's debug lines.

use std::ffi::{CStr, c_char, c_int};

use log::{Level, Record};

unsafe extern "C" {
    fn hyperbox_app_install_qt_log();
}

/// Sends Qt's messages to the logger from now on.
pub fn install() {
    // SAFETY: Qt's message handler can be set at any time, from any thread.
    unsafe { hyperbox_app_install_qt_log() };
}

/// Called by Qt's message handler (cpp/diagnostics.cpp) on the thread that sent the message.
#[unsafe(no_mangle)]
extern "C" fn hyperbox_qt_message(level: c_int, category: *const c_char, text: *const c_char) {
    let level = match level {
        0 => Level::Debug,
        1 => Level::Info,
        2 => Level::Warn,
        _ => Level::Error,
    };
    // SAFETY: the handler passes two NUL-terminated strings that live during the call.
    let (category, text) = unsafe {
        (
            CStr::from_ptr(category).to_string_lossy(),
            CStr::from_ptr(text).to_string_lossy(),
        )
    };
    let log = |line: std::fmt::Arguments| {
        log::logger().log(
            &Record::builder()
                .level(level)
                .target("qt")
                .args(line)
                .build(),
        );
    };
    if category == "default" {
        log(format_args!("{text}"));
    } else {
        log(format_args!("{category}: {text}"));
    }
}
