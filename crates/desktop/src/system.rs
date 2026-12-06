//! What the system allows Hyperbox, for Settings › General and › Notifications: the default
//! email app, the login item, notifications and the badge. Each system reads what it can
//! (`system/linux.rs`, `system/macos.rs`) and leaves the rest `None`, which Settings does not
//! show; for each check the system can open its own settings page, or ask the person.
//!
//! Every function blocks (D-Bus, processes, the notification center): call it off the GUI
//! thread. No Qt.

use crate::system_impl as imp;

/// What the system allows, one read. A field is `None` where this system has no such check.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct State {
    /// The app that opens `mailto:` links.
    pub mail: Option<MailHandler>,
    /// Start at login.
    pub login: Option<Login>,
    /// Banners for new mail.
    pub notifications: Option<Notifications>,
    /// The new-mail count on the app icon.
    pub badge: Option<Badge>,
}

/// The app that opens `mailto:` links.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MailHandler {
    Hyperbox,
    /// Another app, by its name; empty when the system names no app.
    Other(String),
}

/// The login item (macOS: System Settings › General › Login Items; Linux: the autostart entry
/// the Background portal writes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Login {
    Off,
    On,
    /// Registered, but the system runs it only after the person allows it in Login Items.
    Approval,
}

/// The notification permission as the person sees it in the system's settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notifications {
    /// The system did not say: a bare macOS binary has no notification center, or the center
    /// did not answer.
    Unknown,
    /// The system has not asked the person yet.
    Unasked,
    /// Allowed, with banners or alerts.
    On,
    /// Allowed, but with no banners: notifications go only to the system's notification list.
    Quiet,
    /// Not allowed, or no notification service runs.
    Off,
}

/// The badge on the app icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Badge {
    Unknown,
    On,
    Off,
}

/// A page of the system's settings that Hyperbox opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// Notifications for Hyperbox (and its badge).
    Notifications,
    /// Where the person approves the login item.
    LoginItems,
    /// Where the system can hide an app's menu bar item.
    MenuBar,
}

/// Reads every check.
pub fn read() -> State {
    imp::read()
}

/// Shows the system's own prompt for notifications and returns when the person answered.
pub fn ask_notifications() {
    imp::ask_notifications()
}

/// Makes Hyperbox open `mailto:` links; the system may ask the person first.
pub fn make_mail_handler() -> Result<(), String> {
    imp::make_mail_handler()
}

/// Whether this system has a settings page for `page` that Hyperbox can open; Settings shows
/// the button only then.
pub fn has_settings_page(page: Page) -> bool {
    imp::has_settings_page(page)
}

/// Opens `page` in the system's settings, where this system has one for it.
pub fn open_settings(page: Page) {
    imp::open_settings(page)
}
