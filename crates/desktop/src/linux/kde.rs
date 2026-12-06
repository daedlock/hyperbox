//! KDE's `kdeglobals`: the accent (`[General] AccentColor`, or the color scheme's selection color),
//! the window color, and `[KDE] AnimationDurationFactor`. Theme tools such as matugen also write it
//! for Qt apps outside Plasma.

use std::path::{Path, PathBuf};

use hyperbox_tokens::color::Oklch;
use hyperbox_tokens::system::Scheme;

/// The values Hyperbox uses from `kdeglobals`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Settings {
    /// `[General] AccentColor`: set when the user picks an accent.
    pub accent_color: Option<[f64; 3]>,
    /// `[General] ColorScheme`: a color scheme is in use, so its colors mean something. Its name
    /// shows on the theme card ("From KDE: Nordic").
    pub color_scheme: Option<String>,
    /// `[Colors:Selection] BackgroundNormal`: the scheme's accent.
    pub selection: Option<[f64; 3]>,
    /// `[Colors:Window] BackgroundNormal`.
    pub window: Option<[f64; 3]>,
    /// `[KDE] AnimationDurationFactor`: 1 normal, 0 no animations.
    pub animation_factor: Option<f64>,
}

impl Settings {
    pub fn accent(&self) -> Option<[f64; 3]> {
        self.accent_color
            .or(self.selection.filter(|_| self.color_scheme.is_some()))
    }

    /// The color scheme's window color, as the neutral surface.
    pub fn neutral(&self) -> Option<[f64; 3]> {
        self.window.filter(|_| self.color_scheme.is_some())
    }

    pub fn scheme(&self) -> Option<Scheme> {
        let window = Oklch::from_srgb(self.neutral()?);
        Some(if window.l < 0.5 {
            Scheme::Dark
        } else {
            Scheme::Light
        })
    }
}

/// `$XDG_CONFIG_HOME/kdeglobals`.
pub fn path() -> Option<PathBuf> {
    crate::linux::appearance::config_dir().map(|d| d.join("kdeglobals"))
}

pub fn read(path: &Path) -> Option<Settings> {
    std::fs::read_to_string(path).ok().map(|text| parse(&text))
}

/// Parses the INI text. Unknown groups and keys are skipped.
pub fn parse(text: &str) -> Settings {
    let mut s = Settings::default();
    let mut group = "";
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            group = name;
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        match (group, key) {
            ("General", "AccentColor") => {
                s.accent_color = crate::linux::appearance::parse_color(value)
            }
            ("General", "ColorScheme") => {
                s.color_scheme = (!value.is_empty()).then(|| value.to_string())
            }
            ("Colors:Selection", "BackgroundNormal") => {
                s.selection = crate::linux::appearance::parse_color(value)
            }
            ("Colors:Window", "BackgroundNormal") => {
                s.window = crate::linux::appearance::parse_color(value)
            }
            ("KDE", "AnimationDurationFactor") => s.animation_factor = value.parse().ok(),
            _ => {}
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    const KDEGLOBALS: &str = "\
[Colors:Selection]
BackgroundNormal=61,174,233

[Colors:Window]
BackgroundNormal=#1d1d1e

[Colors:Header][Inactive]
BackgroundNormal=1,2,3

[General]
ColorScheme=BreezeDark
LastUsedCustomAccentColor=184,117,220

[KDE]
AnimationDurationFactor=0
";

    #[test]
    fn reads_the_scheme_colors() {
        let s = parse(KDEGLOBALS);
        assert!(s.color_scheme.is_some());
        assert_eq!(
            s.accent(),
            Some([61.0 / 255.0, 174.0 / 255.0, 233.0 / 255.0]),
            "the selection color"
        );
        assert_eq!(
            s.neutral(),
            crate::linux::appearance::parse_color("#1d1d1e")
        );
        assert_eq!(s.scheme(), Some(Scheme::Dark));
        assert_eq!(s.animation_factor, Some(0.0));
    }

    #[test]
    fn an_accent_color_wins_over_the_selection() {
        let s = parse(&format!("{KDEGLOBALS}\n[General]\nAccentColor=255,0,0\n"));
        assert_eq!(s.accent(), Some([1.0, 0.0, 0.0]));
    }

    #[test]
    fn scheme_colors_count_only_with_a_scheme() {
        let s = parse("[Colors:Selection]\nBackgroundNormal=61,174,233\n");
        assert_eq!((s.accent(), s.neutral(), s.scheme()), (None, None, None));
    }
}
