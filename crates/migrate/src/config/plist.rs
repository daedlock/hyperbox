//! The XML property list at the end of an `.emlx` file: only the top dictionary's integers
//! are read (`flags`).

use super::xml;

/// The integer under `key` in the top `<dict>`, or `None` when the bytes are not such a plist.
pub(crate) fn top_integer(bytes: &[u8], key: &str) -> Option<i64> {
    let root = xml::parse(trim_ascii(bytes))?;
    if root.name != "plist" {
        return None;
    }
    let dict = root.children.iter().find(|c| c.name == "dict")?;
    let mut entries = dict.children.iter();
    while let Some(entry) = entries.next() {
        if entry.name != "key" {
            continue;
        }
        let value = entries.next()?;
        if entry.text == key {
            return (value.name == "integer")
                .then(|| value.text.trim().parse().ok())
                .flatten();
        }
    }
    None
}

fn trim_ascii(bytes: &[u8]) -> &[u8] {
    let start = bytes
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .unwrap_or(bytes.len());
    &bytes[start..]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_flags() {
        let plist = br#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>date-received</key>
	<integer>1700000000</integer>
	<key>flags</key>
	<integer>8590195717</integer>
	<key>subject</key>
	<string>Hello &amp; bye</string>
</dict>
</plist>
"#;
        assert_eq!(top_integer(plist, "flags"), Some(8_590_195_717));
        assert_eq!(top_integer(plist, "subject"), None);
        assert_eq!(
            top_integer(b"<plist><dict><key>flags</key></dict></plist>", "flags"),
            None
        );
        assert_eq!(top_integer(b"not xml", "flags"), None);
    }
}
