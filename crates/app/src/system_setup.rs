//! `SystemSetup`: what the desktop allows Hyperbox, for Settings: the default email app, the login
//! item, notifications, the badge and the tray icon. Each check has one state, the same words on
//! every platform; a platform reads what it can (`hyperbox_desktop::system`) and the rest stays
//! `unsupported`, which Settings does not show:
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
        // The system has a notification settings page that Hyperbox can open (`openSettings`);
        // a desktop without one gets no button.
        #[qproperty(bool, opens_settings, READ, CONSTANT, cxx_name = "opensSettings")]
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
use hyperbox_desktop::system::{self, Badge, Login, MailHandler, Notifications, Page, State};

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
    opens_settings: bool,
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
            tray_optional: crate::platform::current().tray_optional(),
            opens_settings: system::has_settings_page(Page::Notifications),
        }
    }
}

/// One read of every check, in Settings' words, made off the GUI thread.
pub struct Reading {
    pub default_mail: &'static str,
    pub mail_handler: String,
    pub login: &'static str,
    pub login_item: bool,
    pub notifications: &'static str,
    pub banners_off: bool,
    pub badge: &'static str,
    pub tray: &'static str,
}

impl From<State> for Reading {
    fn from(state: State) -> Self {
        let notifications = state.notifications;
        let allowed = notifications == Some(Notifications::On);
        Self {
            default_mail: match state.mail {
                None => UNSUPPORTED,
                Some(MailHandler::Hyperbox) => "ok",
                Some(MailHandler::Other(_)) => "needsYou",
            },
            mail_handler: match state.mail {
                Some(MailHandler::Other(name)) => name,
                _ => String::new(),
            },
            login: match state.login {
                None => UNSUPPORTED,
                Some(Login::Approval) => "needsYou",
                Some(Login::On | Login::Off) => "ok",
            },
            login_item: matches!(state.login, Some(Login::On | Login::Approval)),
            notifications: match notifications {
                None => UNSUPPORTED,
                Some(Notifications::Unknown) => "unknown",
                Some(Notifications::Unasked) => "unasked",
                Some(Notifications::On) => "ok",
                Some(Notifications::Quiet | Notifications::Off) => "needsYou",
            },
            banners_off: notifications == Some(Notifications::Quiet),
            // The badge depends on notifications: Settings dims it until they are allowed.
            badge: match state.badge {
                None => UNSUPPORTED,
                Some(_) if !allowed => "unknown",
                Some(Badge::On) => "ok",
                Some(Badge::Off) => "needsYou",
                Some(Badge::Unknown) => "unknown",
            },
            // Where the person chooses whether the item shows (the macOS menu bar), the system
            // does not tell an app whether it hides the item; elsewhere the panel decides.
            tray: if crate::platform::current().tray_optional() {
                "unknown"
            } else {
                UNSUPPORTED
            },
        }
    }
}

fn page(check: &str) -> Option<Page> {
    match check {
        "notifications" | "badge" => Some(Page::Notifications),
        "login" => Some(Page::LoginItems),
        "tray" => Some(Page::MenuBar),
        _ => None,
    }
}

impl qobject::SystemSetup {
    fn refresh(self: Pin<&mut Self>) {
        self.read_after(|| {});
    }

    fn ask_notifications(self: Pin<&mut Self>) {
        self.read_after(system::ask_notifications);
    }

    fn make_default_mail(self: Pin<&mut Self>) {
        self.read_after(|| {
            if let Err(reason) = system::make_mail_handler() {
                log::warn!("Hyperbox is not the default email app: {reason}");
            }
        });
    }

    fn open_settings(&self, check: &QString) {
        if let Some(page) = page(&check.to_string()) {
            system::open_settings(page);
        }
    }

    /// Runs `first` (a prompt that waits for the person, or nothing), then reads and applies.
    fn read_after(self: Pin<&mut Self>, first: impl FnOnce() + Send + 'static) {
        let qt_thread = self.qt_thread();
        std::thread::spawn(move || {
            first();
            let reading = Reading::from(system::read());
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
