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
    /// The Date of the mail the engine writes, in Unix seconds; 0 for the time it is written.
    mail_date: Arc<AtomicI64>,
}

impl Clock {
    pub fn new() -> Self {
        Self {
            start: SystemTime::now(),
            tokio: tokio::time::Instant::now(),
            advanced_ms: Arc::default(),
            mail_date: Arc::default(),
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

    /// The Date header of mail written at the wall time `now_ms`, in Unix seconds: that time, or
    /// the one [`Clock::date_mail_at`] set. The demo shows its mail at a fixed time, and a message
    /// sent there is dated in its world; send times and back-off stay on wall time.
    pub fn mail_date(&self, now_ms: i64) -> i64 {
        match self.mail_date.load(Ordering::Relaxed) {
            0 => now_ms / 1000,
            fixed => fixed,
        }
    }

    /// The wall time in the world of the mail, in ms: how old a Message is counts from here.
    pub fn mail_now_ms(&self) -> i64 {
        match self.mail_date.load(Ordering::Relaxed) {
            0 => self.now_ms(),
            fixed => fixed.saturating_mul(1000),
        }
    }

    /// Dates the mail that this clock and its clones write at `secs` (Unix seconds).
    pub fn date_mail_at(&self, secs: i64) {
        self.mail_date.store(secs, Ordering::Relaxed);
    }

    /// The tokio instant of the wall time `at_ms` (now, when it is in the past).
    pub fn instant(&self, at_ms: i64) -> tokio::time::Instant {
        let wait = u64::try_from(at_ms - self.now_ms()).unwrap_or(0);
        tokio::time::Instant::now() + Duration::from_millis(wait)
    }
}

/// When the loop of an Account tries again after a failure.
#[derive(Debug, Default)]
pub struct Tries {
    backoff: Backoff,
    due: Option<tokio::time::Instant>,
}

impl Tries {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// The time of the next try, after one that failed. A try that came before its time (the person
    /// did something) keeps that time: only a try that was due makes the wait longer. A server that
    /// asks for a wait gets it.
    pub fn next(&mut self, retry_after: Option<u64>) -> tokio::time::Instant {
        let now = tokio::time::Instant::now();
        let next = match (self.due, retry_after) {
            (Some(due), None) if now < due => due,
            // Its own back-off: this try does not count.
            (Some(due), Some(_)) if now < due => now + Backoff::default().next(retry_after),
            _ => now + self.backoff.next(retry_after),
        };
        self.due = Some(next);
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A busy server asks for 5 s at each try, and the person does something six times: the next
    /// failure waits as after one try, not as after seven.
    #[tokio::test(start_paused = true)]
    async fn a_try_before_its_time_does_not_count() {
        let mut tries = Tries::default();
        let start = tokio::time::Instant::now();
        let second = Duration::from_secs(1);
        for n in 0..7 {
            assert_eq!(tries.next(Some(5)), start + second * (n + 5));
            tokio::time::advance(second).await;
        }
        tokio::time::advance(second * 5).await;
        let now = tokio::time::Instant::now();
        let due = tries.next(None);
        assert!(due - now <= second * 10, "{:?}", due - now);
        assert_eq!(tries.next(None), due);
    }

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

    #[test]
    fn mail_is_dated_now_unless_a_date_is_set_for_every_clone() {
        let clock = Clock::new();
        let copy = clock.clone();
        assert_eq!(copy.mail_date(1_800_000_123_456), 1_800_000_123);
        clock.date_mail_at(1_794_304_800);
        assert_eq!(copy.mail_date(1_800_000_123_456), 1_794_304_800);
        assert_eq!(copy.mail_now_ms(), 1_794_304_800_000);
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
