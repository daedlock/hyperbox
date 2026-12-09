//! INI files: GLib key files (Geary, Evolution), KConfig files (KMail) and Claws Mail's
//! `accountrc`. One tolerant reader for all: `[group]` lines, `key=value` lines, `#` and `;`
//! comments, and the escapes both GLib and KConfig write.

use std::collections::HashMap;

#[derive(Debug, Default)]
pub(crate) struct Ini {
    /// Groups in file order, each with its keys. A group that comes twice is merged.
    groups: Vec<(String, HashMap<String, String>)>,
    /// The place of each group in `groups`. A file can hold many thousands of groups: a search
    /// of the list for each group line and each value took 15 s for a 1 MiB file, and minutes
    /// for an 8 MiB one.
    index: HashMap<String, usize>,
}

impl Ini {
    pub(crate) fn parse(bytes: &[u8]) -> Ini {
        let text = String::from_utf8_lossy(bytes);
        let mut ini = Ini::default();
        let mut current: Option<usize> = None;
        for line in text.lines() {
            let line = line.trim_start_matches('\u{feff}').trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                let name = &line[1..line.len() - 1];
                current = Some(ini.group_index(name));
                continue;
            }
            let (Some(index), Some((key, value))) = (current, line.split_once('=')) else {
                continue;
            };
            let key = key.trim();
            if key.is_empty() {
                continue;
            }
            ini.groups[index]
                .1
                .insert(key.to_owned(), unescape(value.trim_start()));
        }
        ini
    }

    fn group_index(&mut self, name: &str) -> usize {
        if let Some(index) = self.index.get(name) {
            return *index;
        }
        let index = self.groups.len();
        self.groups.push((name.to_owned(), HashMap::new()));
        self.index.insert(name.to_owned(), index);
        index
    }

    /// The groups' names in file order.
    pub(crate) fn groups(&self) -> impl Iterator<Item = &str> {
        self.groups.iter().map(|(name, _)| name.as_str())
    }

    /// A value. A KConfig key written with `[$e]` (expand variables) is found by its plain
    /// name too.
    pub(crate) fn get(&self, group: &str, key: &str) -> Option<&str> {
        let (_, keys) = &self.groups[*self.index.get(group)?];
        keys.get(key)
            .or_else(|| keys.get(&format!("{key}[$e]")))
            .map(String::as_str)
    }

    /// A value that is not empty.
    pub(crate) fn text(&self, group: &str, key: &str) -> Option<&str> {
        self.get(group, key)
            .map(str::trim)
            .filter(|v| !v.is_empty())
    }

    pub(crate) fn int(&self, group: &str, key: &str) -> Option<i64> {
        self.get(group, key)?.trim().parse().ok()
    }

    pub(crate) fn bool(&self, group: &str, key: &str) -> Option<bool> {
        match self.get(group, key)?.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => Some(true),
            "false" | "0" | "no" | "off" => Some(false),
            _ => None,
        }
    }

    /// A GLib list: items split at `;`, with `\;` kept.
    pub(crate) fn list(&self, group: &str, key: &str) -> Vec<String> {
        let Some(value) = self.get(group, key) else {
            return Vec::new();
        };
        let mut items = Vec::new();
        let mut item = String::new();
        let mut chars = value.chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => match chars.next() {
                    Some(next) => item.push(next),
                    None => item.push('\\'),
                },
                ';' => items.push(std::mem::take(&mut item)),
                _ => item.push(c),
            }
        }
        items.push(item);
        items
            .into_iter()
            .map(|i| i.trim().to_owned())
            .filter(|i| !i.is_empty())
            .collect()
    }
}

/// The escapes of GLib and KConfig: `\n`, `\t`, `\r`, `\s`, `\\` and KConfig's `\xNN`. A list
/// keeps `\;`, which [`Ini::list`] reads.
fn unescape(value: &str) -> String {
    if !value.contains('\\') {
        return value.to_owned();
    }
    let mut out = Vec::with_capacity(value.len());
    let bytes = value.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'\\' || i + 1 == bytes.len() {
            out.push(bytes[i]);
            i += 1;
            continue;
        }
        let next = bytes[i + 1];
        i += 2;
        match next {
            b'n' => out.push(b'\n'),
            b't' => out.push(b'\t'),
            b'r' => out.push(b'\r'),
            b's' => out.push(b' '),
            b'\\' => out.push(b'\\'),
            b';' => out.extend_from_slice(b"\\;"),
            b'x' => {
                let hex = bytes
                    .get(i..i + 2)
                    .and_then(|h| std::str::from_utf8(h).ok());
                match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    Some(byte) => {
                        out.push(byte);
                        i += 2;
                    }
                    None => out.extend_from_slice(b"\\x"),
                }
            }
            other => {
                out.push(b'\\');
                out.push(other);
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_keys_and_escapes() {
        let ini = Ini::parse(
            b"# comment\n[Account]\nlabel = Work\nsignature=<b>A</b>\\nB\\sC\nsender_mailboxes=A <a@example.com>;B\\; C <b@example.com>;\n\
              [Transport 1]\nPath[$e]=$HOME/Mail\nhex=\\x41\n[Account]\nport=993\n",
        );
        assert_eq!(ini.get("Account", "label"), Some("Work"));
        assert_eq!(ini.get("Account", "signature"), Some("<b>A</b>\nB C"));
        assert_eq!(ini.int("Account", "port"), Some(993));
        assert_eq!(
            ini.list("Account", "sender_mailboxes"),
            ["A <a@example.com>", "B; C <b@example.com>"]
        );
        assert_eq!(ini.get("Transport 1", "Path"), Some("$HOME/Mail"));
        assert_eq!(ini.get("Transport 1", "hex"), Some("A"));
        assert_eq!(ini.groups().collect::<Vec<_>>(), ["Account", "Transport 1"]);
    }

    #[test]
    fn many_groups_parse_fast() {
        let mut text = String::new();
        let mut groups = 0;
        while text.len() < 1024 * 1024 {
            text.push_str(&format!("[g{groups}]\nk={groups}\n"));
            groups += 1;
        }
        let start = std::time::Instant::now();
        let ini = Ini::parse(text.as_bytes());
        let last = format!("g{}", groups - 1);
        assert_eq!(ini.int(&last, "k"), Some(groups - 1));
        assert_eq!(ini.groups().count() as i64, groups);
        assert_eq!(
            ini.groups().next(),
            Some("g0"),
            "the groups keep the file order"
        );
        // A search of the group list took 15 s here (a debug build); the index takes
        // milliseconds. The limit is high so that a loaded machine does not fail it.
        assert!(
            start.elapsed() < std::time::Duration::from_secs(2),
            "{:?}",
            start.elapsed()
        );
    }
}
