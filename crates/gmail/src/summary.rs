//! A Message without its body (`messages.get format=metadata`, 20 quota units instead of 60) as
//! a [`RemoteSummary`]: the headers as an RFC 5322 header section, so the engine parses them
//! like any message, and Gmail's snippet as plain text.

use hyperbox_core::contract::source::RemoteSummary;

use crate::labels;
use crate::wire::{Header, Message};

/// The headers a list row, threading and the automated-mail rule need (`hyperbox-mime`
/// `automated`). Gmail sends only these.
pub const HEADERS: &[&str] = &[
    "From",
    "Sender",
    "Reply-To",
    "To",
    "Cc",
    "Bcc",
    "Subject",
    "Date",
    "Message-ID",
    "In-Reply-To",
    "References",
    "Content-Type",
    "Auto-Submitted",
    "Precedence",
    "X-Autoreply",
    "X-Autorespond",
    "List-Id",
    "List-Unsubscribe",
    "List-Post",
    "X-Original-From",
    "X-Original-Sender",
    "Feedback-ID",
    "X-Campaign",
    "X-CampaignID",
    "X-MC-User",
    "X-Mandrill-User",
    "X-SG-EID",
    "X-SES-Outgoing",
    "X-MSFBL",
    "X-SFMC-Stack",
    "X-CSA-Complaints",
    "X-Mailgun-Sid",
    "X-Mailgun-Variables",
];

/// The most characters of a snippet, as `hyperbox-mime` makes them.
const SNIPPET_CHARS: usize = 200;

pub fn summary(m: Message) -> RemoteSummary {
    let label_ids = m.label_ids.unwrap_or_default();
    RemoteSummary {
        arrived: false,
        provider_thread: m.thread_id,
        folders: labels::folders(&label_ids),
        flags: labels::flags(&label_ids),
        received: m
            .internal_date
            .and_then(|ms| ms.parse::<i64>().ok())
            .map(|ms| ms.div_euclid(1000)),
        headers: header_section(m.payload.as_ref().map_or(&[], |p| &p.headers)),
        snippet: snippet(m.snippet.as_deref().unwrap_or_default()),
        size: m.size_estimate.unwrap_or(0),
        remote_id: m.id,
    }
}

/// `Name: value` lines and the empty line after them. A name that is not a header name is
/// dropped, and line breaks in a value become spaces, so the server cannot add a header or
/// start the body early.
fn header_section(headers: &[Header]) -> Vec<u8> {
    let mut out = Vec::new();
    for h in headers {
        let name_ok =
            !h.name.is_empty() && h.name.bytes().all(|b| b.is_ascii_graphic() && b != b':');
        if !name_ok {
            continue;
        }
        out.extend_from_slice(h.name.as_bytes());
        out.extend_from_slice(b": ");
        for c in h.value.chars() {
            match c {
                '\r' | '\n' | '\0' => out.push(b' '),
                c => out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes()),
            }
        }
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(b"\r\n");
    out
}

/// Gmail's snippet as one line of plain text: entities decoded, white space collapsed, at most
/// [`SNIPPET_CHARS`].
fn snippet(escaped: &str) -> String {
    let text = unescape(escaped);
    let mut out = String::new();
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    match out.char_indices().nth(SNIPPET_CHARS) {
        Some((end, _)) => out[..end].to_owned(),
        None => out,
    }
}

/// The HTML entities Gmail puts in a snippet: the five named ones and numeric ones. Anything
/// else stays as it is.
fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let decoded = rest
            .find(';')
            .filter(|&end| end <= 10)
            .and_then(|end| entity(&rest[1..end]).map(|c| (c, end + 1)));
        match decoded {
            Some((c, len)) => {
                out.push(c);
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

fn entity(name: &str) -> Option<char> {
    let code = match name {
        "amp" => return Some('&'),
        "lt" => return Some('<'),
        "gt" => return Some('>'),
        "quot" => return Some('"'),
        "apos" => return Some('\''),
        _ => match name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => name.strip_prefix('#')?.parse().ok()?,
        },
    };
    char::from_u32(code).filter(|c| !c.is_control())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(name: &str, value: &str) -> Header {
        Header {
            name: name.into(),
            value: value.into(),
        }
    }

    #[test]
    fn headers_become_a_header_section() {
        let section = header_section(&[
            header("From", "Lina Haddad <lina@example.com>"),
            header("Subject", "Café ☕"),
        ]);
        assert_eq!(
            String::from_utf8(section).unwrap(),
            "From: Lina Haddad <lina@example.com>\r\nSubject: Café ☕\r\n\r\n"
        );
    }

    #[test]
    fn a_server_cannot_add_headers_or_start_the_body() {
        let section = header_section(&[
            header("Subject", "hi\r\nBcc: evil@example.net\r\n\r\nbody"),
            header("Bad Name", "x"),
            header("Bad:Name", "x"),
            header("", "x"),
            header("X-Ok", "a\0b"),
        ]);
        assert_eq!(
            String::from_utf8(section).unwrap(),
            "Subject: hi  Bcc: evil@example.net    body\r\nX-Ok: a b\r\n\r\n"
        );
    }

    #[test]
    fn any_input_gives_one_header_section() {
        // Fuzz-style: random names and values never panic, and the section always has
        // exactly one empty line, at its end.
        let alphabet: Vec<char> = "aZ:- \r\n\0\t;=&#é☕\u{7f}".chars().collect();
        let mut seed = 0x2545_f491_u32;
        let mut text = || -> String {
            let mut next = || {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                seed as usize
            };
            let len = next() % 12;
            (0..len)
                .map(|_| alphabet[next() % alphabet.len()])
                .collect()
        };
        for _ in 0..2000 {
            let headers: Vec<Header> = (0..3).map(|_| header(&text(), &text())).collect();
            let section = String::from_utf8(header_section(&headers)).unwrap();
            assert!(
                section.ends_with("\r\n\r\n") || section == "\r\n",
                "{section:?}"
            );
            assert_eq!(
                section.matches("\r\n\r\n").count(),
                usize::from(section != "\r\n")
            );
            let snippet = snippet(&text());
            assert!(!snippet.contains(['\r', '\n']));
        }
    }

    #[test]
    fn snippets_are_plain_text() {
        assert_eq!(
            snippet("Tom &amp; Jerry&#39;s  &lt;b&gt;\nshow&#x2019;s &unknown; &#0; &"),
            "Tom & Jerry's <b> show’s &unknown; &#0; &"
        );
        let long = "word ".repeat(100);
        assert_eq!(snippet(&long).chars().count(), SNIPPET_CHARS);
    }

    #[test]
    fn a_metadata_message_is_a_summary() {
        let m: Message = serde_json::from_str(
            r#"{"id":"m1","threadId":"t1","labelIds":["INBOX","UNREAD","STARRED"],
                "internalDate":"1762851600999","snippet":"See you at 6 &amp; bring it",
                "sizeEstimate":48213,
                "payload":{"mimeType":"multipart/mixed","headers":[
                    {"name":"From","value":"Lina <lina@example.com>"},
                    {"name":"Subject","value":"Dinner"}]}}"#,
        )
        .unwrap();
        let s = summary(m);
        assert_eq!(s.remote_id, "m1");
        assert_eq!(s.provider_thread.as_deref(), Some("t1"));
        assert_eq!(s.folders, ["INBOX", "STARRED"]);
        assert!(!s.flags.seen && s.flags.starred);
        assert_eq!(s.received, Some(1_762_851_600));
        assert_eq!(s.snippet, "See you at 6 & bring it");
        assert_eq!(s.size, 48213);
        assert_eq!(
            s.headers,
            b"From: Lina <lina@example.com>\r\nSubject: Dinner\r\n\r\n"
        );
    }
}
