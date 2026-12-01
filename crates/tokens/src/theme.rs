//! Themes: a name and, for each version (dark and light), a seed the engine makes the whole palette
//! from (docs/adr/0019). The seed is an accent, an optional neutral (its hue and chroma tint the
//! grounds; its lightness is the ground the engine keeps when the audit allows), and optional
//! single-color edits. One engine makes every palette: the Desktop theme, the stock themes, imports
//! and the person's own themes, so every palette it makes passes [`crate::audit`]. Only single-color
//! edits can fail it; they stay as the person set them, and [`fix`] repairs them on request.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::Error;
use crate::audit::{GROUNDS, Palette, RULES, ThemeColors, audit};
use crate::color::{Oklch, parse_hex};
use crate::color::{contrast, over};
use crate::model::Tokens;
use crate::qml;
use crate::system::{DesktopColors, Scheme, build, repair};

/// The largest theme file Hyperbox reads.
pub const MAX_FILE_BYTES: usize = 64 * 1024;
/// The longest theme name.
pub const MAX_NAME_CHARS: usize = 60;
/// The format version this build writes.
pub const VERSION: u64 = 1;

/// One version's seed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Seed {
    pub accent: Option<Oklch>,
    pub neutral: Option<Oklch>,
    /// Single-color edits: token name → `oklch(…)`.
    pub tokens: BTreeMap<String, String>,
}

/// A theme as its file holds it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Theme {
    pub name: String,
    pub author: Option<String>,
    pub dark: Option<Seed>,
    pub light: Option<Seed>,
}

impl Theme {
    /// The seed of `scheme`; a theme with one version gives the other version the same hues.
    pub fn seed(&self, scheme: Scheme) -> Seed {
        let (own, other) = match scheme {
            Scheme::Dark => (&self.dark, &self.light),
            Scheme::Light => (&self.light, &self.dark),
        };
        match (own, other) {
            (Some(s), _) => s.clone(),
            (None, Some(o)) => Seed {
                accent: o.accent,
                // The other version's ground lightness means nothing here: keep only the tint.
                neutral: o.neutral.map(|n| Oklch { l: f64::NAN, ..n }),
                tokens: BTreeMap::new(),
            },
            (None, None) => Seed::default(),
        }
    }

    /// The theme file's JSON text.
    pub fn to_json(&self) -> String {
        let seed = |s: &Seed| {
            let mut m = Map::new();
            if let Some(a) = s.accent {
                m.insert("accent".into(), Value::String(a.to_string()));
            }
            if let Some(n) = s.neutral.filter(|n| !n.l.is_nan()) {
                m.insert("neutral".into(), Value::String(n.to_string()));
            }
            if !s.tokens.is_empty() {
                m.insert(
                    "tokens".into(),
                    Value::Object(
                        s.tokens
                            .iter()
                            .map(|(k, v)| (k.clone(), Value::String(v.clone())))
                            .collect(),
                    ),
                );
            }
            Value::Object(m)
        };
        let mut m = Map::new();
        m.insert("format".into(), "hyperbox-theme".into());
        m.insert("version".into(), VERSION.into());
        m.insert("name".into(), self.name.clone().into());
        if let Some(a) = &self.author {
            m.insert("author".into(), a.clone().into());
        }
        if let Some(d) = &self.dark {
            m.insert("dark".into(), seed(d));
        }
        if let Some(l) = &self.light {
            m.insert("light".into(), seed(l));
        }
        serde_json::to_string_pretty(&Value::Object(m)).expect("a JSON object serializes")
    }
}

/// What a read of a theme file found besides the theme: things it ignored.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReadNotes {
    pub unknown_tokens: usize,
    pub newer_version: bool,
}

#[derive(Deserialize, Serialize)]
struct FileSeed {
    accent: Option<String>,
    neutral: Option<String>,
    #[serde(default)]
    tokens: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct File {
    format: String,
    version: u64,
    name: Option<String>,
    author: Option<String>,
    dark: Option<FileSeed>,
    light: Option<FileSeed>,
}

/// `oklch(…)` or `#rrggbb` → a color. Untrusted text: never panics.
pub fn parse_color(value: &str) -> Option<Oklch> {
    let v = value.trim();
    if v.starts_with('#') {
        return parse_hex(v).map(Oklch::from_srgb);
    }
    Oklch::parse(v)
        .ok()
        .filter(|c| c.l.is_finite() && c.c.is_finite() && c.h.is_finite())
}

/// Reads a Hyperbox theme file. `known` holds the color token names: other names are ignored.
pub fn read(text: &str, known: &[&str]) -> Result<(Theme, ReadNotes), Error> {
    if text.len() > MAX_FILE_BYTES {
        return Err(Error::new("The file is larger than 64 KB."));
    }
    let file: File =
        serde_json::from_str(text).map_err(|_| Error::new("It is not a Hyperbox theme."))?;
    if file.format != "hyperbox-theme" {
        return Err(Error::new("It is not a Hyperbox theme."));
    }
    let mut notes = ReadNotes {
        newer_version: file.version > VERSION,
        ..ReadNotes::default()
    };
    let mut seed = |f: Option<FileSeed>| -> Result<Option<Seed>, Error> {
        let Some(f) = f else { return Ok(None) };
        let color = |v: &Option<String>| -> Result<Option<Oklch>, Error> {
            v.as_deref()
                .map(|v| parse_color(v).ok_or_else(|| Error::new(format!("{v:?} is not a color."))))
                .transpose()
        };
        let mut tokens = BTreeMap::new();
        for (k, v) in f.tokens {
            match (known.contains(&k.as_str()), parse_color(&v)) {
                (true, Some(c)) => {
                    tokens.insert(k, c.to_string());
                }
                _ => notes.unknown_tokens += 1,
            }
        }
        Ok(Some(Seed {
            accent: color(&f.accent)?,
            neutral: color(&f.neutral)?,
            tokens,
        }))
    };
    let theme = Theme {
        name: clean_name(file.name.as_deref().unwrap_or("Untitled theme")),
        author: file.author.map(|a| clean_name(&a)),
        dark: seed(file.dark)?,
        light: seed(file.light)?,
    };
    if theme.dark.is_none() && theme.light.is_none() {
        return Err(Error::new("The theme has no dark or light version."));
    }
    Ok((theme, notes))
}

/// A name with control characters removed, at most [`MAX_NAME_CHARS`] long.
pub fn clean_name(name: &str) -> String {
    let n: String = name
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_NAME_CHARS)
        .collect();
    let n = n.trim();
    if n.is_empty() {
        "Untitled theme".into()
    } else {
        n.into()
    }
}

/// One version made by the engine.
#[derive(Debug, Clone, PartialEq)]
pub struct Made {
    pub colors: ThemeColors,
    pub shadows: ThemeColors,
    /// Every audit rule the palette breaks (only single-color edits can cause them).
    pub fails: Vec<String>,
}

/// The ground lightness a neutral may keep, by version: outside it the designed steps stay.
fn ground_range(scheme: Scheme) -> (f64, f64) {
    match scheme {
        Scheme::Dark => (0.14, 0.40),
        Scheme::Light => (0.90, 1.0),
    }
}

/// The palette of one version, without single-color edits. The ground moves toward the seed's
/// neutral lightness as far as the full audit still passes; at no move it is the System engine's own
/// palette, which the System sweep tests.
pub fn derive(tokens: &Tokens, scheme: Scheme, seed: &Seed) -> Result<Made, Error> {
    let desktop = DesktopColors {
        accent: seed.accent,
        neutral: seed.neutral.map(|n| (n.h, n.c)),
    };
    let base_canvas = Oklch::parse(&build(tokens, scheme, &desktop, 0.0)?.colors["canvas"])?.l;
    let (lo, hi) = ground_range(scheme);
    let full = match seed.neutral.map(|n| n.l) {
        Some(l) if (lo..=hi).contains(&l) => l - base_canvas,
        _ => 0.0,
    };
    let steps = (full.abs() / 0.005).ceil() as usize;
    let at = |k: usize| {
        let shift = if steps == 0 {
            0.0
        } else {
            full * k as f64 / steps as f64
        };
        let made = build(tokens, scheme, &desktop, shift)?;
        let fails = audit(&made.colors)?;
        Ok::<_, Error>(Made {
            colors: made.colors,
            shadows: made.shadows,
            fails,
        })
    };
    // The kept ground first; when it fails, the largest step toward Hyperbox's own ground that
    // passes. The audit holds at step 0 (`build`), and a smaller shift breaks fewer pairs, so a
    // binary search finds it in a few builds.
    let made = at(steps)?;
    if made.fails.is_empty() || steps == 0 {
        return Ok(made);
    }
    let (mut good, mut bad) = (0, steps);
    let mut best = None;
    while bad - good > 1 {
        let mid = (good + bad) / 2;
        let m = at(mid)?;
        if m.fails.is_empty() {
            good = mid;
            best = Some(m);
        } else {
            bad = mid;
        }
    }
    match best {
        Some(m) => Ok(m),
        None => at(0),
    }
}

/// The palette of one version with the seed's single-color edits on top.
pub fn make(tokens: &Tokens, scheme: Scheme, seed: &Seed) -> Result<Made, Error> {
    let mut made = derive(tokens, scheme, seed)?;
    for (k, v) in &seed.tokens {
        if made.colors.contains_key(k) {
            made.colors.insert(k.clone(), v.clone());
        }
    }
    made.fails = audit(&made.colors)?;
    Ok(made)
}

/// The edits of `seed` with every edit that breaks a contrast rule moved, the least that passes.
/// Edits that pass and every other token stay as they are.
pub fn fix(tokens: &Tokens, scheme: Scheme, seed: &Seed) -> Result<Seed, Error> {
    let mut made = make(tokens, scheme, seed)?;
    let dark = scheme == Scheme::Dark;
    let mut out = seed.clone();
    for rule in &RULES {
        if !seed.tokens.contains_key(rule.token) {
            continue;
        }
        repair(&mut made.colors, rule.token, dark)?;
        out.tokens
            .insert(rule.token.to_string(), made.colors[rule.token].clone());
    }
    Ok(out)
}

/// The tokens the editor's Single colors list shows, with the target each one needs.
const LISTED: [(&str, f64); 9] = [
    ("fg", 7.0),
    ("fg-muted", 8.5),
    ("fg-subtle", 7.0),
    ("fg-disabled", 0.0),
    ("accent", 7.0),
    ("accent-solid", 3.0),
    ("highlight", 7.0),
    ("canvas", 7.0),
    ("surface", 7.0),
];

/// For each listed token: its lowest contrast, the target and the ground where it is lowest.
/// Text against the grounds text sits on; the fill against the canvas; the highlight with fg on
/// top of it; a ground with fg on it; disabled text is not checked.
fn ratios(colors: &ThemeColors) -> Result<Map<String, Value>, Error> {
    let p = Palette(colors);
    let mut out = Map::new();
    for (token, need) in LISTED {
        let (ratio, ground) = match token {
            "fg-disabled" => (None, ""),
            "accent-solid" => (Some(p.worst(token, &["canvas"])?), "canvas"),
            "highlight" => {
                let h = p.get("highlight")?;
                let mixed = over(h.srgb(), h.alpha, p.rgb("surface")?);
                (Some(contrast(p.rgb("fg")?, mixed)), "surface")
            }
            "canvas" | "surface" => (Some(contrast(p.rgb("fg")?, p.rgb(token)?)), token),
            _ => {
                let fg = p.rgb(token)?;
                let (mut low, mut at) = (f64::INFINITY, "");
                for g in GROUNDS {
                    let r = contrast(fg, p.rgb(g)?);
                    if r < low {
                        (low, at) = (r, g);
                    }
                }
                (Some(low), at)
            }
        };
        out.insert(
            token.into(),
            serde_json::json!({ "ratio": ratio, "need": need, "ground": ground,
                                "below": ratio.is_some_and(|r| r < need) }),
        );
    }
    Ok(out)
}

/// A version as `Theme.qml` and the editor read it: the palette, the token values, the audit
/// result, and the contrast of the tokens the editor lists.
pub fn version_json(tokens: &Tokens, made: &Made) -> Result<Value, Error> {
    let palette: Map<String, Value> = qml::palette(tokens, &made.colors, &made.shadows)?
        .into_iter()
        .collect();
    Ok(serde_json::json!({
        "palette": palette,
        "colors": made.colors,
        "fails": made.fails,
        "ratios": ratios(&made.colors)?,
    }))
}

/// Both versions of `theme`: `{ "dark": {…}, "light": {…} }` (see [`version_json`]).
pub fn theme_json(tokens: &Tokens, theme: &Theme) -> Result<Value, Error> {
    let mut out = Map::new();
    for scheme in Scheme::ALL {
        let made = make(tokens, scheme, &theme.seed(scheme))?;
        out.insert(scheme_key(scheme).into(), version_json(tokens, &made)?);
    }
    Ok(Value::Object(out))
}

pub fn scheme_key(scheme: Scheme) -> &'static str {
    match scheme {
        Scheme::Dark => "dark",
        Scheme::Light => "light",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens() -> Tokens {
        crate::bundled()
    }

    fn known(t: &Tokens) -> Vec<String> {
        t.color.tokens.iter().map(|t| t.name.clone()).collect()
    }

    #[test]
    fn a_theme_file_reads_and_writes_back() {
        let t = tokens();
        let names = known(&t);
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let text = r##"{"format":"hyperbox-theme","version":1,"name":"Moss","author":"Lina",
            "dark":{"accent":"oklch(0.78 0.13 152)","neutral":"#232826",
                    "tokens":{"highlight":"oklch(0.60 0.12 152 / 0.30)","nope":"#000000"}},
            "light":{"accent":"#2f7d4f"}}"##;
        let (theme, notes) = read(text, &names).unwrap();
        assert_eq!(theme.name, "Moss");
        assert_eq!(notes.unknown_tokens, 1);
        assert!(!notes.newer_version);
        assert_eq!(theme.dark.as_ref().unwrap().tokens.len(), 1);
        let (again, _) = read(&theme.to_json(), &names).unwrap();
        assert_eq!(again.name, theme.name);
        assert_eq!(again.dark.unwrap().tokens, theme.dark.unwrap().tokens);
    }

    #[test]
    fn untrusted_files_never_panic() {
        let names = ["fg"];
        for text in [
            "",
            "{",
            "[]",
            "null",
            r##"{"format":"hyperbox-theme","version":1}"##,
            r##"{"format":"x","version":1,"dark":{}}"##,
            r##"{"format":"hyperbox-theme","version":99,"dark":{"accent":"oklch(nan nan nan)"}}"##,
            r##"{"format":"hyperbox-theme","version":1,"dark":{"accent":"#zzzzzz"}}"##,
            r##"{"format":"hyperbox-theme","version":1,"name":"\u0000\u0007","dark":{"tokens":{"fg":"1"}}}"##,
        ] {
            let _ = read(text, &names);
        }
        assert!(read(&"x".repeat(MAX_FILE_BYTES + 1), &names).is_err());
    }

    /// The engine's own palettes pass the audit, with and without a kept ground.
    #[test]
    fn every_seed_makes_a_passing_palette() {
        let t = tokens();
        for hue in (0..360).step_by(30) {
            for (ground_dark, ground_light) in [(0.181, 0.995), (0.30, 0.95), (0.10, 0.99)] {
                for scheme in Scheme::ALL {
                    let ground = if scheme == Scheme::Dark {
                        ground_dark
                    } else {
                        ground_light
                    };
                    let seed = Seed {
                        accent: Some(Oklch::new(0.66, 0.14, hue as f64)),
                        neutral: Some(Oklch::new(ground, 0.02, hue as f64)),
                        tokens: BTreeMap::new(),
                    };
                    let made = derive(&t, scheme, &seed).unwrap();
                    assert!(
                        made.fails.is_empty(),
                        "hue {hue} ground {ground}: {:?}",
                        made.fails
                    );
                }
            }
        }
    }

    #[test]
    fn a_kept_ground_moves_toward_the_source() {
        let t = tokens();
        let seed = |l: f64| Seed {
            accent: Some(Oklch::new(0.7, 0.1, 220.0)),
            neutral: Some(Oklch::new(l, 0.02, 260.0)),
            tokens: BTreeMap::new(),
        };
        let plain = derive(&t, Scheme::Dark, &seed(f64::NAN)).unwrap();
        let lifted = derive(&t, Scheme::Dark, &seed(0.32)).unwrap();
        let canvas = |m: &Made| Oklch::parse(&m.colors["canvas"]).unwrap().l;
        assert!(canvas(&lifted) > canvas(&plain) + 0.01);
        assert!(lifted.fails.is_empty());
    }

    #[test]
    fn edits_that_fail_are_kept_and_fix_repairs_them() {
        let t = tokens();
        let mut seed = Seed {
            accent: Some(Oklch::new(0.66, 0.14, 152.0)),
            ..Seed::default()
        };
        seed.tokens
            .insert("fg-subtle".into(), "oklch(0.5000 0.0100 152.0)".into());
        let made = make(&t, Scheme::Dark, &seed).unwrap();
        assert!(
            made.fails.iter().any(|f| f.starts_with("fg-subtle")),
            "{:?}",
            made.fails
        );
        let fixed = fix(&t, Scheme::Dark, &seed).unwrap();
        let after = make(&t, Scheme::Dark, &fixed).unwrap();
        assert!(after.fails.is_empty(), "{:?}", after.fails);
    }

    #[test]
    fn one_version_gives_the_other_its_hues() {
        let theme = Theme {
            name: "One".into(),
            dark: Some(Seed {
                accent: Some(Oklch::new(0.7, 0.15, 30.0)),
                neutral: Some(Oklch::new(0.25, 0.02, 30.0)),
                tokens: BTreeMap::new(),
            }),
            ..Theme::default()
        };
        let light = theme.seed(Scheme::Light);
        assert_eq!(light.accent, theme.dark.as_ref().unwrap().accent);
        assert!(light.neutral.unwrap().l.is_nan());
    }
}
