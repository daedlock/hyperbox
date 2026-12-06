//! GTK 4 and libadwaita colors: `@define-color accent_bg_color` and `window_bg_color` in
//! `$XDG_CONFIG_HOME/gtk-4.0/gtk.css`, which matugen templates, Gradience and similar tools write.

use std::path::{Path, PathBuf};

use hyperbox_tokens::import::gtk_colors;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Colors {
    pub accent: Option<[f64; 3]>,
    pub window: Option<[f64; 3]>,
}

pub fn path() -> Option<PathBuf> {
    crate::linux::appearance::config_dir().map(|d| d.join("gtk-4.0/gtk.css"))
}

pub fn read(path: &Path) -> Option<Colors> {
    let defs = gtk_colors(&std::fs::read_to_string(path).ok()?);
    let colors = Colors {
        accent: defs
            .get("accent_bg_color")
            .or_else(|| defs.get("accent_color"))
            .copied(),
        window: defs.get("window_bg_color").copied(),
    };
    (colors != Colors::default()).then_some(colors)
}
