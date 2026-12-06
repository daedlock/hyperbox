//! The system checks of Settings › General on macOS (`SystemSetup`): what the system allows
//! Hyperbox, read through `hyperbox_desktop::macos::system`.

use hyperbox_desktop::macos::system::{self, Login, Notifications, Page};

use crate::system_setup::{Reading, SystemChecks};

pub struct MacChecks;

impl SystemChecks for MacChecks {
    fn read(&self) -> Reading {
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

    fn ask_notifications(&self) {
        system::ask_notifications();
    }

    fn make_default_mail(&self) {
        if let Err(reason) = system::make_mail_handler() {
            log::warn!("Hyperbox is not the default email app: {reason}");
        }
    }

    fn open_settings(&self, check: &str) {
        let page = match check {
            "notifications" | "badge" => Page::Notifications,
            "login" => Page::LoginItems,
            "tray" => Page::MenuBar,
            _ => return,
        };
        system::open_settings(page);
    }
}
