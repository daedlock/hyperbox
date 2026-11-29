//! OKLCH → sRGB, with Björn Ottosson's OKLab constants.

use crate::Error;

/// An sRGB color, channels and alpha in 0..=1, alpha not premultiplied.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

impl Rgba {
    pub const TRANSPARENT: Rgba = Rgba {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };

    /// 8-bit channels, rounded: `[r, g, b, a]`.
    pub fn to_u8(self) -> [u8; 4] {
        [self.r, self.g, self.b, self.a].map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8)
    }

    /// QML color literal: `#RRGGBB` when opaque, else `#AARRGGBB`.
    pub fn to_qml(self) -> String {
        let [r, g, b, a] = self.to_u8();
        if a == 255 {
            format!("#{r:02x}{g:02x}{b:02x}")
        } else {
            format!("#{a:02x}{r:02x}{g:02x}{b:02x}")
        }
    }
}

/// Converts OKLCH (L 0..1, C, H in degrees) to gamma-encoded sRGB, clamped to the gamut.
pub fn oklch_to_srgb(l: f64, c: f64, h: f64) -> [f64; 3] {
    linear_srgb(l, c, h).map(|x| encode(x).clamp(0.0, 1.0))
}

/// OKLCH to linear sRGB, not clamped.
fn linear_srgb(l: f64, c: f64, h: f64) -> [f64; 3] {
    let (a, b) = (c * h.to_radians().cos(), c * h.to_radians().sin());
    let l_ = l + 0.3963377774 * a + 0.2158037573 * b;
    let m_ = l - 0.1055613458 * a - 0.0638541728 * b;
    let s_ = l - 0.0894841775 * a - 1.2914855480 * b;
    let (l3, m3, s3) = (l_.powi(3), m_.powi(3), s_.powi(3));
    [
        4.0767416621 * l3 - 3.3077115913 * m3 + 0.2309699292 * s3,
        -1.2684380046 * l3 + 2.6097574011 * m3 - 0.3413193965 * s3,
        -0.0041960863 * l3 - 0.7034186147 * m3 + 1.7076956086 * s3,
    ]
}

fn encode(x: f64) -> f64 {
    if x <= 0.0031308 {
        12.92 * x
    } else {
        1.055 * x.max(0.0).powf(1.0 / 2.4) - 0.055
    }
}

/// Parses `oklch(L C H)` or `oklch(L C H / alpha)`, the only color form the tokens use.
pub fn parse(value: &str) -> Result<Rgba, Error> {
    Ok(Oklch::parse(value)?.to_rgba())
}

/// A color as the tokens write it: OKLCH (L 0..1, chroma, hue in degrees) and alpha.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Oklch {
    pub l: f64,
    pub c: f64,
    pub h: f64,
    pub alpha: f64,
}

impl Oklch {
    pub fn new(l: f64, c: f64, h: f64) -> Self {
        Self {
            l,
            c,
            h,
            alpha: 1.0,
        }
    }

    /// Parses `oklch(L C H)` or `oklch(L C H / alpha)`.
    pub fn parse(value: &str) -> Result<Self, Error> {
        let bad = || Error::new(format!("not an oklch() color: {value:?}"));
        let inner = value
            .trim()
            .strip_prefix("oklch(")
            .and_then(|v| v.strip_suffix(')'))
            .ok_or_else(bad)?;
        let (lch, alpha) = match inner.split_once('/') {
            Some((lch, alpha)) => (lch, alpha.trim().parse::<f64>().map_err(|_| bad())?),
            None => (inner, 1.0),
        };
        let nums: Vec<f64> = lch
            .split_whitespace()
            .map(str::parse)
            .collect::<Result<_, _>>()
            .map_err(|_| bad())?;
        let [l, c, h]: [f64; 3] = nums.try_into().map_err(|_| bad())?;
        Ok(Self { l, c, h, alpha })
    }

    /// From gamma-encoded sRGB channels in 0..=1, opaque.
    pub fn from_srgb(rgb: [f64; 3]) -> Self {
        let [l, a, b] = oklab(rgb);
        Self::new(l, a.hypot(b), b.atan2(a).to_degrees().rem_euclid(360.0))
    }

    /// The same color with another alpha.
    pub fn with_alpha(self, alpha: f64) -> Self {
        Self { alpha, ..self }
    }

    /// Gamma-encoded sRGB, clamped to the gamut.
    pub fn srgb(self) -> [f64; 3] {
        oklch_to_srgb(self.l, self.c, self.h)
    }

    pub fn to_rgba(self) -> Rgba {
        let [r, g, b] = self.srgb();
        Rgba {
            r,
            g,
            b,
            a: self.alpha,
        }
    }

    /// True when the color is inside sRGB without clamping.
    pub fn in_gamut(self) -> bool {
        linear_srgb(self.l, self.c, self.h)
            .iter()
            .all(|x| (-1e-4..=1.0 + 1e-4).contains(x))
    }

    /// The same color with its chroma trimmed until it is inside sRGB.
    pub fn into_gamut(self) -> Self {
        let mut c = self.c;
        while c > 0.0 && !(Self { c, ..self }).in_gamut() {
            c = (c - 0.001).max(0.0);
        }
        Self { c, ..self }
    }
}

impl std::fmt::Display for Oklch {
    /// The token form, as tokens.json writes it: `oklch(0.1510 0.0064 285.0)`,
    /// `oklch(1.0000 0 0)` for no chroma, and ` / alpha` when translucent.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.c < 0.0005 {
            write!(f, "oklch({:.4} 0 0", self.l)?;
        } else {
            write!(f, "oklch({:.4} {:.4} {:.1}", self.l, self.c, self.h)?;
        }
        if self.alpha < 1.0 {
            // As Python's `{a:g}`: no trailing zeros.
            let alpha = format!("{:.6}", self.alpha);
            write!(
                f,
                " / {}",
                alpha.trim_end_matches('0').trim_end_matches('.')
            )?;
        }
        f.write_str(")")
    }
}

/// `#rrggbb` (or `rrggbb`) → gamma-encoded sRGB channels in 0..=1.
pub fn parse_hex(value: &str) -> Option<[f64; 3]> {
    let hex = value.trim().trim_start_matches('#');
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let channel = |i: usize| {
        u8::from_str_radix(&hex[i..i + 2], 16)
            .ok()
            .map(|v| f64::from(v) / 255.0)
    };
    Some([channel(0)?, channel(2)?, channel(4)?])
}

/// WCAG relative luminance of gamma-encoded sRGB.
pub fn luminance(rgb: [f64; 3]) -> f64 {
    let [r, g, b] = rgb.map(decode);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// WCAG contrast ratio, 1..=21.
pub fn contrast(a: [f64; 3], b: [f64; 3]) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// `fg` at `alpha` over an opaque `ground`, blended in gamma-encoded sRGB as browsers do.
pub fn over(fg: [f64; 3], alpha: f64, ground: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| fg[i] * alpha + ground[i] * (1.0 - alpha))
}

/// Color vision for the dot rules: normal, and the two common red-green deficiencies (Machado
/// 2009, severity 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vision {
    Normal,
    Protan,
    Deutan,
}

impl Vision {
    pub const ALL: [Vision; 3] = [Vision::Normal, Vision::Protan, Vision::Deutan];

    fn matrix(self) -> Option<[[f64; 3]; 3]> {
        match self {
            Vision::Normal => None,
            Vision::Protan => Some([
                [0.152286, 1.052583, -0.204868],
                [0.114503, 0.786281, 0.099216],
                [-0.003882, -0.048116, 1.051998],
            ]),
            Vision::Deutan => Some([
                [0.367322, 0.860646, -0.227968],
                [0.280085, 0.672501, 0.047413],
                [-0.011820, 0.042940, 0.968881],
            ]),
        }
    }
}

/// OKLab ΔE × 100 between two sRGB colors as seen with `vision`.
pub fn delta_e(a: [f64; 3], b: [f64; 3], vision: Vision) -> f64 {
    let seen = |rgb: [f64; 3]| {
        let lin = rgb.map(decode);
        let lin = match vision.matrix() {
            None => lin,
            Some(m) => [0, 1, 2].map(|i| {
                (0..3)
                    .map(|k| m[i][k] * lin[k])
                    .sum::<f64>()
                    .clamp(0.0, 1.0)
            }),
        };
        oklab_linear(lin)
    };
    let (a, b) = (seen(a), seen(b));
    100.0 * ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// OKLab `[L, a, b]` of gamma-encoded sRGB.
fn oklab(rgb: [f64; 3]) -> [f64; 3] {
    oklab_linear(rgb.map(decode))
}

fn oklab_linear([r, g, b]: [f64; 3]) -> [f64; 3] {
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    ]
}

fn decode(x: f64) -> f64 {
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn qml(v: &str) -> String {
        parse(v).unwrap().to_qml()
    }

    // Expected values come from the reference OKLab implementation.
    #[test]
    fn matches_the_python_audit() {
        assert_eq!(qml("oklch(0.1510 0.0064 285.0)"), "#0b0b0e");
        assert_eq!(qml("oklch(1.0000 0 0)"), "#ffffff");
        assert_eq!(qml("oklch(0.6653 0.1809 280.0)"), "#8182ff");
        assert_eq!(qml("oklch(0.1408 0.0044 285.0 / 0.07)"), "#1209090b");
    }

    #[test]
    fn black_and_alpha() {
        assert_eq!(qml("oklch(0 0 0)"), "#000000");
        assert_eq!(parse("oklch(0.0000 0 0 / 0.3)").unwrap().a, 0.3);
    }

    #[test]
    fn oklch_round_trips_in_the_token_form() {
        for v in [
            "oklch(0.1510 0.0064 285.0)",
            "oklch(1.0000 0 0)",
            "oklch(0.6653 0.1809 280.0 / 0.28)",
            "oklch(0.0000 0 0 / 0.6)",
        ] {
            assert_eq!(Oklch::parse(v).unwrap().to_string(), v);
        }
        let back = Oklch::from_srgb(Oklch::parse("oklch(0.6653 0.1809 280.0)").unwrap().srgb());
        assert!(
            (back.l - 0.6653).abs() < 1e-3
                && (back.c - 0.1809).abs() < 2e-3
                && (back.h - 280.0).abs() < 0.5
        );
    }

    // Expected values come from the reference OKLab and contrast implementations.
    #[test]
    fn contrast_and_delta_e_match_the_python_audit() {
        let rgb = |v: &str| Oklch::parse(v).unwrap().srgb();
        let white = rgb("oklch(1.0000 0 0)");
        let black = rgb("oklch(0.0000 0 0)");
        assert!((contrast(white, black) - 21.0).abs() < 1e-9);
        assert!(
            (contrast(
                rgb("oklch(0.9764 0.0013 285.0)"),
                rgb("oklch(0.1510 0.0064 285.0)")
            ) - 18.36)
                .abs()
                < 0.01
        );
        let (a, b) = (
            rgb("oklch(0.8000 0.1200 233.0)"),
            rgb("oklch(0.6653 0.1809 280.0)"),
        );
        assert!(
            (delta_e(a, b, Vision::Normal) - 18.88).abs() < 0.01,
            "{}",
            delta_e(a, b, Vision::Normal)
        );
        assert!(Oklch::new(0.5, 0.4, 30.0).into_gamut().in_gamut());
    }

    #[test]
    fn hex_colors() {
        assert_eq!(parse_hex("#ff8000"), Some([1.0, 128.0 / 255.0, 0.0]));
        assert_eq!(
            parse_hex("0b0b0e").map(|c| (c[2] * 255.0).round()),
            Some(14.0)
        );
        assert_eq!(parse_hex("#fff"), None);
        assert_eq!(parse_hex("#gg0000"), None);
    }

    #[test]
    fn rejects_other_forms() {
        for v in ["#fff", "rgb(0, 0, 0)", "oklch(0.5 0.1)", "oklch(a b c)"] {
            assert!(parse(v).is_err(), "{v}");
        }
    }
}
