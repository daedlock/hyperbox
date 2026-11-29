//! The mail domain as the UI shows it. Names follow CONTEXT.md: Account, Thread, Message, Folder.

use serde::{Deserialize, Serialize};

/// One connection to a mail provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// The account's color, 1 … 4 (acct-1 … acct-4).
    pub tone: u8,
    /// The display name, such as "Gmail".
    pub name: String,
    pub address: String,
}

/// One row of a mail list: a thread as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadSummary {
    pub from: String,
    pub subject: String,
    pub snippet: String,
    /// The time as the list shows it ("09:41", "Mon").
    pub time: String,
    /// The tone of the thread's account.
    pub account: u8,
    /// Messages in the thread.
    pub count: u32,
    pub unread: bool,
    /// An Automated Message: receipts, notifications, mailing lists.
    pub automated: bool,
    pub attachment: bool,
}

/// A file attached to a message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Attachment {
    pub name: String,
    /// The size as people read it ("84 KB"), with a no-break space before the unit.
    pub size: String,
    /// An image file: shown with the image icon.
    pub image: bool,
}

/// One message of an open thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Message {
    pub from: String,
    /// The recipient line under the sender, such as "to you, Omar".
    pub to_line: String,
    pub time: String,
    /// The one line a collapsed message shows.
    pub snippet: String,
    /// Paragraphs of plain text.
    pub body: Vec<String>,
    pub attachments: Vec<Attachment>,
}

/// An open thread: its subject, account, folders and messages, oldest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ThreadDetail {
    pub subject: String,
    pub account: Account,
    pub folders: Vec<String>,
    pub messages: Vec<Message>,
}
