//! The macOS desktop: the appearance from the user defaults, Low Power Mode, `open` for files.
//! The notifier and the login item are in `notifications::macos`. No Qt, no AppKit: everything
//! here runs off the GUI thread.

pub mod appearance;
pub mod network;
pub mod open;
pub mod power;
