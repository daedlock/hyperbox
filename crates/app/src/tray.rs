//! `Tray`: the tray icon, a QML singleton. Main.qml starts it with the translated words
//! and handles its signals: a click shows or hides the window, and the menu opens the window,
//! starts a new message or quits. `available` is true while the desktop shows the icon; the
//! window then hides on close, because the tray can always bring it back. `setIcon` sets the
//! glyph: mail waits or inbox clear, white or black for a bar that takes pixmaps only.
//! macOS has no tray: `available` stays false, and `setBadge` shows the new-mail count on the
//! Dock icon instead (`dock.rs`).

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

        /// A click on the icon.
        #[qsignal]
        fn clicked(self: Pin<&mut Tray>);
        #[qsignal]
        #[cxx_name = "openRequested"]
        fn open_requested(self: Pin<&mut Tray>);
        #[qsignal]
        #[cxx_name = "composeRequested"]
        fn compose_requested(self: Pin<&mut Tray>);
        #[qsignal]
        #[cxx_name = "quitRequested"]
        fn quit_requested(self: Pin<&mut Tray>);
    }
    impl cxx_qt::Threading for Tray {}
}

use std::pin::Pin;

#[cfg(target_os = "linux")]
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
#[cfg(target_os = "linux")]
use hyperbox_desktop::tray::{TrayAction, TrayIcon, TrayText};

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

/// No tray on this platform: `available` stays false.
#[cfg(not(target_os = "linux"))]
#[derive(Default)]
pub struct TrayRust {
    available: bool,
}

#[cfg(not(target_os = "linux"))]
impl qobject::Tray {
    fn start(self: Pin<&mut Self>, _: &QString, _: &QString, _: &QString, _: &QString) {}

    fn set_icon(self: Pin<&mut Self>, _mail_waits: bool, _dark: bool) {}

    fn set_badge(&self, count: i32) {
        #[cfg(target_os = "macos")]
        crate::dock::set_badge(count.max(0) as u32);
    }
}

#[cfg(target_os = "linux")]
impl qobject::Tray {
    /// The tray glyph is the badge on Linux.
    fn set_badge(&self, _count: i32) {}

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
