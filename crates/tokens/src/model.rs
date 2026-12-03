//! The shape of `tokens.json`. Only the fields the generators use are read.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::Error;

#[derive(Debug, Deserialize)]
pub struct Tokens {
    pub color: ColorFamily,
    #[serde(rename = "type")]
    pub typography: Typography,
    pub spacing: Family,
    pub radius: Family,
    pub size: Family,
    pub shadow: ThemedFamily,
    pub duration: Family,
    pub easing: Family,
    pub timing: Family,
    pub gesture: Family,
}

#[derive(Debug, Deserialize)]
pub struct ColorFamily {
    pub themes: Vec<Theme>,
    pub tokens: Vec<ThemedToken>,
}

#[derive(Debug, Deserialize)]
pub struct Theme {
    pub id: String,
    pub name: String,
}

/// A family whose values are the same in every theme.
#[derive(Debug, Deserialize)]
pub struct Family {
    pub tokens: Vec<Token>,
}

#[derive(Debug, Deserialize)]
pub struct Token {
    pub name: String,
    pub value: String,
}

/// A family whose values can differ per theme.
#[derive(Debug, Deserialize)]
pub struct ThemedFamily {
    pub tokens: Vec<ThemedToken>,
}

#[derive(Debug, Deserialize)]
pub struct ThemedToken {
    pub name: String,
    pub value: ThemedValue,
}

/// One value for every theme, or one value per theme id.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum ThemedValue {
    Single(String),
    PerTheme(BTreeMap<String, String>),
}

impl ThemedValue {
    /// The value for `theme`. A theme without its own value uses the first theme's value.
    pub fn get<'a>(&'a self, theme: &str, first_theme: &str) -> Option<&'a str> {
        match self {
            Self::Single(v) => Some(v),
            Self::PerTheme(map) => map
                .get(theme)
                .or_else(|| map.get(first_theme))
                .map(String::as_str),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct Typography {
    pub families: BTreeMap<String, String>,
    pub groups: Vec<TypeGroup>,
}

#[derive(Debug, Deserialize)]
pub struct TypeGroup {
    pub family: String,
    pub styles: Vec<TypeStyle>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TypeStyle {
    pub name: String,
    pub font_size: String,
    pub line_height: String,
    pub font_weight: u32,
    pub letter_spacing: Option<String>,
    pub family: Option<String>,
}

impl Tokens {
    /// The theme ids, primary theme first.
    pub fn theme_ids(&self) -> impl Iterator<Item = &str> {
        self.color.themes.iter().map(|t| t.id.as_str())
    }

    pub fn first_theme(&self) -> &str {
        self.color
            .themes
            .first()
            .map(|t| t.id.as_str())
            .unwrap_or_default()
    }

    /// The color token values of `theme`: name → `oklch(…)`.
    pub fn colors(&self, theme: &str) -> Result<BTreeMap<String, String>, Error> {
        self.values(&self.color.tokens, theme)
    }

    /// The shadow token values of `theme`: name → CSS `box-shadow` list.
    pub fn shadows(&self, theme: &str) -> Result<BTreeMap<String, String>, Error> {
        self.values(&self.shadow.tokens, theme)
    }

    fn values(
        &self,
        tokens: &[ThemedToken],
        theme: &str,
    ) -> Result<BTreeMap<String, String>, Error> {
        let first = self.first_theme();
        tokens
            .iter()
            .map(|t| {
                let value = t
                    .value
                    .get(theme, first)
                    .ok_or_else(|| Error::new(format!("{}: no value for {theme}", t.name)))?;
                Ok((t.name.clone(), value.to_string()))
            })
            .collect()
    }
}

/// `"12px"` → 12.0. A bare number is px.
pub fn px(value: &str) -> Result<f64, Error> {
    let v = value.trim();
    v.strip_suffix("px")
        .unwrap_or(v)
        .parse()
        .map_err(|_| Error::new(format!("not a px length: {value:?}")))
}

/// `"140ms"` → 140.
pub fn ms(value: &str) -> Result<u32, Error> {
    let v = value.trim();
    v.strip_suffix("ms")
        .unwrap_or(v)
        .parse()
        .map_err(|_| Error::new(format!("not a ms duration: {value:?}")))
}

/// `"-0.01em"` at `font_px` → -0.2 (px).
pub fn em_to_px(value: &str, font_px: f64) -> Result<f64, Error> {
    let v = value.trim();
    match v.strip_suffix("em") {
        Some(em) => em
            .parse::<f64>()
            .map(|em| em * font_px)
            .map_err(|_| Error::new(format!("not an em length: {value:?}"))),
        None => px(v),
    }
}

/// `"cubic-bezier(0.2, 0, 0, 1)"` → `[0.2, 0.0, 0.0, 1.0]`.
pub fn cubic_bezier(value: &str) -> Result<[f64; 4], Error> {
    let bad = || Error::new(format!("not a cubic-bezier(): {value:?}"));
    let inner = value
        .trim()
        .strip_prefix("cubic-bezier(")
        .and_then(|v| v.strip_suffix(')'))
        .ok_or_else(bad)?;
    let nums: Vec<f64> = inner
        .split(',')
        .map(|n| n.trim().parse())
        .collect::<Result<_, _>>()
        .map_err(|_| bad())?;
    nums.try_into().map_err(|_| bad())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_and_durations() {
        assert_eq!(px("12px"), Ok(12.0));
        assert_eq!(px("0"), Ok(0.0));
        assert_eq!(ms("140ms"), Ok(140));
        assert_eq!(em_to_px("-0.01em", 20.0), Ok(-0.2));
        assert!(px("1rem").is_err());
    }

    #[test]
    fn bezier() {
        assert_eq!(
            cubic_bezier("cubic-bezier(0.2, 0, 0, 1)"),
            Ok([0.2, 0.0, 0.0, 1.0])
        );
        assert!(cubic_bezier("linear").is_err());
    }
}
