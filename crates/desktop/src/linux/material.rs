//! A Material You palette file: a JSON object of Material roles to `#rrggbb`, as matugen writes it
//! from `matugen/hyperbox-material.json`. Hyperbox uses `primary` (the accent) and `surface` (the
//! neutral hue and chroma); other roles are kept in the file for later use.
//!
//! Path: `$HYPERBOX_MATERIAL_PALETTE`, else `material.json` in the profile's home folder
//! ([`hyperbox_core::profile::home`]).

use std::path::{Path, PathBuf};

use hyperbox_tokens::color::Oklch;
use hyperbox_tokens::system::Scheme;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub primary: [f64; 3],
    pub surface: [f64; 3],
}

impl Palette {
    /// Material makes dark palettes on dark surfaces.
    pub fn scheme(&self) -> Scheme {
        if Oklch::from_srgb(self.surface).l < 0.5 {
            Scheme::Dark
        } else {
            Scheme::Light
        }
    }
}

pub fn path() -> Option<PathBuf> {
    if let Some(file) = std::env::var_os("HYPERBOX_MATERIAL_PALETTE").filter(|p| !p.is_empty()) {
        return Some(file.into());
    }
    Some(hyperbox_core::profile::home().join("material.json"))
}

/// `None` when the file does not exist or has no valid `primary` and `surface`.
pub fn read(path: &Path) -> Option<Palette> {
    parse(&std::fs::read_to_string(path).ok()?)
}

pub fn parse(text: &str) -> Option<Palette> {
    let json: serde_json::Value = serde_json::from_str(text).ok()?;
    let role = |name: &str| {
        json.get(name)?
            .as_str()
            .and_then(crate::linux::appearance::parse_color)
    };
    Some(Palette {
        primary: role("primary")?,
        surface: role("surface")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_primary_and_surface() {
        let p =
            parse(r##"{ "primary": "#8bd5b5", "surface": "#0f1512", "on_surface": "#dee4df" }"##)
                .unwrap();
        assert_eq!(
            p.primary,
            crate::linux::appearance::parse_color("#8bd5b5").unwrap()
        );
        assert_eq!(p.scheme(), Scheme::Dark);
    }

    #[test]
    fn needs_both_roles() {
        assert_eq!(parse(r##"{ "primary": "#8bd5b5" }"##), None);
        assert_eq!(
            parse(r##"{ "primary": "#8bd5b5", "surface": "blue" }"##),
            None
        );
        assert_eq!(parse("not json"), None);
    }
}
