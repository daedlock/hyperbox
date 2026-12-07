//! The dark-mail preview: what dark mail programs do to HTML that has no dark styles of its
//! own, element by element.
//!
//! - A dark background that holds text keeps the author's colours, its text too (as Apple Mail
//!   does): the author's own contrast is kept.
//! - A light background is flipped: OKLCH lightness turned over, hue and chroma kept.
//! - A strong fill with no text (a rule) keeps its hue and is lifted to 3:1 against the
//!   background it sits on. Border colours are treated the same way.
//! - A text colour is flipped and lifted to 4.5:1 against the nearest background, after that
//!   background is flipped (the paper when no element sets one). Text that only inherits a
//!   colour is lifted the same way when its element sets a new background.
//! - Images are never changed, nor their own style.
//!
//! Every CSS colour form is read: hex with 3, 4, 6 or 8 digits, `rgb()`, `hsl()`, `oklch()`
//! and the named colours, in `color`, `background`, `background-color`, the border colours and
//! the `bgcolor` attribute.

use crate::color::{self, Color, DARK_PAPER, Rgb};
use crate::css;
use crate::html::{self, Element, Node};

/// The lightness above which a background counts as light.
const LIGHT: f64 = 0.6;

/// The HTML as a dark mail program shows it.
pub fn darken(input: &str) -> String {
    let mut nodes = html::parse(input);
    walk(&mut nodes, DARK_PAPER, None);
    html::write(&nodes)
}

fn walk(nodes: &mut [Node], under: Rgb, inherited: Option<Rgb>) {
    for node in nodes {
        if let Node::Element(e) = node
            && e.name != "img"
        {
            // A held band keeps everything inside as written.
            if let Some((under, text)) = element(e, under, inherited) {
                walk(&mut e.children, under, text);
            }
        }
    }
}

/// Recolours one element. Gives the background and the text colour its children see; `None`
/// for a held band.
fn element(e: &mut Element, under: Rgb, inherited: Option<Rgb>) -> Option<(Rgb, Option<Rgb>)> {
    let mut decls = e.attr("style").map(css::parse).unwrap_or_default();
    let background = decls
        .iter()
        .rev()
        .find(|d| d.prop == "background-color" || d.prop == "background")
        .and_then(|d| colors(&d.value).into_iter().next())
        .or_else(|| e.attr("bgcolor").and_then(color::parse));
    let has_text = !e.text().replace('\u{a0}', " ").trim().is_empty();
    if let Some(bg) = background
        && has_text
        && bg.rgb.oklch().l <= LIGHT
    {
        return None;
    }
    let fill = |c: Rgb, under: Rgb| {
        if c.oklch().l > LIGHT {
            color::flip(c, 0.0, under)
        } else {
            color::flip(c, 3.0, under)
        }
    };
    let new_bg = background.map(|bg| Color {
        rgb: fill(bg.rgb, under),
        alpha: bg.alpha,
    });
    let own_under = new_bg.map_or(under, |bg| color::over(bg, under));
    let mut text = inherited;
    let mut has_color = false;
    for d in &mut decls {
        match d.prop.as_str() {
            "color" => {
                has_color = true;
                d.value = map_colors(&d.value, |c| {
                    let out = color::flip(c.rgb, 4.5, own_under);
                    text = Some(out);
                    out
                });
            }
            "background" | "background-color" => {
                d.value = map_colors(&d.value, |c| fill(c.rgb, under));
            }
            p if p.starts_with("border") => {
                d.value = map_colors(&d.value, |c| fill(c.rgb, own_under));
            }
            _ => {}
        }
    }
    // Text that inherits a colour and now sits on a new background must still read.
    if !has_color
        && new_bg.is_some()
        && let Some(t) = inherited
        && color::contrast(t, own_under) < 4.5
    {
        let lifted = color::lift(t, 4.5, own_under);
        decls.push(css::Decl {
            prop: "color".into(),
            value: lifted.hex(),
        });
        text = Some(lifted);
    }
    if !decls.is_empty() {
        e.set_attr("style", &css::write(&decls));
    }
    if let (Some(bg), Some(_)) = (new_bg, e.attr("bgcolor")) {
        e.set_attr("bgcolor", &bg.rgb.hex());
    }
    Some((own_under, text))
}

/// The colours in a CSS value (a colour function counts as one word).
fn colors(value: &str) -> Vec<Color> {
    words(value).into_iter().filter_map(color::parse).collect()
}

/// The value with each colour in it replaced; the other words stay as written.
fn map_colors(value: &str, mut f: impl FnMut(Color) -> Rgb) -> String {
    words(value)
        .into_iter()
        .map(|w| match color::parse(w) {
            Some(c) => color::css(Color {
                rgb: f(c),
                alpha: c.alpha,
            }),
            None => w.to_owned(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Splits a CSS value on spaces outside brackets.
fn words(value: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut start) = (0i32, None::<usize>);
    for (i, c) in value.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            c if c.is_whitespace() && depth <= 0 => {
                if let Some(s) = start.take() {
                    out.push(&value[s..i]);
                }
                continue;
            }
            _ => {}
        }
        start.get_or_insert(i);
    }
    if let Some(s) = start {
        out.push(&value[s..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::contrast;

    /// The style of each `tag` element, in order.
    fn styles(html: &str, tag: &str) -> Vec<Vec<css::Decl>> {
        let mut found = Vec::new();
        html::walk(&html::parse(html), &mut |e| {
            if e.name == tag {
                found.push(e.attr("style").map(css::parse).unwrap_or_default());
            }
        });
        found
    }

    fn style_of(html: &str, tag: &str) -> Vec<css::Decl> {
        styles(html, tag).into_iter().next().unwrap_or_default()
    }

    fn get(decls: &[css::Decl], prop: &str) -> Rgb {
        color::parse(&decls.iter().find(|d| d.prop == prop).unwrap().value)
            .unwrap()
            .rgb
    }

    #[test]
    fn dark_text_reads_on_the_paper_in_every_form() {
        for c in [
            "#333",
            "#333333",
            "#333333ff",
            "rgb(51,51,51)",
            "rgb(51 51 51)",
            "hsl(0,0%,20%)",
            "darkslategray",
            "oklch(0.3 0 0)",
            "#777",
            "gray",
        ] {
            let out = darken(&format!("<div style=\"color:{c}\">Lina</div>"));
            let text = get(&style_of(&out, "div"), "color");
            assert!(contrast(text, DARK_PAPER) >= 4.5, "{c} -> {out}");
        }
    }

    #[test]
    fn text_reads_against_its_nearest_background() {
        let out = darken(
            "<table style=\"background:#fef3c7\"><tr><td><span style=\"color:#92400e\">Note</span></td></tr></table>",
        );
        let bg = get(&style_of(&out, "table"), "background");
        let text = get(&style_of(&out, "span"), "color");
        assert!(bg.oklch().l < 0.3, "the light band went dark: {out}");
        assert!(contrast(text, bg) >= 4.5, "{out}");
        // Inherited text on a new background is lifted too.
        let out = darken("<div style=\"color:#555\"><div style=\"background:#999\">x</div></div>");
        let [outer, inner] = &styles(&out, "div")[..] else {
            panic!("{out}")
        };
        assert!(
            contrast(get(inner, "color"), get(inner, "background")) >= 4.5,
            "{out}"
        );
        assert!(
            contrast(get(outer, "color"), get(inner, "background")) < 4.5,
            "{out}"
        );
    }

    #[test]
    fn a_dark_band_with_text_keeps_its_colours() {
        let html = "<table><tr><td style=\"background:#1e1b4b;color:#ffffff\">Book a call <b style=\"color:#c7d2fe\">now</b></td></tr></table>";
        assert_eq!(darken(html), html);
    }

    #[test]
    fn a_rule_is_lifted_and_keeps_its_hue() {
        let out = darken(
            "<table><tr><td style=\"width:2px;background:#4f46e5;font-size:1px\">&nbsp;</td></tr></table>",
        );
        let rule = get(&style_of(&out, "td"), "background");
        assert!(contrast(rule, DARK_PAPER) >= 3.0, "{out}");
        let dh = (rule.oklch().h - Rgb::new(0x4f, 0x46, 0xe5).oklch().h).abs();
        assert!(dh < 0.15, "hue kept: {out}");
        // A rule whose plain flip is too faint is lifted.
        let out =
            darken("<table><tr><td style=\"height:3px;background:#c2410c\"></td></tr></table>");
        let rule = get(&style_of(&out, "td"), "background");
        assert!(contrast(rule, DARK_PAPER) >= 3.0, "{out}");
        // A border in the accent too.
        let out = darken("<div style=\"border-left:2px solid #4f46e5\">x</div>");
        let decls = style_of(&out, "div");
        let border = &decls[0].value;
        assert!(border.starts_with("2px solid #"), "{border}");
        let c = color::parse(border.rsplit(' ').next().unwrap())
            .unwrap()
            .rgb;
        assert!(contrast(c, DARK_PAPER) >= 3.0);
    }

    #[test]
    fn images_are_never_changed() {
        let html = "<img src=\"cid:x\" style=\"background:#ffffff;border:1px solid #000\">";
        assert_eq!(darken(html), html);
    }

    #[test]
    fn keeps_alpha_and_other_words() {
        let out = darken("<div style=\"background:rgba(255,255,255,0.5) !important\">x</div>");
        let v = &style_of(&out, "div")[0].value;
        assert!(
            v.starts_with("rgba(") && v.ends_with(",0.5) !important"),
            "{v}"
        );
        // A table cell's bgcolor attribute follows its style.
        let out = darken("<table><tr><td bgcolor=\"#ffffff\">x</td></tr></table>");
        assert!(
            out.contains("bgcolor=\"#") && !out.contains("#ffffff"),
            "{out}"
        );
    }
}
