//! Time for the engine: wall time for the Outbox (send times survive a restart), and the back-off
//! between tries.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub use hyperbox_net::Backoff;

/// Wall time in milliseconds since the Unix epoch.
///
/// It is `SystemTime::now()`, or the wall time at the start plus the time tokio's clock moved,
/// when that is later. In the app tokio's clock is the real clock, so it is the system time; in
/// tests with a paused tokio clock, wall time moves with `tokio::time::advance`, so a scheduled
/// send can be tested without real sleeps. Tests with real network I/O cannot pause tokio's clock;
/// they move wall time with [`Clock::advance`]. The clones of a clock move together.
///
/// Both parts only go forward, so two calls never go back: the Outbox sends in `send_at` order,
/// and a time 1 ms back sent the second of two Messages first. A difference of two clocks read at
/// different moments (the system time less the real time since the start) went back by 1 ms.
#[derive(Debug, Clone)]
pub struct Clock {
    start: SystemTime,
    tokio: tokio::time::Instant,
    advanced_ms: Arc<AtomicI64>,
}

impl Clock {
    pub fn new() -> Self {
        Self {
            start: SystemTime::now(),
            tokio: tokio::time::Instant::now(),
            advanced_ms: Arc::default(),
        }
    }

    /// Moves wall time `by` ahead; monotonic time does not move.
    pub fn advance(&self, by: Duration) {
        let ms = i64::try_from(by.as_millis()).unwrap_or(i64::MAX);
        self.advanced_ms.fetch_add(ms, Ordering::Relaxed);
    }

    pub fn now_ms(&self) -> i64 {
        let wall = SystemTime::now().max(self.start + self.tokio.elapsed());
        let ms = wall
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        ms + self.advanced_ms.load(Ordering::Relaxed)
    }

    /// The tokio instant of the wall time `at_ms` (now, when it is in the past).
    pub fn instant(&self, at_ms: i64) -> tokio::time::Instant {
        let wait = u64::try_from(at_ms - self.now_ms()).unwrap_or(0);
        tokio::time::Instant::now() + Duration::from_millis(wait)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn wall_time_moves_with_the_paused_clock() {
        let clock = Clock::new();
        let start = clock.now_ms();
        tokio::time::advance(Duration::from_secs(3600)).await;
        let moved = clock.now_ms() - start;
        assert!((3_600_000..3_605_000).contains(&moved), "{moved}");
    }

    #[test]
    fn an_advance_moves_wall_time_for_every_clone() {
        let clock = Clock::new();
        let copy = clock.clone();
        let start = clock.now_ms();
        copy.advance(Duration::from_secs(86_400));
        let moved = clock.now_ms() - start;
        assert!((86_400_000..86_405_000).contains(&moved), "{moved}");
    }

    #[tokio::test(start_paused = true)]
    async fn wall_time_never_goes_back() {
        let clock = Clock::new();
        tokio::time::advance(Duration::from_secs(60)).await;
        let mut last = clock.now_ms();
        for _ in 0..200_000 {
            let now = clock.now_ms();
            assert!(now >= last, "{now} after {last}");
            last = now;
        }
    }
}
