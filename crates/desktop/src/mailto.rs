//! A `mailto:` link that the desktop opens with Hyperbox (RFC 6068): the addresses of the new
//! message and its Cc, Bcc, subject and body. Hyperbox is the desktop's handler for
//! `x-scheme-handler/mailto`: a link comes on the command line or in `Open` on D-Bus
//! (`application.rs`).
//!
//! The link is a stranger's text (a web page wrote it). Nothing in it can add a header: a line
//! break or another control character in the subject becomes a space, an address with one is
//! left out, and fields other than `to`, `cc`, `bcc`, `subject` and `body` are ignored
//! (RFC 6068 section 7 asks the same). An escape that does not decode stays as it is written.
//! `+` is a plus sign, not a space (RFC 6068 section 2). No Qt.

use serde_json::json;

/// The longest link that Hyperbox reads: a page, not a file. A longer one opens no message.
pub const MAX_LINK: usize = 16 * 1024;

/// The fields of a new message from a `mailto:` link. Address lists are joined with ", ", as the
/// composer takes them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Mailto {
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub body: String,
}

impl Mailto {
    /// The fields of `link`, or `None` when it is not a `mailto:` link or is longer than
    /// [`MAX_LINK`].
    pub fn parse(link: &str) -> Option<Self> {
        let scheme = link.get(..7)?;
        if !scheme.eq_ignore_ascii_case("mailto:") || link.len() > MAX_LINK {
            return None;
        }
        let rest = &link[7..];
        let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
        let mut to = Vec::new();
        let mut cc = Vec::new();
        let mut bcc = Vec::new();
        let mut subject = None;
        let mut body = None;
        addresses(&mut to, &decode(path));
        for pair in query.split('&').filter(|p| !p.is_empty()) {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            let value = decode(value);
            match decode(name).to_ascii_lowercase().as_str() {
                "to" => addresses(&mut to, &value),
                "cc" => addresses(&mut cc, &value),
                "bcc" => addresses(&mut bcc, &value),
                "subject" => {
                    subject.get_or_insert(value);
                }
                "body" => {
                    body.get_or_insert(value);
                }
                _ => {}
            }
        }
        Some(Self {
            to: to.join(", "),
            cc: cc.join(", "),
            bcc: bcc.join(", "),
            subject: one_line(&subject.unwrap_or_default()),
            body: text(&body.unwrap_or_default()),
        })
    }

    /// The fields as a JSON object (`to`, `cc`, `bcc`, `subject`, `body`), for the window.
    pub fn to_json(&self) -> String {
        json!({
            "to": self.to,
            "cc": self.cc,
            "bcc": self.bcc,
            "subject": self.subject,
            "body": self.body,
        })
        .to_string()
    }
}

/// Percent-decoding (RFC 3986) to UTF-8; a bad escape stays as written, bad UTF-8 becomes U+FFFD.
fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%'
            && let (Some(&a), Some(&b)) = (bytes.get(i + 1), bytes.get(i + 2))
            && let (Some(a), Some(b)) = (hex(a), hex(b))
        {
            out.push((a * 16 + b) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Adds the comma-separated addresses in `list` to `into`; an address with a control character
/// is left out.
fn addresses(into: &mut Vec<String>, list: &str) {
    into.extend(
        list.split(',')
            .map(str::trim)
            .filter(|a| !a.is_empty() && !a.chars().any(char::is_control))
            .map(str::to_owned),
    );
}

/// One line: each control character becomes a space.
fn one_line(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_owned()
}

/// A body: line breaks as `\n`, tabs kept, other control characters left out.
fn text(body: &str) -> String {
    body.replace("\r\n", "\n")
        .replace('\r', "\n")
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(link: &str) -> Mailto {
        Mailto::parse(link).unwrap()
    }

    #[test]
    fn the_rfc_6068_examples_give_their_fields() {
        assert_eq!(parse("mailto:chris@example.com").to, "chris@example.com");
        let m = parse("mailto:infobot@example.com?subject=current-issue");
        assert_eq!(
            (m.to.as_str(), m.subject.as_str()),
            ("infobot@example.com", "current-issue")
        );
        let m = parse("mailto:infobot@example.com?body=send%20current-issue%0D%0Asend%20index");
        assert_eq!(m.body, "send current-issue\nsend index");
        let m = parse("mailto:?to=addr1@an.example,addr2@an.example");
        assert_eq!(m.to, "addr1@an.example, addr2@an.example");
        let m = parse("mailto:addr1@an.example?to=addr2@an.example");
        assert_eq!(m.to, "addr1@an.example, addr2@an.example");
        let m = parse("mailto:joe@example.com?cc=bob@example.com&bcc=ann@example.com&body=hello");
        assert_eq!(
            (m.cc.as_str(), m.bcc.as_str()),
            ("bob@example.com", "ann@example.com")
        );
        assert_eq!(m.body, "hello");
        assert_eq!(
            parse("mailto:%22not%40me%22@example.org").to,
            "\"not@me\"@example.org"
        );
        let m = parse("mailto:user@example.org?subject=caf%C3%A9");
        assert_eq!(m.subject, "café");
        // A plus is a plus; the field name is not case-sensitive.
        assert_eq!(parse("mailto:a@example.com?SUBJECT=1+1").subject, "1+1");
    }

    #[test]
    fn only_a_mailto_link_that_is_not_too_long_is_read() {
        assert_eq!(Mailto::parse("https://example.com"), None);
        assert_eq!(Mailto::parse("mail"), None);
        assert_eq!(Mailto::parse(""), None);
        assert!(Mailto::parse("MAILTO:a@example.com").is_some());
        let long = format!("mailto:a@example.com?body={}", "x".repeat(MAX_LINK));
        assert_eq!(Mailto::parse(&long), None);
    }

    /// A line break in a field never becomes a second header.
    #[test]
    fn a_link_cannot_add_a_header() {
        let m = parse(
            "mailto:a@example.com%0D%0ABcc:%20spy@example.net,b@example.com\
             ?subject=Hi%0D%0ABcc:%20spy@example.net&cc=c@example.com%0Ad@example.com\
             &in-reply-to=%3Cx@example.net%3E&bcc=e@example.com",
        );
        assert_eq!(m.to, "b@example.com");
        assert_eq!(m.cc, "");
        assert_eq!(m.bcc, "e@example.com");
        assert_eq!(m.subject, "Hi  Bcc: spy@example.net");
        assert!(!m.to_json().contains("in-reply-to"));
    }

    #[test]
    fn the_first_subject_and_body_count_and_bad_escapes_stay() {
        let m = parse("mailto:a@example.com?subject=one&subject=two&body=%zz%4&body=no");
        assert_eq!((m.subject.as_str(), m.body.as_str()), ("one", "%zz%4"));
        assert_eq!(parse("mailto:a@example.com?body=%FF").body, "\u{fffd}");
        let m = parse("mailto:a@example.com?body=a%0Db%09c%00d");
        assert_eq!(m.body, "a\nb\tcd");
    }

    #[test]
    fn the_json_has_the_five_fields() {
        let m = parse("mailto:a@example.com?subject=%22Q%22&body=x%5Cy");
        let value: serde_json::Value = serde_json::from_str(&m.to_json()).unwrap();
        assert_eq!(value["to"], "a@example.com");
        assert_eq!(value["subject"], "\"Q\"");
        assert_eq!(value["body"], "x\\y");
        assert_eq!(value.as_object().unwrap().len(), 5);
        assert!(
            !m.to_json().contains('\n'),
            "one line, for the launcher socket"
        );
    }

    /// Random links from an alphabet of syntax characters: never a panic, never a control
    /// character in a header field, and JSON on one line. Seeded, so a failure repeats.
    #[test]
    fn random_links_never_panic_or_break_a_header() {
        const ALPHABET: &[u8] = b"mailto:?&=,%0aAdD9fF@ .\r\n\t+;<>\"\\\x00\xc3\xa9";
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..20_000 {
            let len = (next() % 80) as usize;
            let bytes: Vec<u8> = (0..len)
                .map(|_| ALPHABET[(next() % ALPHABET.len() as u64) as usize])
                .collect();
            let link = format!("mailto:{}", String::from_utf8_lossy(&bytes));
            let Some(m) = Mailto::parse(&link) else {
                continue;
            };
            for field in [&m.to, &m.cc, &m.bcc, &m.subject] {
                assert!(!field.chars().any(char::is_control), "{link:?} gave {m:?}");
            }
            assert!(!m.to_json().contains('\n'));
        }
    }
}
