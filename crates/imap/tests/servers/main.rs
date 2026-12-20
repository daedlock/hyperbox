//! `ImapSource` against fake IMAP and SMTP servers that the tests start in-process, over TLS
//! with a test certificate. No network, no real accounts.

mod connect;
mod hardening;
mod imap;
mod kept;
mod limits;
mod moves;
mod notify;
mod pin;
mod setup;
mod smtp;
mod watch;
