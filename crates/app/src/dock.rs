//! The Dock badge on macOS: the Unified Inbox's new-mail count on the app icon, as Mail shows
//! its unread count. It stands in for the tray glyph (`hyperbox_desktop::tray`), which macOS does
//! not have.

#[cxx_qt::bridge]
pub mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("dock.h");
        fn hyperbox_app_set_dock_badge(label: &QString);
    }
}

/// Shows `count` on the Dock icon; 0 removes the badge. Call on the GUI thread.
pub fn set_badge(count: u32) {
    let label = if count == 0 {
        String::new()
    } else {
        count.to_string()
    };
    ffi::hyperbox_app_set_dock_badge(&cxx_qt_lib::QString::from(&label));
}
