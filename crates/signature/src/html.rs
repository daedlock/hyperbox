//! A small HTML reader and writer for signature HTML.
//!
//! It reads any input (never panics, no recursion limit to hit: nesting stops at
//! [`MAX_DEPTH`]) into a tree, and writes the tree back as well-formed HTML: every attribute
//! quoted and escaped, every text escaped. The sanitizer works on this tree, so what goes out is
//! what the tree holds, whatever tricks the input used. It is not a full HTML5 tree builder: it
//! closes the elements that HTML closes by itself (`p`, `li`, table cells and rows) and ignores
//! an end tag with no open element. Comments, doctypes and the content of `script`, `style` and
//! the other raw-text elements are dropped while reading.

/// Deeper elements are read as their content only.
pub const MAX_DEPTH: usize = 64;

#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Element(Element),
    Text(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    /// Lowercase.
    pub name: String,
    /// Names lowercase, values decoded; the first of a repeated name wins.
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
}

impl Element {
    pub fn new(name: &str) -> Element {
        Element {
            name: name.to_owned(),
            attrs: Vec::new(),
            children: Vec::new(),
        }
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn set_attr(&mut self, name: &str, value: &str) {
        match self.attrs.iter_mut().find(|(n, _)| n == name) {
            Some((_, v)) => *v = value.to_owned(),
            None => self.attrs.push((name.to_owned(), value.to_owned())),
        }
    }

    pub fn is_void(&self) -> bool {
        is_void(&self.name)
    }

    /// The text of the element and its descendants.
    pub fn text(&self) -> String {
        let mut out = String::new();
        collect_text(&self.children, &mut out);
        out
    }
}

fn collect_text(nodes: &[Node], out: &mut String) {
    for node in nodes {
        match node {
            Node::Text(t) => out.push_str(t),
            Node::Element(e) => collect_text(&e.children, out),
        }
    }
}

pub fn is_void(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

/// Elements whose content is not HTML: it is skipped up to the matching end tag.
fn is_raw_text(name: &str) -> bool {
    matches!(
        name,
        "script"
            | "style"
            | "textarea"
            | "title"
            | "xmp"
            | "iframe"
            | "noembed"
            | "noframes"
            | "noscript"
            | "plaintext"
    )
}

enum Token {
    Start {
        name: String,
        attrs: Vec<(String, String)>,
        self_closing: bool,
    },
    End(String),
    Text(String),
}

/// Reads an HTML fragment into nodes.
pub fn parse(input: &str) -> Vec<Node> {
    let mut builder = Builder {
        stack: vec![Element::new("#root")],
    };
    let mut tokens = Tokenizer { s: input, pos: 0 };
    while let Some(token) = tokens.next_token() {
        match token {
            Token::Text(t) => builder.text(t),
            Token::Start {
                name,
                attrs,
                self_closing,
            } => {
                if is_raw_text(&name) {
                    // Skipped with its content; nothing of it reaches the tree.
                    if !self_closing {
                        tokens.skip_raw(&name);
                    }
                    continue;
                }
                builder.start(name, attrs, self_closing);
            }
            Token::End(name) => builder.end(&name),
        }
    }
    while builder.stack.len() > 1 {
        builder.pop();
    }
    builder.stack.pop().map(|r| r.children).unwrap_or_default()
}

struct Builder {
    stack: Vec<Element>,
}

impl Builder {
    fn current(&mut self) -> &mut Element {
        let last = self.stack.len() - 1;
        &mut self.stack[last]
    }

    fn text(&mut self, t: String) {
        if t.is_empty() {
            return;
        }
        let children = &mut self.current().children;
        if let Some(Node::Text(prev)) = children.last_mut() {
            prev.push_str(&t);
        } else {
            children.push(Node::Text(t));
        }
    }

    fn pop(&mut self) {
        if self.stack.len() > 1
            && let Some(e) = self.stack.pop()
        {
            self.current().children.push(Node::Element(e));
        }
    }

    /// The index of the open element `name`, looking no further out than a `stop` element.
    fn open(&self, names: &[&str], stop: &[&str]) -> Option<usize> {
        for (i, e) in self.stack.iter().enumerate().skip(1).rev() {
            if names.contains(&e.name.as_str()) {
                return Some(i);
            }
            if stop.contains(&e.name.as_str()) {
                return None;
            }
        }
        None
    }

    fn close_to(&mut self, index: usize) {
        while self.stack.len() > index {
            self.pop();
        }
    }

    fn start(&mut self, name: String, attrs: Vec<(String, String)>, self_closing: bool) {
        const TABLE: &[&str] = &["table"];
        const BLOCK: &[&str] = &[
            "address",
            "article",
            "aside",
            "blockquote",
            "center",
            "div",
            "dl",
            "fieldset",
            "figure",
            "footer",
            "form",
            "h1",
            "h2",
            "h3",
            "h4",
            "h5",
            "h6",
            "header",
            "hr",
            "main",
            "nav",
            "ol",
            "p",
            "pre",
            "section",
            "table",
            "ul",
        ];
        match name.as_str() {
            "td" | "th" => {
                if let Some(i) = self.open(&["td", "th"], TABLE) {
                    self.close_to(i);
                }
            }
            "tr" => {
                if let Some(i) = self.open(&["tr"], TABLE) {
                    self.close_to(i);
                }
            }
            "tbody" | "thead" | "tfoot" => {
                if let Some(i) = self.open(&["tbody", "thead", "tfoot"], TABLE) {
                    self.close_to(i);
                }
            }
            "li" => {
                if let Some(i) = self.open(&["li"], &["ul", "ol"]) {
                    self.close_to(i);
                }
            }
            "a" => {
                if let Some(i) = self.open(&["a"], &[]) {
                    self.close_to(i);
                }
            }
            n if BLOCK.contains(&n) => {
                if let Some(i) =
                    self.open(&["p"], &["td", "th", "table", "li", "blockquote", "div"])
                {
                    self.close_to(i);
                }
            }
            _ => {}
        }
        let element = Element {
            name,
            attrs,
            children: Vec::new(),
        };
        if element.is_void() || self_closing {
            self.current().children.push(Node::Element(element));
        } else if self.stack.len() > MAX_DEPTH {
            // Too deep: the element is left out and its content goes to its parent.
        } else {
            self.stack.push(element);
        }
    }

    fn end(&mut self, name: &str) {
        if let Some(i) = self.open(&[name], &[]) {
            self.close_to(i);
        }
    }
}

struct Tokenizer<'a> {
    s: &'a str,
    pos: usize,
}

impl Tokenizer<'_> {
    fn rest(&self) -> &str {
        &self.s[self.pos..]
    }

    fn next_token(&mut self) -> Option<Token> {
        loop {
            if self.pos >= self.s.len() {
                return None;
            }
            let rest = self.rest();
            if !rest.starts_with('<') {
                let end = rest.find('<').unwrap_or(rest.len());
                let text = decode(&rest[..end]);
                self.pos += end;
                return Some(Token::Text(text));
            }
            let b = rest.as_bytes();
            let next = b.get(1).copied();
            if let Some(comment) = rest.strip_prefix("<!--") {
                self.pos += comment.find("-->").map_or(rest.len(), |i| i + 7);
                continue;
            }
            match next {
                Some(c) if c.is_ascii_alphabetic() => {
                    if let Some(token) = self.tag(false) {
                        return Some(token);
                    }
                }
                Some(b'/') if b.get(2).is_some_and(u8::is_ascii_alphabetic) => {
                    if let Some(token) = self.tag(true) {
                        return Some(token);
                    }
                }
                Some(b'!' | b'?' | b'/') => {
                    // A doctype, a processing instruction, a bogus comment: skipped.
                    self.pos += rest.find('>').map_or(rest.len(), |i| i + 1);
                }
                _ => {
                    self.pos += 1;
                    return Some(Token::Text("<".into()));
                }
            }
        }
    }

    /// A start or end tag at `pos`. `None` (and `pos` at the end) when the input ends inside it.
    fn tag(&mut self, end: bool) -> Option<Token> {
        let s = self.s;
        let bytes = s.as_bytes();
        let mut i = self.pos + if end { 2 } else { 1 };
        let start = i;
        while i < bytes.len() && !is_space(bytes[i]) && bytes[i] != b'/' && bytes[i] != b'>' {
            i += 1;
        }
        let name = s[start..i].to_ascii_lowercase();
        let mut attrs: Vec<(String, String)> = Vec::new();
        let mut self_closing = false;
        loop {
            while i < bytes.len() && (is_space(bytes[i]) || bytes[i] == b'/') {
                self_closing = bytes[i] == b'/';
                i += 1;
            }
            if i >= bytes.len() {
                self.pos = bytes.len();
                return None;
            }
            if bytes[i] == b'>' {
                i += 1;
                break;
            }
            self_closing = false;
            let name_start = i;
            i += 1; // A first `=` belongs to the name.
            while i < bytes.len() && !is_space(bytes[i]) && !matches!(bytes[i], b'/' | b'>' | b'=')
            {
                i += 1;
            }
            let attr = s[name_start..i].to_ascii_lowercase();
            let mut j = i;
            while j < bytes.len() && is_space(bytes[j]) {
                j += 1;
            }
            let mut value = String::new();
            if j < bytes.len() && bytes[j] == b'=' {
                j += 1;
                while j < bytes.len() && is_space(bytes[j]) {
                    j += 1;
                }
                if j < bytes.len() && (bytes[j] == b'"' || bytes[j] == b'\'') {
                    let quote = bytes[j] as char;
                    let from = j + 1;
                    match s[from..].find(quote) {
                        Some(k) => {
                            value = decode(&s[from..from + k]);
                            j = from + k + 1;
                        }
                        None => {
                            self.pos = bytes.len();
                            return None;
                        }
                    }
                } else {
                    let from = j;
                    while j < bytes.len() && !is_space(bytes[j]) && bytes[j] != b'>' {
                        j += 1;
                    }
                    value = decode(&s[from..j]);
                }
                i = j;
            }
            if !attrs.iter().any(|(n, _)| *n == attr) {
                attrs.push((attr, value));
            }
        }
        self.pos = i;
        Some(if end {
            Token::End(name)
        } else {
            Token::Start {
                name,
                attrs,
                self_closing,
            }
        })
    }

    /// Skips the content of a raw-text element and its end tag.
    fn skip_raw(&mut self, name: &str) {
        let rest = self.rest().to_ascii_lowercase();
        let close = format!("</{name}");
        let mut from = 0;
        while let Some(i) = rest[from..].find(&close) {
            let at = from + i;
            let after = rest.as_bytes().get(at + close.len()).copied();
            if after.is_none_or(|c| is_space(c) || c == b'>' || c == b'/') {
                self.pos += at + rest[at..].find('>').map_or(rest.len() - at, |k| k + 1);
                return;
            }
            from = at + close.len();
        }
        self.pos = self.s.len();
    }
}

fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\x0c')
}

/// Decodes character references. An unknown one stays as written.
pub fn decode(s: &str) -> String {
    if !s.contains('&') {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        match reference(rest) {
            Some((c, len)) => {
                out.push_str(c.as_ref());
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

/// The text of the reference at the start of `s` (which starts with `&`) and its length.
fn reference(s: &str) -> Option<(std::borrow::Cow<'static, str>, usize)> {
    let body = &s[1..];
    if let Some(num) = body.strip_prefix('#') {
        let (digits, radix, skip) = match num.strip_prefix(['x', 'X']) {
            Some(hex) => (hex, 16, 3),
            None => (num, 10, 2),
        };
        let n = digits
            .bytes()
            .take_while(|b| b.is_ascii_digit() || (radix == 16 && b.is_ascii_hexdigit()))
            .count();
        if n == 0 || n > 8 {
            return None;
        }
        let value = u32::from_str_radix(&digits[..n], radix).ok()?;
        let c = match char::from_u32(value) {
            Some('\0') | None => '\u{fffd}',
            Some(c) => c,
        };
        let semi = usize::from(digits[n..].starts_with(';'));
        return Some((c.to_string().into(), skip + n + semi));
    }
    let n = body
        .bytes()
        .take_while(u8::is_ascii_alphanumeric)
        .take(12)
        .count();
    let name = &body[..n];
    let text = match name {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => "\u{a0}",
        "middot" => "\u{b7}",
        "bull" => "\u{2022}",
        "copy" => "\u{a9}",
        "reg" => "\u{ae}",
        "trade" => "\u{2122}",
        "mdash" => "\u{2014}",
        "ndash" => "\u{2013}",
        "hellip" => "\u{2026}",
        "lsquo" => "\u{2018}",
        "rsquo" => "\u{2019}",
        "ldquo" => "\u{201c}",
        "rdquo" => "\u{201d}",
        "zwnj" => "\u{200c}",
        "zwj" => "\u{200d}",
        "thinsp" => "\u{2009}",
        "ensp" => "\u{2002}",
        "emsp" => "\u{2003}",
        "vert" => "|",
        "verbar" => "|",
        _ => return None,
    };
    let semi = usize::from(body[n..].starts_with(';'));
    Some((text.into(), 1 + n + semi))
}

/// Writes nodes as HTML.
pub fn write(nodes: &[Node]) -> String {
    let mut out = String::new();
    write_into(nodes, &mut out);
    out
}

fn write_into(nodes: &[Node], out: &mut String) {
    for node in nodes {
        match node {
            Node::Text(t) => escape_into(t, false, out),
            Node::Element(e) => {
                out.push('<');
                out.push_str(&e.name);
                for (name, value) in &e.attrs {
                    out.push(' ');
                    out.push_str(name);
                    out.push_str("=\"");
                    escape_into(value, true, out);
                    out.push('"');
                }
                out.push('>');
                if !e.is_void() {
                    write_into(&e.children, out);
                    out.push_str("</");
                    out.push_str(&e.name);
                    out.push('>');
                }
            }
        }
    }
}

/// Escapes text (`attr`: an attribute value in double quotes).
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    escape_into(s, true, &mut out);
    out
}

fn escape_into(s: &str, attr: bool, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attr => out.push_str("&quot;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            c => out.push(c),
        }
    }
}

/// Calls `f` on every element, parents first.
pub fn walk(nodes: &[Node], f: &mut dyn FnMut(&Element)) {
    for node in nodes {
        if let Node::Element(e) = node {
            f(e);
            walk(&e.children, f);
        }
    }
}

/// The text of nodes as plain lines: a line break at each block, `br` and row; cells side by
/// side. Spaces folded as a browser does.
pub fn plain_text(nodes: &[Node]) -> String {
    let mut out = String::new();
    plain_into(nodes, &mut out);
    let lines: Vec<String> = out
        .split('\n')
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect();
    lines.join("\n")
}

fn plain_into(nodes: &[Node], out: &mut String) {
    for node in nodes {
        match node {
            Node::Text(t) => out.push_str(&t.replace('\u{a0}', " ")),
            Node::Element(e) => {
                let block = matches!(
                    e.name.as_str(),
                    "div" | "p" | "tr" | "table" | "li" | "ul" | "ol" | "blockquote" | "hr"
                );
                if e.name == "br" || block {
                    out.push('\n');
                }
                if e.name == "td" || e.name == "th" {
                    out.push(' ');
                }
                plain_into(&e.children, out);
                if block {
                    out.push('\n');
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(s: &str) -> String {
        write(&parse(s))
    }

    #[test]
    fn reads_and_writes_back() {
        let html =
            "<table cellpadding=\"0\"><tr><td style=\"color:#000\">A &amp; B</td></tr></table>";
        assert_eq!(round(html), html);
        assert_eq!(round("<br/><img src=x>"), "<br><img src=\"x\">");
        assert_eq!(round("<p>one<p>two"), "<p>one</p><p>two</p>");
        assert_eq!(
            round("<table><tr><td>a<td>b<tr><td>c</table>"),
            "<table><tr><td>a</td><td>b</td></tr><tr><td>c</td></tr></table>"
        );
        assert_eq!(round("a</b>c"), "ac");
        assert_eq!(round("<b><i>x</b>y"), "<b><i>x</i></b>y");
        assert_eq!(
            round("1 < 2 &nbsp;&middot; &#x41;&#66;&bogus;"),
            "1 &lt; 2 &nbsp;\u{b7} AB&amp;bogus;"
        );
    }

    #[test]
    fn drops_comments_and_raw_text() {
        assert_eq!(round("a<!-- <b>x</b> -->b"), "ab");
        assert_eq!(round("a<script>alert('<b>')</script>b"), "ab");
        assert_eq!(round("a<style>p{}</style >b"), "ab");
        assert_eq!(round("a<SCRIPT>x</scriptx></SCRIPT>b"), "ab");
        assert_eq!(round("a<script>never closed"), "a");
        assert_eq!(round("<!doctype html>x<?php ?>"), "x");
    }

    #[test]
    fn quotes_what_it_writes() {
        assert_eq!(
            round("<a title='a\"b' href=x\"y>t</a>"),
            "<a title=\"a&quot;b\" href=\"x&quot;y\">t</a>"
        );
        // A tag cut off by the end of the input is dropped.
        assert_eq!(round("x<img src=\"y"), "x");
        assert_eq!(round("x<a href=y"), "x");
    }

    #[test]
    fn nesting_has_a_limit() {
        let deep = "<div>".repeat(10_000) + "x";
        let nodes = parse(&deep);
        fn depth(nodes: &[Node]) -> usize {
            nodes
                .iter()
                .map(|n| match n {
                    Node::Element(e) => 1 + depth(&e.children),
                    Node::Text(_) => 0,
                })
                .max()
                .unwrap_or(0)
        }
        assert!(depth(&nodes) <= MAX_DEPTH + 1);
        assert!(write(&nodes).contains('x'));
    }

    #[test]
    fn plain_text_has_lines() {
        let nodes = parse(
            "<div>Lina</div><div>Head&nbsp;of  Design</div><table><tr><td>a</td><td>b</td></tr></table>x<br>y",
        );
        assert_eq!(plain_text(&nodes), "Lina\nHead of Design\na b\nx\ny");
    }
}
