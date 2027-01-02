//! The quoted original of a reply or forward of an HTML Message: its body's content with its
//! layout, without active content, and without anything that reaches past the quote. The reader
//! can show active content safely (no JavaScript, a content policy); a recipient's mail program
//! may not, so a reply or forward never sends it on. The original's style sheets, its `<head>` and
//! the attributes of its `<html>` and `<body>` are left out, and so are fixed and absolute
//! positions: the person's text comes first, outside the quote, and the original must not
//! restyle, hide or cover it.

use lol_html::html_content::{ContentType, Element, TextType};
use lol_html::{RewriteStrSettings, doc_comments, doc_text, doctype, element, rewrite_str};

/// Elements removed with their content: they run code, load another page or document, or (as
/// `noscript`) are parsed as HTML by readers that do not run scripts.
const REMOVED: &[&str] = &[
    "script",
    "noscript",
    "iframe",
    "frame",
    "frameset",
    "object",
    "embed",
    "applet",
    "portal",
    "base",
    "input",
    "select",
    "textarea",
    "keygen",
    "isindex",
    // SVG animation can set an `href` to a script URL.
    "animate",
    "set",
    "animatemotion",
    "animatetransform",
];

/// Elements removed with their content: they style or describe the whole page, not the quote.
const PAGE: &[&str] = &["head", "style", "link", "meta", "title"];

/// Elements removed with their content kept: a form's layout stays, it cannot submit; the page's
/// own frame goes with its attributes.
const UNWRAPPED: &[&str] = &["form", "button", "html", "body"];

/// Attributes that hold a URL.
const URLS: &[&str] = &[
    "href",
    "src",
    "action",
    "formaction",
    "background",
    "poster",
    "cite",
    "longdesc",
    "lowsrc",
    "dynsrc",
    "data",
    "ping",
    "xlink:href",
];

/// URL schemes a quoted original may keep. Images may also be `data:image/…`.
const SCHEMES: &[&str] = &["http", "https", "mailto", "tel", "cid"];

/// The content of `original`'s body (HTML), to go inside the quote. `None` when the original
/// cannot be read without doubt; the caller then quotes its text.
pub(super) fn body_content(original: &str) -> Option<String> {
    let out = rewrite_str(
        original,
        RewriteStrSettings {
            element_content_handlers: vec![element!("*", |el| {
                inert_element(el);
                if !el.removed()
                    && let Some(css) = el.get_attribute("style")
                {
                    let kept = without_positions(&css);
                    if kept != css {
                        let _ = el.set_attribute("style", &kept);
                    }
                }
                Ok(())
            })],
            document_content_handlers: vec![
                doctype!(|doctype| {
                    doctype.remove();
                    Ok(())
                }),
                doc_comments!(|comment| {
                    comment.remove();
                    Ok(())
                }),
                doc_text!(|text| {
                    // A `<` in text could join with a tag beside a removed element into a new tag.
                    if text.text_type() == TextType::Data && text.as_str().contains('<') {
                        let escaped = text.as_str().replace('<', "&lt;");
                        text.replace(&escaped, ContentType::Html);
                    }
                    Ok(())
                }),
            ],
            ..RewriteStrSettings::new()
        },
    )
    .ok()?;
    (!looks_active(&out)).then_some(out)
}

/// `css` (a style attribute) without fixed, absolute or sticky positions: a quoted element with
/// one could cover the text above the quote.
fn without_positions(css: &str) -> String {
    css.split(';')
        .filter(|declaration| {
            let Some((property, value)) = declaration.split_once(':') else {
                return true;
            };
            let value = value.trim().to_ascii_lowercase();
            let value = value.trim_end_matches("!important").trim();
            !(property.trim().eq_ignore_ascii_case("position")
                && matches!(value, "fixed" | "absolute" | "sticky" | "-webkit-sticky"))
        })
        .collect::<Vec<_>>()
        .join(";")
}

/// A second lock, in plain text: a removed tag, an event handler or a script URL still in the
/// output outside comments. A browser can parse markup that the rewriter read as text (a
/// `<style>` inside MathML is not raw text), so such a page is quoted as text instead. Words
/// between the tags ("Transcript:", "one = 1") are the mail's own text and never count.
fn looks_active(html: &str) -> bool {
    let whole = html.to_ascii_lowercase();
    let mut lower = whole.clone();
    while let Some(start) = lower.find("<!--") {
        let end = lower[start + 4..]
            .find("-->")
            .map_or(lower.len(), |e| start + 4 + e + 3);
        lower.replace_range(start..end, "");
    }
    let tag = REMOVED
        .iter()
        .chain(PAGE)
        .chain(["form", "button"].iter())
        .any(|name| {
            lower.match_indices(&format!("<{name}")).any(|(at, _)| {
                lower[at + 1 + name.len()..]
                    .chars()
                    .next()
                    .is_none_or(|c| c.is_ascii_whitespace() || c == '/' || c == '>')
            })
        });
    // Most mail stops at the first of these; only a mail with such words has its tags read.
    tag || (runs_code(&lower) && code_in_a_tag(&whole))
}

/// Whether [`runs_code`] holds inside a tag of `html`, which is in lower case.
fn code_in_a_tag(html: &str) -> bool {
    // A `<` in a quoted value starts a tag again: a hostile page could make this read its whole
    // length at each one. No real mail comes near this, and one that does is quoted as text.
    let mut budget = html.len().saturating_mul(4).saturating_add(64 * 1024);
    html.match_indices('<').any(|(at, _)| {
        let rest = &html[at + 1..];
        if !rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
            return false;
        }
        let inside = &rest[..tag_len(rest)];
        budget = budget.saturating_sub(inside.len());
        budget == 0 || runs_code(inside)
    })
}

/// How far the tag at the start of `text` goes: to its `>` outside quoted values.
fn tag_len(text: &str) -> usize {
    let mut quote = None;
    let mut value = false;
    for (at, c) in text.char_indices() {
        match (quote, c) {
            (Some(q), _) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '>') => return at,
            (None, '=') => value = true,
            (None, '"' | '\'') if value => (quote, value) = (Some(c), false),
            (None, _) => value &= c.is_ascii_whitespace(),
        }
    }
    text.len()
}

/// An event handler or a script URL, in lower case.
fn runs_code(text: &str) -> bool {
    let handler = text.match_indices("on").any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let rest = &text[at + 2..];
        let name = rest.len()
            - rest
                .trim_start_matches(|c: char| c.is_ascii_alphabetic())
                .len();
        before.is_some_and(|c| c.is_ascii_whitespace() || matches!(c, '/' | '"' | '\''))
            && name > 0
            && rest[name..].trim_start().starts_with('=')
    });
    handler || text.contains("script:")
}

/// Removes what runs code from one element: the element itself, event handlers, and URLs with a
/// scheme that is not on the list.
fn inert_element(el: &mut Element<'_, '_>) {
    let name = el.tag_name();
    if REMOVED.contains(&name.as_str()) || PAGE.contains(&name.as_str()) {
        el.remove();
        return;
    }
    if UNWRAPPED.contains(&name.as_str()) {
        el.remove_and_keep_content();
        return;
    }
    let image = matches!(name.as_str(), "img" | "image" | "source" | "picture");
    let unsafe_names: Vec<String> = el
        .attributes()
        .iter()
        .filter(|a| {
            let attr = a.name();
            attr.starts_with("on")
                || attr == "srcdoc"
                || (URLS.contains(&attr.as_str()) && !safe_url(&a.value(), image))
                || (attr == "srcset"
                    && !a
                        .value()
                        .split(',')
                        .all(|c| safe_url(c.split_whitespace().next().unwrap_or(""), true)))
        })
        .map(|a| a.name())
        .collect();
    for attr in unsafe_names {
        el.remove_attribute(&attr);
    }
}

/// Whether a URL attribute value may stay: relative, or with a scheme on the list.
fn safe_url(value: &str, image: bool) -> bool {
    let decoded = hyperbox_mime::decode_entities(value);
    // Browsers ignore white space and control characters in a scheme.
    let url: String = decoded
        .chars()
        .filter(|c| !c.is_whitespace() && !c.is_control())
        .collect::<String>()
        .to_ascii_lowercase();
    let scheme_end = url.find(':');
    let path_start = url.find(['/', '?', '#']);
    match scheme_end {
        Some(end) if path_start.is_none_or(|p| end < p) => {
            let scheme = &url[..end];
            SCHEMES.contains(&scheme) || (image && url.starts_with("data:image/"))
        }
        // A reference left undecoded (`&colon;`, `&#58` without `;`) could still be a scheme.
        _ => !url.contains('&'),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a reader's parser finds in `html`: the active elements and attributes left.
    fn active(html: &str) -> Vec<String> {
        let found = std::cell::RefCell::new(Vec::new());
        rewrite_str(
            html,
            RewriteStrSettings {
                element_content_handlers: vec![element!("*", |el| {
                    let name = el.tag_name();
                    if REMOVED.contains(&name.as_str()) || UNWRAPPED.contains(&name.as_str()) {
                        found.borrow_mut().push(name.clone());
                    }
                    for a in el.attributes() {
                        let attr = a.name();
                        let url = URLS.contains(&attr.as_str()) || attr == "srcset";
                        if attr.starts_with("on")
                            || attr == "srcdoc"
                            || (url && a.value().to_ascii_lowercase().contains("script"))
                        {
                            found.borrow_mut().push(format!("{name}[{attr}]"));
                        }
                    }
                    Ok(())
                })],
                // Lenient: a hostile page must not hide a script behind a parse error.
                strict: false,
                ..RewriteStrSettings::new()
            },
        )
        .unwrap_or_else(|_| html.to_string());
        // A second, cruder look: a script tag anywhere outside a comment.
        let mut lower = html.to_ascii_lowercase();
        while let Some(start) = lower.find("<!--") {
            let end = lower[start + 4..]
                .find("-->")
                .map_or(lower.len(), |e| start + 4 + e + 3);
            lower.replace_range(start..end, "");
        }
        let mut found = found.into_inner();
        if lower.contains("<script") {
            found.push("<script text".into());
        }
        found
    }

    #[test]
    fn active_content_goes_and_the_layout_stays() {
        let original = "<!DOCTYPE html><html><head><base href=\"https://evil.example.com/\">\
            <meta http-equiv=\"refresh\" content=\"0;url=https://evil.example.com\">\
            <style>td{color:navy}</style><script>steal()</script></head>\
            <body style=\"background:#fff\" onload=\"steal()\">\
            <table width=\"600\"><tr><td><img src=\"cid:logo@example.com\" onerror=\"steal()\">\
            <a href=\"javascript:steal()\">Pay</a> <a href=\"https://shop.example.com/\">Shop</a>\
            </td></tr></table><form action=\"https://evil.example.com/\"><input name=\"pw\">\
            <button formaction=\"javascript:x()\">Send</button></form>\
            <iframe src=\"https://evil.example.com/\"></iframe></body></html>";
        let out = body_content(original).unwrap();
        assert!(active(&out).is_empty(), "{:?}\n{out}", active(&out));
        for kept in [
            "<table width=\"600\">",
            "src=\"cid:logo@example.com\"",
            "href=\"https://shop.example.com/\"",
            "</table>Send",
        ] {
            assert!(out.contains(kept), "{kept} stays: {out}");
        }
        for gone in [
            "<base",
            "refresh",
            "steal",
            "<form",
            "<input",
            "<iframe",
            "<style",
            "navy",
            "<body",
            "<html",
            "<head",
            "DOCTYPE",
            "background:#fff",
        ] {
            assert!(!out.contains(gone), "{gone} goes: {out}");
        }
    }

    /// Words that look like code are words: the quote keeps the mail's layout and pictures.
    #[test]
    fn words_that_look_like_code_keep_the_layout() {
        for words in [
            "Transcript: see below",
            "Postscript: one = 1, only = 2",
            "set on = true, \"on\" = 'on'",
            "a < b and onload=1",
            "&lt;script&gt; is a tag",
        ] {
            let html =
                format!("<table><tr><td>{words}<img src=\"cid:a@example.com\"></td></tr></table>");
            let out = body_content(&html).unwrap_or_else(|| panic!("{words} is quoted as text"));
            assert!(
                out.contains("cid:a@example.com") && out.starts_with("<table>"),
                "{out}"
            );
        }
    }

    /// The second lock still sees code in a tag, past a `>` in a quoted value too.
    #[test]
    fn code_in_a_tag_is_still_active() {
        for html in [
            "<img src=x onerror=x()>",
            "<img title=\"a>b\" onerror=x()>",
            "<img alt = '>'\nonerror = x()>",
            "<a/href=javascript:x()>a</a>",
            "<script>x()</script>",
            "<p style=\"background:url(javascript:x())\">a</p>",
        ] {
            assert!(looks_active(html), "{html}");
        }
    }

    #[test]
    fn many_open_quotes_end_soon() {
        let hostile = "<a x=\"".repeat(200_000) + " onload=";
        let start = std::time::Instant::now();
        assert!(looks_active(&hostile));
        assert!(start.elapsed() < std::time::Duration::from_secs(5));
    }

    #[test]
    fn nothing_in_the_quote_reaches_past_it() {
        let out = body_content(
            "<!--[if mso]><style>p{display:none}</style><![endif]--><p style=\"position:fixed;top:0;\
             color:navy\">a</p><div style=\"POSITION: Absolute !important\">b</div>\
             <link rel=\"stylesheet\" href=\"https://example.com/a.css\"><div style=\"position:relative\">c</div>",
        )
        .unwrap();
        assert_eq!(
            out,
            "<p style=\"top:0;color:navy\">a</p><div style=\"\">b</div>\
             <div style=\"position:relative\">c</div>"
        );
    }

    #[test]
    fn hidden_script_urls_are_removed() {
        for href in [
            "javascript:x()",
            " JaVaScRiPt:x()",
            "java\tscript:x()",
            "&#106;avascript:x()",
            "java&#115cript:x()",
            "javascript&colon;x()",
            "vbscript:x()",
            "data:text/html,<script>x()</script>",
        ] {
            let html = format!("<a href=\"{href}\">a</a><img src=\"{href}\">");
            let out = body_content(&html).unwrap();
            assert!(
                !out.contains("href=") && !out.contains("src="),
                "{href}: {out}"
            );
        }
        let out =
            body_content("<img src=\"data:image/png;base64,AAAA\"><a href=\"/rel?a=1\">r</a>")
                .unwrap();
        assert!(
            out.contains("data:image/png") && out.contains("href=\"/rel?a=1\""),
            "{out}"
        );
    }

    #[test]
    fn hostile_html_never_panics_and_never_leaves_active_content() {
        const PIECES: &[&str] = &[
            "<script>x()</script>",
            "<scr",
            "ipt>",
            "<",
            "<<iframe></iframe>",
            "script>x()</script>",
            "<img src=x onerror=x()>",
            "<svg><script>x()</script></svg>",
            "<svg><animate attributeName=href to=javascript:x()>",
            "<math><mtext><table><mglyph><style><img src=x onerror=x()>",
            "<noscript><p title=\"</noscript><img src=x onerror=x()>\">",
            "<form><button formaction=javascript:x()>b</button></form>",
            "<a href=\"java&#x09;script:x()\">a</a>",
            "<!--",
            "-->",
            "<![CDATA[",
            "]]>",
            "<body onload=x()>",
            "</body>",
            "<html>",
            "<!doctype html>",
            "<select><xmp><script>x()</script></xmp></select>",
            "<p>text & more</p>",
            "<td background=javascript:x()>",
            "\"",
            "'",
            "=",
            ">",
            "<base href=//evil.example.com/>",
            "<meta http-equiv=refresh content=0>",
            "\u{0}",
            "é",
        ];
        // A small fixed-seed generator: the same cases on every run.
        let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..4000 {
            let mut html = String::new();
            for _ in 0..(next() % 12) {
                html.push_str(PIECES[(next() % PIECES.len() as u64) as usize]);
            }
            if let Some(out) = body_content(&html) {
                let left = active(&out);
                assert!(left.is_empty(), "{left:?} in {out:?} from {html:?}");
            }
        }
    }
}
