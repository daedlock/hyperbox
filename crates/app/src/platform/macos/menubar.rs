//! The menu bar item on macOS: the brand's depth glyph (paper in the box while mail waits, an
//! empty box when the inbox is clear), the macOS form of the tray (`crate::tray`). Its menu
//! shows the inbox state, then Open Hyperbox, New Message and Quit Hyperbox; the Dock menu
//! offers New Message too. The Dock icon carries the new-mail count (`dock`). The person can
//! choose the Dock only in Settings, or drag it out of the menu bar with the Command key, which turns
//! that setting off. A quit from the system (the Dock menu's Quit, AppleScript, a logout) comes
//! as the Quit choice too, so it runs the app's quit flow and ends the app while it runs in the
//! background; the system waits for the flow's answer (menubar.mm, `Platform::ended`).

use std::sync::OnceLock;

use cxx_qt::CxxQtThread;
use cxx_qt_lib::QString;

use super::dock;
use crate::tray::qobject::Tray;
use crate::tray::{Action, Icon, TrayBackend, Words};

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

fn on_action(tag: u8) {
    let Some(tray) = TRAY.get() else { return };
    let action = match tag {
        OPEN => Action::Open,
        COMPOSE => Action::Compose,
        QUIT => Action::Quit,
        REMOVED => Action::Removed,
        _ => return,
    };
    let _ = tray.queue(move |tray| tray.chose(action));
}

/// The item's state: the glyph, the menu's state line and the item's spoken description,
/// shown once the item is made.
#[derive(Default)]
pub struct MenuBarItem {
    made: bool,
    mail_waits: bool,
    state: QString,
    description: QString,
}

impl MenuBarItem {
    fn show(&self) {
        if !self.made {
            return;
        }
        let (image, image2x) = if self.mail_waits { WAITS } else { CLEAR };
        super::ffi::hyperbox_app_menubar_show(image, image2x, &self.state, &self.description);
    }
}

impl TrayBackend for MenuBarItem {
    /// Makes the item, once; `tray` gets its choices as signals. The item shows at once.
    fn start(&mut self, tray: CxxQtThread<Tray>, words: Words, icon: Icon) -> bool {
        if TRAY.set(tray).is_ok() {
            let name =
                QString::from(format!("{}.menubar", hyperbox_core::profile::APP_ID).as_str());
            super::ffi::hyperbox_app_menubar_start(
                &name,
                &QString::from(&words.title),
                &QString::from(&words.open),
                &QString::from(&words.compose),
                &QString::from(&words.quit),
                on_action,
            );
        }
        self.made = true;
        self.mail_waits = icon.mail_waits;
        self.show();
        true
    }

    /// The glyph follows `mail_waits`; a template image takes the bar's own color.
    fn set_icon(&mut self, icon: Icon) {
        self.mail_waits = icon.mail_waits;
        self.show();
    }

    fn set_badge(&mut self, count: u32) {
        dock::set_badge(count);
    }

    fn set_status(&mut self, state: &QString, description: &QString) {
        self.state = state.clone();
        self.description = description.clone();
        self.show();
    }

    /// Settings › General › Show Hyperbox in: off for the Dock only.
    fn set_shown(&mut self, shown: bool) {
        super::ffi::hyperbox_app_menubar_set_visible(shown);
    }
}
