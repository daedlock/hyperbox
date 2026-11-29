//! Wall time for the sync: the age of a mailbox's last full check (`sync::FULL_CHECK_SECS`)
//! and the first day of the sync window. A test gives the source its own clock, so it can move
//! the time without real waits or edits of the cursor.

use std::time::{SystemTime, UNIX_EPOCH};

/// Wall time in Unix seconds. It can jump back (NTP) or forward (a suspend).
pub trait Clock: Send + Sync {
    fn now(&self) -> u64;
}

/// The system's wall time; the default of every [`ImapSource`](crate::ImapSource).
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
    }
}
