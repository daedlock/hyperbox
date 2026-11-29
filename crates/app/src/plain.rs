//! Plain-text mail for the reader, as Geary renders it (docs/adr/0015): [`html`] makes the page
//! body, and [`blocks`] the StyledText that a reply quotes (HB-083; docs/research/geary.md items
//! 6-8). The sender's line breaks stay, links are links with short labels, quotes keep their depth, the
//! signature is apart, and long quotes fold. `format=flowed` text arrives unwrapped
//! (`hyperbox_mime::parse`).

use serde::Serialize;

/// A quote of more lines than this folds behind "Show quoted text" (Geary folds quotes taller
/// than 120 px: about 6 lines).
const FOLD_LINES: usize = 6;
/// A link label longer than this shows the domain and a short path; the tooltip has the URL.
const LONG_URL: usize = 48;
/// The first path segment stays in a short label up to this length.
const SHORT_SEGMENT: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// The sender's own text: one paragraph.
    Text,
    /// Quoted text at `level`; level 0 is a reply header ("On … wrote:").
    Quote,
    /// One paragraph of the signature, after a `-- ` line.
    Signature,
    /// The "Show quoted text" control of the quote `fold`.
    Fold,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Block {
    pub kind: Kind,
    /// Quote depth: 0 for the sender's own text.
    pub level: usize,
    /// Qt StyledText: escaped text, `<br>` between lines, `<a href>` links. Empty for a fold.
    pub text: String,
    /// The quote that folds, which this block is part of (or, for a fold, opens): from 1. 0 when
    /// the block never folds.
    pub fold: u32,
}

/// One source line, sorted.
struct Line<'a> {
    kind: Kind,
    level: usize,
    text: &'a str,
}

/// The blocks of a plain-text body.
pub fn blocks(text: &str) -> Vec<Block> {
    let text = hyperbox_mime::decode_entities(&text.replace("\r\n", "\n").replace('\t', "    "));
    let lines = sort(&text);
    let mut out: Vec<Block> = Vec::new();
    // The lines of the block that is still open.
    let mut run: Vec<&Line> = Vec::new();
    for (n, line) in lines.iter().enumerate() {
        let blank = line.text.trim().is_empty();
        let continues = run
            .last()
            .is_some_and(|last| last.kind == line.kind && last.level == line.level);
        // A blank line ends a paragraph; inside a quote it stays, unless the quote ends there.
        let keep_blank = blank
            && line.kind == Kind::Quote
            && line.level > 0
            && lines[n + 1..]
                .iter()
                .find(|l| !l.text.trim().is_empty())
                .is_some_and(|next| next.kind == Kind::Quote && next.level == line.level);
        if !continues || (blank && !keep_blank) {
            push(&mut out, &mut run);
        }
        if !blank || (keep_blank && !run.is_empty()) {
            run.push(line);
        }
    }
    push(&mut out, &mut run);
    fold(out)
}

fn push(out: &mut Vec<Block>, run: &mut Vec<&Line>) {
    let Some(first) = run.first() else {
        return;
    };
    out.push(Block {
        kind: first.kind,
        level: first.level,
        text: run
            .iter()
            .map(|l| styled(l.text))
            .collect::<Vec<_>>()
            .join("<br>"),
        fold: 0,
    });
    run.clear();
}

/// Gives each run of quote blocks longer than [`FOLD_LINES`] a fold number, with a fold block
/// before it.
fn fold(blocks: Vec<Block>) -> Vec<Block> {
    let mut out = Vec::with_capacity(blocks.len() + 1);
    let mut group: Vec<Block> = Vec::new();
    let mut folds = 0;
    let mut flush = |out: &mut Vec<Block>, group: &mut Vec<Block>| {
        let lines: usize = group
            .iter()
            .map(|b| b.text.matches("<br>").count() + 1)
            .sum();
        if lines > FOLD_LINES {
            folds += 1;
            out.push(Block {
                kind: Kind::Fold,
                level: 0,
                text: String::new(),
                fold: folds,
            });
            for block in group.iter_mut() {
                block.fold = folds;
            }
        }
        out.append(group);
    };
    for block in blocks {
        if block.kind == Kind::Quote {
            group.push(block);
        } else {
            flush(&mut out, &mut group);
            out.push(block);
        }
    }
    flush(&mut out, &mut group);
    out
}

/// The plain text as HTML for the reader's page, as Geary makes it (docs/adr/0015): one
/// `div.plaintext` (its style keeps the line breaks: `white-space: break-spaces`), links, one
/// `<blockquote>` per quote level, the signature in `div.hb-signature`, and a unified diff in
/// `div.hb-diff`, which does not wrap (as Roundcube). No other change to the lines:
/// `format=flowed` text arrives unwrapped (`hyperbox_mime::parse`).
pub fn html(text: &str) -> String {
    let text = hyperbox_mime::decode_entities(&text.replace("\r\n", "\n").replace('\t', "    "));
    let lines = sort(&text);
    let mut out = String::with_capacity(text.len() + text.len() / 4 + 64);
    out.push_str("<div class=\"plaintext\">");
    let mut depth = 0;
    let mut signature = false;
    let mut diff = false;
    // Every line ends with its line break, as Geary writes it: a blank line is a gap, also next
    // to a box, and the break at the end of a box adds no line.
    for (n, line) in lines.iter().enumerate() {
        let in_diff = diff_line(line.text, diff, lines.get(n + 1).map(|l| l.text));
        if diff && !in_diff {
            out.push_str("</div>");
        }
        if signature && line.kind != Kind::Signature {
            out.push_str("</div>");
            signature = false;
        }
        while depth > line.level {
            out.push_str("</blockquote>");
            depth -= 1;
        }
        while depth < line.level {
            out.push_str("<blockquote>");
            depth += 1;
        }
        if line.kind == Kind::Signature && !signature {
            out.push_str("<div class=\"hb-signature\">");
            signature = true;
        }
        if in_diff && !diff {
            out.push_str("<div class=\"hb-diff\">");
        }
        diff = in_diff;
        out.push_str(&styled(line.text));
        out.push('\n');
    }
    if diff {
        out.push_str("</div>");
    }
    if signature {
        out.push_str("</div>");
    }
    out.push_str(&"</blockquote>".repeat(depth));
    out.push_str("</div>");
    out
}

/// Whether a line is part of a unified diff: its file and hunk headers (`--- `, `+++ `, `@@ `)
/// and, inside one, the lines that start with a space, `+`, `-` or `\`. `next` tells a
/// `--- ` header from a lone `---`.
fn diff_line(line: &str, inside: bool, next: Option<&str>) -> bool {
    line.starts_with("@@ ")
        || line.starts_with("diff --git ")
        || (line.starts_with("--- ") && next.is_some_and(|n| n.starts_with("+++ ")))
        || line.starts_with("+++ ")
        || (inside && (line.starts_with([' ', '+', '-', '\\'])))
}

/// Each line with its kind and quote depth.
fn sort(text: &str) -> Vec<Line<'_>> {
    let raw: Vec<(usize, &str)> = text.lines().map(depth).collect();
    let mut lines = Vec::with_capacity(raw.len());
    let mut signature = false;
    // Inside an Outlook-style original ("-----Original Message-----"): one level deeper.
    let mut original = 0;
    for (n, &(level, text)) in raw.iter().enumerate() {
        let level = level + original;
        let kind = if level > 0 {
            Kind::Quote
        } else if original == 0 && starts_original(text) {
            original = 1;
            Kind::Quote
        } else if attribution(&raw, n) {
            signature = false;
            Kind::Quote
        } else if text.trim_end() == "--" {
            signature = true;
            Kind::Signature
        } else if signature {
            Kind::Signature
        } else {
            Kind::Text
        };
        lines.push(Line { kind, level, text });
    }
    lines
}

/// The quote depth of a line (`>`, `> >`, `>>`) and its text without the markers.
fn depth(line: &str) -> (usize, &str) {
    let mut level = 0;
    let mut rest = line;
    loop {
        if let Some(after) = rest.strip_prefix('>') {
            level += 1;
            rest = after;
        } else if level > 0 && rest.starts_with(" >") {
            rest = &rest[1..];
        } else {
            break;
        }
    }
    if level > 0 {
        rest = rest.strip_prefix(' ').unwrap_or(rest);
    }
    (level, rest)
}

/// A reply header: "On Mon, 9 Nov 2026, Lina <lina@example.com> wrote:" (also cut over two
/// lines), or a line that ends with ":" and names an address, right before a quote ("Le … a
/// écrit :"). "Here is what Lina wrote:" in a person's own text is not one.
fn attribution(lines: &[(usize, &str)], n: usize) -> bool {
    let starts_on = |t: &str| t.trim_start().starts_with("On ");
    let (level, text) = lines[n];
    let text = text.trim();
    if level > 0 {
        return false;
    }
    // The first line of a header cut in two.
    if starts_on(text)
        && lines
            .get(n + 1)
            .is_some_and(|(level, next)| *level == 0 && next.trim().ends_with("wrote:"))
    {
        return true;
    }
    if !text.ends_with(':') {
        return false;
    }
    let quote_next = lines[n + 1..]
        .iter()
        .find(|(_, t)| !t.trim().is_empty())
        .is_some_and(|(level, _)| *level > 0);
    let wrapped = n
        .checked_sub(1)
        .is_some_and(|prev| starts_on(lines[prev].1) && lines[prev].0 == 0);
    (text.ends_with("wrote:") && (starts_on(text) || wrapped))
        || (quote_next && (text.contains('@') || starts_on(text) || wrapped))
}

/// The first line of an original under a reply that has no quote markers (Outlook).
fn starts_original(text: &str) -> bool {
    let text = text.trim();
    text.starts_with("-----Original Message-----")
        || (text.len() >= 10 && text.bytes().all(|b| b == b'_'))
}

/// The line as StyledText, with links.
fn styled(line: &str) -> String {
    let mut out = String::with_capacity(line.len() + 16);
    // Where the text not yet written starts.
    let mut done = 0;
    let mut at = 0;
    while let Some((start, end)) = next_url(line, at) {
        let url = &line[start..end];
        let before = &line[done..start];
        let after = &line[end..];
        // "Label ( https://… )": html-to-text tools write a link so. The label becomes the link.
        let open = before.trim_end().strip_suffix('(');
        let close = after
            .trim_start_matches(' ')
            .strip_prefix(')')
            .map(|rest| line.len() - rest.len());
        match (open, close) {
            (Some(label), Some(close)) if !label.trim().is_empty() => {
                let lead = label.len() - label.trim_start().len();
                text(&mut out, &label[..lead]);
                anchor(&mut out, url, label.trim());
                done = close;
            }
            (Some(label), Some(close)) => {
                // The label is on a line before: the link shows alone, without the brackets.
                text(&mut out, label);
                anchor(&mut out, url, &short(url));
                done = close;
            }
            _ => {
                text(&mut out, before);
                anchor(&mut out, url, &short(url));
                done = end;
            }
        }
        at = done.max(end);
    }
    text(&mut out, &line[done..]);
    out
}

/// The next `http://`, `https://` or `mailto:` link from byte `from`: its start and end.
fn next_url(line: &str, from: usize) -> Option<(usize, usize)> {
    let lower = line.to_ascii_lowercase();
    let mut search = from;
    loop {
        let start = ["http://", "https://", "mailto:"]
            .iter()
            .filter_map(|scheme| {
                lower[search..]
                    .find(scheme)
                    .map(|i| (search + i, scheme.len()))
            })
            .min()?;
        let (start, scheme) = start;
        let word_start = line[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        let len = line[start..]
            .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '`'))
            .unwrap_or(line.len() - start);
        let mut end = start + len;
        // Sentence marks and a closing bracket the link did not open are text.
        loop {
            let url = &line[start..end];
            let Some(last) = url.chars().next_back() else {
                break;
            };
            let unopened = |open: char, close: char| {
                last == close && url.matches(open).count() < url.matches(close).count()
            };
            if matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '*')
                || unopened('(', ')')
                || unopened('[', ']')
            {
                end -= last.len_utf8();
            } else {
                break;
            }
        }
        if word_start && end > start + scheme {
            return Some((start, end));
        }
        search = start + scheme;
    }
}

/// How a link reads: as written when short; else its domain and a short path ("example.com/
/// news/…"); a mail address without its query.
pub fn short(url: &str) -> String {
    if let Some(address) = url
        .get(..7)
        .filter(|s| s.eq_ignore_ascii_case("mailto:"))
        .map(|_| &url[7..])
    {
        return address.split('?').next().unwrap_or(address).to_string();
    }
    if url.chars().count() <= LONG_URL {
        return url.to_string();
    }
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = rest[..host_end].rsplit('@').next().unwrap_or_default();
    let host = host
        .strip_prefix("www.")
        .or_else(|| host.strip_prefix("WWW."))
        .unwrap_or(host);
    let path = &rest[host_end..];
    let segment = path
        .strip_prefix('/')
        .map(|p| &p[..p.find(['/', '?', '#']).unwrap_or(p.len())])
        .filter(|s| !s.is_empty() && s.chars().count() <= SHORT_SEGMENT);
    let more = |used: usize| path.len() > used && path[used..] != *"/";
    match segment {
        Some(segment) if more(1 + segment.len()) => format!("{host}/{segment}/…"),
        Some(segment) => format!("{host}/{segment}"),
        None if more(0) => format!("{host}/…"),
        None => host.to_string(),
    }
}

fn anchor(out: &mut String, url: &str, label: &str) {
    // StyledText reads the href as written: no references, and a `"` would end it.
    out.push_str("<a href=\"");
    out.push_str(&url.replace('"', "%22"));
    out.push_str("\">");
    text(out, label);
    out.push_str("</a>");
}

/// Escaped text. Spaces after a space (and at the line start) are `&nbsp;`, so columns and
/// indents keep their width.
fn text(out: &mut String, s: &str) {
    let mut space = out.is_empty() || out.ends_with("<br>");
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            ' ' if space => out.push_str("&nbsp;"),
            _ => out.push(c),
        }
        space = c == ' ';
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(blocks: &[Block]) -> Vec<(Kind, usize, u32)> {
        blocks.iter().map(|b| (b.kind, b.level, b.fold)).collect()
    }

    #[test]
    fn line_breaks_stay_and_blank_lines_make_paragraphs() {
        let b = blocks("Hi Lina,\r\n\r\nFlight: LH 1301\nSeat:   12A\n\n\n  Indented <b> & co\n");
        assert_eq!(
            b.iter().map(|b| b.text.as_str()).collect::<Vec<_>>(),
            [
                "Hi Lina,",
                "Flight: LH 1301<br>Seat: &nbsp;&nbsp;12A",
                "&nbsp;&nbsp;Indented &lt;b&gt; &amp; co"
            ]
        );
        assert!(b.iter().all(|b| b.kind == Kind::Text && b.fold == 0));
        assert!(blocks("").is_empty());
        assert!(blocks(" \n\n").is_empty());
    }

    #[test]
    fn a_newsletter_text_part_shows_labels_and_short_links() {
        // As html-to-text tools write a newsletter (fixture modeled on a real one, HB-083).
        let text = "View in browser ( https://click.news.example.com/?qs=4f1a9c0e7d2b4a6f8e1c3b5d7f9a2c4e6b8d0f1a3c5e7a9b )\n\
                    \n\
                    Trade 250+ coins with zero fees.\n\
                    START NOW\n\
                    ( https://click.news.example.com/?qs=aa11bb22cc33dd44ee55ff6677889900aabbccddeeff )\n\
                    Read more at https://www.example.com/blog/2026/11/zero-fee-trading-explained?utm_source=newsletter&utm_medium=email.\n\
                    Questions? <mailto:help@example.com?subject=Hi> or https://example.com/help";
        let b = blocks(text);
        assert_eq!(
            b[0].text,
            "<a href=\"https://click.news.example.com/?qs=4f1a9c0e7d2b4a6f8e1c3b5d7f9a2c4e6b8d0f1a3c5e7a9b\">View in browser</a>"
        );
        let lines: Vec<&str> = b[1].text.split("<br>").collect();
        assert_eq!(lines[1], "START NOW");
        assert_eq!(
            lines[2],
            "<a href=\"https://click.news.example.com/?qs=aa11bb22cc33dd44ee55ff6677889900aabbccddeeff\">click.news.example.com/…</a>"
        );
        assert_eq!(
            lines[3],
            "Read more at <a href=\"https://www.example.com/blog/2026/11/zero-fee-trading-explained?utm_source=newsletter&utm_medium=email\">example.com/blog/…</a>."
        );
        assert_eq!(
            lines[4],
            "Questions? &lt;<a href=\"mailto:help@example.com?subject=Hi\">help@example.com</a>&gt; or <a href=\"https://example.com/help\">https://example.com/help</a>"
        );
    }

    #[test]
    fn links_are_only_http_https_and_mailto_at_a_word_start() {
        for line in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "xhttps://example.com",
            "https://",
            "see ftp://example.com",
        ] {
            assert!(!styled(line).contains("<a "), "{line}");
        }
        assert_eq!(
            styled("(see https://example.com/a_(b)), \"https://example.com/q\""),
            "(see <a href=\"https://example.com/a_(b)\">https://example.com/a_(b)</a>), \"<a href=\"https://example.com/q\">https://example.com/q</a>\""
        );
        assert_eq!(
            styled("HTTPS://Example.com/x."),
            "<a href=\"HTTPS://Example.com/x\">HTTPS://Example.com/x</a>."
        );
    }

    #[test]
    fn short_labels_keep_the_domain_and_a_short_path() {
        assert_eq!(short("https://example.com/a"), "https://example.com/a");
        assert_eq!(
            short("https://www.example.com/news?id=0123456789012345678901234567890"),
            "example.com/news/…"
        );
        assert_eq!(
            short("https://user@links.example.com/0123456789abcdef0123456789abcdef/x"),
            "links.example.com/…"
        );
        assert_eq!(
            short("https://example.com/careers/0123456789012345678901234567890/"),
            "example.com/careers/…"
        );
        assert_eq!(
            short("http://example.com:8080/abcdefghijklmnopqrstuvwxyz0123456789"),
            "example.com:8080/…"
        );
        assert_eq!(short("mailto:a@example.com"), "a@example.com");
        assert_eq!(short("https://é.example.com/ü"), "https://é.example.com/ü");
    }

    #[test]
    fn a_reply_chain_folds_its_long_quote_with_the_header() {
        let text = "Yes, 9 works for me.\n\
                    \n\
                    On Mon, 9 Nov 2026 at 09:41, Lina Haddad <\n\
                    lina@example.com> wrote:\n\
                    > Is 9 good? The gate moved\n\
                    > to B12.\n\
                    >\n\
                    > On Sun, 8 Nov 2026, Omar <omar@example.org> wrote:\n\
                    >> Can you book the car?\n\
                    >> For 10 please.\n\
                    > Lina\n";
        let b = blocks(text);
        assert_eq!(
            kinds(&b),
            [
                (Kind::Text, 0, 0),
                (Kind::Fold, 0, 1),
                (Kind::Quote, 0, 1),
                (Kind::Quote, 1, 1),
                (Kind::Quote, 2, 1),
                (Kind::Quote, 1, 1),
            ]
        );
        assert_eq!(
            b[3].text,
            "Is 9 good? The gate moved<br>to B12.<br><br>On Sun, 8 Nov 2026, Omar &lt;omar@example.org&gt; wrote:"
        );
        // A short quote stays open.
        let short = blocks("Agreed.\n\nOn Mon, Lina wrote:\n> Is 9 good?\n");
        assert_eq!(
            kinds(&short),
            [(Kind::Text, 0, 0), (Kind::Quote, 0, 0), (Kind::Quote, 1, 0)]
        );
    }

    #[test]
    fn the_signature_is_apart_until_the_quote() {
        let text = "See you there.\n\n-- \nOmar Farouk\nExample Travel\n\nhttps://example.com\n\nOn Mon, Lina wrote:\n> Is 9 good?";
        assert_eq!(
            kinds(&blocks(text)),
            [
                (Kind::Text, 0, 0),
                (Kind::Signature, 0, 0),
                (Kind::Signature, 0, 0),
                (Kind::Quote, 0, 0),
                (Kind::Quote, 1, 0),
            ]
        );
        // "--" inside text, and "Here is what Lina wrote:", are the sender's text.
        assert_eq!(
            kinds(&blocks("a -- b\nHere is what Lina wrote:\nThe gate moved.")),
            [(Kind::Text, 0, 0)]
        );
    }

    #[test]
    fn an_outlook_original_is_a_quote() {
        let mut text = String::from("Thanks!\n\n-----Original Message-----\nFrom: Lina\n");
        for n in 0..6 {
            text.push_str(&format!("Line {n}\n"));
        }
        let b = blocks(&text);
        assert_eq!(
            kinds(&b),
            [
                (Kind::Text, 0, 0),
                (Kind::Fold, 0, 1),
                (Kind::Quote, 0, 1),
                (Kind::Quote, 1, 1)
            ]
        );
    }

    #[test]
    fn references_decode_even_when_escaped_twice() {
        let b = blocks("Don&#39;t miss&amp;nbsp;it &amp;amp;amp; AT&T");
        assert_eq!(b[0].text, "Don't miss it &amp;amp; AT&amp;T");
    }

    /// The text a block shows: tags out, the references StyledText knows decoded.
    fn shown(block: &Block) -> String {
        let mut out = String::new();
        let mut tag = false;
        for c in block.text.replace("<br>", "\n").chars() {
            match c {
                '<' => tag = true,
                '>' => tag = false,
                _ if !tag => out.push(c),
                _ => {}
            }
        }
        out.replace("&nbsp;", " ")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&")
    }

    #[test]
    fn the_newsletter_fixture_reads_well() {
        let b = blocks(include_str!("../tests/fixtures/mail/newsletter.txt"));
        let text: Vec<String> = b.iter().map(shown).collect();
        assert_eq!(
            text,
            [
                "Your weekly market update",
                "View in browser",
                "Bitcoin rose 4% this week. ETH held steady, and the new staking\nrewards start on Monday.",
                "Read the full report at example.com/research/…",
                "START TRADING\nclick.news.example.com/…",
                "Fees:     0.1%\nMinimum:  10 USD",
                "Questions? Write to help@example.com",
                "-- \nExample Exchange Ltd.\n1 Example Street, Example City\nUnsubscribe",
            ]
        );
        let links: usize = b.iter().map(|b| b.text.matches("<a href=").count()).sum();
        assert_eq!(links, 5);
        assert_eq!(b.last().map(|b| b.kind), Some(Kind::Signature));
    }

    #[test]
    fn the_page_keeps_every_line_and_nests_quotes_as_geary_does() {
        // ADR 0015: hard-wrapped text keeps its lines (no unwrap heuristic); `break-spaces`
        // wraps a long line in the reader.
        let page = html(include_str!("../tests/fixtures/mail/hard-wrapped.txt"));
        assert!(page.starts_with("<div class=\"plaintext\">Hi Lina,\n\nThanks for the notes"));
        assert!(page.ends_with("repairs\n</div></div>"), "{page}");
        assert!(page.contains("I went through the budget for the\ntrail repairs again"));
        assert!(page.contains("- a date for the volunteers\n1. Posts\n2. Paint"));
        assert!(
            page.contains("\n&nbsp;&nbsp;&nbsp;&nbsp;total = sum(line.cost for line in budget)\n")
        );
        // One blockquote per level; the attribution and the end of a quote are outside it.
        assert!(page.contains(
            "&lt;lina@example.com&gt; wrote:\n<blockquote>Can you check the budget again? The \
             railing looked worse than we\nthought when I walked"
        ));
        assert!(page.contains(
            "- paint\n\n<blockquote>We walked the north valley trail on Sunday and the railing \
             on the bridge\nwas loose in two places, so please do not lean on it for now.\n\
             </blockquote></blockquote>"
        ));
        // The signature, its lines as sent, until the end.
        assert!(
            page.contains(
                "</blockquote></blockquote>\n<div class=\"hb-signature\">--\nOmar Farouk, \
                 Example Trails Group, volunteer coordinator for the north\nvalley section and \
                 the bridge repairs\n</div></div>"
            ),
            "{}",
            &page[page.len() - 300..]
        );
        // A long link shows its domain and a short path.
        let link =
            html("See https://www.example.com/research/2026/11/weekly-market-update?utm_source=x");
        assert!(link.contains(">example.com/research/…</a>"), "{link}");
    }

    #[test]
    fn a_diff_does_not_wrap() {
        // Roundcube keeps a unified diff on its lines; the page scrolls it in its own box.
        let page = html(include_str!("../tests/fixtures/mail/patch.txt"));
        let diff = &page[page.find("<div class=\"hb-diff\">").expect("a diff box")..];
        let diff = &diff[..diff.find("</div>").unwrap()];
        assert!(diff.starts_with("<div class=\"hb-diff\">diff --git a/crates/sync/src/client.rs"));
        assert_eq!(diff.lines().count(), 9, "{diff}");
        // A blank line is a gap before and after the box too.
        assert!(
            page.contains("Friday.\n\n<div class=\"hb-diff\">"),
            "{page}"
        );
        assert!(page.ends_with("</div>\nThanks,\nOmar\n</div>"), "{page}");
        // A `---` rule and a `-- ` signature are not a diff.
        assert!(!html("Notes\n---\nMore").contains("hb-diff"));
        assert!(!html("Bye\n-- \nOmar").contains("hb-diff"));
    }

    #[test]
    fn the_reply_chain_fixture_folds_its_quote() {
        let b = blocks(include_str!("../tests/fixtures/mail/reply-chain.txt"));
        assert_eq!(
            kinds(&b),
            [
                (Kind::Text, 0, 0),
                (Kind::Text, 0, 0),
                (Kind::Fold, 0, 1),
                (Kind::Quote, 0, 1),
                (Kind::Quote, 1, 1),
                (Kind::Quote, 2, 1),
                (Kind::Quote, 1, 1),
            ]
        );
        assert_eq!(
            shown(&b[3]),
            "On Mon, 9 Nov 2026 at 09:41, Lina Haddad <\nlina@example.com> wrote:"
        );
    }

    #[test]
    fn odd_input_never_panics() {
        for text in [
            ">",
            "> >",
            ">>>>>>",
            "(https://",
            "( https://x )",
            "x ( https://é )",
            "https://é.example.com/ü)",
            "mailto:",
            "On \n",
            "wrote:",
            "--",
            "-----Original Message-----",
            "\u{1F600}https://a.example",
            "&amp;",
            "&",
        ] {
            let _ = blocks(text);
            for cut in 0..text.len() {
                if let Some(part) = text.get(..cut) {
                    let _ = blocks(part);
                }
            }
        }
    }
}
