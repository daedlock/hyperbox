//! Time for the engine: wall time for the Outbox (send times survive a restart), and the back-off
//! between tries.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub use hyperbox_net::Backoff;

/// Wall time in milliseconds since the Unix epoch.
///
/// It is `SystemTime::now()`, plus the distance that tokio's clock moved ahead of the real
/// clock. That distance is 0 in the app; in tests with a paused tokio clock, wall time moves with
/// `tokio::time::advance`, so a scheduled send can be tested without real sleeps. Tests with real
/// network I/O cannot pause tokio's clock; they move wall time with [`Clock::advance`]. The
/// clones of a clock move together.
#[derive(Debug, Clone)]
pub struct Clock {
    real: std::time::Instant,
    tokio: tokio::time::Instant,
    advanced_ms: Arc<AtomicI64>,
}

impl Clock {
    pub fn new() -> Self {
        Self {
            real: std::time::Instant::now(),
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
        let wall = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        let ahead =
            self.tokio.elapsed().as_millis() as i64 - self.real.elapsed().as_millis() as i64;
        wall + ahead.max(0) + self.advanced_ms.load(Ordering::Relaxed)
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
}
