//! An Email object (RFC 8621 §4.1) as the contract's types: a `RemoteSummary`, flags and
//! folders. The object is the server's JSON, so each part is checked:
//!
//! - Every id is a JMAP `Id` (`is_id`), else the object is unreadable.
//! - `mailboxIds` has at least one mailbox (§4.1.1); `keywords` give the four flags.
//! - The header section is made from the `headers` property (the Raw form keeps the folding):
//!   a field name of printable ASCII without a colon, a value whose line breaks are folds. No
//!   value can end the section or start a new field.

use std::collections::BTreeMap;

use hyperbox_core::contract::Result;
use hyperbox_core::contract::model::Flags;
use hyperbox_core::contract::source::RemoteSummary;
use serde::Deserialize;
use serde_json::Value;

use crate::error;
use crate::session::is_id;

/// The properties of a summary.
pub(crate) const SUMMARY: &[&str] = &[
    "id",
    "threadId",
    "mailboxIds",
    "keywords",
    "size",
    "receivedAt",
    "preview",
    "headers",
];
/// The properties of a flag and folder change.
pub(crate) const STATE: &[&str] = &["id", "mailboxIds", "keywords"];

/// The most header fields copied, and their bytes.
const MAX_FIELDS: usize = 500;
const MAX_HEADER_BYTES: usize = 256 << 10;
/// The longest snippet, in characters (`preview` is at most 256, §4.1.4).
const SNIPPET_CHARS: usize = 256;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Email {
    pub id: String,
    #[serde(default)]
    thread_id: Option<String>,
    mailbox_ids: BTreeMap<String, Value>,
    #[serde(default)]
    keywords: BTreeMap<String, Value>,
    #[serde(default)]
    size: Option<u64>,
    #[serde(default)]
    received_at: Option<String>,
    #[serde(default)]
    preview: Option<String>,
    #[serde(default)]
    headers: Option<Vec<Header>>,
}

#[derive(Deserialize)]
struct Header {
    name: String,
    value: String,
}

impl Email {
    /// One object of a `/get` list.
    pub(crate) fn parse(value: &Value) -> Result<Self> {
        let email = Email::deserialize(value).map_err(|_| error::unreadable())?;
        if !is_id(&email.id) {
            return Err(error::unreadable());
        }
        email.folders()?;
        Ok(email)
    }

    /// The mailboxes that hold it: at least one (RFC 8621 §4.1.1).
    pub(crate) fn folders(&self) -> Result<Vec<String>> {
        let folders: Vec<String> = self
            .mailbox_ids
            .iter()
            .filter(|(_, on)| **on == Value::Bool(true))
            .map(|(id, _)| id.clone())
            .collect();
        if folders.is_empty() || !folders.iter().all(|id| is_id(id)) {
            return Err(error::unreadable());
        }
        Ok(folders)
    }

    pub(crate) fn in_folder(&self, folder: &str) -> bool {
        self.mailbox_ids.get(folder) == Some(&Value::Bool(true))
    }

    /// The four flags from the keywords (§4.1.1: case-insensitive, `true` only).
    pub(crate) fn flags(&self) -> Flags {
        let has = |name: &str| {
            self.keywords
                .iter()
                .any(|(k, on)| k.eq_ignore_ascii_case(name) && *on == Value::Bool(true))
        };
        Flags {
            seen: has("$seen"),
            starred: has("$flagged"),
            answered: has("$answered"),
            draft: has("$draft"),
        }
    }

    pub(crate) fn received(&self) -> Option<i64> {
        let at = self.received_at.as_deref()?;
        at.parse::<jiff::Timestamp>().ok().map(|t| t.as_second())
    }

    pub(crate) fn summary(self, arrived: bool) -> Result<RemoteSummary> {
        Ok(RemoteSummary {
            arrived,
            provider_thread: self.thread_id.clone().filter(|t| is_id(t)),
            folders: self.folders()?,
            flags: self.flags(),
            received: self.received(),
            headers: header_section(self.headers.as_deref().unwrap_or_default()),
            snippet: snippet(self.preview.as_deref().unwrap_or_default()),
            size: self.size.unwrap_or(0),
            remote_id: self.id,
        })
    }
}

/// The header section of the message, with the empty line that ends it.
fn header_section(headers: &[Header]) -> Vec<u8> {
    let mut out = String::new();
    for header in headers.iter().take(MAX_FIELDS) {
        let name = header.name.trim();
        let name_ok = (1..=76).contains(&name.len())
            && name.bytes().all(|b| b.is_ascii_graphic() && b != b':');
        if !name_ok {
            continue;
        }
        let line = format!("{name}:{}\r\n", folded(&header.value));
        if out.len() + line.len() > MAX_HEADER_BYTES {
            break;
        }
        out.push_str(&line);
    }
    out.push_str("\r\n");
    out.into_bytes()
}

/// A Raw header value with each line break made a fold (CRLF and a space): no empty line, no
/// line that starts a new field. A bare CR and a NUL become spaces.
fn folded(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for (i, line) in value.split('\n').enumerate() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let line = line.replace(['\r', '\0'], " ");
        if i > 0 {
            if line.trim().is_empty() {
                continue;
            }
            out.push_str("\r\n");
            if !line.starts_with([' ', '\t']) {
                out.push(' ');
            }
        }
        out.push_str(&line);
    }
    out
}

fn snippet(preview: &str) -> String {
    let words: Vec<&str> = preview.split_whitespace().collect();
    let out = words.join(" ");
    match out.char_indices().nth(SNIPPET_CHARS) {
        Some((end, _)) => out[..end].to_owned(),
        None => out,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn email(headers: Value) -> RemoteSummary {
        let value = json!({
            "id": "e1", "threadId": "t1", "mailboxIds": { "mb-inbox": true },
            "keywords": { "$seen": true, "$Flagged": true, "$draft": false },
            "size": 1234, "receivedAt": "2026-11-20T09:00:00Z", "preview": "Hi\r\n  all",
            "headers": headers,
        });
        Email::parse(&value).unwrap().summary(false).unwrap()
    }

    #[test]
    fn an_email_maps_to_a_summary() {
        let s = email(json!([
            { "name": "From", "value": " Sam <sam@example.com>" },
            { "name": "Subject", "value": " Plan\r\n for Friday" },
        ]));
        assert_eq!(s.remote_id, "e1");
        assert_eq!(s.provider_thread.as_deref(), Some("t1"));
        assert_eq!(s.folders, ["mb-inbox"]);
        assert_eq!(
            s.flags,
            Flags {
                seen: true,
                starred: true,
                answered: false,
                draft: false
            }
        );
        assert_eq!(s.received, Some(1_795_165_200));
        assert_eq!(s.snippet, "Hi all");
        assert_eq!(s.size, 1234);
        assert_eq!(
            s.headers,
            b"From: Sam <sam@example.com>\r\nSubject: Plan\r\n for Friday\r\n\r\n"
        );
    }

    #[test]
    fn a_header_value_cannot_end_the_section_or_add_a_field() {
        let s = email(json!([
            { "name": "Subject", "value": " Hi\r\nBcc: evil@example.com\r\n\r\nbody\n\nX: 1\r" },
            { "name": "X-Evil: 1\r\nBcc", "value": " x" },
            { "name": "", "value": " x" },
            { "name": "To", "value": " a\0b\rc@example.com" },
        ]));
        let text = String::from_utf8(s.headers).unwrap();
        assert_eq!(
            text,
            "Subject: Hi\r\n Bcc: evil@example.com\r\n body\r\n X: 1\r\nTo: a b c@example.com\r\n\r\n"
        );
    }

    #[test]
    fn an_email_without_a_mailbox_or_with_a_bad_id_is_unreadable() {
        for bad in [
            json!({ "id": "e1", "mailboxIds": {} }),
            json!({ "id": "e1", "mailboxIds": { "mb": false } }),
            json!({ "id": "e/1", "mailboxIds": { "mb": true } }),
            json!({ "id": "e1", "mailboxIds": { "../x": true } }),
            json!({ "id": "e1" }),
            json!([]),
        ] {
            assert!(Email::parse(&bad).is_err(), "{bad}");
        }
    }
}
