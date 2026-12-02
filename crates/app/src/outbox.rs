//! The Outbox rows and recovered drafts displayed in QML.

use hyperbox_core::contract::model::{AccountId, Address, Draft, Timestamp};
use hyperbox_sync::{OutboxItem, OutboxState};
use serde::Serialize;

use crate::compose::{Field, Recipient};

/// An Outbox Message for QML.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OutboxView {
    id: i64,
    account: i64,
    subject: String,
    to: Vec<String>,
    send_at: Timestamp,
    state: &'static str,
    reason: String,
    /// It waits for the time it was scheduled for (the Scheduled list), not for the undo window.
    scheduled: bool,
    /// A scheduled reply that goes back to the Drafts if someone replies first.
    cancel_on_reply: bool,
}

impl OutboxView {
    pub(crate) fn new(item: &OutboxItem) -> Self {
        let (state, reason) = match &item.state {
            OutboxState::Sending => ("sending", String::new()),
            OutboxState::Failed(reason) => ("failed", reason.clone()),
            _ => ("queued", String::new()),
        };
        Self {
            id: item.id.0,
            account: item.account.0,
            subject: item.subject.clone(),
            to: item
                .to
                .iter()
                .map(|a| Recipient::new(a, Field::To).name)
                .collect(),
            send_at: item.send_at,
            state,
            reason,
            scheduled: item.scheduled,
            cancel_on_reply: item.cancel_on_reply,
        }
    }
}

/// An Outbox Message's content, for the Outbox reader: the people it goes to, its text and
/// its files (name and bytes).
#[derive(Serialize)]
pub(crate) struct OutboxBody {
    /// `Name <address>`, or the address alone.
    from: String,
    to: Vec<String>,
    text: String,
    files: Vec<OutboxFile>,
}

#[derive(Serialize)]
struct OutboxFile {
    name: String,
    size: usize,
}

impl OutboxBody {
    pub(crate) fn new(draft: &Draft) -> Self {
        let from = draft
            .from
            .as_ref()
            .map_or(String::new(), |f| match &f.name {
                Some(name) => format!("{name} <{}>", f.email),
                None => f.email.clone(),
            });
        Self {
            from,
            to: draft
                .to
                .iter()
                .chain(&draft.cc)
                .map(|a| Recipient::new(a, Field::To).name)
                .collect(),
            text: draft.text.clone(),
            files: draft
                .attachments
                .iter()
                .filter(|f| f.content_id.is_none())
                .map(|f| OutboxFile {
                    name: f.name.clone(),
                    size: f.data.len(),
                })
                .collect(),
        }
    }
}

/// A draft taken back from the Outbox, for the composer.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DraftView {
    account: i64,
    /// The address it is from.
    from: Option<String>,
    recipients: Vec<Recipient>,
    subject: String,
    text: String,
}

impl DraftView {
    pub(crate) fn new(account: AccountId, draft: &Draft) -> Self {
        let field = |list: &[Address], field| -> Vec<Recipient> {
            list.iter().map(|a| Recipient::new(a, field)).collect()
        };
        let mut recipients = field(&draft.to, Field::To);
        recipients.extend(field(&draft.cc, Field::Cc));
        recipients.extend(field(&draft.bcc, Field::Bcc));
        Self {
            account: account.0,
            from: draft.from.as_ref().map(|f| f.email.clone()),
            recipients,
            subject: draft.subject.clone(),
            text: draft.text.clone(),
        }
    }
}
