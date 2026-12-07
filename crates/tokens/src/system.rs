//! The System themes at run time. `tokens.json` holds an approved System palette for a sample
//! moss-green desktop (`system-dark`, `system-light`). This module moves it to the desktop's own
//! colors, keeping its OKLCH lightness steps, then checks every rule of [`crate::audit`] and moves
//! lightness where a rule fails.
//!
//! - Accent only (the XDG portal or KDE): Hyperbox's Dark or Light neutrals, the desktop accent hue.
//! - A Material palette (matugen): also the neutral hue and chroma of the desktop's surfaces.
//! - Nothing: exactly the Dark or Light theme.
//!
//! An Account dot or status color that would look like the accent, a dot or another status moves
//! the least that keeps it apart: dots by hue, lightness and chroma; status colors by lightness
//! first, so success stays green (the Hyperbox UI README, "How System works").

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::Error;
use crate::audit::{
    self, DOT_SEPARATION, DOTS, Palette, RULES, STATE_STEPS, STATUS, STATUS_PAIR_SEPARATION,
    STATUS_SEPARATION, ThemeColors,
};
use crate::color::{Oklch, Vision, contrast, delta_e, over};
use crate::model::Tokens;
use crate::qml;

/// Light or dark, as the desktop prefers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    Dark,
    Light,
}

impl Scheme {
    pub const ALL: [Scheme; 2] = [Scheme::Dark, Scheme::Light];

    /// The theme id this scheme fills, and the theme its neutrals come from without a palette.
    pub fn theme_id(self) -> &'static str {
        match self {
            Scheme::Dark => "system-dark",
            Scheme::Light => "system-light",
        }
    }

    fn base_id(self) -> &'static str {
        match self {
            Scheme::Dark => "dark",
            Scheme::Light => "light",
        }
    }
}

/// The colors the desktop gives.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DesktopColors {
    /// The accent: the portal's `accent-color`, KDE's `AccentColor`, or Material `primary`.
    pub accent: Option<Oklch>,
    /// The hue and chroma of the desktop's neutral surfaces (Material `surface`). Without it,
    /// the neutrals are Hyperbox's own.
    pub neutral: Option<(f64, f64)>,
}

/// One System theme: color and shadow token values, as in `tokens.json`.
#[derive(Debug, Clone, PartialEq)]
pub struct SystemTheme {
    pub colors: ThemeColors,
    pub shadows: ThemeColors,
}

/// How a token follows the desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    /// Takes the accent hue.
    Accent,
    /// Account dots, status colors and the star: keep their meaning; dots and status colors
    /// turn only to stay apart.
    Fixed,
    /// Calendar account hues stay distinct, with shades tuned to the neutral grid.
    CalendarAccount,
    /// Grounds, lines and text: take the neutral hue.
    Neutral,
}

fn role(token: &str) -> Role {
    if ACCENT.contains(&token) {
        Role::Accent
    } else if ["cal-1-", "cal-2-", "cal-3-", "cal-4-"]
        .iter()
        .any(|prefix| token.starts_with(prefix))
    {
        Role::CalendarAccount
    } else if DOTS.contains(&token)
        || STATUS.contains(&token)
        || DANGER_SOFT.contains(&token)
        || token == "star"
    {
        Role::Fixed
    } else {
        Role::Neutral
    }
}

/// The hot Delete target: it keeps the meaning of `danger`, like it.
const DANGER_SOFT: [&str; 2] = ["danger-soft", "danger-on-soft"];

const ACCENT: [&str; 7] = [
    "accent",
    "accent-solid",
    "accent-soft",
    "accent-on-soft",
    "highlight",
    "cal-today",
    "cal-on-today",
];

/// Shadow colors are copies of these tokens (with their own alpha); they follow them.
const SHADOW_SOURCES: [&str; 4] = ["canvas", "accent-solid", "fg", "primary"];

/// The hue step tried for a dot or status color, in degrees, both ways, up to half a circle.
const TURN_STEP: f64 = 5.0;
/// The lightness step of the contrast repair.
const L_STEP: f64 = 0.002;

/// The System theme for `scheme` on a desktop with `desktop` colors.
pub fn system_theme(
    tokens: &Tokens,
    scheme: Scheme,
    desktop: &DesktopColors,
) -> Result<SystemTheme, Error> {
    build(tokens, scheme, desktop, 0.0)
}

/// Grounds and lines: the tokens that move together when a theme keeps its source's ground lightness.
pub(crate) fn is_ground(token: &str) -> bool {
    let token = token.strip_prefix("inverted-").unwrap_or(token);
    ["canvas", "surface", "chrome", "island"]
        .iter()
        .any(|p| token.starts_with(p))
        || [
            "control-thumb",
            "line",
            "line-strong",
            "control-off",
            "control-hover",
            "control-locked",
            "control-locked-fill",
            "cal-off-hours",
        ]
        .contains(&token)
}

/// The engine: the System palette moved to `desktop`'s hues, with every ground and line moved by
/// `ground_shift` in lightness (0 keeps the designed steps), then the contrast repairs.
pub(crate) fn build(
    tokens: &Tokens,
    scheme: Scheme,
    desktop: &DesktopColors,
    ground_shift: f64,
) -> Result<SystemTheme, Error> {
    let sample = tokens.colors(scheme.theme_id())?;
    let base = tokens.colors(scheme.base_id())?;
    let dark = scheme == Scheme::Dark;

    // Start from the sample System palette where the desktop gives the color, else the base theme.
    let given = |role| match role {
        Role::Accent => desktop.accent.is_some(),
        Role::Neutral | Role::CalendarAccount => desktop.neutral.is_some(),
        Role::Fixed => false,
    };
    let source: ThemeColors = sample
        .keys()
        .map(|name| {
            let from = if given(role(name)) { &sample } else { &base };
            (name.clone(), from[name].clone())
        })
        .collect();

    let sample_accent = Oklch::parse(&sample["accent-solid"])?;
    let sample_neutral = Oklch::parse(&sample["surface"])?;
    let mut colors = ThemeColors::new();
    for (name, value) in &source {
        let v = Oklch::parse(value)?;
        // Keep the sample's lightness; take the desktop hue, and scale the chroma by how colorful
        // the desktop color is against the sample's. A gray desktop accent gives a gray accent.
        let moved = match (role(name), desktop.accent, desktop.neutral) {
            (Role::Accent, Some(accent), _) => Oklch {
                c: v.c * (accent.c / sample_accent.c).min(2.5),
                h: (v.h + accent.h - sample_accent.h).rem_euclid(360.0),
                ..v
            },
            // A light theme's ground is its own color (Solarized's cream, Gruvbox's paper): its
            // grounds take the neutral's full chroma, where the sample is near gray. Text and dark
            // grounds keep the gentle scale.
            (Role::Neutral, _, Some((hue, chroma))) => Oklch {
                c: v.c
                    * (chroma / sample_neutral.c)
                        .clamp(0.0, if !dark && is_ground(name) { 12.0 } else { 2.0 }),
                h: (v.h + hue - sample_neutral.h).rem_euclid(360.0),
                ..v
            },
            _ => {
                colors.insert(name.clone(), value.clone());
                continue;
            }
        };
        // A ground that moves next is fitted to the gamut after the move: near white there is no
        // room for its chroma, at its new lightness there is.
        let moved = if ground_shift != 0.0 && is_ground(name) {
            moved
        } else {
            moved.into_gamut()
        };
        colors.insert(name.clone(), moved.to_string());
    }
    if ground_shift != 0.0 {
        for (_, value) in colors.iter_mut().filter(|(n, _)| is_ground(n)) {
            let v = Oklch::parse(value)?;
            *value = Oklch {
                l: (v.l + ground_shift).clamp(0.0, 1.0),
                ..v
            }
            .into_gamut()
            .to_string();
        }
    }

    for token in ["accent", "accent-solid", "accent-on-soft"] {
        repair(&mut colors, token, dark)?;
    }
    // A contrast repair can move a status color back near a dot: repeat until both hold.
    for _ in 0..3 {
        keep_apart(&mut colors)?;
        for rule in &RULES {
            repair(&mut colors, rule.token, dark)?;
        }
    }
    keep_states_apart(&mut colors, dark)?;
    if ground_shift != 0.0 {
        keep_disabled_readable(&mut colors, dark)?;
    }
    darken_today(&mut colors)?;
    tune_highlight(&mut colors)?;

    let shadow_source = if desktop.neutral.is_some() {
        tokens.shadows(scheme.theme_id())?
    } else {
        tokens.shadows(scheme.base_id())?
    };
    let shadows = shadow_source
        .into_iter()
        .map(|(name, value)| Ok((name, follow(&value, &source, &colors)?)))
        .collect::<Result<_, Error>>()?;
    Ok(SystemTheme { colors, shadows })
}

/// Both System palettes as `Theme.qml` reads them: `{ "system-dark": {…}, "system-light": {…} }`.
pub fn palettes_json(tokens: &Tokens, desktop: &DesktopColors) -> Result<String, Error> {
    let mut out = Map::new();
    for scheme in Scheme::ALL {
        let theme = system_theme(tokens, scheme, desktop)?;
        let palette: Map<String, Value> = qml::palette(tokens, &theme.colors, &theme.shadows)?
            .into_iter()
            .collect();
        out.insert(scheme.theme_id().to_string(), Value::Object(palette));
    }
    serde_json::to_string(&Value::Object(out)).map_err(|e| Error::new(e.to_string()))
}

/// Each state color keeps its step from the color under it (the audit's state rule). A strongly
/// tinted light ground can shrink a step: the state moves further from its ground.
fn keep_states_apart(colors: &mut ThemeColors, dark: bool) -> Result<(), Error> {
    let step = if dark { L_STEP } else { -L_STEP };
    for (ground, state, need) in STATE_STEPS {
        let mut v = Palette(colors).get(state)?;
        while contrast(Palette(colors).rgb(ground)?, v.srgb()) < need && v.l > 0.0 && v.l < 1.0 {
            v = Oklch {
                l: (v.l + step).clamp(0.0, 1.0),
                ..v
            }
            .into_gamut();
            colors.insert(state.to_string(), v.to_string());
        }
    }
    Ok(())
}

/// Disabled text keeps 4.5:1 on the grounds a disabled control sits on (the audit's rule). Only a
/// moved ground can break it: the designed steps already hold.
fn keep_disabled_readable(colors: &mut ThemeColors, dark: bool) -> Result<(), Error> {
    const GROUNDS: [&str; 4] = [
        "surface",
        "surface-card",
        "surface-raised",
        "surface-selected",
    ];
    let step = if dark { L_STEP } else { -L_STEP };
    let mut v = Palette(colors).get("fg-disabled")?;
    while Palette(colors).worst("fg-disabled", &GROUNDS)? < 4.5 && (0.0..=1.0).contains(&v.l) {
        v = Oklch {
            l: (v.l + step).clamp(0.0, 1.0),
            ..v
        }
        .into_gamut();
        colors.insert("fg-disabled".into(), v.to_string());
        if v.l == 0.0 || v.l == 1.0 {
            break;
        }
    }
    Ok(())
}

/// Moves the lightness of `token` away from its grounds until its contrast rule passes.
pub(crate) fn repair(colors: &mut ThemeColors, token: &str, dark: bool) -> Result<(), Error> {
    let Some(rule) = RULES.iter().find(|r| r.token == token) else {
        return Ok(());
    };
    let mut v = Palette(colors).get(token)?;
    // Every ground is dark in a dark theme and light in a light one: go the other way.
    let step = if dark { L_STEP } else { -L_STEP };
    while Palette(colors).worst(token, rule.grounds)? < rule.need && (0.0..=1.0).contains(&v.l) {
        v = Oklch {
            l: (v.l + step).clamp(0.0, 1.0),
            ..v
        }
        .into_gamut();
        colors.insert(token.to_string(), v.to_string());
        if v.l == 0.0 || v.l == 1.0 {
            break;
        }
    }
    Ok(())
}

/// Moves each dot and status color the least that keeps it apart from the accent, the other dots
/// and the status colors (the separation rules of [`audit::audit`]). Red-green color blindness
/// sees mostly lightness, so a dot may also move its lightness; a status color only turns its hue
/// (its lightness is set by its AAA text rule).
fn keep_apart(colors: &mut ThemeColors) -> Result<(), Error> {
    for token in DOTS.iter().chain(&STATUS) {
        let v = Palette(colors).get(token)?;
        if apart(colors, token, v)? {
            continue;
        }
        let is_dot = DOTS.contains(token);
        // A status color may move its lightness too (its AAA rule is checked for each move).
        let max_shift = DOT_L_SHIFT;
        let chromas: &[f64] = if is_dot { &DOT_CHROMA } else { &[1.0] };
        let mut moves: Vec<Move> = (-max_shift..=max_shift)
            .flat_map(|l| {
                (-HALF_TURNS..=HALF_TURNS).flat_map(move |t| {
                    chromas.iter().map(move |&c| Move {
                        dl: f64::from(l) * DOT_L_STEP,
                        turn: f64::from(t) * TURN_STEP,
                        chroma: c,
                    })
                })
            })
            .collect();
        // A status color keeps its hue when it can (success stays green): lightness first.
        moves.sort_by(|a, b| {
            let cost = |m: &Move| if is_dot { m.cost() } else { m.status_cost() };
            cost(a).total_cmp(&cost(b))
        });
        let rule = RULES.iter().find(|r| r.token == *token);
        for Move { dl, turn, chroma } in moves.into_iter().skip(1) {
            let c = Oklch {
                l: (v.l + dl).clamp(0.0, 1.0),
                c: v.c * chroma,
                h: (v.h + turn).rem_euclid(360.0),
                ..v
            }
            .into_gamut();
            if !apart(colors, token, c)? {
                continue;
            }
            let mut tried = colors.clone();
            tried.insert(token.to_string(), c.to_string());
            if (dl != 0.0 || chroma != 1.0)
                && let Some(rule) = rule
                && Palette(&tried).worst(token, rule.grounds)? < rule.need
            {
                continue;
            }
            *colors = tried;
            break;
        }
    }
    Ok(())
}

/// A dot's lightness moves in steps of 0.02, up to 0.3 either way; its chroma may drop to these
/// shares of its own.
const DOT_L_STEP: f64 = 0.02;
const DOT_L_SHIFT: i32 = 15;
const DOT_CHROMA: [f64; 3] = [1.0, 0.7, 0.45];
const HALF_TURNS: i32 = (180.0 / TURN_STEP) as i32;

/// A change tried on a dot or status color.
#[derive(Debug, Clone, Copy)]
struct Move {
    dl: f64,
    turn: f64,
    chroma: f64,
}

impl Move {
    /// Cheapest first: 0.02 of lightness costs as much as a 20° turn or 15% less chroma.
    fn cost(self) -> f64 {
        self.dl.abs() / 0.02 + self.turn.abs() / 20.0 + (1.0 - self.chroma) / 0.15
    }

    /// For a status color: any lightness move comes before any hue turn.
    fn status_cost(self) -> f64 {
        self.dl.abs() / 0.02 + self.turn.abs() / TURN_STEP * 1000.0
    }
}

/// Whether `token` with the color `c` meets the separation rules against the other colors.
fn apart(colors: &ThemeColors, token: &str, c: Oklch) -> Result<bool, Error> {
    let p = Palette(colors);
    let rgb = c.srgb();
    let far = |other: &str, visions: &[Vision], need: f64| -> Result<bool, Error> {
        let other = p.rgb(other)?;
        Ok(visions.iter().all(|&v| delta_e(rgb, other, v) >= need))
    };
    let mut ok = true;
    if DOTS.contains(&token) {
        ok &= far("accent-solid", &Vision::ALL, DOT_SEPARATION)?;
        for dot in DOTS.iter().filter(|d| **d != token) {
            ok &= far(dot, &Vision::ALL, DOT_SEPARATION)?;
        }
        for status in STATUS {
            ok &= far(status, &[Vision::Normal], STATUS_SEPARATION)?;
        }
    } else {
        // A status color must not read as the accent (the unread dot), a dot, or another status.
        ok &= far("accent-solid", &[Vision::Normal], DOT_SEPARATION)?;
        for dot in DOTS {
            ok &= far(dot, &[Vision::Normal], STATUS_SEPARATION)?;
        }
        for status in STATUS.iter().filter(|s| **s != token) {
            ok &= far(status, &[Vision::Normal], STATUS_PAIR_SEPARATION)?;
        }
    }
    Ok(ok)
}

/// Moves the search highlight's alpha until text stays AAA on it and it still shows on every ground.
/// Today always carries near-white text, including on a light desktop: darken the today ground
/// until that text is AAA. An error when even black is not enough (the text is too dark).
fn darken_today(colors: &mut ThemeColors) -> Result<(), Error> {
    let mut today = Palette(colors).get("cal-today")?;
    let on_today = Palette(colors).rgb("cal-on-today")?;
    while contrast(on_today, today.srgb()) < audit::AAA {
        if today.l == 0.0 {
            return Err(Error::new(format!(
                "cal-on-today {} does not reach AAA on any cal-today lightness",
                Palette(colors).get("cal-on-today")?
            )));
        }
        today = Oklch {
            l: (today.l - 0.002).max(0.0),
            ..today
        }
        .into_gamut();
        colors.insert("cal-today".into(), today.to_string());
    }
    Ok(())
}

fn tune_highlight(colors: &mut ThemeColors) -> Result<(), Error> {
    let fails = |colors: &ThemeColors| -> Result<(bool, bool), Error> {
        let p = Palette(colors);
        let (h, fg) = (p.get("highlight")?, p.rgb("fg")?);
        let mut text = false;
        let mut faint = false;
        for g in audit::GROUNDS.iter().filter(|g| **g != "control-thumb") {
            let ground = p.rgb(g)?;
            let mixed = over(h.srgb(), h.alpha, ground);
            text |= contrast(fg, mixed) < audit::AAA;
            faint |= contrast(mixed, ground) < 1.4;
        }
        Ok((text, faint))
    };
    for _ in 0..40 {
        let step = match fails(colors)? {
            (false, false) | (true, true) => return Ok(()),
            (true, false) => -0.01,
            (false, true) => 0.01,
        };
        let h = Palette(colors).get("highlight")?;
        let alpha = ((h.alpha + step) * 100.0).round() / 100.0;
        colors.insert(
            "highlight".into(),
            h.with_alpha(alpha.clamp(0.05, 0.6)).to_string(),
        );
    }
    Ok(())
}

/// A shadow list with each color that copies a [`SHADOW_SOURCES`] token replaced by that token's
/// new value, keeping the shadow's alpha. Other colors (black) stay.
fn follow(shadow: &str, source: &ThemeColors, colors: &ThemeColors) -> Result<String, Error> {
    let mut out = String::new();
    let mut rest = shadow;
    while let Some(start) = rest.find("oklch(") {
        let end = start
            + rest[start..]
                .find(')')
                .ok_or_else(|| Error::new(format!("unclosed oklch( in {shadow:?}")))?;
        let found = Oklch::parse(&rest[start..=end])?;
        let same = |token: &&&str| {
            Oklch::parse(&source[**token])
                .is_ok_and(|s| s.with_alpha(1.0).to_string() == found.with_alpha(1.0).to_string())
        };
        let replaced = match SHADOW_SOURCES.iter().find(same) {
            Some(token) => Oklch::parse(&colors[*token])?.with_alpha(found.alpha),
            None => found,
        };
        out.push_str(&rest[..start]);
        out.push_str(&replaced.to_string());
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// The tokens of `scheme` on `desktop`, in the shape of `tokens.json` color values.
pub fn tokens_json_values(
    tokens: &Tokens,
    desktop: &DesktopColors,
) -> Result<BTreeMap<String, BTreeMap<String, String>>, Error> {
    let mut out: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for scheme in Scheme::ALL {
        for (name, value) in system_theme(tokens, scheme, desktop)?.colors {
            out.entry(name)
                .or_default()
                .insert(scheme.theme_id().to_string(), value);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens() -> Tokens {
        crate::bundled()
    }

    #[test]
    fn no_desktop_colors_is_the_dark_or_light_theme() {
        let tokens = tokens();
        for (scheme, base) in [(Scheme::Dark, "dark"), (Scheme::Light, "light")] {
            let theme = system_theme(&tokens, scheme, &DesktopColors::default()).unwrap();
            assert_eq!(theme.colors, tokens.colors(base).unwrap(), "{base} colors");
            assert_eq!(
                theme.shadows,
                tokens.shadows(base).unwrap(),
                "{base} shadows"
            );
        }
    }

    #[test]
    fn the_sample_desktop_gives_the_approved_system_palette() {
        let tokens = tokens();
        for scheme in Scheme::ALL {
            let sample = tokens.colors(scheme.theme_id()).unwrap();
            let surface = Oklch::parse(&sample["surface"]).unwrap();
            let desktop = DesktopColors {
                accent: Some(Oklch::parse(&sample["accent-solid"]).unwrap()),
                neutral: Some((surface.h, surface.c)),
            };
            let theme = system_theme(&tokens, scheme, &desktop).unwrap();
            // Every color, status colors included (the engine reproduces the
            // Designer's status values).
            for (name, value) in &theme.colors {
                assert_eq!(value, &sample[name], "{} {name}", scheme.theme_id());
            }
            assert_eq!(theme.shadows, tokens.shadows(scheme.theme_id()).unwrap());
        }
    }

    /// Every accent a desktop can give, with and without a Material neutral, in both schemes:
    /// the palette passes every rule of `audit`.
    #[test]
    fn every_desktop_accent_passes_the_audit() {
        let tokens = tokens();
        let mut fails = Vec::new();
        let mut count = 0;
        for hue in (0..360).step_by(15) {
            for chroma in [0.0, 0.01, 0.04, 0.1, 0.18, 0.3] {
                for lightness in [0.35, 0.6, 0.85] {
                    let accent = Oklch::new(lightness, chroma, f64::from(hue)).into_gamut();
                    for neutral in [
                        None,
                        Some((f64::from(hue), 0.012)),
                        Some((f64::from(hue), 0.03)),
                    ] {
                        for scheme in Scheme::ALL {
                            let desktop = DesktopColors {
                                accent: Some(accent),
                                neutral,
                            };
                            let theme = match system_theme(&tokens, scheme, &desktop) {
                                Ok(theme) => theme,
                                Err(e) => {
                                    fails.push(format!("{} {accent}: {e}", scheme.theme_id()));
                                    continue;
                                }
                            };
                            count += 1;
                            let today = Palette(&theme.colors);
                            if contrast(
                                today.rgb("cal-on-today").unwrap(),
                                today.rgb("cal-today").unwrap(),
                            ) < audit::AAA
                            {
                                fails.push(format!(
                                    "{} {accent}: cal-on-today below AAA",
                                    scheme.theme_id()
                                ));
                            }
                            for f in audit::audit(&theme.colors).unwrap() {
                                fails.push(format!(
                                    "{} {accent} {neutral:?}: {f}",
                                    scheme.theme_id()
                                ));
                            }
                        }
                    }
                }
            }
        }
        let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
        for f in &fails {
            let kind = f
                .split(": ")
                .nth(1)
                .unwrap_or(f)
                .split(" ΔE")
                .next()
                .unwrap_or(f)
                .split(" worst")
                .next()
                .unwrap_or(f);
            *kinds.entry(kind.to_string()).or_default() += 1;
        }
        assert!(
            fails.is_empty(),
            "{} failures in {count} palettes: {kinds:#?} {:#?}",
            fails.len(),
            &fails[..fails.len().min(60)]
        );
    }

    #[test]
    fn today_reports_text_that_no_ground_can_carry() {
        let mut colors = ThemeColors::new();
        colors.insert("cal-today".into(), "oklch(0.5000 0.1000 270.0)".into());
        colors.insert("cal-on-today".into(), "oklch(0.3000 0 0)".into());
        assert!(darken_today(&mut colors).is_err());
        colors.insert("cal-on-today".into(), "oklch(0.9900 0 0)".into());
        darken_today(&mut colors).unwrap();
        let today = Palette(&colors);
        assert!(
            contrast(
                today.rgb("cal-on-today").unwrap(),
                today.rgb("cal-today").unwrap()
            ) >= audit::AAA
        );
    }

    #[test]
    fn gray_desktop_changes_today_and_preserves_calendar_account_hues() {
        let tokens = tokens();
        let gray_desktop = DesktopColors {
            accent: Some(Oklch::new(0.65, 0.0, 0.0)),
            neutral: Some((32.0, 0.0)),
        };
        for scheme in Scheme::ALL {
            let theme = system_theme(&tokens, scheme, &gray_desktop).unwrap();
            let colors = Palette(&theme.colors);
            assert_eq!(colors.get("cal-today").unwrap().c, 0.0);
            assert_eq!(colors.get("cal-off-hours").unwrap().c, 0.0);
            assert!(
                contrast(
                    colors.rgb("cal-on-today").unwrap(),
                    colors.rgb("cal-today").unwrap()
                ) >= audit::AAA
            );
            let sample = tokens.colors(scheme.theme_id()).unwrap();
            for family in 1..=4 {
                let name = format!("cal-{family}-fill");
                assert_eq!(theme.colors[&name], sample[&name]);
            }
        }
    }

    #[test]
    fn the_hot_delete_colors_keep_their_meaning_on_every_desktop() {
        let tokens = tokens();
        let desktop = DesktopColors {
            accent: Some(Oklch::new(0.6, 0.18, 140.0)),
            neutral: Some((140.0, 0.03)),
        };
        for scheme in Scheme::ALL {
            let base = tokens.colors(scheme.base_id()).unwrap();
            let theme = system_theme(&tokens, scheme, &desktop).unwrap();
            for token in DANGER_SOFT {
                assert_eq!(theme.colors[token], base[token], "{token}");
            }
        }
    }

    #[test]
    fn a_dot_like_the_accent_turns_away() {
        let tokens = tokens();
        let acct1 = Oklch::parse(&tokens.colors("dark").unwrap()["acct-1"]).unwrap();
        let desktop = DesktopColors {
            accent: Some(acct1),
            neutral: None,
        };
        let theme = system_theme(&tokens, Scheme::Dark, &desktop).unwrap();
        let moved = Oklch::parse(&theme.colors["acct-1"]).unwrap();
        assert!(
            (moved.h - acct1.h).abs() >= TURN_STEP,
            "acct-1 turned from {} to {}",
            acct1.h,
            moved.h
        );
        assert!(audit::audit(&theme.colors).unwrap().is_empty());
    }

    #[test]
    fn palettes_json_has_both_system_themes() {
        let json: Value =
            serde_json::from_str(&palettes_json(&tokens(), &DesktopColors::default()).unwrap())
                .unwrap();
        assert_eq!(json["system-dark"]["canvas"], "#111115");
        assert_eq!(json["system-light"]["canvas"], "#ffffff");
        assert!(json["system-dark"]["shadowFocusRings"].is_array());
    }
}
