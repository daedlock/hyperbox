//! What the Linux desktop says about appearance, for the Desktop theme: light or dark, the accent
//! color, the neutral surface color, and reduced motion (docs/adr/0019).
//!
//! Sources, first found wins for each value:
//! 1. A Material palette file (`material.json`, written by matugen; see `matugen/`).
//! 2. qt6ct, qt5ct or hyprqt6engine, when `QT_QPA_PLATFORMTHEME` names it.
//! 3. The XDG desktop portal (`org.freedesktop.appearance`, and GNOME's `enable-animations`).
//! 4. KDE's `kdeglobals` (also written by matugen and other theme tools for Qt apps).
//! 5. GTK 4's `gtk.css` (`accent_bg_color`, `window_bg_color`).
//!
//! The light-or-dark preference comes from the portal first: it is the desktop's own setting.
//! [`read`] does blocking I/O (D-Bus, files): call it off the GUI thread. No Qt.
//! On macOS, [`read`] takes the appearance, the accent and Reduce Motion from the user defaults
//! (`macos::appearance`), and [`watch`] follows the system's change notifications.

pub mod application;
#[cfg(target_os = "linux")]
pub mod gtk;
#[cfg(target_os = "linux")]
pub mod kde;
#[cfg(target_os = "macos")]
pub mod macos;
pub mod mailto;
#[cfg(target_os = "linux")]
pub mod material;
#[cfg(target_os = "linux")]
pub mod network;
pub mod notifications;
#[cfg(target_os = "linux")]
pub mod open;
#[cfg(target_os = "linux")]
pub mod portal;
#[cfg(target_os = "linux")]
pub mod power;
#[cfg(target_os = "linux")]
pub mod qt6ct;
pub mod system;
#[cfg(target_os = "linux")]
#[path = "system/linux.rs"]
mod system_impl;
#[cfg(target_os = "macos")]
#[path = "system/macos.rs"]
mod system_impl;
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
#[path = "system/other.rs"]
mod system_impl;
#[cfg(target_os = "linux")]
pub mod tray;

#[cfg(target_os = "macos")]
pub use macos::{network, open, power};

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
    /// Where the colors came from, for the theme card: "From KDE: Nordic", "From matugen".
    pub origin: Option<String>,
}

impl Appearance {
    /// The Desktop theme's seed, the same for both versions: the accent, and the neutral with its
    /// lightness (the engine keeps it as the ground of the version it fits, as far as AAA allows).
    pub fn seed(&self) -> hyperbox_tokens::theme::Seed {
        hyperbox_tokens::theme::Seed {
            accent: self.accent.map(Oklch::from_srgb),
            neutral: self.neutral.map(Oklch::from_srgb),
            tokens: Default::default(),
        }
    }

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
#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sources {
    pub material: Option<material::Palette>,
    pub qt6ct: Option<qt6ct::Scheme>,
    pub portal: portal::Settings,
    pub kde: Option<kde::Settings>,
    pub gtk: Option<gtk::Colors>,
}

/// Reads every source. Blocking: D-Bus and files.
#[cfg(target_os = "linux")]
pub fn read() -> Appearance {
    merge(&Sources {
        material: material::path().and_then(|p| material::read(&p)),
        qt6ct: qt6ct::config_path().and_then(|p| qt6ct::read(&p)),
        portal: portal::read().unwrap_or_default(),
        kde: kde::path().and_then(|p| kde::read(&p)),
        gtk: gtk::path().and_then(|p| gtk::read(&p)),
    })
}

/// The files the sources read (and the qt6ct scheme it names), to watch for changes. The portal
/// sends its own change signal.
#[cfg(target_os = "linux")]
pub fn watched_files() -> Vec<PathBuf> {
    let qt_config = qt6ct::config_path();
    let qt_scheme = qt_config.as_deref().and_then(qt6ct::read).map(|s| s.file);
    [
        material::path(),
        qt_config,
        qt_scheme,
        kde::path(),
        gtk::path(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Calls `f` each time the desktop reports a change of its appearance, until `f` returns false.
/// Blocks on Linux (the portal's signal stream): run it on its own thread.
#[cfg(target_os = "linux")]
pub fn watch(f: impl FnMut() -> bool + Send + Sync + 'static) {
    let _ = portal::watch(f);
}

/// The macOS appearance, from the user defaults.
#[cfg(target_os = "macos")]
pub fn read() -> Appearance {
    macos::appearance::read()
}

/// macOS reads no files: a change comes as a notification ([`watch`]).
#[cfg(target_os = "macos")]
pub fn watched_files() -> Vec<PathBuf> {
    Vec::new()
}

/// Calls `f` on the main thread each time the appearance or the accent changes, until `f`
/// returns false. Returns at once.
#[cfg(target_os = "macos")]
pub fn watch(f: impl Fn() -> bool + Send + Sync + 'static) {
    macos::appearance::watch(f);
}

/// Picks each value from the first source that has it.
#[cfg(target_os = "linux")]
pub fn merge(s: &Sources) -> Appearance {
    let mut out = Appearance::default();
    let kde = s.kde.as_ref();
    let mut pick = |what: &str, found: Option<&str>| {
        if let Some(source) = found {
            out.sources.push(format!("{what}: {source}"));
        }
    };

    let gtk = s.gtk.as_ref();
    let accent = s
        .material
        .as_ref()
        .map(|m| (m.primary, "material.json primary"))
        .or_else(|| s.qt6ct.as_ref().map(|q| (q.accent, "qt6ct scheme")))
        .or_else(|| s.portal.accent.map(|v| (v, "portal accent-color")))
        .or_else(|| {
            kde.and_then(|k| k.accent())
                .map(|v| (v, "kdeglobals accent"))
        })
        .or_else(|| {
            gtk.and_then(|g| g.accent)
                .map(|v| (v, "gtk.css accent_bg_color"))
        });
    pick("accent", accent.map(|(_, src)| src));

    let neutral = s
        .material
        .as_ref()
        .map(|m| (m.surface, "material.json surface"))
        .or_else(|| s.qt6ct.as_ref().map(|q| (q.window, "qt6ct scheme")))
        .or_else(|| {
            kde.and_then(|k| k.neutral())
                .map(|v| (v, "kdeglobals window color"))
        })
        .or_else(|| {
            gtk.and_then(|g| g.window)
                .map(|v| (v, "gtk.css window_bg_color"))
        });
    pick("neutral", neutral.map(|(_, src)| src));

    let lightness = |rgb: [f64; 3]| {
        if Oklch::from_srgb(rgb).l < 0.5 {
            Scheme::Dark
        } else {
            Scheme::Light
        }
    };
    let scheme = s
        .portal
        .scheme()
        .map(|v| (v, "portal color-scheme"))
        .or_else(|| neutral.map(|(v, src)| (lightness(v), src)));
    pick("scheme", scheme.map(|(_, src)| src));

    // The card names the source of the colors: the accent's source, else the neutral's.
    out.origin = match accent.or(neutral).map(|(_, src)| src) {
        Some("material.json primary" | "material.json surface") => Some("From matugen".into()),
        Some("qt6ct scheme") => s.qt6ct.as_ref().map(|q| format!("From qt6ct: {}", q.name)),
        Some("portal accent-color") => Some("From the desktop accent".into()),
        Some("kdeglobals accent" | "kdeglobals window color") => {
            Some(match kde.and_then(|k| k.color_scheme.as_deref()) {
                Some(name) => format!("From KDE: {name}"),
                None => "From KDE".into(),
            })
        }
        Some(_) => Some("From GTK 4".into()),
        None => None,
    };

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

/// `$XDG_CONFIG_HOME`, or `~/.config`.
#[cfg(target_os = "linux")]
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
#[cfg(target_os = "linux")]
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

#[cfg(all(test, target_os = "linux"))]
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
            ..Sources::default()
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
    fn qt6ct_comes_before_the_portal_and_gtk_is_last() {
        let qt = qt6ct::Scheme {
            accent: [0.2, 0.5, 0.8],
            window: [0.1, 0.1, 0.12],
            name: "Darker".into(),
            file: PathBuf::from("/x/darker.conf"),
        };
        let mut sources = Sources {
            qt6ct: Some(qt),
            portal: portal::Settings {
                accent: Some([0.9, 0.1, 0.1]),
                ..Default::default()
            },
            gtk: Some(gtk::Colors {
                accent: Some([0.0, 1.0, 0.0]),
                window: Some([1.0, 1.0, 1.0]),
            }),
            ..Sources::default()
        };
        let a = merge(&sources);
        assert_eq!(a.accent, Some([0.2, 0.5, 0.8]));
        assert_eq!(a.scheme, Some(Scheme::Dark), "from the qt6ct window color");
        assert_eq!(a.origin.as_deref(), Some("From qt6ct: Darker"));
        sources.qt6ct = None;
        sources.portal = portal::Settings::default();
        let a = merge(&sources);
        assert_eq!(a.accent, Some([0.0, 1.0, 0.0]));
        assert_eq!(a.scheme, Some(Scheme::Light));
        assert_eq!(a.origin.as_deref(), Some("From GTK 4"));
    }

    #[test]
    fn nothing_found_is_all_none() {
        let a = merge(&Sources::default());
        assert_eq!(a, Appearance::default());
        assert_eq!(a.desktop_colors(), DesktopColors::default());
    }
}
