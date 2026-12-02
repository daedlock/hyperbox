//! Spell check for the composer, with no Qt: the Hunspell dictionaries installed on the system
//! and a bundled en_US one ([`dictionaries`]), the words of a draft that are checked ([`words`]),
//! a [`Checker`] that finds the misspelled ones paragraph by paragraph, and the person's own
//! word list ([`PersonalWords`]).
//!
//! Positions are in UTF-16 code units, as Qt's text positions are.

mod checker;
pub mod dictionaries;
mod personal;
pub mod words;

pub use checker::{Checker, Miss};
pub use dictionaries::Dictionary;
pub use personal::PersonalWords;

/// A dictionary that could not be read or parsed.
#[derive(Debug)]
pub struct Error(String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}
