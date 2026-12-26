//! Errors of the copied Proton crypto helpers, mapped to the contract's errors.

use hyperbox_core::contract::Error as Contract;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub enum Error {
    Crypto(String),
    Srp(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Crypto(m) => write!(f, "{m}"),
            Error::Srp(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<Error> for Contract {
    fn from(err: Error) -> Self {
        match err {
            Error::Crypto(_) => {
                Contract::Rejected("Hyperbox could not decrypt or encrypt Proton data.".into())
            }
            Error::Srp(_) => Contract::Auth("Proton sign-in failed.".into()),
        }
    }
}
