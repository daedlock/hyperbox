//! `Tray`: the tray icon, a QML singleton. Main.qml starts it with the translated words
//! and handles its signals: a click shows or hides the window, and the menu opens the window,
//! starts a new message or quits. `available` is true while the desktop shows the icon; the
//! window then hides on close, because the tray can always bring it back. `setIcon` sets the
//! glyph: mail waits or inbox clear, white or black for a bar that takes pixmaps only.
//!
//! The icon's form is the platform's [`TrayBackend`] (`Platform::tray`): a StatusNotifierItem
//! on Linux (`platform::linux::tray`); on macOS the menu bar item (`platform::macos::menubar`),
//! whose menu's first line is the inbox state (`setStatus`), with the new-mail count on the Dock
//! icon (`setBadge`); nothing elsewhere.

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
        fn set_badge(self: Pin<&mut Tray>, count: i32);
        /// The inbox state in words, for a platform whose item has a menu line and a spoken
        /// description for it (macOS): "3 new in Unified Inbox", "Inbox clear".
        #[qinvokable]
        #[cxx_name = "setStatus"]
        fn set_status(self: Pin<&mut Tray>, state: &QString, description: &QString);
        /// Shows or hides the icon, for a platform where the person chooses (macOS).
        #[qinvokable]
        #[cxx_name = "setShown"]
        fn set_shown(self: Pin<&mut Tray>, shown: bool);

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

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::QString;

/// What the icon shows. The glyph is the status: paper inside the box while mail waits, an empty
/// opening when the inbox is clear (Hyperbox Brand hand-off, "Glyphs for top bars, trays and
/// panels").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Icon {
    pub mail_waits: bool,
    /// The desktop prefers dark: a bar that takes pixmaps only gets the white glyph then, and the
    /// black one on a light desktop.
    pub dark: bool,
}

/// The words in the item, in the person's language (QML translates them).
#[derive(Clone, Debug)]
pub struct Words {
    pub title: String,
    pub open: String,
    pub compose: String,
    pub quit: String,
}

/// What the person chose in the item; the Tray signals it to QML.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// A click on the icon: show the window, or hide it when it shows.
    Toggle,
    Open,
    Compose,
    Quit,
    /// The person removed the item from the bar themselves.
    Removed,
}

/// The icon's form on one platform. Every method runs on the GUI thread; a backend that talks
/// to the desktop off it (over D-Bus) does so on its own task and comes back through the
/// Tray's thread handle. A method with a body is what a platform without that part does.
pub trait TrayBackend {
    /// Shows the item. `tray` is the Qt object's thread: the backend sends the person's choices
    /// to it ([`qobject::Tray::chose`]) and, when the item shows later than this call, says so
    /// ([`qobject::Tray::set_available`]). Returns whether the item shows now.
    fn start(&mut self, tray: CxxQtThread<qobject::Tray>, words: Words, icon: Icon) -> bool;

    fn set_icon(&mut self, icon: Icon);

    /// The new-mail count on the app icon, where the platform has one (the Dock).
    fn set_badge(&mut self, _count: u32) {}

    /// The inbox state in words, where the item has a menu line and a spoken description.
    fn set_status(&mut self, _state: &QString, _description: &QString) {}

    /// Shows or hides the item, where the person chooses (elsewhere the desktop's panel does).
    fn set_shown(&mut self, _shown: bool) {}
}

/// No tray on this platform: `available` stays false.
pub struct NoTray;

impl TrayBackend for NoTray {
    fn start(&mut self, _tray: CxxQtThread<qobject::Tray>, _words: Words, _icon: Icon) -> bool {
        false
    }

    fn set_icon(&mut self, _icon: Icon) {}
}

pub struct TrayRust {
    available: bool,
    started: bool,
    icon: Icon,
    backend: Box<dyn TrayBackend>,
}

impl Default for TrayRust {
    fn default() -> Self {
        Self {
            available: false,
            started: false,
            icon: Icon::default(),
            backend: crate::platform::current().tray(),
        }
    }
}

impl qobject::Tray {
    fn start(
        mut self: Pin<&mut Self>,
        title: &QString,
        open: &QString,
        compose: &QString,
        quit: &QString,
    ) {
        if self.started {
            return;
        }
        self.as_mut().rust_mut().started = true;
        let words = Words {
            title: title.to_string(),
            open: open.to_string(),
            compose: compose.to_string(),
            quit: quit.to_string(),
        };
        let (thread, icon) = (self.qt_thread(), self.icon);
        if self.as_mut().rust_mut().backend.start(thread, words, icon) {
            self.set_available();
        }
    }

    fn set_icon(mut self: Pin<&mut Self>, mail_waits: bool, dark: bool) {
        let icon = Icon { mail_waits, dark };
        if self.icon == icon {
            return;
        }
        self.as_mut().rust_mut().icon = icon;
        self.as_mut().rust_mut().backend.set_icon(icon);
    }

    fn set_badge(mut self: Pin<&mut Self>, count: i32) {
        self.as_mut()
            .rust_mut()
            .backend
            .set_badge(count.max(0) as u32);
    }

    fn set_status(mut self: Pin<&mut Self>, state: &QString, description: &QString) {
        self.as_mut()
            .rust_mut()
            .backend
            .set_status(state, description);
    }

    fn set_shown(mut self: Pin<&mut Self>, shown: bool) {
        self.as_mut().rust_mut().backend.set_shown(shown);
    }

    /// The desktop shows the item.
    pub fn set_available(mut self: Pin<&mut Self>) {
        if self.available {
            return;
        }
        self.as_mut().rust_mut().available = true;
        self.as_mut().available_changed();
    }

    /// A choice in the item, as the signal Main.qml handles.
    pub fn chose(self: Pin<&mut Self>, action: Action) {
        match action {
            Action::Toggle => self.clicked(),
            Action::Open => self.open_requested(),
            Action::Compose => self.compose_requested(),
            Action::Quit => self.quit_requested(),
            Action::Removed => self.removed(),
        }
    }
}
