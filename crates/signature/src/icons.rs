//! Link icons as PNG bytes, for the image host.
//!
//! Gmail and Outlook drop SVG images, so a sent signature links PNGs. Each icon is drawn at
//! twice its size (32 px for a 16 px icon) in the accent's icon tone, on the CPU with resvg.
//! The bytes depend only on the glyph and the tone, so the same icon always gets the same
//! content-addressed URL and is uploaded once.

use resvg::{tiny_skia, usvg};

use crate::color::Rgb;
use crate::links::{Glyph, LinkKind};

/// The PNG's width and height: a 16 px icon at 2x.
pub const ICON_PX: u32 = 32;

/// The glyph as an SVG document, 24 x 24.
pub fn icon_svg(kind: LinkKind, tone: Rgb) -> String {
    let body = match kind.glyph() {
        Glyph::Brand(d) => format!("<path fill=\"{tone}\" d=\"{d}\"/>"),
        Glyph::Line(paths) => paths
            .iter()
            .map(|d| {
                format!(
                    "<path d=\"{d}\" fill=\"none\" stroke=\"{tone}\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>"
                )
            })
            .collect(),
    };
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"24\" height=\"24\" viewBox=\"0 0 24 24\">{body}</svg>"
    )
}

/// The icon as PNG bytes, [`ICON_PX`] square, transparent around the glyph. `None` only if
/// the glyph cannot be drawn (a bug in a glyph table).
pub fn icon_png(kind: LinkKind, tone: Rgb) -> Option<Vec<u8>> {
    let tree = usvg::Tree::from_str(&icon_svg(kind, tone), &usvg::Options::default()).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(ICON_PX, ICON_PX)?;
    let scale = ICON_PX as f32 / 24.0;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    pixmap.encode_png().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TONE: Rgb = Rgb::new(0x5b, 0x5b, 0xf0);

    #[test]
    fn every_kind_draws() {
        for kind in LinkKind::ALL {
            let png = icon_png(kind, TONE).unwrap_or_else(|| panic!("{kind:?}"));
            let pixmap = tiny_skia::Pixmap::decode_png(&png).unwrap();
            assert_eq!((pixmap.width(), pixmap.height()), (ICON_PX, ICON_PX));
            // Some pixels are the tone, fully covered; some are clear.
            let solid = pixmap
                .pixels()
                .iter()
                .filter(|p| p.alpha() == 255)
                .map(|p| p.demultiply())
                .filter(|c| (c.red(), c.green(), c.blue()) == (TONE.r, TONE.g, TONE.b))
                .count();
            assert!(solid > 20, "{kind:?}: {solid} pixels in the tone");
            let clear = pixmap.pixels().iter().filter(|p| p.alpha() == 0).count();
            assert!(clear > 20, "{kind:?}: {clear} clear pixels");
        }
    }

    #[test]
    fn same_icon_same_bytes() {
        let a = icon_png(LinkKind::LinkedIn, TONE).unwrap();
        assert_eq!(a, icon_png(LinkKind::LinkedIn, TONE).unwrap());
        assert_ne!(
            a,
            icon_png(LinkKind::LinkedIn, Rgb::new(0x0d, 0x8a, 0x7f)).unwrap()
        );
        assert_ne!(a, icon_png(LinkKind::GitHub, TONE).unwrap());
        assert!(a.starts_with(b"\x89PNG\r\n\x1a\n"));
    }
}
