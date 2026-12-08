//! macOS: Qt's Cocoa theme (native dialogs and menus), the Dock badge and the menu bar item in
//! place of a tray, the background priority class.

use super::Platform;
use crate::tray::TrayBackend;

pub mod dock;
// The bridge file sits in `src/`: the cxx-qt build wants every bridge file in one folder.
#[path = "../macos_ffi.rs"]
mod macos_ffi;
pub mod menubar;

use macos_ffi::ffi;

pub struct MacOS;

/// A link the system opened with this running Hyperbox (a `mailto:` link through Launch
/// Services, `instance.cpp`). A `mailto:` link starts a new message; another link shows the
/// window.
///
/// # Safety
/// `link` is a valid NUL-terminated string (`instance.cpp` passes a `QByteArray`'s data).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hyperbox_app_open_link(link: *const std::ffi::c_char) {
    use hyperbox_desktop::launch::Launch;
    // SAFETY: the caller promises a valid NUL-terminated string.
    let link = unsafe { std::ffi::CStr::from_ptr(link) }.to_string_lossy();
    crate::instance::launch("", &Launch::of_links([link.as_ref()]));
}

impl Platform for MacOS {
    fn qt_platform_theme(&self) -> Option<&'static str> {
        None
    }

    /// The menu bar item (`menubar`), with the new-mail count on the Dock icon (`dock`); a
    /// click on the Dock icon brings the window back.
    fn tray(&self) -> Box<dyn TrayBackend> {
        Box::new(menubar::MenuBarItem::default())
    }

    /// Settings › General › Show Hyperbox in the menu bar.
    fn tray_optional(&self) -> bool {
        true
    }

    fn install_label(&self) -> &'static str {
        "macOS app"
    }

    fn mail_apps_os(&self) -> Option<hyperbox_migrate::Os> {
        Some(hyperbox_migrate::Os::MacOs)
    }

    /// Apple Mail's folders need Full Disk Access; Hyperbox asks for it here and never works
    /// around it (docs/adr/0027).
    fn open_disk_access_settings(&self) {
        const PANE: &str =
            "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles";
        match std::process::Command::new("/usr/bin/open")
            .arg(PANE)
            .spawn()
        {
            // Waited for on its own thread: `open` ends at once, and the GUI thread never waits.
            Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
            Err(e) => log::warn!("the Full Disk Access settings did not open: {e}"),
        }
    }

    /// Cocoa draws the menu bar at the top of the screen (MacMenuBar).
    fn native_menu_bar(&self) -> bool {
        true
    }

    fn compose_word(&self) -> &'static str {
        "New Message"
    }

    /// AppKit must know the process as an application, or the notification center answers
    /// "Notifications are not allowed" and never asks the person (`dock`).
    fn prepare_process(&self) {
        dock::register_with_appkit();
    }

    /// macOS clears an app's notifications when it quits: stay long enough to see it.
    fn notification_linger(&self) -> std::time::Duration {
        std::time::Duration::from_secs(4)
    }

    /// Qt's Quit event, sent here: Qt's own quit goes through `[NSApp terminate:]`, which AppKit
    /// brings back as a new request to the delegate in menubar.mm.
    fn quit(&self) {
        ffi::hyperbox_app_quit();
    }

    fn cancel_quit(&self) {
        ffi::hyperbox_app_cancel_quit();
    }

    fn ended(&self) {
        ffi::hyperbox_app_answer_quit();
    }

    /// The background class (CPU and I/O), for the calling thread.
    fn lower_priority(&self) {
        // SAFETY: a plain call for the calling thread.
        unsafe {
            libc::setpriority(libc::PRIO_DARWIN_THREAD, 0, libc::PRIO_DARWIN_BG);
        }
    }
}
