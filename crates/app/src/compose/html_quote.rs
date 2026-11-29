//! The HTML part of a reply or forward of an HTML Message (HB-161): the person's text as
//! paragraphs, the attribution or forward header, then the original HTML with its layout and
//! without active content. The reader can show active content safely (no JavaScript, a content
//! policy); a recipient's mail program may not, so a reply or forward never sends it on.

use std::cell::Cell;

use lol_html::html_content::{ContentType, Element, TextType};
use lol_html::{RewriteStrSettings, doc_text, element, rewrite_str};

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

/// Elements removed with their content kept: a form's layout stays, it cannot submit.
const UNWRAPPED: &[&str] = &["form", "button"];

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

/// `original` under `lead` (HTML): at the start of its `<body>`, or of the document when it has
/// none. `cite` puts the original in a quote block (a reply). `None` when the original cannot be
/// read without doubt; the caller then quotes its text.
pub(super) fn quoted(original: &str, lead: &str, cite: bool) -> Option<String> {
    const OPEN: &str = "<blockquote type=\"cite\" style=\"margin:0 0 0 .8ex;\
                        border-left:1px solid #ccc;padding-left:1ex\">";
    let head = if cite {
        format!("{lead}{OPEN}")
    } else {
        lead.to_string()
    };
    let body_seen = Cell::new(false);
    let out = rewrite_str(
        original,
        RewriteStrSettings {
            element_content_handlers: vec![element!("*", |el| {
                inert_element(el);
                if !el.removed() && el.tag_name() == "body" && !body_seen.replace(true) {
                    el.prepend(&head, ContentType::Html);
                    if cite {
                        let _ = el.on_end_tag(Box::new(|end| {
                            end.before("</blockquote>", ContentType::Html);
                            Ok(())
                        }));
                    }
                }
                Ok(())
            })],
            document_content_handlers: vec![doc_text!(|text| {
                // A `<` in text could join with a tag beside a removed element into a new tag.
                if text.text_type() == TextType::Data && text.as_str().contains('<') {
                    let escaped = text.as_str().replace('<', "&lt;");
                    text.replace(&escaped, ContentType::Html);
                }
                Ok(())
            })],
            ..RewriteStrSettings::new()
        },
    )
    .ok()?;
    if looks_active(&out) {
        return None;
    }
    if body_seen.get() {
        return Some(out);
    }
    // No `<body>`: the head goes first, after a doctype so the page keeps its standards mode.
    let start = out.trim_start_matches(['\u{feff}', ' ', '\t', '\r', '\n']);
    let at = match start.get(..9) {
        Some(s) if s.eq_ignore_ascii_case("<!doctype") => {
            out.len() - start.len() + start.find('>').map_or(start.len(), |end| end + 1)
        }
        _ => 0,
    };
    let close = if cite { "</blockquote>" } else { "" };
    Some(format!("{}{head}{}{close}", &out[..at], &out[at..]))
}

/// A second lock, in plain text: a removed tag, an event handler or a script URL still in the
/// output outside comments. A browser can parse markup that the rewriter read as text (a
/// `<style>` inside MathML is not raw text), so such a page is quoted as text instead.
fn looks_active(html: &str) -> bool {
    let mut lower = html.to_ascii_lowercase();
    while let Some(start) = lower.find("<!--") {
        let end = lower[start + 4..]
            .find("-->")
            .map_or(lower.len(), |e| start + 4 + e + 3);
        lower.replace_range(start..end, "");
    }
    let tag = REMOVED.iter().chain(UNWRAPPED).any(|name| {
        lower.match_indices(&format!("<{name}")).any(|(at, _)| {
            lower[at + 1 + name.len()..]
                .chars()
                .next()
                .is_none_or(|c| c.is_ascii_whitespace() || c == '/' || c == '>')
        })
    });
    let handler = lower.match_indices("on").any(|(at, _)| {
        let before = lower[..at].chars().next_back();
        let rest = &lower[at + 2..];
        let name = rest.len()
            - rest
                .trim_start_matches(|c: char| c.is_ascii_alphabetic())
                .len();
        before.is_some_and(|c| c.is_ascii_whitespace() || matches!(c, '/' | '"' | '\''))
            && name > 0
            && rest[name..].trim_start().starts_with('=')
    });
    tag || handler || lower.contains("script:")
}

/// Removes what runs code from one element: the element itself, event handlers, and URLs with a
/// scheme that is not on the list.
fn inert_element(el: &mut Element<'_, '_>) {
    let name = el.tag_name();
    if REMOVED.contains(&name.as_str())
        || (name == "meta" && (el.has_attribute("http-equiv") || el.has_attribute("charset")))
    {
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

/// The person's plain text as HTML paragraphs: a blank line starts a paragraph, a line break
/// stays a line break.
pub(super) fn paragraphs(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    let mut out = String::new();
    for para in text.split("\n\n").map(|p| p.trim_matches('\n')) {
        if para.trim().is_empty() {
            continue;
        }
        let lines: Vec<String> = para.lines().map(escape).collect();
        out.push_str("<p>");
        out.push_str(&lines.join("<br>"));
        out.push_str("</p>");
    }
    if out.is_empty() {
        out
    } else {
        format!("<div dir=\"auto\">{out}</div>")
    }
}

/// Text as HTML text and attribute values.
pub(super) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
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
        let out = quoted(original, "<div>LEAD</div>", false).unwrap();
        assert!(active(&out).is_empty(), "{:?}\n{out}", active(&out));
        for kept in [
            "<!DOCTYPE html>",
            "<style>td{color:navy}</style>",
            "<table width=\"600\">",
            "src=\"cid:logo@example.com\"",
            "href=\"https://shop.example.com/\"",
            ">Send<",
        ] {
            assert!(out.contains(kept), "{kept} stays: {out}");
        }
        for gone in ["<base", "refresh", "steal", "<form", "<input", "<iframe"] {
            assert!(!out.contains(gone), "{gone} goes: {out}");
        }
        assert!(
            !out.contains("onload")
                && out.contains("<body style=\"background:#fff\"><div>LEAD</div><table"),
            "the lead opens the body: {out}"
        );
    }

    #[test]
    fn a_reply_quotes_inside_the_body_and_a_fragment_gets_the_lead_first() {
        let out = quoted("<html><body><p>Hi</p></body></html>", "<p>On</p>", true).unwrap();
        assert_eq!(
            out.replace(
                "<blockquote type=\"cite\" style=\"margin:0 0 0 .8ex;border-left:1px solid #ccc;padding-left:1ex\">",
                "<q>"
            ),
            "<html><body><p>On</p><q><p>Hi</p></blockquote></body></html>"
        );
        let out = quoted("<!doctype html><p>Hi</p>", "<p>L</p>", false).unwrap();
        assert_eq!(out, "<!doctype html><p>L</p><p>Hi</p>");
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
            let out = quoted(&html, "", false).unwrap();
            assert!(
                !out.contains("href=") && !out.contains("src="),
                "{href}: {out}"
            );
        }
        let out = quoted(
            "<img src=\"data:image/png;base64,AAAA\"><a href=\"/rel?a=1\">r</a>",
            "",
            false,
        )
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
            for cite in [false, true] {
                if let Some(out) = quoted(&html, "<div>lead</div>", cite) {
                    let left = active(&out);
                    assert!(left.is_empty(), "{left:?} in {out:?} from {html:?}");
                }
            }
        }
    }

    #[test]
    fn typed_text_becomes_escaped_paragraphs() {
        assert_eq!(
            paragraphs("Hi <b>Lina</b> & co,\nsee below.\n\n\nThanks"),
            "<div dir=\"auto\"><p>Hi &lt;b&gt;Lina&lt;/b&gt; &amp; co,<br>see below.</p>\
             <p>Thanks</p></div>"
        );
        assert_eq!(paragraphs(" \n\n"), "");
    }
}
