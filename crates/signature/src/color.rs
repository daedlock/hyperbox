//! Colours: CSS colour values in every form, OKLCH, WCAG contrast, and the accent tones.
//!
//! The accent tones follow the approved prototype: a preset has fixed tones; a custom colour
//! keeps its hue and strength (OKLCH chroma) and only its lightness moves, just far enough to
//! read: links 4.5:1 on white, light links 4.5:1 on the dark paper, icons 3:1 on white and on
//! dark. The rule keeps the picked colour.

use std::fmt;

/// An opaque sRGB colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

/// A CSS colour with its alpha (0 to 1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    pub rgb: Rgb,
    pub alpha: f64,
}

pub const WHITE: Rgb = Rgb::new(0xff, 0xff, 0xff);
/// The paper of a dark mail program (Apple Mail, Gmail and Outlook are within a few steps).
pub const DARK_PAPER: Rgb = Rgb::new(0x1c, 0x1c, 0x1f);
/// The darker paper the icon tones are checked on.
pub const DARK_ICON_PAPER: Rgb = Rgb::new(0x1f, 0x1f, 0x1f);

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Rgb {
        Rgb { r, g, b }
    }

    /// `#rrggbb` (or `#rgb`) only.
    pub fn from_hex(s: &str) -> Option<Rgb> {
        let c = parse(s)?;
        let hex = s.trim().strip_prefix('#')?;
        (c.alpha == 1.0 && (hex.len() == 6 || hex.len() == 3)).then_some(c.rgb)
    }

    pub fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    /// WCAG 2 relative luminance.
    pub fn luminance(self) -> f64 {
        0.2126 * lin(self.r) + 0.7152 * lin(self.g) + 0.0722 * lin(self.b)
    }

    /// OKLCH: lightness (0 to 1), chroma, hue in radians.
    pub fn oklch(self) -> Oklch {
        let (r, g, b) = (lin(self.r), lin(self.g), lin(self.b));
        let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
        let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
        let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
        let big_l = 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s;
        let a = 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s;
        let bb = 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s;
        Oklch {
            l: big_l,
            c: a.hypot(bb),
            h: bb.atan2(a),
        }
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.hex())
    }
}

/// An OKLCH colour; `h` in radians.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Oklch {
    pub l: f64,
    pub c: f64,
    pub h: f64,
}

impl Oklch {
    /// The nearest sRGB colour (each channel clamped).
    pub fn rgb(self) -> Rgb {
        let (a, b) = (self.c * self.h.cos(), self.c * self.h.sin());
        let cube = |x: f64| x * x * x;
        let l = cube(self.l + 0.3963377774 * a + 0.2158037573 * b);
        let m = cube(self.l - 0.1055613458 * a - 0.0638541728 * b);
        let s = cube(self.l - 0.0894841775 * a - 1.2914855480 * b);
        let r = 4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s;
        let g = -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s;
        let bl = -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s;
        Rgb::new(gam(r), gam(g), gam(bl))
    }
}

fn lin(c: u8) -> f64 {
    let c = c as f64 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn gam(c: f64) -> u8 {
    let c = if c <= 0.0031308 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    let c = if c.is_nan() { 0.0 } else { c.clamp(0.0, 1.0) };
    (c * 255.0).round() as u8
}

/// WCAG 2 contrast ratio.
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (x, y) = (a.luminance(), b.luminance());
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// `color` drawn at its alpha over `under`.
pub fn over(color: Color, under: Rgb) -> Rgb {
    let mix = |a: u8, b: u8| {
        (a as f64 * color.alpha + b as f64 * (1.0 - color.alpha))
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Rgb::new(
        mix(color.rgb.r, under.r),
        mix(color.rgb.g, under.g),
        mix(color.rgb.b, under.b),
    )
}

/// What a dark mail program does to one colour: lightness flipped in OKLCH (hue and chroma
/// kept), then lifted in steps of 0.02 until it has `need` against `under` (0: no lift).
pub fn flip(rgb: Rgb, need: f64, under: Rgb) -> Rgb {
    let o = rgb.oklch();
    let mut l = 1.0 - 0.9 * o.l;
    let mut out = Oklch { l, ..o }.rgb();
    while need > 0.0 && contrast(out, under) < need && l < 0.98 {
        l += 0.02;
        out = Oklch { l, ..o }.rgb();
    }
    out
}

/// Moves the lightness away from `under` in steps of 0.02 until `rgb` has `need` against it.
pub fn lift(rgb: Rgb, need: f64, under: Rgb) -> Rgb {
    let o = rgb.oklch();
    let dir = if under.oklch().l > 0.5 { -0.02 } else { 0.02 };
    let (mut l, mut out) = (o.l, rgb);
    while contrast(out, under) < need && (0.02..=0.98).contains(&l) {
        l += dir;
        out = Oklch { l, ..o }.rgb();
    }
    out
}

/// Moves the lightness by 0.01 in `dir` until `rgb` has `need` against `under` (60 steps at
/// most).
fn tone(rgb: Rgb, under: Rgb, need: f64, dir: f64) -> Rgb {
    let o = rgb.oklch();
    let (mut l, mut out) = (o.l, rgb);
    for _ in 0..60 {
        if contrast(out, under) >= need {
            break;
        }
        l += dir * 0.01;
        out = Oklch { l, ..o }.rgb();
    }
    out
}

/// The six accent presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Preset {
    Indigo,
    Ink,
    Teal,
    Coral,
    Plum,
    Sky,
}

impl Preset {
    pub const ALL: [Preset; 6] = [
        Preset::Indigo,
        Preset::Ink,
        Preset::Teal,
        Preset::Coral,
        Preset::Plum,
        Preset::Sky,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Preset::Indigo => "indigo",
            Preset::Ink => "ink",
            Preset::Teal => "teal",
            Preset::Coral => "coral",
            Preset::Plum => "plum",
            Preset::Sky => "sky",
        }
    }

    pub fn from_id(id: &str) -> Option<Preset> {
        Preset::ALL.into_iter().find(|p| p.id() == id)
    }

    /// The colour, the links on white, the links on dark, the icons (3:1 on white and dark).
    fn table(self) -> [Rgb; 3] {
        let h = |v: u32| Rgb::new((v >> 16) as u8, (v >> 8) as u8, v as u8);
        match self {
            Preset::Indigo => [h(0x4f46e5), h(0xa5b4fc), h(0x5b5bf0)],
            Preset::Ink => [h(0x27272a), h(0xe4e4e7), h(0x6b6b74)],
            Preset::Teal => [h(0x0f766e), h(0x5eead4), h(0x0d8a7f)],
            Preset::Coral => [h(0xc2410c), h(0xfdba74), h(0xc2410c)],
            Preset::Plum => [h(0x86198f), h(0xf0abfc), h(0xb02bbd)],
            Preset::Sky => [h(0x0369a1), h(0x7dd3fc), h(0x0377b3)],
        }
    }

    pub fn color(self) -> Rgb {
        self.table()[0]
    }
}

/// The tones one accent gives a signature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tones {
    /// The picked colour: the rule and the logo placeholder.
    pub rule: Rgb,
    /// Links on white: 4.5:1.
    pub link: Rgb,
    /// Links on the dark paper: 4.5:1.
    pub dark_link: Rgb,
    /// Link icons, PNGs that dark mail programs never recolour: 3:1 on white and on dark.
    pub icon: Rgb,
}

pub fn preset_tones(p: Preset) -> Tones {
    let [c, dark_link, icon] = p.table();
    Tones {
        rule: c,
        link: c,
        dark_link,
        icon,
    }
}

/// The tones of a custom colour.
pub fn custom_tones(c: Rgb) -> Tones {
    let mut icon = tone(c, WHITE, 3.0, -1.0);
    if contrast(icon, DARK_ICON_PAPER) < 3.0 {
        let o = c.oklch();
        icon = Oklch {
            l: 0.6,
            c: o.c.min(0.2),
            h: o.h,
        }
        .rgb();
    }
    Tones {
        rule: c,
        link: tone(c, WHITE, 4.5, -1.0),
        dark_link: tone(c, DARK_PAPER, 4.5, 1.0),
        icon,
    }
}

/// Reads a CSS colour: `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb()`/`rgba()`,
/// `hsl()`/`hsla()` (comma or space syntax, `/ alpha`), `oklch()`, and the named colours.
/// `None` for anything else (`transparent`, `currentColor`, `inherit`, a gradient).
pub fn parse(s: &str) -> Option<Color> {
    let s = s.trim().to_ascii_lowercase();
    if let Some(hex) = s.strip_prefix('#') {
        return parse_hex(hex);
    }
    if let Some(open) = s.find('(') {
        let name = s[..open].trim();
        let inner = s[open + 1..].strip_suffix(')')?;
        let (args, alpha) = split_args(inner)?;
        let alpha = match alpha {
            Some(a) => number_or_percent(&a, 1.0)?.clamp(0.0, 1.0),
            None => 1.0,
        };
        let rgb = match (name, args.as_slice()) {
            ("rgb" | "rgba", [r, g, b]) => Rgb::new(channel(r)?, channel(g)?, channel(b)?),
            ("hsl" | "hsla", [h, sat, l]) => hsl(angle(h)?, percent(sat)?, percent(l)?),
            ("oklch", [l, c, h]) => Oklch {
                l: number_or_percent(l, 1.0)?.clamp(0.0, 1.0),
                c: number_or_percent(c, 0.4)?.max(0.0),
                h: angle(h)?.to_radians(),
            }
            .rgb(),
            _ => return None,
        };
        return Some(Color { rgb, alpha });
    }
    named(&s).map(|v| Color {
        rgb: Rgb::new((v >> 16) as u8, (v >> 8) as u8, v as u8),
        alpha: 1.0,
    })
}

fn parse_hex(hex: &str) -> Option<Color> {
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let digit = |i: usize| u8::from_str_radix(&hex[i..i + 1], 16).ok();
    let pair = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    let (r, g, b, a) = match hex.len() {
        3 | 4 => (
            digit(0)? * 17,
            digit(1)? * 17,
            digit(2)? * 17,
            if hex.len() == 4 { digit(3)? * 17 } else { 255 },
        ),
        6 | 8 => (
            pair(0)?,
            pair(2)?,
            pair(4)?,
            if hex.len() == 8 { pair(6)? } else { 255 },
        ),
        _ => return None,
    };
    Some(Color {
        rgb: Rgb::new(r, g, b),
        alpha: a as f64 / 255.0,
    })
}

/// The arguments of a colour function and its alpha, in either syntax.
fn split_args(inner: &str) -> Option<(Vec<String>, Option<String>)> {
    let (main, slash_alpha) = match inner.split_once('/') {
        Some((m, a)) => (m, Some(a.trim().to_owned())),
        None => (inner, None),
    };
    let mut args: Vec<String> = if main.contains(',') {
        main.split(',').map(|a| a.trim().to_owned()).collect()
    } else {
        main.split_whitespace().map(str::to_owned).collect()
    };
    let alpha = if args.len() == 4 && slash_alpha.is_none() {
        args.pop()
    } else {
        slash_alpha
    };
    (args.len() == 3 && args.iter().all(|a| !a.is_empty())).then_some((args, alpha))
}

fn number(s: &str) -> Option<f64> {
    let v: f64 = s.trim().parse().ok()?;
    v.is_finite().then_some(v)
}

/// A number, or a percentage of `full`.
fn number_or_percent(s: &str, full: f64) -> Option<f64> {
    match s.trim().strip_suffix('%') {
        Some(p) => Some(number(p)? / 100.0 * full),
        None => number(s),
    }
}

fn percent(s: &str) -> Option<f64> {
    let v = match s.trim().strip_suffix('%') {
        Some(p) => number(p)? / 100.0,
        None => number(s)? / 100.0,
    };
    Some(v.clamp(0.0, 1.0))
}

fn channel(s: &str) -> Option<u8> {
    Some(number_or_percent(s, 255.0)?.round().clamp(0.0, 255.0) as u8)
}

/// Degrees.
fn angle(s: &str) -> Option<f64> {
    let s = s.trim();
    let v = if let Some(d) = s.strip_suffix("deg") {
        number(d)?
    } else if let Some(t) = s.strip_suffix("turn") {
        number(t)? * 360.0
    } else if let Some(r) = s.strip_suffix("rad") {
        number(r)?.to_degrees()
    } else {
        number(s)?
    };
    Some(v.rem_euclid(360.0))
}

fn hsl(h: f64, s: f64, l: f64) -> Rgb {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let to = |v: f64| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    Rgb::new(to(r), to(g), to(b))
}

/// The CSS named colours.
fn named(name: &str) -> Option<u32> {
    const NAMES: &[(&str, u32)] = &[
        ("aliceblue", 0xf0f8ff),
        ("antiquewhite", 0xfaebd7),
        ("aqua", 0x00ffff),
        ("aquamarine", 0x7fffd4),
        ("azure", 0xf0ffff),
        ("beige", 0xf5f5dc),
        ("bisque", 0xffe4c4),
        ("black", 0x000000),
        ("blanchedalmond", 0xffebcd),
        ("blue", 0x0000ff),
        ("blueviolet", 0x8a2be2),
        ("brown", 0xa52a2a),
        ("burlywood", 0xdeb887),
        ("cadetblue", 0x5f9ea0),
        ("chartreuse", 0x7fff00),
        ("chocolate", 0xd2691e),
        ("coral", 0xff7f50),
        ("cornflowerblue", 0x6495ed),
        ("cornsilk", 0xfff8dc),
        ("crimson", 0xdc143c),
        ("cyan", 0x00ffff),
        ("darkblue", 0x00008b),
        ("darkcyan", 0x008b8b),
        ("darkgoldenrod", 0xb8860b),
        ("darkgray", 0xa9a9a9),
        ("darkgreen", 0x006400),
        ("darkgrey", 0xa9a9a9),
        ("darkkhaki", 0xbdb76b),
        ("darkmagenta", 0x8b008b),
        ("darkolivegreen", 0x556b2f),
        ("darkorange", 0xff8c00),
        ("darkorchid", 0x9932cc),
        ("darkred", 0x8b0000),
        ("darksalmon", 0xe9967a),
        ("darkseagreen", 0x8fbc8f),
        ("darkslateblue", 0x483d8b),
        ("darkslategray", 0x2f4f4f),
        ("darkslategrey", 0x2f4f4f),
        ("darkturquoise", 0x00ced1),
        ("darkviolet", 0x9400d3),
        ("deeppink", 0xff1493),
        ("deepskyblue", 0x00bfff),
        ("dimgray", 0x696969),
        ("dimgrey", 0x696969),
        ("dodgerblue", 0x1e90ff),
        ("firebrick", 0xb22222),
        ("floralwhite", 0xfffaf0),
        ("forestgreen", 0x228b22),
        ("fuchsia", 0xff00ff),
        ("gainsboro", 0xdcdcdc),
        ("ghostwhite", 0xf8f8ff),
        ("gold", 0xffd700),
        ("goldenrod", 0xdaa520),
        ("gray", 0x808080),
        ("green", 0x008000),
        ("greenyellow", 0xadff2f),
        ("grey", 0x808080),
        ("honeydew", 0xf0fff0),
        ("hotpink", 0xff69b4),
        ("indianred", 0xcd5c5c),
        ("indigo", 0x4b0082),
        ("ivory", 0xfffff0),
        ("khaki", 0xf0e68c),
        ("lavender", 0xe6e6fa),
        ("lavenderblush", 0xfff0f5),
        ("lawngreen", 0x7cfc00),
        ("lemonchiffon", 0xfffacd),
        ("lightblue", 0xadd8e6),
        ("lightcoral", 0xf08080),
        ("lightcyan", 0xe0ffff),
        ("lightgoldenrodyellow", 0xfafad2),
        ("lightgray", 0xd3d3d3),
        ("lightgreen", 0x90ee90),
        ("lightgrey", 0xd3d3d3),
        ("lightpink", 0xffb6c1),
        ("lightsalmon", 0xffa07a),
        ("lightseagreen", 0x20b2aa),
        ("lightskyblue", 0x87cefa),
        ("lightslategray", 0x778899),
        ("lightslategrey", 0x778899),
        ("lightsteelblue", 0xb0c4de),
        ("lightyellow", 0xffffe0),
        ("lime", 0x00ff00),
        ("limegreen", 0x32cd32),
        ("linen", 0xfaf0e6),
        ("magenta", 0xff00ff),
        ("maroon", 0x800000),
        ("mediumaquamarine", 0x66cdaa),
        ("mediumblue", 0x0000cd),
        ("mediumorchid", 0xba55d3),
        ("mediumpurple", 0x9370db),
        ("mediumseagreen", 0x3cb371),
        ("mediumslateblue", 0x7b68ee),
        ("mediumspringgreen", 0x00fa9a),
        ("mediumturquoise", 0x48d1cc),
        ("mediumvioletred", 0xc71585),
        ("midnightblue", 0x191970),
        ("mintcream", 0xf5fffa),
        ("mistyrose", 0xffe4e1),
        ("moccasin", 0xffe4b5),
        ("navajowhite", 0xffdead),
        ("navy", 0x000080),
        ("oldlace", 0xfdf5e6),
        ("olive", 0x808000),
        ("olivedrab", 0x6b8e23),
        ("orange", 0xffa500),
        ("orangered", 0xff4500),
        ("orchid", 0xda70d6),
        ("palegoldenrod", 0xeee8aa),
        ("palegreen", 0x98fb98),
        ("paleturquoise", 0xafeeee),
        ("palevioletred", 0xdb7093),
        ("papayawhip", 0xffefd5),
        ("peachpuff", 0xffdab9),
        ("peru", 0xcd853f),
        ("pink", 0xffc0cb),
        ("plum", 0xdda0dd),
        ("powderblue", 0xb0e0e6),
        ("purple", 0x800080),
        ("rebeccapurple", 0x663399),
        ("red", 0xff0000),
        ("rosybrown", 0xbc8f8f),
        ("royalblue", 0x4169e1),
        ("saddlebrown", 0x8b4513),
        ("salmon", 0xfa8072),
        ("sandybrown", 0xf4a460),
        ("seagreen", 0x2e8b57),
        ("seashell", 0xfff5ee),
        ("sienna", 0xa0522d),
        ("silver", 0xc0c0c0),
        ("skyblue", 0x87ceeb),
        ("slateblue", 0x6a5acd),
        ("slategray", 0x708090),
        ("slategrey", 0x708090),
        ("snow", 0xfffafa),
        ("springgreen", 0x00ff7f),
        ("steelblue", 0x4682b4),
        ("tan", 0xd2b48c),
        ("teal", 0x008080),
        ("thistle", 0xd8bfd8),
        ("tomato", 0xff6347),
        ("turquoise", 0x40e0d0),
        ("violet", 0xee82ee),
        ("wheat", 0xf5deb3),
        ("white", 0xffffff),
        ("whitesmoke", 0xf5f5f5),
        ("yellow", 0xffff00),
        ("yellowgreen", 0x9acd32),
    ];
    NAMES
        .binary_search_by(|(n, _)| (*n).cmp(name))
        .ok()
        .map(|i| NAMES[i].1)
}

/// A colour as CSS: `#rrggbb` when opaque, else `rgba()`.
pub fn css(color: Color) -> String {
    if color.alpha >= 1.0 {
        color.rgb.hex()
    } else {
        let a = (color.alpha * 1000.0).round() / 1000.0;
        format!("rgba({},{},{},{a})", color.rgb.r, color.rgb.g, color.rgb.b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgb(s: &str) -> Rgb {
        parse(s).unwrap().rgb
    }

    #[test]
    fn reads_every_form() {
        let ink = Rgb::new(31, 31, 35);
        assert_eq!(rgb("#1f1f23"), ink);
        assert_eq!(rgb("#1F1F23"), ink);
        assert_eq!(rgb("rgb(31,31,35)"), ink);
        assert_eq!(rgb("rgb(31 31 35)"), ink);
        assert_eq!(rgb("rgba(31, 31, 35, 0.5)"), ink);
        assert_eq!(parse("rgba(31, 31, 35, 0.5)").unwrap().alpha, 0.5);
        assert_eq!(parse("rgb(31 31 35 / 50%)").unwrap().alpha, 0.5);
        assert_eq!(rgb("#333"), Rgb::new(0x33, 0x33, 0x33));
        assert_eq!(parse("#3338").unwrap().alpha, 0x88 as f64 / 255.0);
        assert_eq!(rgb("#11223344"), Rgb::new(0x11, 0x22, 0x33));
        assert_eq!(rgb("hsl(0, 100%, 50%)"), Rgb::new(255, 0, 0));
        assert_eq!(rgb("hsl(240deg 100% 25%)"), Rgb::new(0, 0, 128));
        assert_eq!(rgb("hsla(120, 100%, 25%, 1)"), Rgb::new(0, 128, 0));
        assert_eq!(rgb("Navy"), Rgb::new(0, 0, 128));
        assert_eq!(rgb("rebeccapurple"), Rgb::new(0x66, 0x33, 0x99));
        assert_eq!(rgb("oklch(100% 0 0)"), WHITE);
        assert_eq!(rgb("oklch(0 0 0)"), Rgb::new(0, 0, 0));
        // The indigo preset read back from its own OKLCH.
        let o = Rgb::new(0x4f, 0x46, 0xe5).oklch();
        let back = rgb(&format!("oklch({} {} {}deg)", o.l, o.c, o.h.to_degrees()));
        assert_eq!(back, Rgb::new(0x4f, 0x46, 0xe5));
        for bad in [
            "",
            "#12",
            "#gggggg",
            "rgb(1,2)",
            "transparent",
            "currentcolor",
            "url(x)",
            "rgb(a,b,c)",
            "hsl(nan,1%,1%)",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn names_are_sorted_for_the_search() {
        // A name out of order would never be found.
        for name in ["aliceblue", "yellowgreen", "gray", "grey", "teal", "white"] {
            assert!(named(name).is_some(), "{name}");
        }
    }

    #[test]
    fn oklch_round_trips() {
        for hex in [
            "#4f46e5", "#0f766e", "#c2410c", "#ececf1", "#000000", "#ffffff",
        ] {
            let c = Rgb::from_hex(hex).unwrap();
            assert_eq!(c.oklch().rgb(), c, "{hex}");
        }
    }

    #[test]
    fn preset_tones_keep_their_contrast() {
        for p in Preset::ALL {
            let t = preset_tones(p);
            assert!(contrast(t.link, WHITE) >= 4.5, "{p:?} link");
            assert!(contrast(t.dark_link, DARK_PAPER) >= 4.5, "{p:?} dark link");
            assert!(contrast(t.icon, WHITE) >= 3.0, "{p:?} icon on white");
            assert!(
                contrast(t.icon, DARK_ICON_PAPER) >= 3.0,
                "{p:?} icon on dark"
            );
        }
    }

    #[test]
    fn custom_tones_are_lifted_to_read() {
        for hex in [
            "#2f8f5b", "#f5c542", "#ffff00", "#000080", "#e11d48", "#777777",
        ] {
            let c = Rgb::from_hex(hex).unwrap();
            let t = custom_tones(c);
            assert_eq!(t.rule, c, "{hex}: the rule keeps the picked colour");
            assert!(contrast(t.link, WHITE) >= 4.5, "{hex} link");
            assert!(contrast(t.dark_link, DARK_PAPER) >= 4.5, "{hex} dark link");
            assert!(contrast(t.icon, WHITE) >= 3.0, "{hex} icon on white");
            assert!(
                contrast(t.icon, DARK_ICON_PAPER) >= 3.0,
                "{hex} icon on dark"
            );
            // Hue kept (for a colour with a hue).
            if c.oklch().c > 0.05 {
                let dh = (t.link.oklch().h - c.oklch().h).abs();
                assert!(
                    !(0.2..=std::f64::consts::TAU - 0.2).contains(&dh),
                    "{hex} hue"
                );
            }
        }
    }

    #[test]
    fn flip_keeps_hue_and_lifts() {
        let rule = Rgb::new(0x4f, 0x46, 0xe5);
        let out = flip(rule, 3.0, DARK_PAPER);
        assert!(contrast(out, DARK_PAPER) >= 3.0);
        let text = flip(Rgb::new(0x5b, 0x5b, 0x66), 4.5, DARK_PAPER);
        assert!(contrast(text, DARK_PAPER) >= 4.5);
        // A light background goes dark, with no lift.
        let bg = flip(Rgb::new(0xf4, 0xf4, 0xf5), 0.0, DARK_PAPER);
        assert!(bg.oklch().l < 0.2);
    }
}
