//! The composer's rich text as mail. The editor hands over its content as simple HTML (the
//! `RichTextFormatter` export; a paste brings HTML from any program). This module reads that
//! HTML into a small model of blocks and marked text, then writes the model again in one of three
//! forms: the HTML part of the mail, the text/plain part that matches it, and the editor's own
//! HTML for a paste. No markup of the input passes through: every tag and attribute of the output
//! is written here, so the output holds only the allowed set (div, p, br, b, i, u, s, code, a with
//! an http, https or mailto link, ul, ol, li, blockquote, img with a cid) and the few inline
//! styles that mail programs need. An image stays only when the caller names its Content-ID
//! (`parse_with_images`): one the composition sends as a part of its own. Any other `cid:` points
//! at nothing in the sent mail, and every other source would load from the network.

/// Lists, quotes and indents deeper than this read as this deep.
const MAX_LEVEL: u8 = 8;
/// The highest number that a list can start at.
const MAX_START: u32 = 9999;
/// Open elements that are kept; a deeper element reads as part of the deepest kept one.
const MAX_DEPTH: usize = 512;
/// Pixels per indent level and per list level, as the editor shows them.
pub(crate) const INDENT_PX: u32 = 24;
/// The look of a quote block (the one Gmail and Apple Mail use for a cited reply).
pub(crate) const QUOTE_STYLE: &str =
    "margin:0 0 0 .8ex;border-left:1px solid #ccc;padding-left:1ex";
/// The width of a "Small" image, at most (the editor's `RichTextFormatter::SmallImage`).
pub(crate) const SMALL_IMAGE_PX: u32 = 240;

/// The size choice of an inline image, as Gmail offers it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum ImageSize {
    /// At most `SMALL_IMAGE_PX` wide.
    Small,
    /// At most the width of the text: the default.
    #[default]
    Fit,
    /// Its own size.
    Original,
}

impl ImageSize {
    /// What an `img` style says: the editor writes `max-width:240px` for Small and
    /// `max-width:100%` for Best fit, nothing for Original.
    fn of_style(css: &str) -> Self {
        let max = css.split(';').find_map(|declaration| {
            let (property, value) = declaration.split_once(':')?;
            property
                .trim()
                .eq_ignore_ascii_case("max-width")
                .then(|| value.trim().to_ascii_lowercase())
        });
        match max.as_deref() {
            Some(v) if v == format!("{SMALL_IMAGE_PX}px") => ImageSize::Small,
            Some("100%") => ImageSize::Fit,
            _ => ImageSize::Original,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Marks {
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    code: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Inline {
    Text {
        text: String,
        marks: Marks,
        link: Option<String>,
    },
    Break,
    Image {
        cid: String,
        alt: String,
        size: ImageSize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Para,
    /// A list item at `level` (1 is the outer list). `restart`: the first item of a new list,
    /// and the number that it has.
    Item {
        ordered: bool,
        level: u8,
        restart: Option<u32>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Block {
    kind: Kind,
    quote: u8,
    indent: u8,
    inlines: Vec<Inline>,
}

/// A composition's formatted text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Rich {
    blocks: Vec<Block>,
}

/// The form `write` produces.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Dialect {
    /// The mail's HTML part: inline styles that mail programs keep, `dir="auto"` on each block.
    Mail,
    /// HTML that Qt's rich text reads into the editor's formats.
    Editor,
}

impl Rich {
    /// The model of `html`: any HTML, read as a browser would show it, keeping only the formats
    /// of the allowed set, without images. It never fails: what it cannot read is text or nothing.
    pub(crate) fn parse(html: &str) -> Self {
        Self::parse_with_images(html, &[])
    }

    /// As `parse`, keeping the images whose Content-ID is in `images` (`<img src="cid:…">`).
    pub(crate) fn parse_with_images(html: &str, images: &[String]) -> Self {
        let mut reader = Reader {
            images,
            ..Reader::default()
        };
        for token in tokens(html) {
            reader.token(token);
        }
        reader.finish()
    }

    /// Plain text: one paragraph per line.
    pub(crate) fn from_text(text: &str) -> Self {
        let text = text
            .replace("\r\n", "\n")
            .replace(['\r', '\u{2028}', '\u{2029}'], "\n");
        let blocks = text
            .split('\n')
            .map(|line| Block {
                kind: Kind::Para,
                quote: 0,
                indent: 0,
                inlines: clean_chars(line)
                    .map(|text| Inline::Text {
                        text,
                        marks: Marks::default(),
                        link: None,
                    })
                    .into_iter()
                    .collect(),
            })
            .collect();
        let mut rich = Self { blocks };
        rich.trim();
        rich
    }

    /// What plain text loses of this text: the marks its words have (bold, italic, underline,
    /// strike, code, in that order), and how many links it has. Lists and quotes stay as text.
    pub(crate) fn formats(&self) -> (Vec<&'static str>, usize) {
        let mut all = Marks::default();
        let mut links = 0;
        for inline in self.blocks.iter().flat_map(|b| &b.inlines) {
            if let Inline::Text { marks, link, .. } = inline {
                all.bold |= marks.bold;
                all.italic |= marks.italic;
                all.underline |= marks.underline;
                all.strike |= marks.strike;
                all.code |= marks.code;
                links += usize::from(link.is_some());
            }
        }
        let names = [
            (all.bold, "bold"),
            (all.italic, "italic"),
            (all.underline, "underline"),
            (all.strike, "strike"),
            (all.code, "code"),
        ];
        let marks = names
            .iter()
            .filter(|(on, _)| *on)
            .map(|(_, n)| *n)
            .collect();
        (marks, links)
    }

    /// The HTML part's content, to go inside its `<body>`.
    pub(crate) fn mail_html(&self) -> String {
        self.write(Dialect::Mail)
    }

    /// HTML for the editor: a paste, with only the formats the editor has.
    pub(crate) fn editor_html(&self) -> String {
        self.write(Dialect::Editor)
    }

    /// The text/plain part: lists as "- " and "1. ", links as "text <url>", quote lines with "> ".
    pub(crate) fn text(&self) -> String {
        let mut lines: Vec<String> = Vec::new();
        let mut numbers = Numbers::default();
        for block in &self.blocks {
            let lead = match block.kind {
                Kind::Para => {
                    numbers.reset();
                    "    ".repeat(usize::from(block.indent))
                }
                Kind::Item {
                    ordered,
                    level,
                    restart,
                } => {
                    let n = numbers.next(ordered, level, restart, block.quote);
                    let marker = if ordered {
                        format!("{}.", number(n, level))
                    } else {
                        "-".to_string()
                    };
                    format!("{}{marker} ", "  ".repeat(usize::from(level) - 1))
                }
            };
            let hang = " ".repeat(lead.chars().count());
            for (i, line) in inline_text(&block.inlines).split('\n').enumerate() {
                let body = format!("{}{line}", if i == 0 { &lead } else { &hang });
                let body = body.trim_end();
                lines.push(match block.quote {
                    0 => body.to_string(),
                    q if body.is_empty() => ">".repeat(usize::from(q)),
                    q => format!("{} {body}", ">".repeat(usize::from(q))),
                });
            }
        }
        lines.join("\n")
    }

    /// A quoted original as the composer puts it in its text: the `head` lines (an attribution
    /// line, a forward header) as one paragraph, then `original`, in a quote block when `cite`.
    pub(crate) fn quoted(head: &[String], original: Rich, cite: bool) -> Self {
        let mut inlines = Vec::new();
        for (i, line) in head.iter().enumerate() {
            if i > 0 {
                inlines.push(Inline::Break);
            }
            inlines.extend(clean_chars(line).map(|text| Inline::Text {
                text,
                marks: Marks::default(),
                link: None,
            }));
        }
        let mut blocks = vec![Block {
            kind: Kind::Para,
            quote: 0,
            indent: 0,
            inlines,
        }];
        if !cite {
            blocks.push(Block {
                kind: Kind::Para,
                quote: 0,
                indent: 0,
                inlines: Vec::new(),
            });
        }
        blocks.extend(original.blocks.into_iter().map(|mut block| {
            if cite {
                block.quote = (block.quote + 1).min(MAX_LEVEL);
            }
            block
        }));
        Self { blocks }
    }

    /// Without the empty lines at the end.
    fn trim(&mut self) {
        while self
            .blocks
            .last()
            .is_some_and(|b| b.kind == Kind::Para && b.inlines.iter().all(Inline::is_blank))
        {
            self.blocks.pop();
        }
    }

    fn write(&self, dialect: Dialect) -> String {
        let mut out = String::new();
        let mut quote = 0u8;
        // The open lists, outer first: (ordered, an item is open).
        let mut lists: Vec<(bool, bool)> = Vec::new();
        let close_lists = |out: &mut String, lists: &mut Vec<(bool, bool)>, to: usize| {
            while lists.len() > to {
                let (ordered, open) = lists.pop().unwrap_or_default();
                if open {
                    out.push_str("</li>");
                }
                out.push_str(if ordered { "</ol>" } else { "</ul>" });
            }
        };
        for block in &self.blocks {
            if block.quote != quote || block.kind == Kind::Para {
                close_lists(&mut out, &mut lists, 0);
            }
            while quote < block.quote {
                out.push_str(match dialect {
                    Dialect::Mail => "<blockquote style=\"",
                    Dialect::Editor => "<blockquote",
                });
                if dialect == Dialect::Mail {
                    out.push_str(QUOTE_STYLE);
                    out.push('"');
                }
                out.push('>');
                quote += 1;
            }
            while quote > block.quote {
                out.push_str("</blockquote>");
                quote -= 1;
            }
            match block.kind {
                Kind::Para => {
                    let empty = block.inlines.is_empty();
                    match (dialect, block.indent) {
                        (Dialect::Mail, 0) => out.push_str("<div dir=\"auto\">"),
                        (Dialect::Mail, n) => {
                            out.push_str(&format!(
                                "<div dir=\"auto\" style=\"margin-left:{}px\">",
                                u32::from(n) * INDENT_PX
                            ));
                        }
                        (Dialect::Editor, n) => {
                            let mut style = String::new();
                            if n > 0 {
                                style.push_str(&format!("-qt-block-indent:{n};"));
                            }
                            if empty {
                                style.push_str("-qt-paragraph-type:empty;");
                            }
                            if style.is_empty() {
                                out.push_str("<p>");
                            } else {
                                out.push_str(&format!("<p style=\"{style}\">"));
                            }
                        }
                    }
                    if empty {
                        out.push_str("<br>");
                    } else {
                        write_inlines(&mut out, &block.inlines, dialect);
                    }
                    out.push_str(match dialect {
                        Dialect::Mail => "</div>",
                        Dialect::Editor => "</p>",
                    });
                }
                Kind::Item {
                    ordered,
                    level,
                    restart,
                } => {
                    let level = usize::from(level);
                    close_lists(&mut out, &mut lists, level);
                    if lists.len() == level
                        && (restart.is_some() || lists.last().is_some_and(|(o, _)| *o != ordered))
                    {
                        close_lists(&mut out, &mut lists, level - 1);
                    }
                    while lists.len() < level {
                        let depth = lists.len() + 1;
                        // A list nested deeper than its parent's level sits in an item of its own.
                        if let Some((_, open)) = lists.last_mut()
                            && !*open
                        {
                            out.push_str("<li style=\"list-style-type:none\">");
                            *open = true;
                        }
                        let kind = if depth == level { ordered } else { false };
                        out.push_str(if kind { "<ol" } else { "<ul" });
                        if let Some(start) = restart.filter(|&n| kind && depth == level && n > 1) {
                            out.push_str(&format!(" start=\"{start}\""));
                        }
                        let style = list_style(kind, depth);
                        match dialect {
                            Dialect::Mail => out.push_str(&format!(
                                " style=\"margin:0;padding-left:{INDENT_PX}px{}\">",
                                style
                                    .map(|s| format!(";list-style-type:{s}"))
                                    .unwrap_or_default()
                            )),
                            Dialect::Editor => match style {
                                Some(s) => {
                                    out.push_str(&format!(" style=\"list-style-type:{s}\">"))
                                }
                                None => out.push('>'),
                            },
                        }
                        lists.push((kind, false));
                    }
                    if let Some((_, open)) = lists.last_mut() {
                        if *open {
                            out.push_str("</li>");
                        }
                        *open = true;
                    }
                    out.push_str(match dialect {
                        Dialect::Mail => "<li dir=\"auto\">",
                        Dialect::Editor => "<li>",
                    });
                    write_inlines(&mut out, &block.inlines, dialect);
                }
            }
        }
        close_lists(&mut out, &mut lists, 0);
        for _ in 0..quote {
            out.push_str("</blockquote>");
        }
        out
    }
}

impl Inline {
    fn is_blank(&self) -> bool {
        matches!(self, Inline::Text { text, .. } if text.trim().is_empty())
    }
}

/// The CSS list style of an ordered list at `level` (the editor's choice), or none for bullets:
/// mail programs draw disc, circle and square by nesting.
fn list_style(ordered: bool, level: usize) -> Option<&'static str> {
    match (ordered, level) {
        (false, _) => None,
        (true, 1) => Some("decimal"),
        (true, 2) => Some("lower-alpha"),
        (true, _) => Some("lower-roman"),
    }
}

/// Number `n` as an ordered list at `level` shows it: 1, a, i.
fn number(n: u32, level: u8) -> String {
    match level {
        1 => n.to_string(),
        2 => {
            let mut n = n;
            let mut out = Vec::new();
            while n > 0 {
                n -= 1;
                out.push(char::from(b'a' + (n % 26) as u8));
                n /= 26;
            }
            out.iter().rev().collect()
        }
        _ => {
            const ROMAN: &[(u32, &str)] = &[
                (1000, "m"),
                (900, "cm"),
                (500, "d"),
                (400, "cd"),
                (100, "c"),
                (90, "xc"),
                (50, "l"),
                (40, "xl"),
                (10, "x"),
                (9, "ix"),
                (5, "v"),
                (4, "iv"),
                (1, "i"),
            ];
            let mut n = n;
            let mut out = String::new();
            for (value, digits) in ROMAN {
                while n >= *value {
                    out.push_str(digits);
                    n -= value;
                }
            }
            out
        }
    }
}

/// The item numbers of the lists, as the HTML part counts them.
#[derive(Default)]
struct Numbers {
    /// Per level: (ordered, the last number).
    levels: Vec<(bool, u32)>,
    quote: u8,
}

impl Numbers {
    fn reset(&mut self) {
        self.levels.clear();
    }

    fn next(&mut self, ordered: bool, level: u8, restart: Option<u32>, quote: u8) -> u32 {
        if quote != self.quote {
            self.levels.clear();
            self.quote = quote;
        }
        let level = usize::from(level);
        self.levels.truncate(level);
        while self.levels.len() < level {
            self.levels.push((ordered, 0));
        }
        let last = &mut self.levels[level - 1];
        if restart.is_some() || last.0 != ordered {
            *last = (ordered, restart.map_or(0, |start| start.saturating_sub(1)));
        }
        last.1 += 1;
        last.1
    }
}

/// The text of `inlines`, with "\n" for each line break and each link's address after it.
fn inline_text(inlines: &[Inline]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < inlines.len() {
        match &inlines[i] {
            Inline::Break => out.push('\n'),
            Inline::Image { alt, .. } => out.push_str(alt),
            Inline::Text {
                link: Some(href), ..
            } => {
                let mut shown = String::new();
                while let Some(Inline::Text { text, link, .. }) = inlines.get(i)
                    && link.as_ref() == Some(href)
                {
                    shown.push_str(text);
                    i += 1;
                }
                let shown = shown.replace('\u{a0}', " ");
                let address = href
                    .strip_prefix("mailto:")
                    .filter(|a| !a.is_empty())
                    .unwrap_or(href);
                out.push_str(&shown);
                let same = shown.trim() == href.as_str() || shown.trim() == address;
                if !same {
                    out.push_str(&format!(" <{address}>"));
                }
                continue;
            }
            Inline::Text { text, .. } => out.push_str(&text.replace('\u{a0}', " ")),
        }
        i += 1;
    }
    out
}

fn write_inlines(out: &mut String, inlines: &[Inline], dialect: Dialect) {
    let mut i = 0;
    // A space at the start of a line, or after a space, shows only as a no-break space.
    let mut after_space = true;
    while i < inlines.len() {
        match &inlines[i] {
            Inline::Break => {
                out.push_str("<br>");
                after_space = true;
            }
            Inline::Image { cid, alt, size } => {
                let style = match (size, dialect) {
                    (ImageSize::Small, Dialect::Mail) => {
                        format!(" style=\"max-width:{SMALL_IMAGE_PX}px;height:auto\"")
                    }
                    (ImageSize::Small, Dialect::Editor) => {
                        format!(" style=\"max-width:{SMALL_IMAGE_PX}px\"")
                    }
                    (ImageSize::Fit, Dialect::Mail) => {
                        " style=\"max-width:100%;height:auto\"".to_string()
                    }
                    (ImageSize::Fit, Dialect::Editor) => " style=\"max-width:100%\"".to_string(),
                    (ImageSize::Original, _) => String::new(),
                };
                out.push_str(&format!(
                    "<img src=\"cid:{}\" alt=\"{}\"{style}>",
                    escape(cid),
                    escape(alt)
                ));
                after_space = false;
            }
            Inline::Text {
                link: Some(href), ..
            } => {
                out.push_str(&format!("<a href=\"{}\">", escape(href)));
                while let Some(Inline::Text { text, marks, link }) = inlines.get(i)
                    && link.as_ref() == Some(href)
                {
                    let marks = Marks {
                        underline: false,
                        ..*marks
                    };
                    write_marked(out, text, marks, dialect, &mut after_space);
                    i += 1;
                }
                out.push_str("</a>");
                continue;
            }
            Inline::Text { text, marks, .. } => {
                write_marked(out, text, *marks, dialect, &mut after_space);
            }
        }
        i += 1;
    }
    // A line break at the end of a block shows only when another follows it.
    if matches!(inlines.last(), Some(Inline::Break)) {
        out.push_str("<br>");
    }
}

fn write_marked(
    out: &mut String,
    text: &str,
    marks: Marks,
    dialect: Dialect,
    after_space: &mut bool,
) {
    let code = match dialect {
        Dialect::Mail => "<code style=\"font-family:Menlo,Consolas,monospace\">",
        Dialect::Editor => "<code>",
    };
    let tags = [
        (marks.bold, "<b>", "</b>"),
        (marks.italic, "<i>", "</i>"),
        (marks.underline, "<u>", "</u>"),
        (marks.strike, "<s>", "</s>"),
        (marks.code, code, "</code>"),
    ];
    for (on, open, _) in tags {
        if on {
            out.push_str(open);
        }
    }
    for c in text.chars() {
        match c {
            ' ' if *after_space => out.push_str("&nbsp;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
        *after_space = c == ' ';
    }
    for (on, _, close) in tags.iter().rev() {
        if *on {
            out.push_str(close);
        }
    }
}

/// The Content-IDs that the `img` elements of `html` show (`src="cid:…"`), in order, once each.
pub(crate) fn cid_sources(html: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for token in tokens(html) {
        if let Token::Start { name, attrs } = token
            && name == "img"
            && let Some((_, src)) = attrs.iter().find(|(k, _)| k == "src")
            && let Some(id) = src
                .trim()
                .get(..4)
                .filter(|s| s.eq_ignore_ascii_case("cid:"))
                .and_then(|_| src.trim().get(4..))
                .filter(|id| !id.is_empty())
            && !out.iter().any(|known| known == id)
        {
            out.push(id.to_string());
        }
    }
    out
}

/// Text as HTML text and attribute values.
pub(crate) fn escape(text: &str) -> String {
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

/// `text` without control characters, a tab as four spaces, or none when nothing is left.
fn clean_chars(text: &str) -> Option<String> {
    let text: String = text
        .replace('\t', "    ")
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    (!text.is_empty()).then_some(text)
}

/// The link of an `href`, when it is one a recipient can follow safely: http, https or mailto.
fn safe_link(href: &str) -> Option<String> {
    let href: String = href.trim().chars().filter(|c| !c.is_control()).collect();
    let lower = href.to_ascii_lowercase();
    let ok = ["http://", "https://", "mailto:"]
        .iter()
        .any(|scheme| lower.starts_with(scheme) && lower.len() > scheme.len())
        && !href.chars().any(char::is_whitespace);
    ok.then_some(href)
}

// ---- Reading HTML ----

#[derive(Debug, PartialEq, Eq)]
enum Token {
    Start {
        name: String,
        attrs: Vec<(String, String)>,
    },
    End(String),
    Text(String),
}

/// Elements whose content is not text that shows: skipped with their content.
const RAW: &[&str] = &[
    "script", "style", "title", "textarea", "xmp", "noscript", "iframe", "noembed", "noframes",
    "template", "select", "object", "svg", "math",
];

/// Elements with no end tag.
const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr", "keygen",
];

/// Elements that start and end a block of text.
const BLOCKS: &[&str] = &[
    "p",
    "div",
    "li",
    "ul",
    "ol",
    "dl",
    "dt",
    "dd",
    "blockquote",
    "pre",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "table",
    "thead",
    "tbody",
    "tfoot",
    "tr",
    "td",
    "th",
    "caption",
    "section",
    "article",
    "aside",
    "header",
    "footer",
    "nav",
    "main",
    "figure",
    "figcaption",
    "address",
    "center",
    "fieldset",
    "legend",
    "details",
    "summary",
    "form",
    "hr",
    "body",
    "html",
    "head",
];

/// Blocks that are a line of their own even with no text in them (an empty line).
const LINES: &[&str] = &[
    "p",
    "div",
    "li",
    "dt",
    "dd",
    "pre",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "address",
    "center",
    "figcaption",
    "summary",
];

fn tokens(html: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut rest = html;
    let flush = |text: &mut String, out: &mut Vec<Token>| {
        if !text.is_empty() {
            out.push(Token::Text(decode(text)));
            text.clear();
        }
    };
    while let Some(at) = rest.find('<') {
        text.push_str(&rest[..at]);
        let tag = &rest[at..];
        let second = tag.as_bytes().get(1).copied();
        if let Some(comment) = tag.strip_prefix("<!--") {
            flush(&mut text, &mut out);
            rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
        } else if matches!(second, Some(b'!' | b'?')) {
            flush(&mut text, &mut out);
            rest = tag.find('>').map_or("", |end| &tag[end + 1..]);
        } else if second == Some(b'/') && tag.as_bytes().get(2).is_some_and(u8::is_ascii_alphabetic)
        {
            flush(&mut text, &mut out);
            let end = tag.find('>').map_or(tag.len(), |end| end + 1);
            out.push(Token::End(tag_name(&tag[2..end])));
            rest = &tag[end..];
        } else if second.is_some_and(|c| c.is_ascii_alphabetic()) {
            flush(&mut text, &mut out);
            let (name, attrs, len) = start_tag(tag);
            rest = &tag[len..];
            if RAW.contains(&name.as_str()) {
                // Its content up to its own end tag is not markup.
                let lower = rest.to_ascii_lowercase();
                let close = format!("</{name}");
                rest = match lower.find(&close) {
                    Some(end) => {
                        let after = &rest[end..];
                        after.find('>').map_or("", |e| &after[e + 1..])
                    }
                    None => "",
                };
                continue;
            }
            out.push(Token::Start { name, attrs });
        } else {
            text.push('<');
            rest = &tag[1..];
        }
    }
    text.push_str(rest);
    flush(&mut text, &mut out);
    out
}

/// The lowercase name at the start of a tag's inside.
fn tag_name(inside: &str) -> String {
    inside
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | ':' | '_'))
        .collect::<String>()
        .to_ascii_lowercase()
}

/// A start tag at the start of `tag`: its name, its attributes and its length.
fn start_tag(tag: &str) -> (String, Vec<(String, String)>, usize) {
    let b = tag.as_bytes();
    let len = b.len();
    let mut i = 1;
    while i < len && !b[i].is_ascii_whitespace() && b[i] != b'/' && b[i] != b'>' {
        i += 1;
    }
    let name = tag_name(&tag[1..i]);
    let mut attrs = Vec::new();
    loop {
        while i < len && (b[i].is_ascii_whitespace() || b[i] == b'/') {
            i += 1;
        }
        if i >= len {
            break;
        }
        if b[i] == b'>' {
            i += 1;
            break;
        }
        let start = i;
        while i < len && !b[i].is_ascii_whitespace() && !matches!(b[i], b'=' | b'>' | b'/') {
            i += 1;
        }
        if start == i {
            // A stray "=": skip it.
            i += 1;
            continue;
        }
        let attr = tag[start..i].to_ascii_lowercase();
        while i < len && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if i < len && b[i] == b'=' {
            i += 1;
            while i < len && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < len && (b[i] == b'"' || b[i] == b'\'') {
                let quote = b[i];
                i += 1;
                let from = i;
                while i < len && b[i] != quote {
                    i += 1;
                }
                value = decode(&tag[from..i]);
                i = (i + 1).min(len);
            } else {
                let from = i;
                while i < len && !b[i].is_ascii_whitespace() && b[i] != b'>' {
                    i += 1;
                }
                value = decode(&tag[from..i]);
            }
        }
        attrs.push((attr, value));
    }
    (name, attrs, i)
}

/// HTML character references in `text`, decoded once.
fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let name_len = rest[1..]
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'#')
            .count();
        let name = &rest[1..1 + name_len];
        match entity(name) {
            Some(c) => {
                out.push(c);
                let end = 1 + name_len;
                rest = &rest[end + usize::from(rest.as_bytes().get(end) == Some(&b';'))..];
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

fn entity(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse().ok()?,
        };
        // A reference to nothing, a surrogate or past Unicode reads as the replacement character.
        return Some(
            char::from_u32(code)
                .filter(|c| *c != '\0')
                .unwrap_or('\u{fffd}'),
        );
    }
    Some(match name {
        "nbsp" => '\u{a0}',
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "ndash" => '–',
        "mdash" => '—',
        "hellip" => '…',
        "bull" => '•',
        "middot" => '·',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        "euro" => '€',
        "pound" => '£',
        "times" => '×',
        "ensp" => '\u{2002}',
        "emsp" => '\u{2003}',
        "thinsp" => '\u{2009}',
        "zwnj" => '\u{200c}',
        "zwj" => '\u{200d}',
        "shy" => '\u{ad}',
        _ => return None,
    })
}

#[derive(Debug, Clone, Default)]
struct Style {
    marks: Marks,
    link: Option<String>,
    hidden: bool,
    pre: bool,
    quote: u8,
    indent: u8,
    /// The list that a `li` here belongs to: (ordered, level).
    list: Option<(bool, u8)>,
}

struct Frame {
    name: String,
    style: Style,
    /// A block element: the blocks pushed before it opened, to find an empty line.
    block: Option<usize>,
}

#[derive(Default)]
struct Reader<'a> {
    /// The Content-IDs of the images that stay.
    images: &'a [String],
    blocks: Vec<Block>,
    line: Option<Block>,
    stack: Vec<Frame>,
    /// A `li` opened and its first block is not made yet: (ordered, level).
    item: Option<(bool, u8)>,
    /// A list opened at this level: its next item starts it.
    restart: [Option<u32>; MAX_LEVEL as usize + 1],
    base: Style,
}

impl Reader<'_> {
    fn style(&self) -> &Style {
        self.stack.last().map_or(&self.base, |f| &f.style)
    }

    fn token(&mut self, token: Token) {
        match token {
            Token::Text(text) => self.text(&text),
            Token::End(name) => self.end(&name),
            Token::Start { name, attrs } => self.start(name, &attrs),
        }
    }

    fn start(&mut self, name: String, attrs: &[(String, String)]) {
        let attr = |key: &str| {
            attrs
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.as_str())
        };
        let parent = self.style().clone();
        match name.as_str() {
            "br" if !parent.hidden => {
                self.inline(Inline::Break);
                return;
            }
            "img" if !parent.hidden => {
                let src = attr("src").unwrap_or("").trim();
                if let Some(cid) = src
                    .get(..4)
                    .filter(|scheme| scheme.eq_ignore_ascii_case("cid:"))
                    .and_then(|_| src.get(4..))
                    .filter(|cid| !cid.is_empty())
                    && self.images.iter().any(|id| id == cid)
                {
                    let alt = clean_chars(attr("alt").unwrap_or("")).unwrap_or_default();
                    let size = ImageSize::of_style(attr("style").unwrap_or(""));
                    self.inline(Inline::Image {
                        cid: cid.to_string(),
                        alt,
                        size,
                    });
                }
                return;
            }
            _ if VOID.contains(&name.as_str()) => {
                if name == "hr" && !parent.hidden {
                    self.close_line();
                }
                return;
            }
            // A new paragraph or item ends the one that is open.
            "p" | "li" => {
                let stop = if name == "li" {
                    ["ul", "ol"]
                } else {
                    ["div", "li"]
                };
                if let Some(at) = self.stack.iter().rposition(|f| f.name == name)
                    && !self.stack[at..]
                        .iter()
                        .any(|f| stop.contains(&f.name.as_str()))
                {
                    self.pop_to(at);
                }
            }
            _ => {}
        }
        if self.stack.len() >= MAX_DEPTH {
            return;
        }
        let parent = self.style().clone();
        let mut style = parent.clone();
        match name.as_str() {
            "b" | "strong" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "th" => {
                style.marks.bold = true;
            }
            "i" | "em" | "cite" | "dfn" | "var" => style.marks.italic = true,
            "u" | "ins" => style.marks.underline = true,
            "s" | "strike" | "del" => style.marks.strike = true,
            "code" | "kbd" | "samp" | "tt" => style.marks.code = true,
            "pre" => {
                style.pre = true;
                style.marks.code = true;
            }
            "a" => {
                if let Some(href) = attr("href").and_then(safe_link) {
                    style.link = Some(href);
                }
            }
            "blockquote" => style.quote = (style.quote + 1).min(MAX_LEVEL),
            "ul" | "ol" => {
                let level = parent.list.map_or(1, |(_, l)| l + 1).min(MAX_LEVEL);
                style.list = Some((name == "ol", level));
            }
            "head" => style.hidden = true,
            _ => {}
        }
        if attr("hidden").is_some() {
            style.hidden = true;
        }
        if let Some(css) = attr("style") {
            apply_css(&mut style, css, &name);
        }
        if let ("ol" | "ul", Some((_, level))) = (name.as_str(), style.list) {
            let start = attr("start").and_then(|n| n.trim().parse().ok());
            let start = start.filter(|n| name == "ol" && (1..=MAX_START).contains(n));
            self.restart[usize::from(level)] = Some(start.unwrap_or(1));
        }
        let block = BLOCKS.contains(&name.as_str()) && !style.hidden;
        if block {
            self.close_line();
            if name == "li" {
                self.item = Some(parent.list.unwrap_or((false, 1)));
            }
        }
        self.stack.push(Frame {
            name,
            style,
            block: block.then_some(self.blocks.len()),
        });
    }

    fn end(&mut self, name: &str) {
        if let Some(at) = self.stack.iter().rposition(|f| f.name == name) {
            self.pop_to(at);
        }
    }

    /// Closes the elements from `at` up.
    fn pop_to(&mut self, at: usize) {
        while self.stack.len() > at {
            let Some(frame) = self.stack.pop() else { break };
            let Some(before) = frame.block else { continue };
            // A line element with nothing in it is an empty line.
            if self.line.is_none()
                && self.blocks.len() == before
                && LINES.contains(&frame.name.as_str())
            {
                self.open_line(&frame.style);
            }
            self.close_line();
            if frame.name == "li" {
                self.item = None;
            }
        }
    }

    fn text(&mut self, text: &str) {
        let style = self.style().clone();
        if style.hidden {
            return;
        }
        if style.pre {
            for (i, part) in text
                .replace("\r\n", "\n")
                .split(['\n', '\r', '\u{2028}', '\u{2029}'])
                .enumerate()
            {
                if i > 0 {
                    self.inline(Inline::Break);
                }
                if let Some(part) = clean_chars(part) {
                    self.push_text(part, &style);
                }
            }
            return;
        }
        for (i, part) in text.split(['\u{2028}', '\u{2029}']).enumerate() {
            if i > 0 {
                self.inline(Inline::Break);
            }
            // White space collapses to one space, and none at the start of a line.
            let mut collapsed = String::with_capacity(part.len());
            let mut space = self.at_line_start();
            for c in part.chars() {
                if matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{c}') {
                    if !space {
                        collapsed.push(' ');
                        space = true;
                    }
                } else if !c.is_control() {
                    collapsed.push(c);
                    space = false;
                }
            }
            if !collapsed.is_empty() {
                self.push_text(collapsed, &style);
            }
        }
    }

    /// No text yet on this line, or a space before the end of it.
    fn at_line_start(&self) -> bool {
        match self.line.as_ref().and_then(|l| l.inlines.last()) {
            None | Some(Inline::Break) => true,
            Some(Inline::Text { text, .. }) => text.ends_with(' '),
            Some(Inline::Image { .. }) => false,
        }
    }

    fn push_text(&mut self, text: String, style: &Style) {
        let marks = style.marks;
        let link = style.link.clone();
        let line = self.open_line(style);
        if let Some(Inline::Text {
            text: last,
            marks: m,
            link: l,
        }) = line.inlines.last_mut()
            && *m == marks
            && *l == link
        {
            last.push_str(&text);
            return;
        }
        line.inlines.push(Inline::Text { text, marks, link });
    }

    fn inline(&mut self, inline: Inline) {
        let style = self.style().clone();
        self.open_line(&style).inlines.push(inline);
    }

    fn open_line(&mut self, style: &Style) -> &mut Block {
        if self.line.is_none() {
            let kind = match self.item.take() {
                Some((ordered, level)) => {
                    let level = level.clamp(1, MAX_LEVEL);
                    let restart = std::mem::take(&mut self.restart[usize::from(level)]);
                    for deeper in &mut self.restart[usize::from(level) + 1..] {
                        *deeper = Some(1);
                    }
                    Kind::Item {
                        ordered,
                        level,
                        restart,
                    }
                }
                None => Kind::Para,
            };
            let indent = match (kind, style.list) {
                // A second paragraph of an item sits under its text.
                (Kind::Para, Some((_, level))) if self.stack.iter().any(|f| f.name == "li") => {
                    style.indent.max(level)
                }
                _ => style.indent,
            };
            self.line = Some(Block {
                kind,
                quote: style.quote,
                indent: indent.min(MAX_LEVEL),
                inlines: Vec::new(),
            });
        }
        self.line.get_or_insert_with(|| Block {
            kind: Kind::Para,
            quote: 0,
            indent: 0,
            inlines: Vec::new(),
        })
    }

    /// Ends the open line: without the spaces and the one line break at its end.
    fn close_line(&mut self) {
        let Some(mut line) = self.line.take() else {
            return;
        };
        if matches!(line.inlines.last(), Some(Inline::Break)) {
            line.inlines.pop();
        }
        while let Some(Inline::Text { text, .. }) = line.inlines.last_mut() {
            let trimmed = text.trim_end_matches(' ').len();
            text.truncate(trimmed);
            if !text.is_empty() {
                break;
            }
            line.inlines.pop();
        }
        self.blocks.push(line);
    }

    fn finish(mut self) -> Rich {
        self.pop_to(0);
        self.close_line();
        let mut rich = Rich {
            blocks: self.blocks,
        };
        rich.trim();
        rich
    }
}

/// The inline CSS of an element that the model keeps: weight, slant, lines, a monospace font,
/// hiding, and Qt's own list and block levels.
fn apply_css(style: &mut Style, css: &str, element: &str) {
    for declaration in css.split(';') {
        let Some((property, value)) = declaration.split_once(':') else {
            continue;
        };
        let property = property.trim().to_ascii_lowercase();
        let value = value.trim().to_ascii_lowercase();
        let value = value.trim_end_matches("!important").trim();
        match property.as_str() {
            "font-weight" => {
                style.marks.bold = match value {
                    "bold" | "bolder" => true,
                    "normal" | "lighter" => false,
                    number => number.parse::<u32>().map_or(style.marks.bold, |w| w >= 600),
                }
            }
            "font-style" => style.marks.italic = matches!(value, "italic" | "oblique"),
            "text-decoration" | "text-decoration-line" => {
                if value.contains("none") {
                    style.marks.underline = false;
                    style.marks.strike = false;
                }
                if value.contains("underline") {
                    style.marks.underline = true;
                }
                if value.contains("line-through") {
                    style.marks.strike = true;
                }
            }
            "font-family" => {
                const MONO: &[&str] = &[
                    "mono", "courier", "consolas", "menlo", "monaco", "fixed", "code",
                ];
                if MONO.iter().any(|m| value.contains(m)) {
                    style.marks.code = true;
                }
            }
            "display" if value == "none" => style.hidden = true,
            "visibility" if value == "hidden" => style.hidden = true,
            "white-space" if element == "pre" || value.starts_with("pre") => {
                style.pre = value.starts_with("pre");
            }
            "-qt-list-indent" if matches!(element, "ul" | "ol") => {
                if let (Some((_, level)), Ok(n)) = (&mut style.list, value.parse::<u8>()) {
                    *level = n.clamp(1, MAX_LEVEL);
                }
            }
            "list-style-type" if matches!(element, "ul" | "ol") => {
                if let Some((ordered, _)) = &mut style.list {
                    *ordered = !matches!(value, "disc" | "circle" | "square" | "none");
                }
            }
            "margin-left" if matches!(element, "p" | "div") => {
                if let Some(px) = value
                    .strip_suffix("px")
                    .and_then(|v| v.trim().parse::<f32>().ok())
                {
                    style.indent = (px / INDENT_PX as f32)
                        .round()
                        .clamp(0.0, f32::from(MAX_LEVEL)) as u8;
                }
            }
            "-qt-block-indent" => {
                if let Ok(n) = value.parse::<u8>() {
                    style.indent = n.min(MAX_LEVEL);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mail(html: &str) -> String {
        Rich::parse(html).mail_html()
    }

    fn text(html: &str) -> String {
        Rich::parse(html).text()
    }

    #[test]
    fn formats_name_what_plain_text_loses() {
        let none: Vec<&str> = Vec::new();
        assert_eq!(
            Rich::parse("<p>Hi</p><ul><li>one</li></ul><blockquote><p>q</p></blockquote>")
                .formats(),
            (none.clone(), 0)
        );
        assert_eq!(
            Rich::parse("<p>a <b>b</b> <code>c</code> <b><i>d</i></b></p>").formats(),
            (vec!["bold", "italic", "code"], 0)
        );
        assert_eq!(
            Rich::parse("<p><a href=\"https://example.com\">x</a> and <a href=\"mailto:a@example.com\">y</a></p>").formats(),
            (none.clone(), 2)
        );
        assert_eq!(Rich::from_text("plain *text*").formats(), (none, 0));
    }

    #[test]
    fn each_mark_becomes_its_tag() {
        let html = "<p>a <b>bold</b> <i>it</i> <u>under</u> <s>gone</s> <code>x()</code></p>";
        assert_eq!(
            mail(html),
            "<div dir=\"auto\">a <b>bold</b> <i>it</i> <u>under</u> <s>gone</s> \
             <code style=\"font-family:Menlo,Consolas,monospace\">x()</code></div>"
        );
        assert_eq!(text(html), "a bold it under gone x()");
    }

    #[test]
    fn qt_spans_read_as_marks() {
        // As Qt's toHtml writes formats: spans with inline CSS, and a weight of 400 on the body.
        let html = "<body style=\" font-family:'Inter'; font-weight:400;\"><p style=\" margin-top:0px;\">\
            <span style=\" font-weight:700;\">B</span><span style=\" font-style:italic;\">I</span>\
            <span style=\" text-decoration: underline line-through;\">US</span>\
            <span style=\" font-family:'JetBrains Mono';\">C</span></p></body>";
        assert_eq!(
            Rich::parse(html).editor_html(),
            "<p><b>B</b><i>I</i><u><s>US</s></u><code>C</code></p>"
        );
        // Google Docs wraps a copy in a <b> with a normal weight.
        assert_eq!(
            Rich::parse("<b style=\"font-weight:normal\"><span>plain</span></b>").editor_html(),
            "<p>plain</p>"
        );
    }

    #[test]
    fn links_keep_only_safe_addresses() {
        let html = "<p><a href=\"https://example.com/a?b=1&amp;c=2\">site</a> \
            <a href=\"mailto:lina@example.com\">lina@example.com</a> \
            <a href=\"javascript:x()\">bad</a> <a href=\" JAVA script:x()\">bad2</a> \
            <a href=\"https://example.com\"><span style=\"text-decoration:underline\">ex</span></a></p>";
        assert_eq!(
            mail(html),
            "<div dir=\"auto\"><a href=\"https://example.com/a?b=1&amp;c=2\">site</a> \
             <a href=\"mailto:lina@example.com\">lina@example.com</a> bad bad2 \
             <a href=\"https://example.com\">ex</a></div>"
        );
        assert_eq!(
            text(html),
            "site <https://example.com/a?b=1&c=2> lina@example.com bad bad2 ex <https://example.com>"
        );
    }

    #[test]
    fn nested_lists_number_by_level() {
        let html = "<ol><li>one<ol><li>a</li><li>b<ul><li>dot</li></ul></li></ol></li>\
            <li>two</li></ol><p>after</p><ul><li>x</li></ul>";
        assert_eq!(
            mail(html),
            "<ol style=\"margin:0;padding-left:24px;list-style-type:decimal\"><li dir=\"auto\">one\
             <ol style=\"margin:0;padding-left:24px;list-style-type:lower-alpha\"><li dir=\"auto\">a\
             </li><li dir=\"auto\">b<ul style=\"margin:0;padding-left:24px\"><li dir=\"auto\">dot\
             </li></ul></li></ol></li><li dir=\"auto\">two</li></ol><div dir=\"auto\">after</div>\
             <ul style=\"margin:0;padding-left:24px\"><li dir=\"auto\">x</li></ul>"
        );
        assert_eq!(
            text(html),
            "1. one\n  a. a\n  b. b\n    - dot\n2. two\nafter\n- x"
        );
    }

    /// Outlook goes on with the numbers after a line between two items: a list of its own that
    /// starts at 3.
    #[test]
    fn a_list_starts_at_its_own_number() {
        let html = "<ol><li>One</li><li>Two</li></ol><p>So:</p><ol start=\"3\"><li>Three<ol start=\"2\">\
            <li>b</li></ol></li><li>Four</li></ol><ol start=\"-1\"><li>a</li></ol><ol start=\"x\"><li>c</li></ol>\
            <ul start=\"4\"><li>d</li></ul>";
        assert_eq!(
            text(html),
            "1. One\n2. Two\nSo:\n3. Three\n  b. b\n4. Four\n1. a\n1. c\n- d"
        );
        let editor = Rich::parse(html).editor_html();
        assert!(
            editor.contains(
                "<ol start=\"3\" style=\"list-style-type:decimal\"><li>Three\
                 <ol start=\"2\" style=\"list-style-type:lower-alpha\"><li>b</li></ol></li>"
            ),
            "{editor}"
        );
        assert_eq!(editor.matches("start=").count(), 2, "{editor}");
        assert_eq!(Rich::parse(&editor).editor_html(), editor);
        assert_eq!(mail(html).matches("<ol start=\"3\" ").count(), 1);
    }

    #[test]
    fn qt_flat_list_levels_and_numbers_restart_in_a_new_list() {
        // Qt writes its list level as -qt-list-indent.
        let html = "<ol style=\"-qt-list-indent: 1;\"><li>a</li></ol>\
            <ol style=\"-qt-list-indent: 3;\"><li>deep</li></ol><ol style=\"-qt-list-indent: 1;\"><li>b</li></ol>";
        assert_eq!(text(html), "1. a\n    i. deep\n1. b");
        let fourteen = format!("<ol>{}</ol>", "<li>x</li>".repeat(14));
        assert!(text(&fourteen).ends_with("14. x"));
        assert_eq!(number(28, 2), "ab");
        assert_eq!(number(14, 3), "xiv");
    }

    #[test]
    fn quotes_and_indents_carry_into_both_parts() {
        let html = "<p>Above</p><blockquote><p>said</p><p></p><blockquote><p>older</p></blockquote>\
            </blockquote><p style=\"-qt-block-indent:2\">in</p>";
        assert_eq!(
            mail(html),
            format!(
                "<div dir=\"auto\">Above</div><blockquote style=\"{QUOTE_STYLE}\"><div dir=\"auto\">said\
                 </div><div dir=\"auto\"><br></div><blockquote style=\"{QUOTE_STYLE}\">\
                 <div dir=\"auto\">older</div></blockquote></blockquote>\
                 <div dir=\"auto\" style=\"margin-left:48px\">in</div>"
            )
        );
        assert_eq!(text(html), "Above\n> said\n>\n>> older\n        in");
    }

    #[test]
    fn empty_lines_and_spaces_stay_as_typed() {
        let html = "<p>a</p><p style=\"-qt-paragraph-type:empty\"><br></p><p>&nbsp;&nbsp;two&nbsp; spaces</p>\
            <div><br></div><div>x<br>y<br></div><p></p><p><br></p>";
        assert_eq!(
            mail(html),
            "<div dir=\"auto\">a</div><div dir=\"auto\"><br></div>\
             <div dir=\"auto\">&nbsp;&nbsp;two&nbsp; spaces</div><div dir=\"auto\"><br></div>\
             <div dir=\"auto\">x<br>y</div>"
        );
        assert_eq!(text(html), "a\n\n  two  spaces\n\nx\ny");
        let plain = Rich::from_text("Hi  there\n\n  indented\n\n\n");
        assert_eq!(
            plain.mail_html(),
            "<div dir=\"auto\">Hi &nbsp;there</div><div dir=\"auto\"><br></div>\
             <div dir=\"auto\">&nbsp;&nbsp;indented</div>"
        );
        assert_eq!(plain.text(), "Hi  there\n\n  indented");
    }

    #[test]
    fn foreign_layout_flattens_to_lines() {
        let html = "<html><head><title>T</title><style>p{color:red}</style></head><body>\
            <h1 style=\"color:red;font-size:40px\">Title</h1><table><tr><td>cell 1</td><td>cell 2</td>\
            </tr></table><div style=\"display:none\">hidden</div><font color=red face=Arial>red</font>\
            <img src=\"https://tracker.example.com/p.gif\"><img src=\"cid:logo@x\" alt=\"Logo\">\
            <script>alert(1)</script></body></html>";
        assert_eq!(
            Rich::parse(html).editor_html(),
            "<p><b>Title</b></p><p>cell 1</p><p>cell 2</p><p>red</p>"
        );
        assert_eq!(
            Rich::parse_with_images(html, &["logo@x".into()]).editor_html(),
            "<p><b>Title</b></p><p>cell 1</p><p>cell 2</p><p>red<img src=\"cid:logo@x\" alt=\"Logo\"></p>"
        );
    }

    #[test]
    fn only_the_compositions_own_images_stay_with_their_size() {
        let html = "<p>a<img src=\"cid:one@hyperbox.email\" style=\"max-width:240px\">\
            <img src=\"cid:two@hyperbox.email\" style=\"max-width:100%\">\
            <img src=\"CID:three@hyperbox.email\"><img src=\"cid:other@example.com\">\
            <img src=\"https://tracker.example.com/p.gif\"><img src=\"data:image/png;base64,AAAA\"></p>";
        let own: Vec<String> = ["one", "two", "three"]
            .iter()
            .map(|id| format!("{id}@hyperbox.email"))
            .collect();
        let rich = Rich::parse_with_images(html, &own);
        assert_eq!(
            rich.editor_html(),
            "<p>a<img src=\"cid:one@hyperbox.email\" alt=\"\" style=\"max-width:240px\">\
             <img src=\"cid:two@hyperbox.email\" alt=\"\" style=\"max-width:100%\">\
             <img src=\"cid:three@hyperbox.email\" alt=\"\"></p>"
        );
        assert_eq!(
            rich.mail_html(),
            "<div dir=\"auto\">a<img src=\"cid:one@hyperbox.email\" alt=\"\" \
             style=\"max-width:240px;height:auto\"><img src=\"cid:two@hyperbox.email\" alt=\"\" \
             style=\"max-width:100%;height:auto\"><img src=\"cid:three@hyperbox.email\" alt=\"\"></div>"
        );
        // The editor's form reads back as the same model.
        assert_eq!(Rich::parse_with_images(&rich.editor_html(), &own), rich);
        // Without the list, no image stays.
        assert_eq!(Rich::parse(html).editor_html(), "<p>a</p>");
    }

    #[test]
    fn a_quoted_original_has_its_head_and_a_quote_block() {
        let original =
            Rich::parse("<p>Lunch at <b>noon</b>?</p><blockquote><p>older</p></blockquote>");
        let head = ["On Tue, 10 Nov 2026 at 09:41, Lina <lina@example.com> wrote:".to_string()];
        let reply = Rich::quoted(&head, original.clone(), true);
        assert_eq!(
            reply.editor_html(),
            "<p>On Tue, 10 Nov 2026 at 09:41, Lina &lt;lina@example.com&gt; wrote:</p>\
             <blockquote><p>Lunch at <b>noon</b>?</p><blockquote><p>older</p></blockquote></blockquote>"
        );
        assert_eq!(
            reply.text(),
            "On Tue, 10 Nov 2026 at 09:41, Lina <lina@example.com> wrote:\n> Lunch at noon?\n>> older"
        );
        let lines = [
            "---------- Forwarded message ----------".to_string(),
            "From: Lina".to_string(),
        ];
        let forward = Rich::quoted(&lines, original, false);
        assert_eq!(
            forward.text(),
            "---------- Forwarded message ----------\nFrom: Lina\n\nLunch at noon?\n> older"
        );
    }

    #[test]
    fn markup_in_text_stays_text() {
        let html = "<p>&lt;script&gt;x()&lt;/script&gt; &amp;amp; 5 &lt; 6 &#x1F600; &#0; &bogus; a < b</p>";
        let out = mail(html);
        assert_eq!(
            out,
            "<div dir=\"auto\">&lt;script&gt;x()&lt;/script&gt; &amp;amp; 5 &lt; 6 😀 \u{fffd} \
             &amp;bogus; a &lt; b</div>"
        );
        assert_eq!(
            text(html),
            "<script>x()</script> &amp; 5 < 6 😀 \u{fffd} &bogus; a < b"
        );
    }

    #[test]
    fn the_editor_form_reads_back_the_same() {
        let html = "<p><b>B</b> <a href=\"https://example.com\">l</a></p><ol><li>one<ol style=\"list-style-type:lower-alpha\">\
            <li>a</li></ol></li></ol><blockquote><p>q</p></blockquote><p style=\"-qt-block-indent:1;\">i</p>\
            <p style=\"-qt-paragraph-type:empty;\"><br></p><p>end</p>";
        let once = Rich::parse(html);
        assert_eq!(Rich::parse(&once.editor_html()), once);
        assert_eq!(Rich::parse(&once.mail_html()).text(), once.text());
    }

    #[test]
    fn right_to_left_blocks_get_auto_direction() {
        assert_eq!(
            mail("<p dir=\"rtl\">مرحبا</p><ul><li>שלום</li></ul>"),
            "<div dir=\"auto\">مرحبا</div><ul style=\"margin:0;padding-left:24px\"><li dir=\"auto\">שלום</li></ul>"
        );
    }

    /// A tag or attribute in `html` outside the allowed set, as a browser would read it.
    fn disallowed(html: &str) -> Option<String> {
        const TAGS: &[&str] = &[
            "div",
            "p",
            "br",
            "b",
            "i",
            "u",
            "s",
            "code",
            "a",
            "ul",
            "ol",
            "li",
            "blockquote",
            "img",
        ];
        for token in tokens(html) {
            if let Token::Start { name, attrs } = token {
                if !TAGS.contains(&name.as_str()) {
                    return Some(name);
                }
                for (attr, value) in attrs {
                    let ok = match attr.as_str() {
                        "dir" => value == "auto",
                        "style" => !value.contains("url") && !value.contains("expression"),
                        "href" => {
                            name == "a" && safe_link(&value).as_deref() == Some(value.as_str())
                        }
                        // Only the one image the fuzz run allows.
                        "src" => name == "img" && value == "cid:a",
                        "alt" => name == "img",
                        _ => false,
                    };
                    if !ok {
                        return Some(format!("{name}[{attr}={value}]"));
                    }
                }
            }
        }
        None
    }

    #[test]
    fn hostile_or_odd_input_never_panics_and_gives_only_the_allowed_set() {
        const PIECES: &[&str] = &[
            "<p>",
            "</p>",
            "<div>",
            "</div>",
            "<li>",
            "</li>",
            "<ul>",
            "</ul>",
            "<ol>",
            "</ol>",
            "<blockquote>",
            "</blockquote>",
            "<b>",
            "</b>",
            "<i>",
            "<u>",
            "<s>",
            "<code>",
            "<pre>",
            "</pre>",
            "<a href=\"https://example.com\">",
            "<a href=javascript:x()>",
            "</a>",
            "<br>",
            "<img src=cid:a onerror=x()>",
            "<img src=\"x\" alt=\"<b>\">",
            "<img src=\"cid:a\" style=\"max-width:240px\">",
            "<img src=\"cid:b\" style=\"max-width:100%;background:url(x)\">",
            "<script>x()</script>",
            "<style>p{}",
            "<!--",
            "-->",
            "<!doctype html>",
            "<?xml?>",
            "<",
            ">",
            "&",
            "&amp;",
            "&#x0;",
            "&#xD800;",
            "&#99999999;",
            "&nbsp;",
            "\"",
            "'",
            "=",
            " ",
            "\n",
            "\t",
            "\u{0}",
            "\u{2028}",
            "é",
            "مرحبا",
            "<span style=\"font-weight:700;font-family:mono\">",
            "<ol style=\"-qt-list-indent: 200;\">",
            "<p style=\"-qt-block-indent:255\">",
            "<td>",
            "<table>",
            "<h1>",
            "<head>",
            "</head>",
            "<svg><a href=javascript:x()>s</a></svg>",
            "<a href=\"https://x.example.com/\" onclick=\"x()\">",
            "<li style=\"display:none\">",
            "text",
            "<b style=\"font-weight:normal\">",
            "</",
            "</ >",
            "<a\nhref='mailto:a@b.c'>",
            "<p style=\"-qt-paragraph-type:empty\">",
        ];
        let mut seed: u64 = 0x2545_f491_4f6c_dd1d;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..6000 {
            let mut html = String::new();
            for _ in 0..(next() % 16) {
                html.push_str(PIECES[(next() % PIECES.len() as u64) as usize]);
            }
            let rich = Rich::parse_with_images(&html, &["a".to_string()]);
            let _ = rich.text();
            for out in [rich.mail_html(), rich.editor_html()] {
                assert_eq!(disallowed(&out), None, "{out:?} from {html:?}");
                // What the HTML part shows reads back as the same model: the parts match.
                assert_eq!(
                    Rich::parse_with_images(&out, &["a".to_string()]).text(),
                    rich.text(),
                    "{out:?} from {html:?}"
                );
            }
        }
        // Deep nesting is cut, not followed.
        let deep = "<ul><li>".repeat(5000) + "x";
        assert!(Rich::parse(&deep).mail_html().contains('x'));
        let deep = "<b>".repeat(100_000) + "y";
        assert!(Rich::parse(&deep).text().contains('y'));
    }
}
