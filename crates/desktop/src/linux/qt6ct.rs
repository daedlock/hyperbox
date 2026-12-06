//! qt6ct, qt5ct and hyprqt6engine: the Qt platform theme tools that give Qt apps a color scheme
//! outside Plasma. Read only when `QT_QPA_PLATFORMTHEME` names the tool, so a leftover file of a
//! tool the desktop does not use changes nothing.

use std::path::{Path, PathBuf};

use hyperbox_tokens::import::{Ini, qt, qt_roles};

/// The colors of the active color scheme.
#[derive(Debug, Clone, PartialEq)]
pub struct Scheme {
    /// `Accent` (Qt 6.6 and later), else `Highlight`.
    pub accent: [f64; 3],
    pub window: [f64; 3],
    /// The scheme's file name without its extension, for the theme card ("From qt6ct: Airy").
    pub name: String,
    /// The scheme file, so a change to it is seen.
    pub file: PathBuf,
}

/// The tool's own config file, when `QT_QPA_PLATFORMTHEME` names it.
pub fn config_path() -> Option<PathBuf> {
    let tool = std::env::var("QT_QPA_PLATFORMTHEME").ok()?;
    let dir = crate::linux::appearance::config_dir()?;
    match tool.split(':').next()? {
        "qt6ct" => Some(dir.join("qt6ct/qt6ct.conf")),
        "qt5ct" => Some(dir.join("qt5ct/qt5ct.conf")),
        "hyprqt6engine" => Some(dir.join("hypr/hyprqt6engine.conf")),
        _ => None,
    }
}

/// The scheme the tool's config names: qt6ct and qt5ct with `custom_palette=true` and
/// `color_scheme_path`, hyprqt6engine with `color_scheme = …` in its `theme` block.
pub fn read(config: &Path) -> Option<Scheme> {
    let text = std::fs::read_to_string(config).ok()?;
    let path = scheme_path(&text)?;
    let roles = qt_roles(
        Ini::parse(&std::fs::read_to_string(&path).ok()?).get("ColorScheme", "active_colors")?,
    )
    .ok()?;
    Some(Scheme {
        accent: *roles.get(qt::ACCENT).unwrap_or(&roles[qt::HIGHLIGHT]),
        window: roles[qt::WINDOW],
        name: path.file_stem()?.to_string_lossy().into_owned(),
        file: path,
    })
}

fn scheme_path(config: &str) -> Option<PathBuf> {
    let ini = Ini::parse(config);
    if let Some(p) = ini.get("Appearance", "color_scheme_path") {
        return (ini.get("Appearance", "custom_palette") == Some("true")).then(|| expand(p));
    }
    config.lines().find_map(|l| {
        let (k, v) = l.trim().split_once('=')?;
        (k.trim() == "color_scheme").then(|| expand(v.trim()))
    })
}

fn expand(path: &str) -> PathBuf {
    match path.strip_prefix("~/") {
        Some(rest) => std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join(rest),
        None => PathBuf::from(path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_scheme_in_each_config_shape() {
        let qt6ct = "[Appearance]\ncustom_palette=true\ncolor_scheme_path=/usr/share/qt6ct/colors/darker.conf\n";
        assert_eq!(
            scheme_path(qt6ct),
            Some(PathBuf::from("/usr/share/qt6ct/colors/darker.conf"))
        );
        let off = "[Appearance]\ncustom_palette=false\ncolor_scheme_path=/x.conf\n";
        assert_eq!(scheme_path(off), None);
        let hypr = "theme {\n    color_scheme = /home/a/.config/hypr/colors.conf\n}\n";
        assert_eq!(
            scheme_path(hypr),
            Some(PathBuf::from("/home/a/.config/hypr/colors.conf"))
        );
        assert_eq!(scheme_path("garbage"), None);
    }
}
