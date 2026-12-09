//! Mozilla `prefs.js` and `user.js`: `user_pref("key", value);` lines, where a value is a
//! string, an integer or a boolean. A small scanner, not a JavaScript parser: anything it
//! does not know is skipped to the next `;`.

use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Pref {
    Str(String),
    Int(i64),
    Bool(bool),
}

#[derive(Debug, Default)]
pub(crate) struct Prefs(HashMap<String, Pref>);

impl Prefs {
    /// Reads one file over the values already read: `user.js` after `prefs.js`.
    pub(crate) fn add(&mut self, bytes: &[u8]) {
        let text = String::from_utf8_lossy(bytes);
        let mut scanner = Scanner {
            chars: text.chars().collect(),
            at: 0,
        };
        while let Some((key, value)) = scanner.next_pref() {
            self.0.insert(key, value);
        }
    }

    /// A string value that is not empty.
    pub(crate) fn str(&self, key: &str) -> Option<&str> {
        match self.0.get(key)? {
            Pref::Str(s) if !s.trim().is_empty() => Some(s.trim()),
            _ => None,
        }
    }

    /// An integer value, or a string that holds one.
    pub(crate) fn int(&self, key: &str) -> Option<i64> {
        match self.0.get(key)? {
            Pref::Int(n) => Some(*n),
            Pref::Str(s) => s.trim().parse().ok(),
            Pref::Bool(_) => None,
        }
    }

    /// A comma list ("account1,account2"), each item once. The scan reads values of each item,
    /// so an item written many times would multiply that work.
    pub(crate) fn list(&self, key: &str) -> Vec<String> {
        let mut seen = HashSet::new();
        self.items(key)
            .filter(|item| seen.insert(*item))
            .map(String::from)
            .collect()
    }

    /// The first item of a comma list. The rest of the list is not read.
    pub(crate) fn first(&self, key: &str) -> Option<&str> {
        self.items(key).next()
    }

    fn items(&self, key: &str) -> impl Iterator<Item = &str> {
        self.str(key)
            .into_iter()
            .flat_map(|s| s.split(','))
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }
}

struct Scanner {
    chars: Vec<char>,
    at: usize,
}

impl Scanner {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    /// The next `pref(...)` or `user_pref(...)` call, or `None` at the end.
    fn next_pref(&mut self) -> Option<(String, Pref)> {
        loop {
            self.skip_space_and_comments();
            self.peek()?;
            let start = self.at;
            while self
                .peek()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                self.at += 1;
            }
            let word: String = self.chars[start..self.at].iter().collect();
            if matches!(word.as_str(), "user_pref" | "pref" | "sticky_pref")
                && let Some(found) = self.call()
            {
                return Some(found);
            }
            self.skip_statement();
        }
    }

    /// `("key", value)` after the name.
    fn call(&mut self) -> Option<(String, Pref)> {
        self.skip_space_and_comments();
        self.eat('(')?;
        self.skip_space_and_comments();
        let key = self.string()?;
        self.skip_space_and_comments();
        self.eat(',')?;
        self.skip_space_and_comments();
        let value = self.value()?;
        self.skip_space_and_comments();
        self.eat(')')?;
        Some((key, value))
    }

    fn eat(&mut self, c: char) -> Option<()> {
        (self.peek() == Some(c)).then(|| self.at += 1)
    }

    fn value(&mut self) -> Option<Pref> {
        match self.peek()? {
            '"' | '\'' => self.string().map(Pref::Str),
            c if c == '-' || c.is_ascii_digit() => {
                let start = self.at;
                self.at += 1;
                while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                    self.at += 1;
                }
                let text: String = self.chars[start..self.at].iter().collect();
                text.parse().ok().map(Pref::Int)
            }
            _ => {
                let start = self.at;
                while self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
                    self.at += 1;
                }
                let word: String = self.chars[start..self.at].iter().collect();
                match word.as_str() {
                    "true" => Some(Pref::Bool(true)),
                    "false" => Some(Pref::Bool(false)),
                    _ => None,
                }
            }
        }
    }

    /// A JavaScript string literal with its escapes.
    fn string(&mut self) -> Option<String> {
        let quote = self.peek().filter(|c| *c == '"' || *c == '\'')?;
        self.at += 1;
        let mut out = String::new();
        loop {
            let c = self.peek()?;
            self.at += 1;
            match c {
                c if c == quote => return Some(out),
                '\\' => {
                    let escaped = self.peek()?;
                    self.at += 1;
                    match escaped {
                        'n' => out.push('\n'),
                        't' => out.push('\t'),
                        'r' => out.push('\r'),
                        'u' => {
                            let hex: String =
                                self.chars.get(self.at..self.at + 4)?.iter().collect();
                            let unit = u32::from_str_radix(&hex, 16).ok()?;
                            self.at += 4;
                            out.push(self.utf16(unit));
                        }
                        'x' => {
                            let hex: String =
                                self.chars.get(self.at..self.at + 2)?.iter().collect();
                            let byte = u32::from_str_radix(&hex, 16).ok()?;
                            self.at += 2;
                            out.push(char::from_u32(byte).unwrap_or('\u{fffd}'));
                        }
                        other => out.push(other),
                    }
                }
                c => out.push(c),
            }
        }
    }

    /// A `\uXXXX` unit, with the low half of a surrogate pair when one follows.
    fn utf16(&mut self, unit: u32) -> char {
        if (0xD800..0xDC00).contains(&unit) {
            let rest: String = self
                .chars
                .get(self.at..self.at + 6)
                .map(|c| c.iter().collect())
                .unwrap_or_default();
            if let Some(low) = rest
                .strip_prefix("\\u")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .filter(|low| (0xDC00..0xE000).contains(low))
            {
                self.at += 6;
                let code = 0x10000 + ((unit - 0xD800) << 10) + (low - 0xDC00);
                return char::from_u32(code).unwrap_or('\u{fffd}');
            }
        }
        char::from_u32(unit).unwrap_or('\u{fffd}')
    }

    fn skip_space_and_comments(&mut self) {
        loop {
            while self.peek().is_some_and(char::is_whitespace) {
                self.at += 1;
            }
            match (self.peek(), self.chars.get(self.at + 1).copied()) {
                (Some('/'), Some('/')) | (Some('#'), _) => {
                    while self.peek().is_some_and(|c| c != '\n') {
                        self.at += 1;
                    }
                }
                (Some('/'), Some('*')) => {
                    self.at += 2;
                    while self.at < self.chars.len()
                        && !(self.chars[self.at] == '*'
                            && self.chars.get(self.at + 1) == Some(&'/'))
                    {
                        self.at += 1;
                    }
                    self.at = (self.at + 2).min(self.chars.len());
                }
                _ => return,
            }
        }
    }

    /// Skips to after the next `;` or line end, outside strings.
    fn skip_statement(&mut self) {
        while let Some(c) = self.peek() {
            match c {
                '"' | '\'' => {
                    if self.string().is_none() {
                        self.at = self.chars.len();
                    }
                }
                ';' | '\n' => {
                    self.at += 1;
                    return;
                }
                _ => self.at += 1,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_escapes_and_comments() {
        let mut prefs = Prefs::default();
        prefs.add(
            r#"// Mozilla User Preferences
/* a "block" comment */
user_pref("mail.accountmanager.accounts", "account1,account2,account1");
user_pref("mail.server.server1.port", 993);
user_pref("mail.identity.id1.htmlSigFormat", true);
user_pref("mail.identity.id1.htmlSigText", "<b>Ana</b>\n\u00e9 \"q\" \ud83d\ude00");
garbage("x", 1);
user_pref("broken", );
user_pref("negative", -1);
"#
            .as_bytes(),
        );
        assert_eq!(
            prefs.list("mail.accountmanager.accounts"),
            ["account1", "account2"],
            "each item once"
        );
        assert_eq!(
            prefs.first("mail.accountmanager.accounts"),
            Some("account1")
        );
        assert_eq!(prefs.int("mail.server.server1.port"), Some(993));
        assert_eq!(
            prefs.str("mail.identity.id1.htmlSigFormat"),
            None,
            "a boolean"
        );
        assert_eq!(
            prefs.str("mail.identity.id1.htmlSigText"),
            Some("<b>Ana</b>\n\u{e9} \"q\" \u{1f600}")
        );
        assert_eq!(prefs.int("negative"), Some(-1));
        assert!(!prefs.0.contains_key("broken"));
        assert!(!prefs.0.contains_key("x"));
    }
}
