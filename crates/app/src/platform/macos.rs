//! macOS: Qt's Cocoa theme (native dialogs and menus), the Dock badge and the menu bar item in
//! place of a tray, the background priority class.

use super::Platform;
use crate::system_setup::SystemChecks;

pub mod dock;
// The bridge file sits in `src/`: the cxx-qt build wants every bridge file in one folder.
#[path = "../macos_ffi.rs"]
mod macos_ffi;
pub mod menubar;
mod system;

use macos_ffi::ffi;

pub struct MacOS;

impl Platform for MacOS {
    fn qt_platform_theme(&self) -> Option<&'static str> {
        None
    }

    /// No tray: the Dock shows the app and its unread badge (`dock`), and a click on the Dock
    /// icon brings the window back. The menu bar item (`menubar`) is the Tray object's form here.
    fn has_tray(&self) -> bool {
        false
    }

    /// Settings › General › Show Hyperbox in the menu bar.
    fn tray_optional(&self) -> bool {
        true
    }

    fn install_label(&self) -> &'static str {
        "macOS app"
    }

    /// The DMG's bundle, with its updater beside the binary (`packaging/macos/build.sh`).
    fn release_package(&self) -> bool {
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.join("UpdateMac").is_file()))
            .unwrap_or(false)
    }

    fn compose_word(&self) -> &'static str {
        "New Message"
    }

    /// The product name and version (`sw_vers`).
    fn system_name(&self) -> String {
        let version = std::process::Command::new("/usr/bin/sw_vers")
            .arg("-productVersion")
            .output()
            .ok()
            .filter(|out| out.status.success())
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned());
        match version {
            Some(version) => format!("macOS {version}"),
            None => "macOS".into(),
        }
    }

    fn system_checks(&self) -> Option<&'static dyn SystemChecks> {
        Some(&system::MacChecks)
    }

    /// The background class (CPU and I/O), for the calling thread.
    fn lower_priority(&self) {
        // SAFETY: a plain call for the calling thread.
        unsafe {
            libc::setpriority(libc::PRIO_DARWIN_THREAD, 0, libc::PRIO_DARWIN_BG);
        }
    }
}
