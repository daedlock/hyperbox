//! CSS `box-shadow` lists, sorted into the three kinds of layer that Surface.qml draws:
//! blur layers (an exact Gaussian shader), sharp rings, and the inset top highlight.

use crate::Error;
use crate::color::{self, Rgba};
use crate::model::px;

#[derive(Debug, Clone, PartialEq)]
pub enum Layer {
    /// `0 0 0 <width> <color>`: an outline around the element.
    Ring { width: f64, color: Rgba },
    /// `inset 0 <y> 0 <color>`: a line along the top inside edge.
    Highlight { y: f64, color: Rgba },
    /// `<x> <y> <blur> [<spread>] <color>`: a soft outer shadow.
    Blur(Blur),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Blur {
    pub x: f64,
    pub y: f64,
    pub blur: f64,
    pub spread: f64,
    pub color: Rgba,
}

/// Parses a comma-separated `box-shadow` list.
pub fn parse(value: &str) -> Result<Vec<Layer>, Error> {
    split_top_level(value)
        .into_iter()
        .map(parse_layer)
        .collect()
}

fn split_top_level(value: &str) -> Vec<&str> {
    let (mut parts, mut depth, mut start) = (Vec::new(), 0usize, 0);
    for (i, ch) in value.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(value[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(value[start..].trim());
    parts
}

fn parse_layer(layer: &str) -> Result<Layer, Error> {
    let unsupported = || Error::new(format!("unsupported box-shadow layer: {layer:?}"));
    let at = layer.find("oklch(").ok_or_else(unsupported)?;
    let color = color::parse(&layer[at..])?;
    let mut words: Vec<&str> = layer[..at].split_whitespace().collect();
    let inset = words.first() == Some(&"inset");
    if inset {
        words.remove(0);
    }
    let n: Vec<f64> = words.iter().map(|w| px(w)).collect::<Result<_, _>>()?;
    let (x, y, blur, spread) = match n[..] {
        [x, y] => (x, y, 0.0, 0.0),
        [x, y, b] => (x, y, b, 0.0),
        [x, y, b, s] => (x, y, b, s),
        _ => return Err(unsupported()),
    };
    match (inset, x, blur, spread) {
        (true, 0.0, 0.0, 0.0) => Ok(Layer::Highlight { y, color }),
        (false, 0.0, 0.0, s) if y == 0.0 && s > 0.0 => Ok(Layer::Ring { width: s, color }),
        (false, _, b, _) if b > 0.0 => Ok(Layer::Blur(Blur {
            x,
            y,
            blur,
            spread,
            color,
        })),
        _ => Err(unsupported()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CARD_DARK: &str = "0 0 0 1px oklch(1.0000 0 0 / 0.06), inset 0 1px 0 oklch(1.0000 0 0 / 0.03), 0 1px 2px oklch(0.0000 0 0 / 0.3)";

    #[test]
    fn sorts_layers_by_kind() {
        let layers = parse(CARD_DARK).unwrap();
        assert!(matches!(layers[0], Layer::Ring { width: 1.0, .. }));
        assert!(matches!(layers[1], Layer::Highlight { y: 1.0, .. }));
        assert!(matches!(&layers[2], Layer::Blur(b) if b.y == 1.0 && b.blur == 2.0));
    }

    #[test]
    fn rejects_unknown_layers() {
        assert!(parse("inset 2px 2px 4px oklch(0 0 0)").is_err());
        assert!(parse("0 0 0 1px #000").is_err());
    }
}
