//! RFC 5322 bytes made from Proton's metadata and decrypted content, so Hyperbox's parser and
//! renderer work as they do for IMAP and Gmail.

use crate::model::message::{MessageMetadata, Recipient};
use chrono::{DateTime, Utc};
use hyperbox_core::contract::source::RemoteSummary;

use crate::labels;

/// The headers of a Proton Message as RFC 5322, ending with the empty line.
pub(crate) fn headers(meta: &MessageMetadata) -> String {
    let mut out = String::new();
    if !meta.sender.address.is_empty() {
        out.push_str(&format!("From: {}\r\n", recipient(&meta.sender)));
    }
    if !meta.to_list.is_empty() {
        out.push_str(&format!("To: {}\r\n", list(&meta.to_list)));
    }
    if !meta.cc_list.is_empty() {
        out.push_str(&format!("Cc: {}\r\n", list(&meta.cc_list)));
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

fn recipient(recipient: &Recipient) -> String {
    let name = header_value(&recipient.name);
    let address = header_value(&recipient.address);
    if name.is_empty() || name.eq_ignore_ascii_case(&address) {
        address
    } else {
        format!("{name} <{address}>")
    }
}

fn list(recipients: &[Recipient]) -> String {
    recipients
        .iter()
        .filter(|r| !r.address.is_empty())
        .map(recipient)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Header text without control characters that could split a header.
pub(crate) fn header_value(text: &str) -> String {
    text.chars()
        .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_owned()
}
