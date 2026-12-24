//! The back-off between tries, for `Offline` and `Server` errors.

use std::time::Duration;

/// The first wait after a failure, and the longest.
const FIRST_WAIT: Duration = Duration::from_secs(5);
const MAX_WAIT: Duration = Duration::from_secs(5 * 60);
/// The longest `retry_after` a client obeys, as a wait or as a hold on the account's lanes.
pub(crate) const MAX_RETRY_AFTER: u64 = 60 * 60;

/// Exponential back-off with jitter.
#[derive(Debug, Default)]
pub struct Backoff {
    failures: u32,
}

impl Backoff {
    pub fn reset(&mut self) {
        self.failures = 0;
    }

    /// The wait before the next try: the server's `retry_after` when it gave one above 0, else 5 s
    /// doubled per failure up to 5 min. Half of the wait is random, so many clients that lost
    /// the network together do not come back together.
    pub fn next(&mut self, retry_after: Option<u64>) -> Duration {
        let wait = FIRST_WAIT
            .saturating_mul(1 << self.failures.min(16))
            .min(MAX_WAIT);
        self.failures = self.failures.saturating_add(1);
        match retry_after.filter(|secs| *secs > 0) {
            Some(secs) => Duration::from_secs(secs.min(MAX_RETRY_AFTER)),
            None => {
                let half = wait.as_millis() as u64 / 2;
                Duration::from_millis(half + fastrand::u64(0..=half))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_with_jitter_up_to_the_cap() {
        let mut b = Backoff::default();
        for expected in [5, 10, 20, 40, 80, 160, 300, 300, 300] {
            let wait = b.next(None);
            let full = Duration::from_secs(expected);
            assert!(wait >= full / 2 && wait <= full, "{wait:?} for {full:?}");
        }
        b.reset();
        assert!(b.next(None) <= FIRST_WAIT);
    }

    #[test]
    fn backoff_obeys_retry_after_with_a_cap() {
        let mut b = Backoff::default();
        assert_eq!(b.next(Some(120)), Duration::from_secs(120));
        assert_eq!(
            b.next(Some(1_000_000)),
            Duration::from_secs(MAX_RETRY_AFTER)
        );
    }

    #[test]
    fn a_retry_after_of_zero_is_no_wait_to_obey() {
        let mut b = Backoff::default();
        assert!(b.next(Some(0)) >= FIRST_WAIT / 2);
        assert!(b.next(Some(0)) >= FIRST_WAIT);
    }
}
