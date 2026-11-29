//! The contracts of the mail core (plan P5, docs/adr/0006): the domain model, the search query,
//! and the traits that storage and mail providers implement. Every P5 crate builds against these;
//! a change here is a CTO decision and needs an ADR note.
//!
//! - [`model`]: Accounts, Folders, Messages and Threads as Hyperbox stores them.
//! - [`query`]: the search and View query language (`from:lina is:unread flight`).
//! - [`store`]: the local database (`hyperbox-store`: rusqlite + FTS5).
//! - [`source`]: a mail provider (`hyperbox-gmail`, `hyperbox-imap`): reading and sending.
//! - [`session`]: the services of one Account that the sync engine runs.
//! - [`calendar`]: Calendars, Events and the event action queue (docs/adr/0011).
//! - [`error`]: the one error type that crosses crate lines.

pub mod calendar;
mod draft;
pub mod error;
pub mod model;
pub mod query;
pub mod session;
pub mod source;
pub mod store;

pub use error::{Blocked, Error, Result};

use std::future::Future;
use std::pin::Pin;

/// A boxed future that can move between threads, so traits with async methods stay usable as
/// `dyn` objects (the sync engine holds one `dyn MailSource` per Account).
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
