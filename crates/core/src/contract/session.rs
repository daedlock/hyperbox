//! The services of one Account that the sync engine runs (contract v14a, docs/adr/0016 D1).

use std::sync::Arc;

use super::calendar::CalendarSource;
use super::source::{MailSource, MailSubmission};

/// What an Account reads mail from, sends mail with, and reads its calendar from. The app
/// builds it from the Account record (`hyperbox-backends` from P-10a) and gives it to the sync
/// engine.
#[derive(Clone)]
pub struct Session {
    pub mail: Arc<dyn MailSource>,
    pub submit: Arc<dyn MailSubmission>,
    pub calendar: Option<Arc<dyn CalendarSource>>,
}

impl Session {
    /// One backend that reads and sends (the Gmail API, the demo), without a calendar.
    pub fn single<B: MailSource + MailSubmission + 'static>(backend: Arc<B>) -> Self {
        Self {
            mail: backend.clone(),
            submit: backend,
            calendar: None,
        }
    }
}
