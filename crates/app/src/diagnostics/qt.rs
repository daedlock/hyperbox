//! Qt's messages in the app's log: Qt and QML (binding errors, TypeErrors) warnings. Without this
//! they went only to the journal, and the log file had nothing about a broken page. The target is
//! `qt`, so `RUST_LOG=qt=debug` shows Qt's debug lines.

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
    // A QML warning or error in one of Hyperbox's own files is counted for the usage report
    // (docs/adr/0026): its file name and line only, never the message.
    // This runs for every Qt message: the cheap checks go first, and only a message of ours
    // allocates (the file name).
    if level <= Level::Warn
        && hyperbox_analytics::global().is_some_and(|a| a.enabled())
        && let Some((file, line)) = qml_place(&text)
    {
        hyperbox_analytics::count(hyperbox_analytics::Count::QmlError { file, line });
    }
    if category == "default" {
        log(format_args!("{text}"));
    } else {
        log(format_args!("{category}: {text}"));
    }
}

/// The file and line a QML message starts with (`qrc:/qt/qml/Hyperbox/qml/ListPane.qml:120:5: …`),
/// when the file is one of Hyperbox's.
fn qml_place(text: &str) -> Option<(hyperbox_analytics::QmlFile, u32)> {
    let end = text.find(".qml:")? + ".qml".len();
    let (url, rest) = (&text[..end], &text[end + 1..]);
    let ours =
        url.contains("/Hyperbox/") || url.contains("/crates/app/") || url.contains("/crates/ui/");
    if !ours {
        return None;
    }
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let line = rest[..digits].parse().ok()?;
    Some((hyperbox_analytics::QmlFile::of(url)?, line))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_qml_message_gives_its_file_and_line_when_the_file_is_ours() {
        let (file, line) =
            qml_place("qrc:/qt/qml/Hyperbox/qml/ListPane.qml:120:5: TypeError: x").unwrap();
        assert_eq!((file.as_str(), line), ("ListPane.qml", 120));
        let (file, line) = qml_place(
            "file:///home/me/hb/crates/ui/qml/Hyperbox/Ui/Select.qml:9: Unable to assign",
        )
        .unwrap();
        assert_eq!((file.as_str(), line), ("Select.qml", 9));
        assert!(
            qml_place("qrc:/qt-project.org/imports/QtQuick/Controls/Button.qml:3: x").is_none()
        );
        assert!(qml_place("a plain message").is_none());
    }
}
