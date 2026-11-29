//! What the Linux desktop says about appearance, for the System theme: light or dark, the accent
//! color, the neutral surface color of a Material You palette, and reduced motion.
//!
//! Sources, first found wins for each value:
//! 1. A Material palette file (`material.json`, written by matugen; see `matugen/`).
//! 2. The XDG desktop portal (`org.freedesktop.appearance`, and GNOME's `enable-animations`).
//! 3. KDE's `kdeglobals` (also written by matugen and other theme tools for Qt apps).
//!
//! The light-or-dark preference comes from the portal first: it is the desktop's own setting.
//! [`read`] does blocking I/O (D-Bus, files): call it off the GUI thread. No Qt.

pub mod application;
pub mod kde;
pub mod material;
pub mod network;
pub mod notifications;
pub mod open;
pub mod portal;
pub mod power;
pub mod tray;

use std::path::PathBuf;

use hyperbox_tokens::color::Oklch;
use hyperbox_tokens::system::{DesktopColors, Scheme};

/// The desktop's appearance. `None` means no source gave the value.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Appearance {
    pub scheme: Option<Scheme>,
    /// sRGB channels in 0..=1.
    pub accent: Option<[f64; 3]>,
    /// The neutral surface color (Material `surface`), sRGB.
    pub neutral: Option<[f64; 3]>,
    /// 1 = full motion, 0 = reduced motion.
    pub motion_scale: Option<f64>,
    /// Where each value came from, as `value: source` lines, for the log.
    pub sources: Vec<String>,
}

impl Appearance {
    /// The colors the System theme is made from.
    pub fn desktop_colors(&self) -> DesktopColors {
        DesktopColors {
            accent: self.accent.map(Oklch::from_srgb),
            neutral: self.neutral.map(|rgb| {
                let n = Oklch::from_srgb(rgb);
                (n.h, n.c)
            }),
        }
    }
}

/// What each source gave.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sources {
    pub material: Option<material::Palette>,
    pub portal: portal::Settings,
    pub kde: Option<kde::Settings>,
}

/// Reads every source. Blocking: D-Bus and files.
pub fn read() -> Appearance {
    merge(&Sources {
        material: material::path().and_then(|p| material::read(&p)),
        portal: portal::read().unwrap_or_default(),
        kde: kde::path().and_then(|p| kde::read(&p)),
    })
}

/// Picks each value from the first source that has it.
pub fn merge(s: &Sources) -> Appearance {
    let mut out = Appearance::default();
    let kde = s.kde.as_ref();
    let mut pick = |what: &str, found: Option<&str>| {
        if let Some(source) = found {
            out.sources.push(format!("{what}: {source}"));
        }
    };

    let scheme = s
        .portal
        .scheme()
        .map(|v| (v, "portal color-scheme"))
        .or_else(|| {
            s.material
                .as_ref()
                .map(|m| (m.scheme(), "material.json surface"))
        })
        .or_else(|| {
            kde.and_then(kde::Settings::scheme)
                .map(|v| (v, "kdeglobals window color"))
        });
    pick("scheme", scheme.map(|(_, src)| src));

    let accent = s
        .material
        .as_ref()
        .map(|m| (m.primary, "material.json primary"))
        .or_else(|| s.portal.accent.map(|v| (v, "portal accent-color")))
        .or_else(|| {
            kde.and_then(|k| k.accent())
                .map(|v| (v, "kdeglobals accent"))
        });
    pick("accent", accent.map(|(_, src)| src));

    let neutral = s
        .material
        .as_ref()
        .map(|m| (m.surface, "material.json surface"))
        .or_else(|| {
            kde.and_then(|k| k.neutral())
                .map(|v| (v, "kdeglobals window color"))
        });
    pick("neutral", neutral.map(|(_, src)| src));

    let motion = s.portal.motion_scale().map(|v| (v, "portal")).or_else(|| {
        kde.and_then(|k| k.animation_factor)
            .map(|v| (v.clamp(0.0, 1.0), "kdeglobals AnimationDurationFactor"))
    });
    pick("motion", motion.map(|(_, src)| src));

    out.scheme = scheme.map(|(v, _)| v);
    out.accent = accent.map(|(v, _)| v);
    out.neutral = neutral.map(|(v, _)| v);
    out.motion_scale = motion.map(|(v, _)| v);
    out
}

/// The environment switch `name` (`HYPERBOX_…`), else its name before the rename from Hushbox
/// (2026-11-28): `HUSHBOX_…` still works until the release after that.
fn env_var_os(name: &str) -> Option<std::ffi::OsString> {
    std::env::var_os(name).or_else(|| {
        let rest = name.strip_prefix("HYPERBOX_")?;
        std::env::var_os(format!("HUSHBOX_{rest}"))
    })
}

/// `$XDG_CONFIG_HOME`, or `~/.config`.
fn config_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
}

/// The XDG data directories, first wins: `$XDG_DATA_HOME` (or `~/.local/share`), then
/// `$XDG_DATA_DIRS` (or `/usr/local/share:/usr/share`). Where desktop entries and icons are found.
pub fn data_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("XDG_DATA_HOME")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));
    let system = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    home.into_iter()
        .chain(system.split(':').map(PathBuf::from))
        .collect()
}

/// "r,g,b" (0..=255) or "#rrggbb" → sRGB in 0..=1.
fn parse_color(value: &str) -> Option<[f64; 3]> {
    let value = value.trim();
    if value.starts_with('#') {
        return hyperbox_tokens::color::parse_hex(value);
    }
    let parts: Vec<f64> = value
        .split(',')
        .map(|p| p.trim().parse::<u8>().map(|v| f64::from(v) / 255.0))
        .collect::<Result<_, _>>()
        .ok()?;
    parts.try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_in_both_forms() {
        assert_eq!(parse_color("255,0,51"), Some([1.0, 0.0, 0.2]));
        assert_eq!(parse_color("#ff0033"), Some([1.0, 0.0, 0.2]));
        assert_eq!(parse_color("255,0"), None);
        assert_eq!(parse_color("300,0,0"), None);
    }

    #[test]
    fn material_wins_for_colors_and_the_portal_for_the_scheme() {
        let sources = Sources {
            material: Some(material::Palette {
                primary: [0.2, 0.6, 0.4],
                surface: [0.95, 0.97, 0.95],
            }),
            portal: portal::Settings {
                color_scheme: Some(1),
                accent: Some([0.1, 0.3, 0.9]),
                ..Default::default()
            },
            kde: None,
        };
        let a = merge(&sources);
        assert_eq!(
            a.scheme,
            Some(Scheme::Dark),
            "the portal's preference, not the light surface"
        );
        assert_eq!(a.accent, Some([0.2, 0.6, 0.4]));
        assert_eq!(a.neutral, Some([0.95, 0.97, 0.95]));
        assert_eq!(a.motion_scale, None);
        assert!(
            a.sources
                .contains(&"accent: material.json primary".to_string())
        );
    }

    #[test]
    fn nothing_found_is_all_none() {
        let a = merge(&Sources::default());
        assert_eq!(a, Appearance::default());
        assert_eq!(a.desktop_colors(), DesktopColors::default());
    }
}
