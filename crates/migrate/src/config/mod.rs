//! Parsers for the config files of other apps. Each takes untrusted bytes and never panics.

pub(crate) mod ini;
pub(crate) mod plist;
pub(crate) mod prefs;
pub(crate) mod xml;

use std::io::Read;
use std::path::Path;

/// The most a config file may hold. A larger one is not a config file.
pub(crate) const MAX_CONFIG: u64 = 8 * 1024 * 1024;

/// Reads a small file, read-only. `None` when it is missing, unreadable or too large.
pub(crate) fn read_small(path: &Path) -> Option<Vec<u8>> {
    read_capped(path, MAX_CONFIG).ok()
}

/// Reads at most `cap` bytes; a larger file is an error.
pub(crate) fn read_capped(path: &Path, cap: u64) -> std::io::Result<Vec<u8>> {
    let file = std::fs::File::open(path)?;
    let mut out = Vec::new();
    file.take(cap + 1).read_to_end(&mut out)?;
    if out.len() as u64 > cap {
        return Err(std::io::Error::new(
            std::io::ErrorKind::FileTooLarge,
            "the file is too large",
        ));
    }
    Ok(out)
}

/// Splits `Name <address>` (or a bare address) into its name and address.
pub(crate) fn mailbox(text: &str) -> Option<(Option<String>, String)> {
    let text = text.trim();
    let (name, address) = match (text.rfind('<'), text.rfind('>')) {
        (Some(open), Some(close)) if open < close => {
            let name = text[..open].trim().trim_matches('"').trim();
            (name, text[open + 1..close].trim())
        }
        _ => ("", text),
    };
    if !address.contains('@') || address.contains(char::is_whitespace) {
        return None;
    }
    let name = (!name.is_empty()).then(|| name.to_owned());
    Some((name, address.to_owned()))
}

/// A signature text is HTML when it holds a tag.
pub(crate) fn looks_like_html(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes
        .windows(2)
        .any(|w| w[0] == b'<' && (w[1].is_ascii_alphabetic() || w[1] == b'/'))
        && text.contains('>')
}

/// `~/x` and `$HOME/x` under `home`.
pub(crate) fn expand_home(value: &str, home: &Path) -> std::path::PathBuf {
    for prefix in ["~/", "$HOME/", "${HOME}/"] {
        if let Some(rest) = value.strip_prefix(prefix) {
            return home.join(rest);
        }
    }
    if value == "~" || value == "$HOME" {
        return home.to_path_buf();
    }
    std::path::PathBuf::from(value)
}
