//! Test fakes that every backend's tests share (docs/adr/0016): fake IMAP and SMTP servers over
//! TLS with a test certificate, a fake Gmail API, a fake CalDAV world with its DNS and its
//! calendar-suite fixture, a fake Microsoft Graph calendar service and its mail service, a fake JMAP server, a fake Google Calendar, a
//! scripted `MailSource`, a `Store` that fails on purpose, an engine set up on them, and the
//! mail and calendar suites. No network, no real accounts: every address is example.com and
//! every secret is a test value.
//!
//! Use it only from `tests/`, never from `#[cfg(test)]` in a crate's `src`: a unit-test build is a
//! second copy of that crate, so its types would not match the ones this crate links.

pub mod caldav;
pub mod caldav_calendar;
pub mod calendar_suite;
pub mod engine;
pub mod gmail;
pub mod google_calendar;
pub mod graph;
pub mod graph_calendar;
pub mod graph_mail;
pub mod graph_series;
pub mod imap;
pub mod jmap;
pub mod mail;
pub mod servers;
pub mod smtp;
pub mod store;
pub mod suite;
pub mod tls;
