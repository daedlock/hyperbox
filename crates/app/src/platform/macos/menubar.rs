//! The menu bar item on macOS: the brand's depth glyph (paper in the box while mail waits, an
//! empty box when the inbox is clear), the macOS form of the Linux tray (`hyperbox_desktop::tray`).
//! Its menu shows the inbox state, then Open Hyperbox, New Message and Quit Hyperbox; the Dock menu
//! offers New Message too. The person can hide the item in Settings, or drag it out of the menu bar
//! with the Command key, which turns that setting off. A quit from the system (the Dock menu's
//! Quit, AppleScript, a logout) comes as the Quit choice too, so it runs the app's quit flow and
//! ends the app while it runs in the background (menubar.mm).

use std::sync::OnceLock;

use cxx_qt::CxxQtThread;
use cxx_qt_lib::QString;

use crate::tray::qobject::Tray;

/// The glyphs (crates/desktop/data/icons/build.py): 18 px at 1x and 36 px at 2x, black and
/// alpha, as a template image wants.
const WAITS: (&[u8], &[u8]) = (
    include_bytes!("../../../../desktop/data/icons/macos/menubar-waits.png"),
    include_bytes!("../../../../desktop/data/icons/macos/menubar-waits@2x.png"),
);
const CLEAR: (&[u8], &[u8]) = (
    include_bytes!("../../../../desktop/data/icons/macos/menubar-clear.png"),
    include_bytes!("../../../../desktop/data/icons/macos/menubar-clear@2x.png"),
);

/// The item's choices, by the tag of their menu item (menubar.mm).
const OPEN: u8 = 0;
const COMPOSE: u8 = 1;
/// Quit Hyperbox in the menu, and every quit from the system.
const QUIT: u8 = 2;
/// Not a menu item: the person dragged the item out of the menu bar (menubar.mm).
const REMOVED: u8 = 3;

static TRAY: OnceLock<CxxQtThread<Tray>> = OnceLock::new();

fn on_action(action: u8) {
    let Some(tray) = TRAY.get() else { return };
    let _ = tray.queue(move |tray| match action {
        OPEN => tray.open_requested(),
        COMPOSE => tray.compose_requested(),
        QUIT => tray.quit_requested(),
        REMOVED => tray.removed(),
        _ => {}
    });
}

/// Makes the item, once; `tray` gets its choices as signals.
pub fn start(
    tray: CxxQtThread<Tray>,
    title: &QString,
    open: &QString,
    compose: &QString,
    quit: &QString,
) {
    if TRAY.set(tray).is_ok() {
        let name = QString::from(format!("{}.menubar", hyperbox_core::profile::APP_ID).as_str());
        super::ffi::hyperbox_app_menubar_start(&name, title, open, compose, quit, on_action);
    }
}

/// Shows or hides the item (Settings › General › Show Hyperbox in the menu bar).
pub fn set_visible(visible: bool) {
    super::ffi::hyperbox_app_menubar_set_visible(visible);
}

/// Shows the glyph for `mail_waits`, the menu's state line and the item's spoken description.
pub fn show(mail_waits: bool, state: &QString, description: &QString) {
    let (image, image2x) = if mail_waits { WAITS } else { CLEAR };
    super::ffi::hyperbox_app_menubar_show(image, image2x, state, description);
}
