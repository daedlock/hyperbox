//! A Material You palette file: a JSON object of Material roles to `#rrggbb`, as matugen writes it
//! from `matugen/hyperbox-material.json`. Hyperbox uses `primary` (the accent) and `surface` (the
//! neutral hue and chroma); other roles are kept in the file for later use.
//!
//! Path: `$HYPERBOX_MATERIAL_PALETTE`, else `$XDG_CONFIG_HOME/Hyperbox/material.json`. A matugen
//! set up before the rename from Hushbox (2026-11-28) still writes `Hushbox/material.json`: of the
//! two files, the newer one is read, until the release after that.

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
    if let Some(file) = crate::env_var_os("HYPERBOX_MATERIAL_PALETTE").filter(|p| !p.is_empty()) {
        return Some(file.into());
    }
    let config = crate::config_dir()?;
    Some(newest(
        config.join("Hyperbox").join("material.json"),
        config.join("Hushbox").join("material.json"),
    ))
}

/// `current`, unless only `legacy` exists or `legacy` was written later.
fn newest(current: PathBuf, legacy: PathBuf) -> PathBuf {
    let written = |p: &Path| p.metadata().and_then(|m| m.modified()).ok();
    match (written(&current), written(&legacy)) {
        (Some(new), Some(old)) if old > new => legacy,
        (None, Some(_)) => legacy,
        _ => current,
    }
}

/// `None` when the file does not exist or has no valid `primary` and `surface`.
pub fn read(path: &Path) -> Option<Palette> {
    parse(&std::fs::read_to_string(path).ok()?)
}

pub fn parse(text: &str) -> Option<Palette> {
    let json: serde_json::Value = serde_json::from_str(text).ok()?;
    let role = |name: &str| json.get(name)?.as_str().and_then(crate::parse_color);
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
        assert_eq!(p.primary, crate::parse_color("#8bd5b5").unwrap());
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

    /// A matugen of the old name keeps writing `Hushbox/material.json` after the move.
    #[test]
    fn reads_the_newer_of_the_new_and_the_old_file() {
        let dir = tempfile::tempdir().unwrap();
        let current = dir.path().join("Hyperbox.json");
        let legacy = dir.path().join("Hushbox.json");
        let write = |path: &Path, secs: u64| {
            let file = std::fs::File::create(path).unwrap();
            file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs))
                .unwrap();
        };
        assert_eq!(newest(current.clone(), legacy.clone()), current);
        write(&legacy, 100);
        assert_eq!(newest(current.clone(), legacy.clone()), legacy);
        write(&current, 50);
        assert_eq!(newest(current.clone(), legacy.clone()), legacy);
        write(&current, 200);
        assert_eq!(newest(current.clone(), legacy), current);
    }
}
