//! The Dock badge on macOS: the Unified Inbox's new-mail count on the app icon, as Mail shows
//! its unread count. It stands in for the tray glyph (`hyperbox_desktop::linux::tray`), which macOS does
//! not have. The person can keep Hyperbox out of the Dock while no window is open.

/// Shows `count` on the Dock icon; 0 removes the badge. Call on the GUI thread.
pub fn set_badge(count: u32) {
    let label = if count == 0 {
        String::new()
    } else {
        count.to_string()
    };
    super::ffi::hyperbox_app_set_dock_badge(&cxx_qt_lib::QString::from(&label));
}

/// With `windows_only`, Hyperbox is in the Dock only while one of its windows is open, and while
/// its menu bar item does not show; else it is always there. Call on the GUI thread.
pub fn follow_windows(windows_only: bool) {
    super::ffi::hyperbox_app_dock_follow_windows(windows_only);
}

/// Registers the process with AppKit (no Dock icon) for a run that has no Qt application, such as
/// `--test-notification`: macOS answers a process it does not know as an application with
/// "Notifications are not allowed" and never asks the person. Call on the main thread.
pub fn register_with_appkit() {
    super::ffi::hyperbox_app_register_with_appkit();
}
