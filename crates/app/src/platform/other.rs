//! Systems that do not have their own choices yet (Windows): Qt's defaults, and the trait's
//! bodies for everything else.

use super::Platform;

pub struct QtDefaults;

impl Platform for QtDefaults {
    fn qt_platform_theme(&self) -> Option<&'static str> {
        None
    }

    fn has_tray(&self) -> bool {
        false
    }

    /// No release package updates itself here yet; About never shows this word.
    fn install_label(&self) -> &'static str {
        "self-updating app"
    }
}
