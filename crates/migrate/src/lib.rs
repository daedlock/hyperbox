//! Import from and export to other mail apps (docs/adr/0027). No Qt, no store: the caller
//! puts what this crate reads into the store, and gives it what to write.
//!
//! ```text
//! Roots ──scan──▶ [FoundApp { accounts, local: [LocalStore], signatures }]
//! path ──LocalStore::from_path──▶ LocalStore
//! LocalStore ──count──▶ [Counts]          (one per folder, for progress and disk space)
//! LocalStore ──read(from: Position)──▶ Item, Item, … (each Item has the Position after it)
//! (folder, raw, flags) ──MboxWriter | MaildirWriter | EmlWriter──▶ files
//! ```
//!
//! Every file of another app is opened read-only, and nothing here locks, moves or writes it.
//! Every reader takes untrusted bytes: it never panics, and a message it cannot read is an
//! [`Item::Problem`] with its bytes. An error that can pass (a disk or network error) is an
//! [`Item::Stopped`]: the run pauses there and goes on from the same place.

pub mod accounts_list;
mod config;
mod found;
pub mod ics;
mod mail;
mod path_text;
pub mod readme;
mod roots;
mod run_state;
mod scan;
mod space;
mod tree;
pub mod vcard;
mod write;

#[cfg(test)]
mod fuzz;

pub use found::{
    AccountKind, App, FoundAccount, FoundApp, FoundSignature, Install, LocalFolder, LocalStore,
    MaildirFlavor, ScanProblem, Server, SignIn, StoreFormat,
};
pub use mail::{
    Counts, FromPathError, Item, MAX_MESSAGE, Position, ProblemReason, Reader, SourceMessage,
    UnsupportedFormat, count, read,
};
pub use roots::{Os, Roots};
pub use run_state::{
    Batch, NewProblem, NewSource, ProblemRow, Run, RunId, RunState, RunStatus, SourceId,
    SourceState, StateError, Total,
};
pub use scan::scan;
pub use space::free_space;
pub use write::{
    EmlWriter, MailWriter, MaildirWriter, MboxWriter, rename_new, sanitize as safe_name,
    write_new,
};

/// The names inside an "Export everything" folder. `readme::write` names them, so the export
/// must use these.
pub mod layout {
    /// The mail, one mbox file per folder (or a Maildir, or `.eml` folders).
    pub const MAIL: &str = "Mail";
    /// One `.ics` file per calendar.
    pub const CALENDARS: &str = "Calendars";
    pub const PEOPLE: &str = "People you mail.vcf";
    pub const ACCOUNTS: &str = "Accounts.txt";
    pub const README: &str = "README.txt";
}
