//! The snippet: the start of a body as one short line for a mail list.

use std::borrow::Cow;

use hyperbox_core::contract::model::MessageBody;

/// At most this many characters (the contract's `MessageMeta::snippet`).
const MAX_CHARS: usize = 200;

/// The start of the body as one line of at most 200 characters. Uses the text part, else the
/// HTML part without its tags. Skips quoted lines (`> …`) and HTML block quotes, and stops at a
/// signature (`-- `), a reply header ("On … wrote:") after the reply, or a forwarded original.
/// A reply header before any text is skipped: the reply is below the quote.
pub fn snippet(body: &MessageBody) -> String {
    let source = match (&body.text, &body.html) {
        // Text parts that tools made from HTML can keep its references (`&nbsp;`).
        (Some(text), _) if !text.trim().is_empty() && text.contains('&') => {
            Cow::Owned(decode_entities(text))
        }
        (Some(text), _) if !text.trim().is_empty() => Cow::Borrowed(text.as_str()),
        (_, Some(html)) => Cow::Owned(html_text(html)),
        _ => return String::new(),
    };
    one_line(&source)
}

/// Joins the words of the lines that a person wrote, up to [`MAX_CHARS`].
fn one_line(text: &str) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let mut out = String::new();
    let mut chars = 0;
    // Where the last line with words starts in `out`.
    let mut last_line = 0;
    for (n, &line) in lines.iter().enumerate() {
        if ends_the_reply(line) {
            break;
        }
        if attribution(&lines, n) {
            // A reply header that wraps: its first line ("On Mon, … Lina <") goes too.
            let wrapped = !line.starts_with("On ") && out[last_line..].starts_with("On ");
            if wrapped {
                out.truncate(last_line.saturating_sub(1));
            }
            // Text before it is the reply (top-posting). With none yet, the reply is below
            // the quote (bottom-posting): skip the header and the quoted lines.
            if out.is_empty() {
                continue;
            }
            break;
        }
        if line.starts_with('>') {
            continue;
        }
        let mut first = true;
        for word in line.split_whitespace() {
            let word: String = word.chars().filter(|c| !invisible(*c)).collect();
            if word.is_empty() {
                continue;
            }
            if !out.is_empty() {
                out.push(' ');
                chars += 1;
            }
            if first {
                last_line = out.len();
                first = false;
            }
            out.push_str(&word);
            chars += word.chars().count();
            if chars >= MAX_CHARS {
                return truncate(out);
            }
        }
    }
    out
}

/// A reply header ("On Mon, 9 Nov 2026, Lina wrote:"): a line that ends with "wrote:" and
/// starts with "On ", follows a line that does, or comes before a quoted line. "Here is what
/// Lina wrote:" in a person's own text is not one.
fn attribution(lines: &[&str], n: usize) -> bool {
    lines[n].ends_with("wrote:")
        && (lines[n].starts_with("On ")
            || n.checked_sub(1)
                .is_some_and(|prev| lines[prev].starts_with("On "))
            || lines[n + 1..]
                .iter()
                .find(|line| !line.is_empty())
                .is_some_and(|next| next.starts_with('>')))
}

/// A line after which the rest is not new text from the sender.
fn ends_the_reply(line: &str) -> bool {
    line == "--"
        || line.starts_with("-----Original Message-----")
        || line.starts_with("---------- Forwarded message")
        || (line.len() >= 10 && line.bytes().all(|b| b == b'_'))
}

/// Zero-width and soft characters that mailers use to pad preview text.
fn invisible(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}' | '\u{034F}' | '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{FEFF}'
    )
}

fn truncate(text: String) -> String {
    match text.char_indices().nth(MAX_CHARS) {
        Some((end, _)) => text[..end].trim_end().to_string(),
        None => text,
    }
}

/// The text of an HTML document, with a line break for each block. Drops the content of
/// `head`, `style`, `script` and `title`, comments, and block quotes (quoted replies).
fn html_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    let mut hidden: Option<String> = None;
    let mut quotes = 0usize;
    let mut rest = html;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("<!--") {
            rest = after.find("-->").map_or("", |i| &after[i + 3..]);
            continue;
        }
        if starts_tag(rest) {
            let end = rest.find('>').map_or(rest.len(), |i| i + 1);
            let inner = rest[1..end].trim_end_matches('>');
            rest = &rest[end..];
            let closing = inner.starts_with('/');
            let name = tag_name(inner);
            if let Some(open) = &hidden {
                if closing && name == *open {
                    hidden = None;
                }
                continue;
            }
            match name.as_str() {
                "head" | "style" | "script" | "title" if !closing => hidden = Some(name),
                "blockquote" => {
                    quotes = if closing {
                        quotes.saturating_sub(1)
                    } else {
                        quotes + 1
                    };
                    out.push('\n');
                }
                "br" | "p" | "div" | "tr" | "td" | "th" | "li" | "table" | "hr" | "h1" | "h2"
                | "h3" | "h4" | "h5" | "h6" => out.push('\n'),
                _ => {}
            }
            continue;
        }
        // Text runs to the next tag; a `<` that starts no tag is text.
        let first = rest.chars().next().map_or(1, char::len_utf8);
        let end = rest[first..].find('<').map_or(rest.len(), |i| i + first);
        if hidden.is_none() && quotes == 0 {
            push_decoded(&mut out, &rest[..end]);
        }
        rest = &rest[end..];
    }
    out
}

/// `<p`, `</p`, `<!doctype`: a tag, not a `<` in text.
fn starts_tag(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next() == Some('<')
        && chars
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '/' || c == '!')
}

fn tag_name(inner: &str) -> String {
    inner
        .trim_start_matches('/')
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Appends `text` with its character references decoded (`&amp;`, `&#8217;`, `&#x2019;`).
fn push_decoded(out: &mut String, text: &str) {
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        if let Some((c, len)) = reference(rest) {
            // `&#10;`, `&#0;`: a control character is not text for a one-line preview.
            if !c.is_control() {
                out.push(c);
            }
            rest = &rest[len..];
            continue;
        }
        out.push('&');
        rest = &rest[1..];
    }
    out.push_str(rest);
}

/// `text` with its character references decoded, double-escaped ones (`&amp;nbsp;`) too: plain
/// text that a tool made from HTML. Unknown and broken references stay as written.
pub fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        match reference(rest) {
            Some((c, len)) => {
                out.push(c);
                rest = &rest[len..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The character of the reference at the start of `s` (which starts with `&`) and its length.
/// A double-escaped reference (`&amp;nbsp;`, from HTML escaped twice) decodes to its character:
/// decoding stops after two rounds.
fn reference(s: &str) -> Option<(char, usize)> {
    let (c, len) = named(&s[1..])?;
    match c {
        '&' => Some(named(&s[1 + len..]).map_or((c, 1 + len), |(c, more)| (c, 1 + len + more))),
        _ => Some((c, 1 + len)),
    }
}

/// The character of `name;` at the start of `s`, and the length with the `;`.
fn named(s: &str) -> Option<(char, usize)> {
    let len = s
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'#')
        .count();
    if len == 0 || s.as_bytes().get(len) != Some(&b';') {
        return None;
    }
    entity(&s[..len]).map(|c| (c, len + 1))
}

fn entity(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse().ok()?,
        };
        return char::from_u32(code);
    }
    Some(match name {
        "nbsp" | "ensp" | "emsp" | "thinsp" => ' ',
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "rsquo" | "lsquo" => '\'',
        "rdquo" | "ldquo" => '"',
        "ndash" => '–',
        "mdash" => '—',
        "hellip" => '…',
        "shy" => '\u{00AD}',
        "zwnj" => '\u{200C}',
        "zwj" => '\u{200D}',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> String {
        snippet(&MessageBody {
            smime: None,
            text: Some(text.into()),
            html: None,
            missing: false,
        })
    }

    fn html(html: &str) -> String {
        snippet(&MessageBody {
            smime: None,
            text: None,
            html: Some(html.into()),
            missing: false,
        })
    }

    #[test]
    fn joins_lines_into_one() {
        assert_eq!(
            text("Hi Lina,\r\n\r\nThe gate  moved.\n"),
            "Hi Lina, The gate moved."
        );
    }

    #[test]
    fn double_escaped_references_decode() {
        // A school newsletter whose HTML was escaped twice.
        assert_eq!(
            html("<p>Term&amp;nbsp;starts Monday&amp;#39;s &amp;amp; AT&amp;T &amp;bogus;</p>"),
            "Term starts Monday's & AT&T &bogus;"
        );
        assert_eq!(
            text("Don&#39;t miss&amp;nbsp;it &amp;amp;amp; AT&T"),
            "Don't miss it &amp; AT&T"
        );
        assert_eq!(decode_entities("&amp;lt;b&amp;gt; & &;"), "<b> & &;");
    }

    #[test]
    fn stops_at_the_signature() {
        assert_eq!(text("See you.\n-- \nOmar\nExample Corp"), "See you.");
    }

    #[test]
    fn skips_the_quoted_reply() {
        let body = "Yes, 9 works.\n\nOn Mon, 9 Nov 2026 at 09:41, Lina <lina@example.com> wrote:\n> Is 9 good?\n";
        assert_eq!(text(body), "Yes, 9 works.");
        let wrapped = "Yes.\nOn Mon, 9 Nov 2026 at 09:41, Lina Haddad <\nlina@example.com> wrote:\n> Is 9 good?";
        assert_eq!(text(wrapped), "Yes.");
        assert_eq!(text("> old\nnew text"), "new text");
        // The quoted line can come after a blank line.
        assert_eq!(text("Ok.\nLina wrote:\n\n> Is 9 good?"), "Ok.");
    }

    #[test]
    fn a_reply_below_the_quote_is_the_snippet() {
        let bottom = "On Mon, 9 Nov 2026 at 09:41, Lina <lina@example.com> wrote:\n> Is 9 good?\n\nYes, 9 works.";
        assert_eq!(text(bottom), "Yes, 9 works.");
        let wrapped = "On Mon, 9 Nov 2026 at 09:41, Lina Haddad <\nlina@example.com> wrote:\n> Is 9 good?\nYes.";
        assert_eq!(text(wrapped), "Yes.");
    }

    #[test]
    fn wrote_in_a_persons_text_is_text() {
        let body = "Here's what Lina wrote:\nThe gate moved to B12.\n\nThanks";
        assert_eq!(
            text(body),
            "Here's what Lina wrote: The gate moved to B12. Thanks"
        );
    }

    #[test]
    fn stops_at_a_forwarded_original() {
        assert_eq!(text("FYI\n-----Original Message-----\nFrom: x"), "FYI");
        assert_eq!(
            text("FYI\n________________________________\nFrom: x"),
            "FYI"
        );
    }

    #[test]
    fn is_at_most_200_characters() {
        let long = "é".repeat(500);
        let s = text(&long);
        assert_eq!(s.chars().count(), 200);
        let words = "word ".repeat(100);
        assert!(text(&words).chars().count() <= 200);
        assert!(!text(&words).ends_with(' '));
    }

    #[test]
    fn strips_html() {
        let page = "<html><head><title>T</title><style>p{color:red}</style></head>\
            <body><!-- note --><p>Your order&nbsp;&amp; receipt</p><div>Total: &#36;12 &#x2014; paid</div>\
            <script>var a = '<p>';</script></body></html>";
        assert_eq!(html(page), "Your order & receipt Total: $12 — paid");
    }

    #[test]
    fn html_skips_block_quotes_and_padding() {
        let page = "<p>Sounds good&zwnj;&nbsp;&zwnj;</p><blockquote><p>Old text</p></blockquote>";
        assert_eq!(html(page), "Sounds good");
    }

    #[test]
    fn table_cells_are_separate_words() {
        let page =
            "<table><tr><th>Item</th><th>Price</th></tr><tr><td>Lamp</td><td>$12</td></tr></table>";
        assert_eq!(html(page), "Item Price Lamp $12");
    }

    #[test]
    fn references_to_controls_and_soft_hyphens_are_dropped() {
        assert_eq!(html("<p>a&#0;b&#x7;c&#10;d&#127;e</p>"), "abcde");
        assert_eq!(entity("shy"), Some('\u{00AD}'));
        assert_eq!(html("<p>pre&shy;view</p>"), "preview");
    }

    #[test]
    fn prefers_text_but_uses_html_when_text_is_blank() {
        let body = MessageBody {
            smime: None,
            text: Some(" \n".into()),
            html: Some("<b>Bold</b> move".into()),
            missing: false,
        };
        assert_eq!(snippet(&body), "Bold move");
        assert_eq!(snippet(&MessageBody::default()), "");
    }

    #[test]
    fn broken_html_does_not_panic() {
        for page in [
            "<",
            "<p",
            "&",
            "&#;",
            "&#x110000;",
            "<!--",
            "<style>never closed",
            "a<b>&amp",
        ] {
            let _ = html(page);
        }
        assert_eq!(html("a < b"), "a < b");
    }
}
