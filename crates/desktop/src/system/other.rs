//! Systems with no readings yet: Settings shows no system rows.

use crate::system::{Page, State};

pub fn read() -> State {
    State::default()
}

pub fn ask_notifications() {}

pub fn make_mail_handler() -> Result<(), String> {
    Err("this system has no default email app setting".into())
}

pub fn has_settings_page(_page: Page) -> bool {
    false
}

pub fn open_settings(_page: Page) {}
