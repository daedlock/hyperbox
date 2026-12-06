//! `Tray`: the tray icon, a QML singleton. Main.qml starts it with the translated words
//! and handles its signals: a click shows or hides the window, and the menu opens the window,
//! starts a new message or quits. `available` is true while the desktop shows the icon; the
//! window then hides on close, because the tray can always bring it back. `setIcon` sets the
//! glyph: mail waits or inbox clear, white or black for a bar that takes pixmaps only.
//! On macOS the tray is the menu bar item (`menubar.rs`): the same glyph as a template image, and a
//! menu whose first line is the inbox state (`setStatus`); `setBadge` shows the new-mail count on
//! the Dock icon (`dock.rs`).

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
        #[qproperty(bool, available, READ, NOTIFY)]
        type Tray = super::TrayRust;

        #[qinvokable]
        fn start(
            self: Pin<&mut Tray>,
            title: &QString,
            open: &QString,
            compose: &QString,
            quit: &QString,
        );
        #[qinvokable]
        #[cxx_name = "setIcon"]
        fn set_icon(self: Pin<&mut Tray>, mail_waits: bool, dark: bool);
        /// The Unified Inbox's new-mail count, for a platform with a Dock badge (macOS).
        #[qinvokable]
        #[cxx_name = "setBadge"]
        fn set_badge(self: &Tray, count: i32);
        /// The inbox state in words, for a platform whose item has a menu line and a spoken
        /// description for it (macOS): "3 new in Unified Inbox", "Inbox clear".
        #[qinvokable]
        #[cxx_name = "setStatus"]
        fn set_status(self: Pin<&mut Tray>, state: &QString, description: &QString);
        /// Shows or hides the icon, for a platform where the person chooses (macOS).
        #[qinvokable]
        #[cxx_name = "setShown"]
        fn set_shown(self: &Tray, shown: bool);

        /// A click on the icon.
        #[qsignal]
        fn clicked(self: Pin<&mut Tray>);
        #[qsignal]
        #[cxx_name = "openRequested"]
        fn open_requested(self: Pin<&mut Tray>);
        #[qsignal]
        #[cxx_name = "composeRequested"]
        fn compose_requested(self: Pin<&mut Tray>);
        /// The person asked Hyperbox to quit from outside its window: the tray's or the menu
        /// bar item's Quit, or a quit from the system (the Dock menu's Quit on macOS). An
        /// explicit quit: Main ends the app while it runs in the background.
        #[qsignal]
        #[cxx_name = "quitRequested"]
        fn quit_requested(self: Pin<&mut Tray>);
        /// The person removed the icon from the bar themselves (macOS: a Command-drag out).
        #[qsignal]
        fn removed(self: Pin<&mut Tray>);
    }
    impl cxx_qt::Threading for Tray {}
}

use std::pin::Pin;

#[cfg(any(target_os = "linux", target_os = "macos"))]
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
#[cfg(target_os = "linux")]
use hyperbox_desktop::tray::{TrayAction, TrayIcon, TrayText};

#[cfg(target_os = "macos")]
use crate::platform::macos::{dock, menubar};
#[cfg(target_os = "linux")]
use crate::service::service;

#[cfg(target_os = "linux")]
#[derive(Default)]
pub struct TrayRust {
    available: bool,
    started: bool,
    icon: TrayIcon,
    tray: Option<hyperbox_desktop::tray::Tray>,
}

/// The menu bar item's state: shown once it is made.
#[cfg(target_os = "macos")]
#[derive(Default)]
pub struct TrayRust {
    available: bool,
    mail_waits: bool,
    state: QString,
    description: QString,
}

#[cfg(target_os = "macos")]
impl qobject::Tray {
    fn start(
        mut self: Pin<&mut Self>,
        title: &QString,
        open: &QString,
        compose: &QString,
        quit: &QString,
    ) {
        if self.available {
            return;
        }
        menubar::start(self.qt_thread(), title, open, compose, quit);
        self.as_mut().show_menubar();
        self.as_mut().rust_mut().available = true;
        self.as_mut().available_changed();
    }

    fn set_icon(mut self: Pin<&mut Self>, mail_waits: bool, _dark: bool) {
        self.as_mut().rust_mut().mail_waits = mail_waits;
        self.show_menubar();
    }

    fn set_status(mut self: Pin<&mut Self>, state: &QString, description: &QString) {
        self.as_mut().rust_mut().state = state.clone();
        self.as_mut().rust_mut().description = description.clone();
        self.show_menubar();
    }

    fn show_menubar(self: Pin<&mut Self>) {
        if self.available {
            menubar::show(self.mail_waits, &self.state, &self.description);
        }
    }

    fn set_badge(&self, count: i32) {
        dock::set_badge(count.max(0) as u32);
    }

    fn set_shown(&self, shown: bool) {
        menubar::set_visible(shown);
    }
}

/// No tray on this platform: `available` stays false.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
#[derive(Default)]
pub struct TrayRust {
    available: bool,
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
impl qobject::Tray {
    fn start(self: Pin<&mut Self>, _: &QString, _: &QString, _: &QString, _: &QString) {}

    fn set_icon(self: Pin<&mut Self>, _mail_waits: bool, _dark: bool) {}

    fn set_status(self: Pin<&mut Self>, _state: &QString, _description: &QString) {}

    fn set_badge(&self, _count: i32) {}

    fn set_shown(&self, _shown: bool) {}
}

#[cfg(target_os = "linux")]
impl qobject::Tray {
    /// The tray glyph is the badge on Linux.
    fn set_badge(&self, _count: i32) {}

    /// The tray menu has no state line on Linux: the glyph says it.
    fn set_status(self: Pin<&mut Self>, _state: &QString, _description: &QString) {}

    /// The desktop's panel decides on Linux.
    fn set_shown(&self, _shown: bool) {}

    fn start(
        mut self: Pin<&mut Self>,
        title: &QString,
        open: &QString,
        compose: &QString,
        quit: &QString,
    ) {
        if self.started || !crate::platform::current().has_tray() {
            return;
        }
        self.as_mut().rust_mut().started = true;
        let text = TrayText {
            title: title.to_string(),
            open: open.to_string(),
            compose: compose.to_string(),
            quit: quit.to_string(),
        };
        let icon_at_start = self.icon;
        let qt = self.qt_thread();
        let actions = qt.clone();
        service().spawn(async move {
            let tray = hyperbox_desktop::tray::start(text, icon_at_start, move |action| {
                let _ = actions.queue(move |tray| match action {
                    TrayAction::Toggle => tray.clicked(),
                    TrayAction::Open => tray.open_requested(),
                    TrayAction::Compose => tray.compose_requested(),
                    TrayAction::Quit => tray.quit_requested(),
                });
            })
            .await;
            let tray = match tray {
                Ok(tray) => tray,
                Err(e) => {
                    log::warn!("no tray icon: {e}");
                    return;
                }
            };
            let _ = qt.queue(move |mut bridge| {
                // A change while the icon was starting.
                let icon = bridge.icon;
                if icon != icon_at_start {
                    service().spawn(tray.show(icon));
                }
                bridge.as_mut().rust_mut().tray = Some(tray);
                bridge.as_mut().rust_mut().available = true;
                bridge.as_mut().available_changed();
            });
        });
    }

    fn set_icon(mut self: Pin<&mut Self>, mail_waits: bool, dark: bool) {
        let icon = TrayIcon { mail_waits, dark };
        if self.icon == icon {
            return;
        }
        self.as_mut().rust_mut().icon = icon;
        if let Some(tray) = &self.tray {
            service().spawn(tray.show(icon));
        }
    }
}
