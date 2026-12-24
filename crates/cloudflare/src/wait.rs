//! The waits of a set-up. Unlike a mail backend, which never sleeps, a set-up is finished only when
//! the mailbox works, and Cloudflare needs up to some minutes for that.

use std::time::Duration;

use tokio::time::{Instant, sleep};

/// Seconds between two looks: often at first, as most waits are short.
const DELAYS: [u32; 5] = [1, 2, 3, 5, 8];

/// How long a second is: a test fake has short ones.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Pace {
    pub second: Duration,
}

impl Pace {
    pub fn wait(self, seconds: u32) -> Wait {
        Wait {
            pace: self,
            until: Instant::now() + self.second * seconds,
            looks: 0,
        }
    }

    pub async fn sleep(self, seconds: u32) {
        sleep(self.second * seconds).await;
    }
}

pub(crate) struct Wait {
    pace: Pace,
    until: Instant,
    looks: usize,
}

impl Wait {
    /// Waits before the next look; false when the time is over.
    pub async fn again(&mut self) -> bool {
        if Instant::now() >= self.until {
            return false;
        }
        let delay = DELAYS[self.looks.min(DELAYS.len() - 1)];
        self.looks += 1;
        sleep(self.pace.second * delay).await;
        true
    }
}
