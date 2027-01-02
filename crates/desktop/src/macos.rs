//! The macOS desktop: the appearance from the user defaults, Low Power Mode, `open` for files.
//! The notifier and the login item are in `notifications::macos`; what macOS allows Hyperbox, for
//! Settings, is in `system`. No Qt, and of AppKit only NSWorkspace, which any thread may use:
//! everything here runs off the GUI thread.

pub mod appearance;
pub mod info;
pub mod language;
pub mod network;
pub mod open;
pub mod power;
pub(crate) mod sound;
pub mod system;
