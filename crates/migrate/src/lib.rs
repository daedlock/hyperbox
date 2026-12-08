//! Finds the accounts of other mail apps on this computer (docs/adr/0027). No Qt, no store, no
//! network: the app shows what this crate finds, and the person signs in again in Hyperbox.
//!
//! ```text
//! Roots ──scan──▶ [FoundApp { app, profile, accounts: [FoundAccount], problems }]
//! ```
//!
//! The scan reads only the config files that hold the account settings (address, name, label,
//! servers, sign-in kind), read-only, and never a password, a token or a message. Every parser
//! takes untrusted bytes and never panics.

mod config;
mod found;
mod roots;
mod scan;

#[cfg(test)]
mod fuzz;

pub use found::{
    AccountKind, App, Check, FoundAccount, FoundApp, Install, ScanProblem, Server, SignIn,
};
pub use roots::{Os, Roots};
pub use scan::scan;
