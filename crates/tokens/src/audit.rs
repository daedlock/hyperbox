//! The color rules, for one theme: text contrast (AAA), non-text
//! contrast, state steps, the search highlight, skeletons, and the Account dot separation.
//! The System theme runs them on the palette it makes from the desktop.

use std::collections::BTreeMap;

use crate::Error;
use crate::color::{Oklch, Vision, contrast, delta_e, over};

/// The color token values of one theme: token name → `oklch(…)`.
pub type ThemeColors = BTreeMap<String, String>;

pub const AAA: f64 = 7.0;
pub const NON_TEXT: f64 = 3.0;

/// Every surface that text and controls can sit on.
pub const GROUNDS: [&str; 12] = [
    "canvas",
    "surface",
    "surface-card",
    "surface-card-hover",
    "surface-card-pressed",
    "surface-raised",
    "surface-hover",
    "surface-selected",
    "surface-pressed",
    "surface-raised-hover",
    "surface-raised-selected",
    "control-thumb",
];

/// A rule that one token must meet against its grounds.
pub struct Rule {
    pub token: &'static str,
    pub grounds: &'static [&'static str],
    pub need: f64,
}

/// Contrast rules, text first. `fix` in the System theme moves the lightness of `token` until it
/// meets them.
pub const RULES: [Rule; 18] = [
    Rule {
        token: "fg",
        grounds: &GROUNDS,
        need: AAA,
    },
    Rule {
        token: "fg-muted",
        grounds: &GROUNDS,
        need: 8.5,
    },
    Rule {
        token: "fg-subtle",
        grounds: &GROUNDS,
        need: AAA,
    },
    Rule {
        token: "accent",
        grounds: &GROUNDS,
        need: AAA,
    },
    Rule {
        token: "danger",
        grounds: &GROUNDS,
        need: AAA,
    },
    Rule {
        token: "warning",
        grounds: &GROUNDS,
        need: AAA,
    },
    Rule {
        token: "success",
        grounds: &GROUNDS,
        need: AAA,
    },
    Rule {
        token: "accent-on-soft",
        grounds: &["accent-soft"],
        need: AAA,
    },
    Rule {
        token: "danger-on-soft",
        grounds: &["danger-soft"],
        need: AAA,
    },
    Rule {
        token: "fg-on-primary",
        grounds: &["primary", "primary-hover", "primary-active"],
        need: AAA,
    },
    Rule {
        token: "control-off",
        grounds: &NON_TEXT_GROUNDS,
        need: NON_TEXT,
    },
    Rule {
        token: "control-hover",
        grounds: &NON_TEXT_GROUNDS,
        need: NON_TEXT,
    },
    Rule {
        token: "accent-solid",
        grounds: &NON_TEXT_GROUNDS,
        need: NON_TEXT,
    },
    Rule {
        token: "acct-1",
        grounds: &NON_TEXT_GROUNDS,
        need: NON_TEXT,
    },
    Rule {
        token: "acct-2",
        grounds: &NON_TEXT_GROUNDS,
        need: NON_TEXT,
    },
    Rule {
        token: "acct-3",
        grounds: &NON_TEXT_GROUNDS,
        need: NON_TEXT,
    },
    Rule {
        token: "acct-4",
        grounds: &NON_TEXT_GROUNDS,
        need: NON_TEXT,
    },
    Rule {
        token: "star",
        grounds: &NON_TEXT_GROUNDS,
        need: NON_TEXT,
    },
];

/// Grounds for controls and dots: every surface but the switch thumb.
const NON_TEXT_GROUNDS: [&str; 11] = [
    "canvas",
    "surface",
    "surface-card",
    "surface-raised",
    "surface-hover",
    "surface-selected",
    "surface-pressed",
    "surface-card-hover",
    "surface-card-pressed",
    "surface-raised-hover",
    "surface-raised-selected",
];

/// The Account dots and the colors they must stay apart from.
pub const DOTS: [&str; 4] = ["acct-1", "acct-2", "acct-3", "acct-4"];
pub const STATUS: [&str; 3] = ["success", "warning", "danger"];
/// ΔE between dots, and between a dot and the accent, in every vision.
pub const DOT_SEPARATION: f64 = 10.0;
/// ΔE between a dot and a status color, in normal vision.
pub const STATUS_SEPARATION: f64 = 6.0;
/// ΔE between two status colors, in normal vision, so success never reads as warning.
pub const STATUS_PAIR_SEPARATION: f64 = 8.0;

/// The steps a state color keeps from the color under it: (ground, state, contrast), in the order a
/// repair moves them (a hover before the pressed color past it).
pub const STATE_STEPS: [(&str, &str, f64); 5] = [
    ("surface-card", "surface-card-hover", 1.1),
    ("surface-card-hover", "surface-card-pressed", 1.05),
    ("surface-raised", "surface-raised-hover", 1.08),
    ("surface", "surface-hover", 1.08),
    ("surface-hover", "surface-selected", 1.08),
];

/// Reads colors of one theme by token name.
pub struct Palette<'a>(pub &'a ThemeColors);

impl Palette<'_> {
    pub fn get(&self, token: &str) -> Result<Oklch, Error> {
        let value = self
            .0
            .get(token)
            .ok_or_else(|| Error::new(format!("no color token {token}")))?;
        Oklch::parse(value)
    }

    pub fn rgb(&self, token: &str) -> Result<[f64; 3], Error> {
        Ok(self.get(token)?.srgb())
    }

    /// The lowest contrast of `token` on any of `grounds`.
    pub fn worst(&self, token: &str, grounds: &[&str]) -> Result<f64, Error> {
        let fg = self.rgb(token)?;
        grounds.iter().try_fold(f64::INFINITY, |worst, g| {
            Ok(worst.min(contrast(fg, self.rgb(g)?)))
        })
    }
}

/// Every rule `colors` breaks, as one line each; empty when the theme passes.
pub fn audit(colors: &ThemeColors) -> Result<Vec<String>, Error> {
    let p = Palette(colors);
    let mut fails = Vec::new();
    for rule in &RULES {
        let worst = p.worst(rule.token, rule.grounds)?;
        if worst < rule.need {
            fails.push(format!("{} worst {worst:.2} < {}", rule.token, rule.need));
        }
    }
    for g in [
        "surface",
        "surface-card",
        "surface-raised",
        "surface-selected",
    ] {
        if contrast(p.rgb("fg-disabled")?, p.rgb(g)?) < 4.5 {
            fails.push(format!("fg-disabled on {g} < 4.5"));
        }
    }
    for (a, b, need) in STATE_STEPS {
        let ratio = contrast(p.rgb(a)?, p.rgb(b)?);
        if ratio < need {
            fails.push(format!("state {a}→{b} {ratio:.2} < {need}"));
        }
    }
    let highlight = p.get("highlight")?;
    for g in GROUNDS.iter().filter(|g| **g != "control-thumb") {
        let ground = p.rgb(g)?;
        let mixed = over(highlight.srgb(), highlight.alpha, ground);
        let fg = contrast(p.rgb("fg")?, mixed);
        if fg < AAA {
            fails.push(format!("fg on highlight over {g} {fg:.2} < 7"));
        }
        let seen = contrast(mixed, ground);
        if seen < 1.4 {
            fails.push(format!("highlight vs {g} {seen:.2} < 1.4"));
        }
    }
    for (g, s) in [
        ("surface", "surface-selected"),
        ("canvas", "surface-selected"),
        ("surface-card", "surface-card-pressed"),
        ("surface-raised", "surface-raised-selected"),
    ] {
        let (ground, shape) = (p.rgb(g)?, p.rgb(s)?);
        let full = contrast(shape, ground);
        let low = contrast(over(shape, 0.6, ground), ground);
        if full < 1.2 || low < 1.1 {
            fails.push(format!("skeleton {s} on {g}: full {full:.2} low {low:.2}"));
        }
    }
    // Text keeps its order: fg, then fg-muted, then fg-subtle, each further from the text color.
    let dark = p.get("canvas")?.l < 0.5;
    let l = |t: &str| p.get(t).map(|c| if dark { c.l } else { 1.0 - c.l });
    for (a, b) in [("fg", "fg-muted"), ("fg-muted", "fg-subtle")] {
        if l(a)? < l(b)? {
            fails.push(format!("text order: {a} is not above {b}"));
        }
    }
    let dots: Vec<(&str, [f64; 3])> = DOTS
        .iter()
        .chain(&["accent-solid"])
        .map(|t| Ok((*t, p.rgb(t)?)))
        .collect::<Result<_, Error>>()?;
    for vision in Vision::ALL {
        for (i, (a, ca)) in dots.iter().enumerate() {
            for (b, cb) in &dots[i + 1..] {
                let de = delta_e(*ca, *cb, vision);
                if de < DOT_SEPARATION {
                    fails.push(format!(
                        "{vision:?} {a} vs {b} ΔE {de:.1} < {DOT_SEPARATION}"
                    ));
                }
            }
        }
    }
    for dot in DOTS {
        for status in STATUS {
            let de = delta_e(p.rgb(dot)?, p.rgb(status)?, Vision::Normal);
            if de < STATUS_SEPARATION {
                fails.push(format!(
                    "{dot} vs {status} ΔE {de:.1} < {STATUS_SEPARATION}"
                ));
            }
        }
    }
    for (i, a) in STATUS.iter().enumerate() {
        for b in &STATUS[i + 1..] {
            let de = delta_e(p.rgb(a)?, p.rgb(b)?, Vision::Normal);
            if de < STATUS_PAIR_SEPARATION {
                fails.push(format!("{a} vs {b} ΔE {de:.1} < {STATUS_PAIR_SEPARATION}"));
            }
        }
    }
    Ok(fails)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The four designed themes in tokens.json pass every rule.
    #[test]
    fn the_designed_themes_pass() {
        let tokens = crate::load(&crate::default_tokens_path()).unwrap();
        for theme in tokens.theme_ids() {
            let fails = audit(&tokens.colors(theme).unwrap()).unwrap();
            assert!(fails.is_empty(), "{theme}: {fails:#?}");
        }
    }

    #[test]
    fn a_failing_theme_is_reported() {
        let tokens = crate::load(&crate::default_tokens_path()).unwrap();
        let mut colors = tokens.colors("dark").unwrap();
        colors.insert("fg-subtle".into(), "oklch(0.4000 0 0)".into());
        let fails = audit(&colors).unwrap();
        assert!(
            fails.iter().any(|f| f.starts_with("fg-subtle worst")),
            "{fails:#?}"
        );
    }
}
