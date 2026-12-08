//! What the running Hyperbox gives the tools. The app implements it with the same Rust paths as
//! its UI (store first, then the sync engine); this crate checks access before every call, so a
//! `Host` method never decides who may do what.

use std::future::Future;

use hyperbox_core::contract::Result;
use hyperbox_core::contract::model::AccountId;
use serde_json::Value;

use crate::ids::Id;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountInfo {
    pub id: AccountId,
    pub name: String,
    pub address: String,
    /// The Account has a calendar.
    pub calendar: bool,
    /// The Account can send and hold drafts: not the mail on this computer (contract v19).
    pub sends: bool,
}

/// What `organize_threads` does to each Thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Organize {
    Read,
    Unread,
    Star,
    Unstar,
    Archive,
    Unarchive,
    /// To a Folder, out of `from` (or out of none: on labels it only adds).
    Move {
        to: i64,
        from: Option<i64>,
    },
    AddFolder(i64),
    RemoveFolder(i64),
    Trash,
}

/// Who a Draft goes to and what it says. A reply or a forward names the Message it answers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DraftInput {
    /// `new`, `reply`, `reply_all` or `forward`.
    pub kind: String,
    pub account: Option<AccountId>,
    pub message: Option<i64>,
    pub to: Option<Vec<String>>,
    pub cc: Option<Vec<String>>,
    pub bcc: Option<Vec<String>>,
    pub subject: Option<String>,
    /// Plain text; Hyperbox adds the quote of a reply or a forward.
    pub body: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventInput {
    pub calendar: i64,
    pub title: String,
    pub start_ms: i64,
    pub end_ms: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EventEdit {
    pub title: Option<String>,
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
}

/// A write's result: what the agent sees, and the steps that undo it (none when Hyperbox cannot
/// undo it).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Written {
    pub result: Value,
    pub undo: Option<Value>,
    /// The line of Recent activity, when the write has a name for it ("the draft “Q4”").
    pub title: Option<String>,
}

/// A setting where Hyperbox stores it: the settings file's category and name.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Stored {
    pub category: String,
    pub name: String,
}

/// A theme as an agent gives it: each version's seed (`{ accent, neutral, colors }`, colors as
/// `oklch(…)` text). For a change, what is left out stays.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ThemeInput {
    pub name: Option<String>,
    pub dark: Option<Value>,
    pub light: Option<Value>,
}

/// A signature change as an agent gives it (docs/adr/0025). `text` or `html` makes the
/// signature the person's own HTML (Custom); `design`, `fields`, `accent`, `link_style` and
/// `logo_size` change a designed one and keep it designed. What is left out stays as it is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SignatureInput {
    /// One of the Account's addresses; its own address when none.
    pub address: Option<String>,
    pub text: Option<String>,
    pub html: Option<String>,
    /// `plain`, `side` or `top`.
    pub design: Option<String>,
    /// `{ name, title, company, phone, links: [{ url, label }] }`, each left out stays.
    pub fields: Option<serde_json::Value>,
    /// A preset id or `#rrggbb`.
    pub accent: Option<String>,
    /// `icons`, `words` or `both`.
    pub link_style: Option<String>,
    /// `s`, `m` or `l`.
    pub logo_size: Option<String>,
    /// Removes the signature.
    pub remove: bool,
    pub for_new: Option<bool>,
    pub for_replies: Option<bool>,
    pub above_quote: Option<bool>,
}

impl SignatureInput {
    /// Only the switches change.
    pub fn switches_only(&self) -> bool {
        !self.remove
            && self.text.is_none()
            && self.html.is_none()
            && self.design.is_none()
            && self.fields.is_none()
            && self.accent.is_none()
            && self.link_style.is_none()
            && self.logo_size.is_none()
    }
}

/// A snippet's fields as an agent gives them; for a change, what is left out stays.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SnippetInput {
    pub name: Option<String>,
    pub subject: Option<String>,
    pub text: Option<String>,
    pub html: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SnippetChange {
    Create(SnippetInput),
    /// The snippet with this name (no case).
    Change(String, SnippetInput),
    Delete(String),
}

pub trait Host: Send + Sync + 'static {
    /// The Accounts as they are now.
    fn accounts(&self) -> Vec<AccountInfo>;

    /// The Account that owns a Thread, Message, Folder, Calendar, Event or Draft.
    fn owner(&self, id: &Id) -> impl Future<Output = Result<AccountId>> + Send;

    /// The Accounts' sync state, identities and calendars, and the time now with its zone.
    fn status(&self, accounts: Vec<AccountId>) -> impl Future<Output = Result<Value>> + Send;

    fn search_threads(
        &self,
        query: String,
        accounts: Vec<AccountId>,
        cursor: Option<String>,
        limit: u32,
    ) -> impl Future<Output = Result<Value>> + Send;

    fn read_thread(&self, thread: i64, full: bool) -> impl Future<Output = Result<Value>> + Send;

    fn list_folders(&self, account: AccountId) -> impl Future<Output = Result<Value>> + Send;

    fn find_people(
        &self,
        query: String,
        accounts: Vec<AccountId>,
        limit: u32,
    ) -> impl Future<Output = Result<Value>> + Send;

    /// The text of an attachment of a safe type, cut at a size.
    fn get_attachment(
        &self,
        message: i64,
        part: String,
    ) -> impl Future<Output = Result<Value>> + Send;

    /// One Thread; its undo steps (a list) reverse exactly what changed.
    fn organize(
        &self,
        thread: i64,
        action: Organize,
    ) -> impl Future<Output = Result<Option<Value>>> + Send;

    /// Runs the undo steps of a write, newest first.
    fn undo(&self, steps: Value) -> impl Future<Output = Result<()>> + Send;

    fn list_drafts(&self, accounts: Vec<AccountId>) -> impl Future<Output = Result<Value>> + Send;
    fn create_draft(&self, input: DraftInput) -> impl Future<Output = Result<Written>> + Send;
    fn update_draft(
        &self,
        key: String,
        input: DraftInput,
    ) -> impl Future<Output = Result<Written>> + Send;
    fn delete_draft(&self, key: String) -> impl Future<Output = Result<Written>> + Send;

    fn list_events(
        &self,
        accounts: Vec<AccountId>,
        start_ms: i64,
        end_ms: i64,
        cursor: Option<String>,
        limit: u32,
    ) -> impl Future<Output = Result<Value>> + Send;
    fn find_free_time(
        &self,
        accounts: Vec<AccountId>,
        start_ms: i64,
        end_ms: i64,
        minutes: u32,
    ) -> impl Future<Output = Result<Value>> + Send;
    /// The Event has guests other than the person: changing it sends them mail.
    fn event_has_guests(&self, event: i64) -> impl Future<Output = Result<bool>> + Send;
    fn create_event(&self, input: EventInput) -> impl Future<Output = Result<Written>> + Send;
    fn update_event(
        &self,
        event: i64,
        edit: EventEdit,
    ) -> impl Future<Output = Result<Written>> + Send;
    fn delete_event(
        &self,
        event: i64,
        scope: String,
    ) -> impl Future<Output = Result<Written>> + Send;

    /// Shows a Thread, an Event or a Draft in the Hyperbox window.
    fn open(&self, id: Id) -> impl Future<Output = Result<()>> + Send;

    /// The stored values of settings, in order; null when the file has none.
    fn read_settings(&self, keys: Vec<Stored>) -> impl Future<Output = Result<Vec<Value>>> + Send;
    /// Stores values (each a stored form, from [`crate::settings`]) through the window, so it
    /// shows them at once. The undo puts the values before back.
    fn write_settings(
        &self,
        values: Vec<(Stored, Value)>,
    ) -> impl Future<Output = Result<Written>> + Send;

    /// The themes: `[{ id, kind (builtin, desktop, stock, custom), name, … }]`.
    fn list_themes(&self) -> impl Future<Output = Result<Vec<Value>>> + Send;
    /// Makes a theme (`id` none) or changes the person's theme `id` (`custom:…`). A theme that
    /// breaks the contrast rules is refused.
    fn save_theme(
        &self,
        id: Option<String>,
        input: ThemeInput,
    ) -> impl Future<Output = Result<Written>> + Send;
    /// Deletes the person's theme `id`; when it is in use, Hyperbox uses its own theme.
    fn delete_theme(&self, id: String) -> impl Future<Output = Result<Written>> + Send;

    /// The signature of each address of the Account.
    fn signatures(&self, account: AccountId) -> impl Future<Output = Result<Value>> + Send;
    fn set_signature(
        &self,
        account: AccountId,
        input: SignatureInput,
    ) -> impl Future<Output = Result<Written>> + Send;

    fn snippets(&self) -> impl Future<Output = Result<Value>> + Send;
    fn change_snippet(&self, change: SnippetChange)
    -> impl Future<Output = Result<Written>> + Send;
}
