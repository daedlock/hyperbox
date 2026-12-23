//! The Windows registry, read-only: a key and the keys and values below it. On Windows the scan
//! reads this user's registry (`HKEY_CURRENT_USER`); tests read the exports that `reg export`
//! wrote of a real app's keys. Both give the same [`RegTree`], within the same limits. The
//! export parser takes untrusted bytes and never panics.

use std::collections::BTreeMap;
use std::path::Path;

/// The folder that stands for `HKEY_CURRENT_USER` in a live location's path.
pub(crate) const LIVE_ROOT: &str = "HKEY_CURRENT_USER";
/// The export of a key, in the key's folder ([`Registry::Exports`](crate::Registry)): the keys
/// below it are in the same file.
pub(crate) const EXPORT: &str = "key.reg";

/// The most keys a tree holds, the most values of a key, the longest value and the deepest key
/// below the root. An app's own keys are a few hundred; Outlook's accounts are 3 levels down.
const MAX_KEYS: usize = 4096;
const MAX_VALUES: usize = 256;
const MAX_VALUE: usize = 64 * 1024;
const MAX_DEPTH: usize = 12;

/// A registry value, by what it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Value {
    /// `REG_SZ`, `REG_EXPAND_SZ`.
    Text(String),
    /// `REG_DWORD`.
    Number(u32),
    /// `REG_BINARY` and the other kinds.
    Bytes(Vec<u8>),
}

impl Value {
    /// The text: a string value, or bytes that hold UTF-16 text up to its NUL (Outlook keeps
    /// its account strings as `REG_BINARY`).
    pub(crate) fn text(&self) -> Option<String> {
        match self {
            Value::Text(text) => Some(text.clone()),
            Value::Bytes(bytes) => Some(utf16(bytes)),
            Value::Number(_) => None,
        }
    }

    pub(crate) fn number(&self) -> Option<u32> {
        match self {
            Value::Number(n) => Some(*n),
            Value::Bytes(bytes) => Some(u32::from_le_bytes(bytes.as_slice().try_into().ok()?)),
            Value::Text(_) => None,
        }
    }
}

/// UTF-16 LE text up to its first NUL; an odd last byte is dropped.
fn utf16(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .take_while(|u| *u != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

/// A value of the registry's kind number (`REG_SZ` is 1).
fn value_of(kind: u32, bytes: Vec<u8>) -> Value {
    match kind {
        1 | 2 => Value::Text(utf16(&bytes)),
        4 if bytes.len() == 4 => {
            Value::Number(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
        }
        _ => Value::Bytes(bytes),
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Key {
    /// The path below the root, as the registry spells it, parts between `\`.
    path: String,
    values: Vec<(String, Value)>,
}

/// A key and the keys below it. Paths are below the root, with `\` between parts; the registry
/// ignores case, and so do the lookups.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RegTree {
    /// By the path in lower case.
    keys: BTreeMap<String, Key>,
}

impl RegTree {
    /// The names of the keys right below `path`, in the registry's order (by name). Lookups
    /// fold ASCII case only, so a part's place in a path is the same in both spellings.
    pub(crate) fn keys(&self, path: &str) -> Vec<String> {
        let prefix = if path.is_empty() {
            String::new()
        } else {
            format!("{}\\", path.to_ascii_lowercase())
        };
        let mut names: Vec<String> = Vec::new();
        for (lower, key) in self.keys.range(prefix.clone()..) {
            let Some(rest) = lower.strip_prefix(&prefix) else {
                break;
            };
            let Some(first) = rest.split('\\').next().filter(|f| !f.is_empty()) else {
                continue;
            };
            // The name as the registry spells it: the same part of the key's own path.
            let name = key.path[prefix.len()..][..first.len()].to_owned();
            if !names.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
                names.push(name);
            }
        }
        names
    }

    /// A value of the key at `path`.
    pub(crate) fn value(&self, path: &str, name: &str) -> Option<&Value> {
        self.keys
            .get(&path.to_ascii_lowercase())?
            .values
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v)
    }

    /// A value's text ([`Value::text`]).
    pub(crate) fn text(&self, path: &str, name: &str) -> Option<String> {
        self.value(path, name).and_then(Value::text)
    }

    /// A value's number ([`Value::number`]).
    pub(crate) fn number(&self, path: &str, name: &str) -> Option<u32> {
        self.value(path, name).and_then(Value::number)
    }

    /// Adds a key below the root and its parent keys, within the limits: an export lists only
    /// the keys that hold values or have none below them, the registry has every parent too.
    /// `false` when the tree is full.
    fn add(&mut self, path: String) -> bool {
        if path.split('\\').count() > MAX_DEPTH {
            return false;
        }
        let mut end = 0;
        loop {
            let part = path[end..].find('\\').map_or(path.len(), |at| end + at);
            let lower = path[..part].to_ascii_lowercase();
            if !self.keys.contains_key(&lower) {
                if self.keys.len() >= MAX_KEYS {
                    return false;
                }
                let key = Key {
                    path: path[..part].to_owned(),
                    values: Vec::new(),
                };
                self.keys.insert(lower, key);
            }
            if part == path.len() {
                return true;
            }
            end = part + 1;
        }
    }

    /// Sets a value of a key that is in the tree. Values are kept by name, as the registry
    /// has no order for them.
    fn set(&mut self, path: &str, name: String, value: Value) {
        let Some(key) = self.keys.get_mut(&path.to_ascii_lowercase()) else {
            return;
        };
        let lower = name.to_ascii_lowercase();
        if let Err(at) = key
            .values
            .binary_search_by(|(n, _)| n.to_ascii_lowercase().cmp(&lower))
            && key.values.len() < MAX_VALUES
        {
            key.values.insert(at, (name, value));
        }
    }

    /// The keys below `path`, with `path` as their root; `None` when there is no such key.
    pub(crate) fn subtree(&self, path: &str) -> Option<RegTree> {
        if path.is_empty() {
            return Some(self.clone());
        }
        let lower = path.to_ascii_lowercase();
        let prefix = format!("{lower}\\");
        let keys: BTreeMap<String, Key> = self
            .keys
            .iter()
            .filter_map(|(k, key)| {
                let rest = if *k == lower {
                    ""
                } else {
                    k.strip_prefix(&prefix)?
                };
                let path = key.path[key.path.len() - rest.len()..].to_owned();
                Some((
                    rest.to_owned(),
                    Key {
                        path,
                        ..key.clone()
                    },
                ))
            })
            .collect();
        (!keys.is_empty()).then_some(RegTree { keys })
    }

    /// The key that an export holds, and the keys below it, from what `reg export` wrote
    /// (UTF-16 with a byte order mark, or `REGEDIT4` text). An export starts with the key it
    /// exports: that first key is the root. `None` when the bytes are no export.
    pub(crate) fn parse(bytes: &[u8]) -> Option<RegTree> {
        let text = decode(bytes);
        let mut lines = logical_lines(&text);
        let header = lines.find(|l| !l.trim().is_empty())?;
        let header = header.trim();
        if header != "Windows Registry Editor Version 5.00" && header != "REGEDIT4" {
            return None;
        }
        let mut prefix: Option<String> = None;
        let mut tree = RegTree::default();
        // The key that the next values belong to: below the root, else none.
        let mut current: Option<String> = None;
        for line in lines {
            let line = line.trim();
            if line.is_empty() || line.starts_with(';') {
                continue;
            }
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                let root = prefix.get_or_insert_with(|| name.to_ascii_lowercase());
                current = below(name, root);
                if current.as_ref().is_some_and(|path| !tree.add(path.clone())) {
                    current = None;
                }
                continue;
            }
            if let Some(path) = &current
                && let Some((name, value)) = value_line(line)
            {
                tree.set(path, name, value);
            }
        }
        (!tree.keys.is_empty()).then_some(tree)
    }
}

/// A key's path below the root, or `None` for a key outside it or a key that the export
/// deletes (`[-…]`). `prefix` is the root key's name in ASCII lower case.
fn below(name: &str, prefix: &str) -> Option<String> {
    let head = name.get(..prefix.len())?;
    if !head.eq_ignore_ascii_case(prefix) {
        return None;
    }
    match &name[prefix.len()..] {
        "" => Some(String::new()),
        rest => rest.strip_prefix('\\').map(str::to_owned),
    }
}

/// The export as text: UTF-16 LE after its byte order mark, else UTF-8 (`REGEDIT4`).
fn decode(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xff, 0xfe]) {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        let rest = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        String::from_utf8_lossy(rest).into_owned()
    }
}

/// The export's lines, with a value's hex data that goes on over several lines (each but the
/// last ends with `\`) joined into one.
fn logical_lines(text: &str) -> impl Iterator<Item = String> + '_ {
    let mut lines = text.lines();
    std::iter::from_fn(move || {
        let mut line = lines.next()?.trim_end().to_owned();
        while !line.trim_start().starts_with('[') && line.ends_with('\\') {
            line.pop();
            match lines.next() {
                Some(next) => line.push_str(next.trim()),
                None => break,
            }
        }
        Some(line)
    })
}

/// `"name"=data` or `@=data`: the value's name and its value. `None` for a line that is no
/// value, a deleted value (`=-`) or data that does not read.
fn value_line(line: &str) -> Option<(String, Value)> {
    let (name, rest) = if let Some(rest) = line.strip_prefix('@') {
        (String::new(), rest)
    } else {
        quoted(line.strip_prefix('"')?)?
    };
    let data = rest.trim_start().strip_prefix('=')?.trim();
    if let Some(text) = data.strip_prefix('"') {
        let (text, after) = quoted(text)?;
        return after.trim().is_empty().then_some((name, Value::Text(text)));
    }
    if let Some(hex) = data.strip_prefix("dword:") {
        let hex = hex.trim();
        if hex.is_empty() || hex.len() > 8 {
            return None;
        }
        return Some((name, Value::Number(u32::from_str_radix(hex, 16).ok()?)));
    }
    let (kind, list) = if let Some(list) = data.strip_prefix("hex:") {
        (3, list)
    } else {
        let rest = data.strip_prefix("hex(")?;
        let (kind, list) = rest.split_once("):")?;
        (u32::from_str_radix(kind, 16).ok()?, list)
    };
    let list = list.trim();
    if list.len() > MAX_VALUE * 3 {
        return None;
    }
    let bytes: Option<Vec<u8>> = if list.is_empty() {
        Some(Vec::new())
    } else {
        list.split(',')
            .map(|b| {
                let b = b.trim();
                (b.len() <= 2).then_some(())?;
                u8::from_str_radix(b, 16).ok()
            })
            .collect()
    };
    Some((name, value_of(kind, bytes?)))
}

/// A string after its opening quote, with `\\` and `\"` read, and the text after its closing
/// quote. `None` when it does not close.
fn quoted(text: &str) -> Option<(String, &str)> {
    let mut out = String::new();
    let mut chars = text.char_indices();
    while let Some((at, c)) = chars.next() {
        match c {
            '"' => return Some((out, &text[at + 1..])),
            '\\' => out.push(chars.next()?.1),
            c => out.push(c),
        }
    }
    None
}

/// A path of folders as a key path: its parts between `\`.
pub(crate) fn key_of(path: &Path) -> String {
    path.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("\\")
}

/// The key `HKEY_CURRENT_USER\<root>` of this user's registry, or `None` when it is not there.
#[cfg(windows)]
pub(crate) fn live(root: &str) -> Option<RegTree> {
    live::read(root)
}

/// Only Windows has a registry.
#[cfg(not(windows))]
pub(crate) fn live(_root: &str) -> Option<RegTree> {
    None
}

#[cfg(windows)]
mod live {
    use super::{MAX_VALUE, RegTree, value_of};
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, RegCloseKey, RegEnumKeyExW, RegEnumValueW, RegOpenKeyExW,
    };

    /// An open key, closed when it goes.
    struct Open(HKEY);

    impl Drop for Open {
        fn drop(&mut self) {
            // SAFETY: a key this module opened, closed once.
            unsafe { RegCloseKey(self.0) };
        }
    }

    fn open(parent: HKEY, path: &str) -> Option<Open> {
        let wide: Vec<u16> = path.encode_utf16().chain([0]).collect();
        let mut key: HKEY = std::ptr::null_mut();
        // SAFETY: a NUL-terminated name, and a handle that Windows fills.
        let status = unsafe { RegOpenKeyExW(parent, wide.as_ptr(), 0, KEY_READ, &mut key) };
        (status == ERROR_SUCCESS).then_some(Open(key))
    }

    pub(super) fn read(root: &str) -> Option<RegTree> {
        let key = open(HKEY_CURRENT_USER, root)?;
        let mut tree = RegTree::default();
        walk(&key, String::new(), &mut tree);
        Some(tree)
    }

    /// Adds the key at `path` (below the root), its values and the keys below it.
    fn walk(key: &Open, path: String, tree: &mut RegTree) {
        if !tree.add(path.clone()) {
            return;
        }
        // A value name has at most 16,383 characters, a key name 255.
        let mut name = vec![0u16; 16_384];
        let mut data = vec![0u8; MAX_VALUE];
        for index in 0.. {
            let mut name_len = name.len() as u32;
            let mut data_len = data.len() as u32;
            let mut kind = 0u32;
            // SAFETY: buffers of the lengths given; Windows writes at most that much.
            let status = unsafe {
                RegEnumValueW(
                    key.0,
                    index,
                    name.as_mut_ptr(),
                    &mut name_len,
                    std::ptr::null(),
                    &mut kind,
                    data.as_mut_ptr(),
                    &mut data_len,
                )
            };
            if status == ERROR_SUCCESS {
                let value_name = String::from_utf16_lossy(&name[..name_len as usize]);
                let bytes = data[..(data_len as usize).min(data.len())].to_vec();
                tree.set(&path, value_name, value_of(kind, bytes));
            } else if status != windows_sys::Win32::Foundation::ERROR_MORE_DATA {
                // No more values (or one that does not read, which ends the list).
                break;
            }
        }
        let mut subkeys = Vec::new();
        for index in 0.. {
            let mut name_len = 256u32;
            // SAFETY: a buffer of 256 characters, as given.
            let status = unsafe {
                RegEnumKeyExW(
                    key.0,
                    index,
                    name.as_mut_ptr(),
                    &mut name_len,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            };
            if status != ERROR_SUCCESS {
                break;
            }
            subkeys.push(String::from_utf16_lossy(&name[..name_len as usize]));
        }
        for sub in subkeys {
            if let Some(child) = open(key.0, &sub) {
                let child_path = if path.is_empty() {
                    sub
                } else {
                    format!("{path}\\{sub}")
                };
                walk(&child, child_path, tree);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16_export(text: &str) -> Vec<u8> {
        let mut bytes = vec![0xff, 0xfe];
        for unit in text.encode_utf16() {
            bytes.extend(unit.to_le_bytes());
        }
        bytes
    }

    const EXPORT_TEXT: &str = "Windows Registry Editor Version 5.00\r\n\r\n\
[HKEY_CURRENT_USER\\Software\\Microsoft\\Office]\r\n\r\n\
[HKEY_CURRENT_USER\\Software\\Microsoft\\Office\\16.0\\Outlook\\Profiles\\Work]\r\n\
\"Name\"=\"a \\\"quoted\\\" \\\\ name\"\r\n\
\"Port\"=dword:000003e1\r\n\
\"Email\"=hex:61,00,40,00,62,00,2e,00,63,00,\\\r\n  6f,00,00,00\r\n\
@=hex(2):43,00,3a,00,00,00\r\n\
\"Gone\"=-\r\n\r\n\
[HKEY_CURRENT_USER\\Software\\Other]\r\n\
\"Name\"=\"elsewhere\"\r\n";

    #[test]
    fn an_export_reads_as_the_key_and_its_values() {
        let tree = RegTree::parse(&utf16_export(EXPORT_TEXT)).unwrap();
        let work = "16.0\\Outlook\\Profiles\\Work";
        assert_eq!(tree.keys(""), ["16.0"]);
        // The parent keys that the export does not list are in the tree, as in the registry.
        assert!(tree.keys.contains_key("16.0\\outlook"));
        assert_eq!(tree.keys("16.0\\OUTLOOK\\profiles"), ["Work"]);
        assert_eq!(
            tree.text(work, "name").as_deref(),
            Some("a \"quoted\" \\ name")
        );
        assert_eq!(tree.number(work, "Port"), Some(993));
        assert_eq!(tree.text(work, "Email").as_deref(), Some("a@b.co"));
        assert_eq!(tree.text(work, "").as_deref(), Some("C:"));
        assert_eq!(tree.value(work, "Gone"), None);
        // A key outside the root is not in the tree.
        assert_eq!(tree.text("..\\Other", "Name"), None);
        // A subtree: the key below, as its own root.
        let profiles = tree.subtree("16.0\\Outlook\\PROFILES").unwrap();
        assert_eq!(profiles.keys(""), ["Work"]);
        assert_eq!(profiles.number("work", "Port"), Some(993));
        assert!(tree.subtree("16.0\\Nothing").is_none());
    }

    #[test]
    fn regedit4_text_reads_too() {
        let text = EXPORT_TEXT.replace("Windows Registry Editor Version 5.00", "REGEDIT4");
        let tree = RegTree::parse(text.as_bytes()).unwrap();
        assert_eq!(
            tree.number("16.0\\Outlook\\Profiles\\Work", "port"),
            Some(993)
        );
    }

    #[test]
    fn a_file_that_is_no_export_gives_nothing() {
        assert!(RegTree::parse(b"").is_none());
        assert!(RegTree::parse(b"[HKEY_CURRENT_USER\\Software]\n").is_none());
        assert!(RegTree::parse(&[0xff, 0xfe, 0x00]).is_none());
        assert!(RegTree::parse(b"REGEDIT4\n\n\"a\"=dword:1\n").is_none());
    }

    #[test]
    fn bad_data_is_no_value() {
        for line in [
            "\"a\"=dword:",
            "\"a\"=dword:123456789",
            "\"a\"=dword:xyz",
            "\"a\"=hex:zz",
            "\"a\"=hex:100",
            "\"a\"=hex(zz):00",
            "\"a\"=\"open",
            "\"a\"=\"x\" tail",
            "\"open=1",
            "a=1",
        ] {
            assert_eq!(value_line(line), None, "{line}");
        }
    }

    /// The live registry reads as its export does. Ignored: it writes a key to this user's
    /// registry (and removes it). Run it once by hand on Windows:
    /// `cargo test -p hyperbox-migrate live -- --ignored`.
    #[test]
    #[cfg(windows)]
    #[ignore]
    fn the_live_registry_reads_as_its_export() {
        let root = "Software\\HyperboxMigrateTest";
        // Only keys under the test key: the sample's key outside the root stays out.
        let (inside, _) = EXPORT_TEXT
            .split_once("[HKEY_CURRENT_USER\\Software\\Other]")
            .unwrap();
        let export = inside.replace("Software\\Microsoft\\Office", root);
        let file = std::env::temp_dir().join("hyperbox-migrate-test.reg");
        std::fs::write(&file, utf16_export(&export)).unwrap();
        let reg = |args: &[&str]| {
            std::process::Command::new("reg")
                .args(args)
                .status()
                .unwrap()
        };
        assert!(reg(&["import", file.to_str().unwrap()]).success());
        let live = live(root);
        let exported = RegTree::parse(&utf16_export(&export));
        reg(&["delete", &format!("HKCU\\{root}"), "/f"]);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(live, exported);
        assert!(live.is_some());
    }

    #[test]
    fn the_tree_keeps_its_limits() {
        let mut text = String::from("REGEDIT4\n[HKEY_CURRENT_USER\\Software]\n");
        for i in 0..MAX_KEYS + 10 {
            text.push_str(&format!(
                "[HKEY_CURRENT_USER\\Software\\k{i}]\n\"v\"=dword:1\n"
            ));
        }
        let deep = (0..MAX_DEPTH + 2)
            .map(|i| format!("d{i}"))
            .collect::<Vec<_>>()
            .join("\\");
        text.push_str(&format!("[HKEY_CURRENT_USER\\Software\\{deep}]\n"));
        let tree = RegTree::parse(text.as_bytes()).unwrap();
        assert_eq!(tree.keys.len(), MAX_KEYS);
    }
}
