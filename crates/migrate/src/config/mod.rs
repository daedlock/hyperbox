//! Parsers for the config files of other apps. Each takes untrusted bytes and never panics.

pub(crate) mod ini;
pub(crate) mod prefs;

use std::io::Read;
use std::path::Path;

/// The most a config file may hold. A larger one is not a config file.
pub(crate) const MAX_CONFIG: u64 = 8 * 1024 * 1024;
/// The most a small config file may hold (`profiles.ini`, an Evolution `.source` file): these
/// are a few hundred bytes.
pub(crate) const MAX_SMALL: u64 = 1024 * 1024;

/// Why a config file did not read.
pub(crate) enum ReadError {
    /// The file is not there: the app does not use it.
    Missing,
    /// The file is there but did not read (no permission, too large, not a file).
    Unreadable,
}

/// Reads a config file, read-only, at most [`MAX_CONFIG`] bytes.
pub(crate) fn read_config(path: &Path) -> Result<Vec<u8>, ReadError> {
    read_at_most(path, MAX_CONFIG)
}

/// Reads a config file, read-only, at most `max` bytes.
pub(crate) fn read_at_most(path: &Path, max: u64) -> Result<Vec<u8>, ReadError> {
    let kind = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::NotFound => ReadError::Missing,
        _ => ReadError::Unreadable,
    };
    // An open of a FIFO (or a link to one) waits for a writer that may never come, and the
    // scan then never ends. `metadata` follows links and does not open the file.
    if !std::fs::metadata(path).map_err(kind)?.is_file() {
        return Err(ReadError::Unreadable);
    }
    let file = std::fs::File::open(path).map_err(kind)?;
    let mut out = Vec::new();
    file.take(max + 1)
        .read_to_end(&mut out)
        .map_err(|_| ReadError::Unreadable)?;
    if out.len() as u64 > max {
        return Err(ReadError::Unreadable);
    }
    Ok(out)
}

/// Reads a small file, read-only. `None` when it is missing, unreadable or larger than
/// [`MAX_SMALL`].
pub(crate) fn read_small(path: &Path) -> Option<Vec<u8>> {
    read_at_most(path, MAX_SMALL).ok()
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
