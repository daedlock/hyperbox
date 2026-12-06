//! `SystemSetup`: what the desktop allows Hyperbox, for Settings: the default email app, the login
//! item, notifications, the badge and the tray icon. Each check has one state, the same words on
//! every platform; a platform reads what it can (`hyperbox_desktop::macos::system` on macOS) and
//! the rest stays `unsupported`, which Settings does not show:
//! - `ok`: the system does what the person chose.
//! - `needsYou`: the person must act (allow, approve, choose Hyperbox); the row says how.
//! - `unasked`: the system has not asked the person yet; Hyperbox can ask.
//! - `unknown`: the system does not tell apps (macOS hides menu bar items without a word).
//! - `unsupported`: this platform has no such check.
//!
//! A QML singleton. Settings calls `refresh` when it opens and each time the window comes to the
//! front, so a row changes as soon as the person comes back from the system's settings.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        // Hyperbox opens `mailto:` links.
        #[qproperty(QString, default_mail, READ, NOTIFY, cxx_name = "defaultMail")]
        // The app that opens them now; empty when none does or the system does not say.
        #[qproperty(QString, mail_handler, READ, NOTIFY, cxx_name = "mailHandler")]
        // The login item runs: `needsYou` while the system waits for the person's approval.
        #[qproperty(QString, login, READ, NOTIFY)]
        // Hyperbox is in the system's login items (on, or waiting for approval); read where
        // `login` is not `unsupported`. The person can remove it there: Settings follows.
        #[qproperty(bool, login_item, READ, NOTIFY, cxx_name = "loginItem")]
        #[qproperty(QString, notifications, READ, NOTIFY)]
        // Notifications are allowed, but the system shows no banners for Hyperbox (`needsYou`).
        #[qproperty(bool, banners_off, READ, NOTIFY, cxx_name = "bannersOff")]
        // The new-mail count on the app icon (the Dock).
        #[qproperty(QString, badge, READ, NOTIFY)]
        // The tray or menu bar icon shows.
        #[qproperty(QString, tray, READ, NOTIFY)]
        // The person chooses whether the icon shows (the macOS menu bar).
        #[qproperty(bool, tray_optional, READ, CONSTANT, cxx_name = "trayOptional")]
        type SystemSetup = super::SystemSetupRust;

        /// Reads every state again, off the GUI thread.
        #[qinvokable]
        fn refresh(self: Pin<&mut SystemSetup>);
        /// Shows the system's own prompt for notifications, then reads again.
        #[qinvokable]
        #[cxx_name = "askNotifications"]
        fn ask_notifications(self: Pin<&mut SystemSetup>);
        /// Makes Hyperbox open email links (the system may ask the person), then reads again.
        #[qinvokable]
        #[cxx_name = "makeDefaultMail"]
        fn make_default_mail(self: Pin<&mut SystemSetup>);
        /// Opens the system's settings page for a check: `notifications` (and the badge),
        /// `login` or `tray`.
        #[qinvokable]
        #[cxx_name = "openSettings"]
        fn open_settings(self: &SystemSetup, check: &QString);
    }
    impl cxx_qt::Threading for SystemSetup {}
}

use std::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;

const UNSUPPORTED: &str = "unsupported";

pub struct SystemSetupRust {
    default_mail: QString,
    mail_handler: QString,
    login: QString,
    login_item: bool,
    notifications: QString,
    banners_off: bool,
    badge: QString,
    tray: QString,
    tray_optional: bool,
}

impl Default for SystemSetupRust {
    fn default() -> Self {
        let unsupported = QString::from(UNSUPPORTED);
        Self {
            default_mail: unsupported.clone(),
            mail_handler: QString::default(),
            login: unsupported.clone(),
            login_item: false,
            notifications: unsupported.clone(),
            banners_off: false,
            badge: unsupported.clone(),
            tray: unsupported,
            tray_optional: cfg!(target_os = "macos"),
        }
    }
}

/// One read of every check, made off the GUI thread.
struct Reading {
    default_mail: &'static str,
    mail_handler: String,
    login: &'static str,
    login_item: bool,
    notifications: &'static str,
    banners_off: bool,
    badge: &'static str,
    tray: &'static str,
}

#[cfg(target_os = "macos")]
mod platform {
    use hyperbox_desktop::macos::system::{self, Login, Notifications, Page};

    use super::Reading;

    pub fn read() -> Reading {
        let state = system::notifications();
        let login = system::login();
        let (mail_handler, ours) = system::mail_handler().unwrap_or_default();
        let allowed = state.is_some_and(|s| matches!(s.notifications, Notifications::On));
        Reading {
            default_mail: if ours { "ok" } else { "needsYou" },
            mail_handler,
            login: match login {
                Login::Approval => "needsYou",
                Login::On | Login::Off => "ok",
            },
            login_item: matches!(login, Login::On | Login::Approval),
            notifications: match state.map(|s| s.notifications) {
                Some(Notifications::Unasked) => "unasked",
                Some(Notifications::On) => "ok",
                Some(Notifications::Quiet | Notifications::Off) => "needsYou",
                // A bare binary has no notification center, or the center did not answer.
                None => "unknown",
            },
            banners_off: state.is_some_and(|s| s.notifications == Notifications::Quiet),
            // The badge depends on notifications: Settings dims it until they are allowed.
            badge: match state {
                Some(_) if !allowed => "unknown",
                Some(s) if s.badge => "ok",
                Some(_) => "needsYou",
                None => "unknown",
            },
            // macOS does not tell an app whether System Settings › Menu Bar hides its item.
            tray: "unknown",
        }
    }

    pub fn ask_notifications() {
        system::ask_notifications();
    }

    pub fn make_default_mail() {
        if let Err(reason) = system::make_mail_handler() {
            log::warn!("Hyperbox is not the default email app: {reason}");
        }
    }

    pub fn open_settings(check: &str) {
        let page = match check {
            "notifications" | "badge" => Page::Notifications,
            "login" => Page::LoginItems,
            "tray" => Page::MenuBar,
            _ => return,
        };
        system::open_settings(page);
    }
}

/// No checks yet on this platform: every one stays `unsupported`.
#[cfg(not(target_os = "macos"))]
mod platform {
    use super::{Reading, UNSUPPORTED};

    pub fn read() -> Reading {
        Reading {
            default_mail: UNSUPPORTED,
            mail_handler: String::new(),
            login: UNSUPPORTED,
            login_item: false,
            notifications: UNSUPPORTED,
            banners_off: false,
            badge: UNSUPPORTED,
            tray: UNSUPPORTED,
        }
    }

    pub fn ask_notifications() {}
    pub fn make_default_mail() {}
    pub fn open_settings(_check: &str) {}
}

impl qobject::SystemSetup {
    fn refresh(self: Pin<&mut Self>) {
        self.read_after(|| {});
    }

    fn ask_notifications(self: Pin<&mut Self>) {
        self.read_after(platform::ask_notifications);
    }

    fn make_default_mail(self: Pin<&mut Self>) {
        self.read_after(platform::make_default_mail);
    }

    fn open_settings(&self, check: &QString) {
        platform::open_settings(&check.to_string());
    }

    /// Runs `first` (a prompt that waits for the person, or nothing), then reads and applies.
    fn read_after(self: Pin<&mut Self>, first: fn()) {
        let qt_thread = self.qt_thread();
        std::thread::spawn(move || {
            first();
            let reading = platform::read();
            let _ = qt_thread.queue(move |object| object.apply(reading));
        });
    }

    fn apply(mut self: Pin<&mut Self>, reading: Reading) {
        macro_rules! set {
            ($field:ident, $changed:ident, $value:expr) => {
                let value = $value;
                if self.$field != value {
                    self.as_mut().rust_mut().$field = value;
                    self.as_mut().$changed();
                }
            };
        }
        set!(
            default_mail,
            default_mail_changed,
            QString::from(reading.default_mail)
        );
        set!(
            mail_handler,
            mail_handler_changed,
            QString::from(reading.mail_handler.as_str())
        );
        set!(login_item, login_item_changed, reading.login_item);
        set!(login, login_changed, QString::from(reading.login));
        set!(
            notifications,
            notifications_changed,
            QString::from(reading.notifications)
        );
        set!(banners_off, banners_off_changed, reading.banners_off);
        set!(badge, badge_changed, QString::from(reading.badge));
        set!(tray, tray_changed, QString::from(reading.tray));
    }
}
