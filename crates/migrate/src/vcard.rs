//! vCard 3.0 (RFC 2426) for "People you mail": one card per address, with CRLF line ends and
//! lines folded at 75 octets.

/// A person Hyperbox knows from mail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    /// Empty when Hyperbox knows only the address.
    pub name: String,
    pub address: String,
}

/// One vCard per person, in the given order.
pub fn write(people: &[Person]) -> String {
    let mut out = String::new();
    for person in people {
        let name = person.name.trim();
        let address = person.address.trim();
        let shown = if name.is_empty() { address } else { name };
        line(&mut out, "BEGIN:VCARD");
        line(&mut out, "VERSION:3.0");
        line(&mut out, &format!("FN:{}", escape(shown)));
        // N is required in 3.0. The parts of a name cannot be known from mail, so the whole
        // name is the given name, as contact apps show it.
        line(&mut out, &format!("N:;{};;;", escape(name)));
        line(
            &mut out,
            &format!("EMAIL;TYPE=INTERNET:{}", escape(address)),
        );
        line(&mut out, "END:VCARD");
    }
    out
}

/// RFC 2426 text escapes.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.push_str("\\\\"),
            ',' => out.push_str("\\,"),
            ';' => out.push_str("\\;"),
            '\r' if chars.peek() == Some(&'\n') => {}
            '\r' | '\n' => out.push_str("\\n"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Writes one content line, folded at 75 octets, never inside a UTF-8 character.
pub(crate) fn line(out: &mut String, text: &str) {
    let mut width = 0;
    for c in text.chars() {
        let len = c.len_utf8();
        if width + len > 75 {
            out.push_str("\r\n ");
            width = 1;
        }
        out.push(c);
        width += len;
    }
    out.push_str("\r\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_escape_and_fold() {
        let text = write(&[
            Person {
                name: "Doe, Jane; \"JD\"\nSecond".into(),
                address: "jane@example.com".into(),
            },
            Person {
                name: String::new(),
                address: "solo@example.org".into(),
            },
        ]);
        assert!(text.contains("FN:Doe\\, Jane\\; \"JD\"\\nSecond\r\n"));
        assert!(text.contains("FN:solo@example.org\r\nN:;;;;\r\n"));
        assert_eq!(text.matches("BEGIN:VCARD").count(), 2);
        let long = write(&[Person {
            name: "é".repeat(80),
            address: "a@example.com".into(),
        }]);
        for physical in long.split("\r\n") {
            assert!(physical.len() <= 75, "{physical:?}");
        }
        let unfolded = long.replace("\r\n ", "");
        assert!(unfolded.contains(&format!("FN:{}\r\n", "é".repeat(80))));
    }
}
