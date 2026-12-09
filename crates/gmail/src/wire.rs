//! The JSON shapes of the Gmail REST API v1 that this crate reads and writes. Only the fields
//! Hyperbox uses; serde ignores the rest. Gmail sends 64-bit numbers (`historyId`,
//! `internalDate`) as strings.

use serde::{Deserialize, Serialize};

/// `users.settings.sendAs.list`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendAsList {
    #[serde(default)]
    pub send_as: Vec<SendAsEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendAsEntry {
    pub send_as_email: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub is_primary: bool,
    /// HTML.
    #[serde(default)]
    pub signature: String,
    /// `accepted` or `pending`; Gmail leaves it out for the primary address.
    #[serde(default)]
    pub verification_status: Option<String>,
    /// The alias's own outgoing server; absent when Gmail sends it itself.
    #[serde(default)]
    pub smtp_msa: Option<SmtpMsa>,
}

/// `SendAs.smtpMsa`: Gmail relays the alias's mail through this server. Gmail never gives the
/// password back.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmtpMsa {
    #[serde(default)]
    pub host: String,
}

/// `users.getProfile`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub history_id: String,
    /// Every Message in the mailbox, spam and trash included.
    pub messages_total: Option<u64>,
    /// The Google Account's address.
    #[serde(default)]
    pub email_address: String,
}

/// `users.labels.list`.
#[derive(Debug, Deserialize)]
pub struct LabelList {
    #[serde(default)]
    pub labels: Vec<Label>,
}

#[derive(Debug, Deserialize)]
pub struct Label {
    pub id: String,
    pub name: String,
    /// `"system"` or `"user"`.
    #[serde(rename = "type", default)]
    pub kind: Option<String>,
}

/// `users.messages.list`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageList {
    #[serde(default)]
    pub messages: Vec<MessageRef>,
    pub next_page_token: Option<String>,
    /// Google's estimate of all the results of the query, not only this page.
    pub result_size_estimate: Option<u64>,
}

#[derive(Debug, Deserialize)]
pub struct MessageRef {
    pub id: String,
}

/// `users.messages.get` (`format=raw`, `metadata`, `minimal` or `full`), and the answer of
/// `send`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    pub thread_id: Option<String>,
    /// Absent in some history records; present on every `messages.get`.
    pub label_ids: Option<Vec<String>>,
    /// Milliseconds since the Unix epoch.
    pub internal_date: Option<String>,
    /// The RFC 5322 message, base64url (`format=raw`).
    pub raw: Option<String>,
    /// The MIME tree (`format=full`), or only the top headers (`format=metadata`).
    pub payload: Option<Part>,
    /// The start of the body text, HTML-escaped (`&amp;`, `&#39;`).
    pub snippet: Option<String>,
    /// Bytes of the whole message.
    pub size_estimate: Option<u64>,
}

/// One node of the MIME tree of `format=full`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    #[serde(default)]
    pub mime_type: String,
    #[serde(default)]
    pub headers: Vec<Header>,
    pub body: Option<PartBody>,
    #[serde(default)]
    pub parts: Vec<Part>,
}

/// One header of a part, as Gmail gives it (one line, folding removed).
#[derive(Debug, Default, Deserialize)]
pub struct Header {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub value: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartBody {
    /// Set when the bytes must be fetched with `messages.attachments.get`.
    pub attachment_id: Option<String>,
    /// The bytes, base64url, when Gmail sends them inline (small parts).
    pub data: Option<String>,
    /// The decoded bytes of the part.
    #[serde(default)]
    pub size: u64,
}

/// `users.history.list`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryList {
    #[serde(default)]
    pub history: Vec<History>,
    pub next_page_token: Option<String>,
    /// The mailbox's current history id.
    pub history_id: Option<String>,
}

/// One history record. A record can hold several kinds of change.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct History {
    #[serde(default)]
    pub messages_added: Vec<HistoryMessage>,
    #[serde(default)]
    pub messages_deleted: Vec<HistoryMessage>,
    #[serde(default)]
    pub labels_added: Vec<HistoryMessage>,
    #[serde(default)]
    pub labels_removed: Vec<HistoryMessage>,
}

/// The `message` of a history change. For label changes, `message.labelIds` is the full label
/// set after the change.
#[derive(Debug, Deserialize)]
pub struct HistoryMessage {
    pub message: Message,
}

/// `users.messages.attachments.get`.
#[derive(Debug, Deserialize)]
pub struct Attachment {
    /// base64url.
    pub data: String,
}

/// The body of `users.messages.modify`.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Modify {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub add_label_ids: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub remove_label_ids: Vec<String>,
}

impl Modify {
    pub fn is_empty(&self) -> bool {
        self.add_label_ids.is_empty() && self.remove_label_ids.is_empty()
    }
}

/// The body of `users.messages.insert`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InsertBody {
    /// The RFC 5322 message, base64url.
    pub raw: String,
    pub label_ids: Vec<String>,
}

/// The body of `users.messages.send`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SendBody {
    /// The RFC 5322 message, base64url.
    pub raw: String,
    /// The thread a reply joins.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
}
