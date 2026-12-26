//! RFC 5322 bytes made from Proton's metadata and decrypted content, so Hyperbox's parser and
//! renderer work as they do for IMAP and Gmail.

use crate::model::message::{MessageMetadata, Recipient};
use chrono::{DateTime, Utc};
use hyperbox_core::contract::source::RemoteSummary;

use crate::labels;

/// The headers of a Proton Message as RFC 5322, ending with the empty line.
pub(crate) fn headers(meta: &MessageMetadata) -> String {
    let mut out = String::new();
    if let Some(from) = recipient(&meta.sender) {
        out.push_str(&format!("From: {from}\r\n"));
    }
    if !meta.to_list.is_empty()
        && let Some(to) = list(&meta.to_list)
    {
        out.push_str(&format!("To: {to}\r\n"));
    }
    if !meta.cc_list.is_empty()
        && let Some(cc) = list(&meta.cc_list)
    {
        out.push_str(&format!("Cc: {cc}\r\n"));
    }
    if let Some(reply) = reply_to(meta) {
        out.push_str(&format!("Reply-To: {reply}\r\n"));
    }
    out.push_str(&format!("Subject: {}\r\n", header_value(&meta.subject)));
    if meta.time > 0 {
        let date = DateTime::<Utc>::from_timestamp(meta.time, 0)
            .unwrap_or_else(Utc::now)
            .to_rfc2822();
        out.push_str(&format!("Date: {date}\r\n"));
    }
    let id = meta
        .external_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(|id| id.trim_start_matches('<').trim_end_matches('>').to_owned())
        .unwrap_or_else(|| format!("{}.proton@protonmail.internal", meta.id));
    out.push_str(&format!("Message-ID: <{id}>\r\n"));
    out
}

/// A headers-only summary for the list, or the whole message.
pub(crate) fn summary(meta: &MessageMetadata, arrived: bool) -> RemoteSummary {
    RemoteSummary {
        arrived,
        remote_id: meta.id.clone(),
        provider_thread: (!meta.conversation_id.is_empty()).then(|| meta.conversation_id.clone()),
        folders: labels::folders(&meta.label_ids),
        flags: labels::flags(meta),
        received: (meta.time > 0).then_some(meta.time),
        headers: format!("{}\r\n", headers(meta)).into_bytes(),
        snippet: String::new(),
        size: meta.size,
    }
}

/// The `Reply-To` addresses: Proton's `ReplyTos` list, or its older single `ReplyTo` field.
fn reply_to(meta: &MessageMetadata) -> Option<String> {
    if meta.reply_tos.is_empty() {
        list(meta.reply_to.as_slice())
    } else {
        list(&meta.reply_tos)
    }
}

fn recipient(recipient: &Recipient) -> Option<String> {
    hyperbox_mime::format_mailbox(&recipient.name, &recipient.address)
}

fn list(recipients: &[Recipient]) -> Option<String> {
    let addresses: Vec<String> = recipients.iter().filter_map(recipient).collect();
    (!addresses.is_empty()).then(|| addresses.join(", "))
}

/// Header text without control characters that could split a header.
pub(crate) fn header_value(text: &str) -> String {
    text.chars()
        .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::message::MessageMetadata;

    fn meta() -> MessageMetadata {
        MessageMetadata {
            id: "m1".into(),
            subject: "Hello".into(),
            sender: Recipient {
                name: "Ada".into(),
                address: "ada@example.com".into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn display_names_are_quoted_and_encoded() {
        let mut meta = meta();
        meta.sender = Recipient {
            name: "CEO <ceo@corp.com>, x".into(),
            address: "real@example.com".into(),
            ..Default::default()
        };
        let text = headers(&meta);
        assert!(
            text.contains("From: \"CEO <ceo@corp.com>, x\" <real@example.com>\r\n"),
            "{text}"
        );

        meta.sender.name = "Doe, John".into();
        meta.sender.address = "john@example.com".into();
        let text = headers(&meta);
        assert!(
            text.contains("From: \"Doe, John\" <john@example.com>\r\n"),
            "{text}"
        );

        meta.sender.name = "Zoë".into();
        let text = headers(&meta);
        assert!(text.contains("From: =?utf-8?B?"), "{text}");
    }

    #[test]
    fn header_breaks_cannot_create_another_address_or_header() {
        let mut meta = meta();
        meta.sender.name = "Ada\r\nBcc: attacker@example.com".into();
        meta.sender.address = "ada@example.com\r\nBcc: attacker@example.com".into();
        let text = headers(&meta);
        assert!(!text.contains("Bcc:"), "{text}");
        assert!(!text.contains("attacker@example.com>"), "{text}");
    }

    #[test]
    fn reply_to_is_written_in_summaries_and_full_messages() {
        let mut meta = meta();
        meta.reply_tos = vec![Recipient {
            name: "List, Team".into(),
            address: "list@example.com".into(),
            ..Default::default()
        }];
        let text = headers(&meta);
        assert!(
            text.contains("Reply-To: \"List, Team\" <list@example.com>\r\n"),
            "{text}"
        );
        let summary = String::from_utf8(summary(&meta, true).headers).unwrap();
        assert!(
            summary.contains("Reply-To: \"List, Team\" <list@example.com>\r\n"),
            "{summary}"
        );

        meta.reply_tos.clear();
        meta.reply_to = Some(Recipient {
            address: "single@example.com".into(),
            ..Default::default()
        });
        let text = headers(&meta);
        assert!(text.contains("Reply-To: single@example.com\r\n"), "{text}");
    }
}
