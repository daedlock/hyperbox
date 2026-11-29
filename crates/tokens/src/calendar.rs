//! Calendar server colors (HB-201; docs/adr/0016 "Owner decisions (2026-11-18)"): how the color a
//! server gives a calendar (CalDAV `calendar-color`, Google `backgroundColor`, Graph `hexColor`)
//! becomes its seven event colors in one theme. The rule and its reasons are on the CalendarColors
//! design-system page; the tests compare this code with the reference values in
//! `calendar/reference.json`.
//!
//! The steps of the reference are kept as they are, including where it rounds each color to the
//! token form before it measures contrast: a contrast that sits on a boundary then moves the same
//! lightness step in both copies.

use crate::color::{Oklch, contrast, luminance, parse_hex};

/// Text: 7:1 with a margin.
const AAA: f64 = 7.05;
/// The bar and the check mark: 3:1 with a margin.
const BAR: f64 = 3.05;
/// Under this chroma a color is a gray: it takes the gray hue of the grounds.
const NEUTRAL: f64 = 0.035;
const GRAY_HUE: f64 = 285.0;
/// Two calendars closer than this (OKLab ΔE × 100, at the point [`key`] gives) are too close.
const MIN_DE: f64 = 6.0;
const TURN_STEP: u32 = 3;
const TURN_MAX: u32 = 30;
/// The lightness step of a contrast search.
const L_STEP: f64 = 0.002;
/// The chroma step of the gamut trim.
const C_STEP: f64 = 0.002;
/// Above any sRGB color (the most is about 0.32): the gamut trim starts here at most, so it ends
/// within 200 steps for any chroma. No server color reaches it, so no output changes.
const MAX_CHROMA: f64 = 0.4;

/// The hues a person can pick, in the order of CalendarColorMenu: Red, Orange, Amber, Yellow,
/// Lime, Green, Teal, Cyan, Blue, Indigo, Violet, Pink. Each is `oklch(0.65 0.15 H)`.
pub const PICKS: [f64; 12] = [
    25.0, 55.0, 85.0, 110.0, 140.0, 160.0, 185.0, 210.0, 240.0, 270.0, 300.0, 335.0,
];

/// The picked color of [`PICKS`]`[index]`.
pub fn pick(index: usize) -> Option<Oklch> {
    PICKS.get(index).map(|&h| Oklch::new(0.65, 0.15, h))
}

/// One theme family's ladder: per step, the fill (L, C) and the bar's lightness shift.
struct Family {
    steps: [((f64, f64), f64); 3],
    hover: f64,
    ink: (f64, f64),
    past: (f64, f64),
    past_ink: (f64, f64),
}

/// The CalendarColors spec: the dark family and its server steps.
const DARK: Family = Family {
    steps: [
        ((0.360, 0.105), 0.0),
        ((0.395, 0.080), 0.09),
        ((0.315, 0.095), -0.15),
    ],
    hover: 0.030,
    ink: (0.900, 0.080),
    past: (0.255, 0.040),
    past_ink: (0.780, 0.045),
};
const LIGHT: Family = Family {
    steps: [
        ((0.915, 0.065), 0.0),
        ((0.962, 0.036), 0.14),
        ((0.865, 0.080), -0.11),
    ],
    hover: -0.045,
    ink: (0.420, 0.140),
    past: (0.965, 0.022),
    past_ink: (0.480, 0.060),
};
/// Dark-theme yellows (hues 80–130) read muddy at the common fill: their own fills and hover.
const YELLOW_DARK: [(f64, f64); 3] = [(0.410, 0.072), (0.445, 0.055), (0.370, 0.065)];
const YELLOW_DARK_HOVER: f64 = 0.025;

/// The server string as OKLCH: `#RGB`, `#RRGGBB` or `#RRGGBBAA` (the alpha is ignored). `None`
/// for anything else: an empty string, Graph's `auto`, a name or a broken value.
pub fn read(value: &str) -> Option<Oklch> {
    let hex = value.trim().strip_prefix('#')?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let six = match hex.len() {
        3 => hex.chars().flat_map(|c| [c, c]).collect(),
        6 | 8 => hex[..6].to_owned(),
        _ => return None,
    };
    parse_hex(&six).map(Oklch::from_srgb)
}

/// What one calendar brings to [`separate`], in the fixed order of the calendars.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Source {
    /// No color, or the person chose the account color: the account shades.
    None,
    /// The server's color ([`read`]).
    Server(Oklch),
    /// The person's pick: it never moves and never moves another calendar. A pick out of the
    /// OKLCH range or not finite keeps the account shades.
    Picked(Oklch),
}

/// Where [`separate`] puts a calendar: its color (the hue maybe turned) and its ladder step (0, 1
/// lighter, 2 darker).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    pub color: Oklch,
    pub step: usize,
}

/// A color the rule can tone: finite, in the OKLCH range, a chroma no sRGB color passes. A pick
/// comes from the person's store and is checked; a server color comes from [`read`].
fn usable(c: Oklch) -> bool {
    (0.0..=1.0).contains(&c.l) && (0.0..=MAX_CHROMA).contains(&c.c) && c.h.is_finite()
}

/// The point where two colors are compared: one lightness, chroma by the server's chroma.
fn key(c: Oklch) -> Oklch {
    if c.c < NEUTRAL {
        Oklch::new(0.70, 0.0, 0.0)
    } else {
        Oklch::new(0.70, 0.15 * chroma_factor(c.c), c.h)
    }
}

fn chroma_factor(c: f64) -> f64 {
    (c / 0.13).clamp(0.55, 1.0)
}

/// OKLab distance × 100 of two OKLCH points (no gamut mapping, as the reference).
fn distance(p: Oklch, q: Oklch) -> f64 {
    let lab = |o: Oklch| {
        let h = o.h.to_radians();
        (o.l, o.c * h.cos(), o.c * h.sin())
    };
    let (a, b) = (lab(p), lab(q));
    100.0 * ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2) + (a.2 - b.2).powi(2)).sqrt()
}

/// Near-identical colors. Server colors come in a fixed order (accounts, then each server's order);
/// a later calendar too close to an earlier one turns its hue by the smallest 3° step (up to 30°)
/// that frees it, else it takes the lighter, then the darker step of the ladder. Earlier calendars
/// never move. A pick passes as it is. `None` keeps the account shades.
pub fn separate(sources: &[Source]) -> Vec<Option<Placed>> {
    let mut taken: Vec<(Oklch, usize)> = Vec::new();
    let free = |c: Oklch, taken: &[(Oklch, usize)]| {
        taken.iter().all(|(q, _)| distance(key(c), *q) >= MIN_DE)
    };
    sources
        .iter()
        .map(|source| {
            let color = match *source {
                Source::None => return None,
                Source::Picked(color) if usable(color) => return Some(Placed { color, step: 0 }),
                Source::Picked(_) => return None,
                Source::Server(color) => color,
            };
            let turn = || {
                (TURN_STEP..=TURN_MAX)
                    .step_by(TURN_STEP as usize)
                    .flat_map(|turn| [f64::from(turn), -f64::from(turn)])
                    .map(|d| Oklch::new(color.l, color.c, (color.h + d).rem_euclid(360.0)))
                    .find(|c| free(*c, &taken))
            };
            let placed = if free(color, &taken) {
                Placed { color, step: 0 }
            } else if let Some(turned) = (color.c >= NEUTRAL).then(turn).flatten() {
                Placed {
                    color: turned,
                    step: 0,
                }
            } else {
                // A crowded hue or a second gray: the color stays, the ladder step changes.
                let used: Vec<usize> = taken
                    .iter()
                    .filter(|(q, _)| distance(key(color), *q) < MIN_DE)
                    .map(|&(_, step)| step)
                    .collect();
                let step = [1, 2].into_iter().find(|s| !used.contains(s)).unwrap_or(2);
                Placed { color, step }
            };
            taken.push((key(placed.color), placed.step));
            Some(placed)
        })
        .collect()
}

/// The grounds a calendar color must stand out from in one theme, as sRGB.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grounds {
    pub canvas: [f64; 3],
    pub surface: [f64; 3],
    pub surface_hover: [f64; 3],
    pub off_hours: [f64; 3],
}

impl Grounds {
    /// `canvas`, `surface`, `surface-hover` and `cal-off-hours` as `#rrggbb` (QML colors).
    pub fn from_hex(
        canvas: &str,
        surface: &str,
        surface_hover: &str,
        off_hours: &str,
    ) -> Option<Self> {
        Some(Self {
            canvas: parse_hex(canvas)?,
            surface: parse_hex(surface)?,
            surface_hover: parse_hex(surface_hover)?,
            off_hours: parse_hex(off_hours)?,
        })
    }

    fn all(&self) -> [[f64; 3]; 4] {
        [
            self.canvas,
            self.surface,
            self.surface_hover,
            self.off_hours,
        ]
    }

    /// A dark theme: a dark canvas (the design-system copy decides the same way).
    pub fn dark(&self) -> bool {
        luminance(self.canvas) < 0.18
    }
}

/// The seven event colors of one calendar in one theme.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tone {
    pub fill: Oklch,
    pub hover: Oklch,
    /// The 3px edge, the sidebar check and every swatch: 3:1 on the grid.
    pub bar: Oklch,
    /// Title and time: 7:1 on the fill, the hover and the grid.
    pub ink: Oklch,
    /// The check mark on the bar.
    pub on_bar: Oklch,
    pub past: Oklch,
    pub past_ink: Oklch,
}

/// The color in sRGB with its chroma trimmed into the gamut, rounded to the token form, as the
/// reference's `col()` then `parse()`.
fn col(l: f64, c: f64, h: f64) -> Oklch {
    let l = l.clamp(0.0, 1.0);
    let mut c = c.min(MAX_CHROMA);
    while c > 0.0 && !Oklch::new(l, c, h).in_gamut() {
        c -= C_STEP;
    }
    let round = |v: f64, places: usize| -> f64 {
        format!("{v:.places$}")
            .parse()
            .expect("a formatted number parses")
    };
    let c = c.max(0.0);
    if c < 0.0005 {
        Oklch::new(round(l, 4), 0.0, 0.0)
    } else {
        Oklch::new(round(l, 4), round(c, 4), round(h, 1))
    }
}

fn worst(fg: Oklch, grounds: &[[f64; 3]]) -> f64 {
    let fg = fg.srgb();
    grounds
        .iter()
        .map(|g| contrast(fg, *g))
        .fold(f64::INFINITY, f64::min)
}

/// Moves lightness away from the grounds (up in a dark theme) until the color meets `need`.
fn solve(l: f64, c: f64, h: f64, grounds: &[[f64; 3]], up: bool, need: f64) -> f64 {
    let mut l = l.clamp(0.001, 0.999);
    while worst(col(l, c, h), grounds) < need && 0.0 < l && l < 1.0 {
        l += if up { L_STEP } else { -L_STEP };
    }
    l
}

/// The seven colors of a placed calendar color on `grounds`.
pub fn tone(placed: Placed, grounds: &Grounds) -> Tone {
    let dark = grounds.dark();
    let f = if dark { &DARK } else { &LIGHT };
    let Oklch { l, c, h, .. } = placed.color;
    let neutral = c < NEUTRAL;
    let hue = if neutral { GRAY_HUE } else { h };
    let k = if neutral { 0.0 } else { chroma_factor(c) };
    let step = placed.step.min(2);
    let ((mut fill_l, mut fill_c), bar_shift) = f.steps[step];
    let mut hover = f.hover;
    if dark && !neutral && (80.0..=130.0).contains(&h) {
        (fill_l, fill_c) = YELLOW_DARK[step];
        hover = YELLOW_DARK_HOVER;
    }
    let fill_c = if neutral { 0.012 } else { fill_c * k };
    let walls = grounds.all();
    let ink_c = if neutral { 0.03 } else { f.ink.1 };
    // The ink reaches 7:1 on the fill, the hover and the grid; where it cannot, the fills step
    // away from it together.
    let mut drop = 0.0_f64;
    let (fill, hover, ink) = loop {
        let fill = col(fill_l - drop, fill_c, hue);
        let hover = col(fill_l - drop + hover, fill_c, hue);
        let tiles = [fill.srgb(), hover.srgb()];
        let grounds: Vec<_> = tiles.iter().chain(&walls).copied().collect();
        let ink = col(solve(f.ink.0, ink_c, hue, &grounds, dark, AAA), ink_c, hue);
        if worst(ink, &tiles) >= AAA || drop.abs() > 0.1 {
            break (fill, hover, ink);
        }
        drop += if dark { 0.005 } else { -0.005 };
    };
    let bar_c = if neutral { 0.02 } else { c };
    let bar = col(
        solve(l + bar_shift, bar_c, hue, &walls, dark, BAR),
        bar_c,
        hue,
    );
    let past = col(
        f.past.0,
        if neutral {
            0.008
        } else {
            f.past.1 * k.max(0.55)
        },
        hue,
    );
    let past_ink_c = if neutral { 0.02 } else { f.past_ink.1 };
    let past_grounds: Vec<_> = std::iter::once(past.srgb()).chain(walls).collect();
    let past_ink = col(
        solve(f.past_ink.0, past_ink_c, hue, &past_grounds, dark, AAA),
        past_ink_c,
        hue,
    );
    let marks = [
        col(0.18, if neutral { 0.0 } else { 0.03 }, hue),
        col(0.99, if neutral { 0.0 } else { 0.008 }, hue),
    ];
    let on_bar = if contrast(marks[0].srgb(), bar.srgb()) >= contrast(marks[1].srgb(), bar.srgb()) {
        marks[0]
    } else {
        marks[1]
    };
    Tone {
        fill,
        hover,
        bar,
        ink,
        on_bar,
        past,
        past_ink,
    }
}

#[cfg(test)]
mod tests;
