//! The href of a calendar object, and the one form two hrefs are compared in.

/// A calendar object's href: its path on the home host, as the server or the caller spells it.
/// Servers write `@` as `%40` in one answer and as `@` in the next, so two spellings of one
/// object have one [`key`](Href::key). The sync and the writes compare by the key; a caller
/// that stores objects keys them by it too.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Href(String);

impl Href {
    pub fn new(href: impl Into<String>) -> Self {
        Self(href.into())
    }

    /// The spelling to send back to the server.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The href percent-decoded: the same for every spelling of one object.
    pub fn key(&self) -> String {
        key(&self.0)
    }
}

impl From<&str> for Href {
    fn from(href: &str) -> Self {
        Self::new(href)
    }
}

impl From<String> for Href {
    fn from(href: String) -> Self {
        Self(href)
    }
}

/// [`Href::key`] of a path. `%2F` stays escaped, so `a%2Fb` and `a/b` stay two objects; a path
/// whose decoded bytes are not UTF-8 keeps its escapes (upper-case hex), so two invalid paths
/// never collapse into one replacement character.
pub(crate) fn key(href: &str) -> String {
    let bytes = href.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let decoded = (bytes[i] == b'%')
            .then(|| Some((hex(*bytes.get(i + 1)?)? << 4) | hex(*bytes.get(i + 2)?)?))
            .flatten()
            .filter(|&b| b != b'/');
        match decoded {
            Some(b) => {
                out.push(b);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| escapes_upper(href))
}

/// `href` with every `%xx` escape in upper-case hex.
fn escapes_upper(href: &str) -> String {
    let bytes = href.as_bytes();
    let mut out = String::with_capacity(href.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && hex(bytes[i + 1]).is_some()
            && hex(bytes[i + 2]).is_some()
        {
            out.push('%');
            out.push(bytes[i + 1].to_ascii_uppercase() as char);
            out.push(bytes[i + 2].to_ascii_uppercase() as char);
            i += 3;
        } else {
            out.push(bytes[i] as char);
            i += 1;
        }
    }
    out
}

fn hex(b: u8) -> Option<u8> {
    (b as char).to_digit(16).map(|d| d as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hrefs_compare_percent_decoded() {
        assert_eq!(key("/cal/a%40b.ics"), "/cal/a@b.ics");
        assert_eq!(key("/cal/a@b.ics"), "/cal/a@b.ics");
        assert_eq!(key("/cal/100%"), "/cal/100%");
        assert_eq!(key("/cal/%zz%4"), "/cal/%zz%4");
        assert_eq!(key("/cal/%C3%A9"), "/cal/é");
        assert_eq!(
            Href::from("/cal/a%40b.ics").key(),
            Href::from("/cal/a@b.ics").key()
        );
    }

    #[test]
    fn different_objects_never_share_a_key() {
        assert_ne!(key("/cal/a%2Fb.ics"), key("/cal/a/b.ics"));
        assert_ne!(key("/cal/%FF.ics"), key("/cal/%FE.ics"));
        assert_ne!(key("/cal/%FF.ics"), key("/cal/%EF%BF%BD.ics"));
        assert_eq!(key("/cal/%ff.ics"), key("/cal/%FF.ics"));
    }
}
