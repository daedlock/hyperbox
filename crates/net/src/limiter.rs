//! A provider's per-account quota, kept on our side so a sync stays under it.
//!
//! A token bucket per account starts at [`Budget::rate`], halves its rate on every quota answer
//! (down to [`Budget::min_rate`]), and adds 10 % after each minute without one (up to the
//! rate), so an account with a lower quota than we planned for still converges. A request that
//! finds too few units waits for them, so parallel requests cannot pass the limit together. The
//! caller gives each request's cost in units from its provider's table.
//!
//! Three lanes share the bucket. A [`Lane::Now`] request (a body the reader waits for) spends at
//! once and waits only for units that are already spent; a [`Lane::Sync`] request spends only
//! when the units are there, so it yields to every `Now` request that comes while it waits (a
//! download ahead of need asks with [`Limiter::try_take`] and never waits, HB-150); a
//! [`Lane::Background`] request (an attachment downloaded ahead, HB-142) spends only when no
//! `Sync` request waits and half the burst stays in the bucket after it, so it never delays the
//! sync or a person.
//!
//! [`Limiter::throttle`] holds every lane until a time the server named (`Retry-After`): the
//! quota is the account's, so every request of the account waits, not only the one refused.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tokio::sync::Mutex;
use tokio::time::Instant;

/// A minute without a quota answer raises the rate again.
const RECOVERY: Duration = Duration::from_secs(60);
const MIN_WAIT: Duration = Duration::from_millis(1);

/// One provider's quota for one account, in the units of its cost table.
#[derive(Debug, Clone, Copy)]
pub struct Budget {
    /// Units per second at most.
    pub rate: f64,
    /// Units per second after repeated quota answers.
    pub min_rate: f64,
    /// Units that can be spent at once after a quiet time.
    pub burst: f64,
}

/// Who waits for a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lane {
    /// A person: goes before every `Sync` request that waits.
    Now,
    /// The sync, in the background.
    Sync,
    /// Below the sync: files downloaded ahead so they preview offline (attachments.md).
    Background,
}

pub struct Limiter {
    budget: Budget,
    bucket: Mutex<Bucket>,
    /// `Sync` requests that wait for units: `Background` requests wait behind them.
    sync_waiting: AtomicUsize,
}

struct Bucket {
    /// Units per second now.
    rate: f64,
    /// Units left; below zero while requests wait for units they already reserved.
    units: f64,
    at: Instant,
    /// The last change of `rate`.
    changed: Instant,
    /// No lane spends before this time.
    held_until: Instant,
}

/// Counts a waiting `Sync` request while it lives, also when its future is dropped mid-wait.
struct Waiting<'a>(&'a AtomicUsize);

impl<'a> Waiting<'a> {
    fn new(count: &'a AtomicUsize) -> Self {
        count.fetch_add(1, Ordering::SeqCst);
        Self(count)
    }
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Limiter {
    pub fn new(budget: Budget) -> Self {
        let now = Instant::now();
        Self {
            budget,
            bucket: Mutex::new(Bucket {
                rate: budget.rate,
                units: budget.burst,
                at: now,
                changed: now,
                held_until: now,
            }),
            sync_waiting: AtomicUsize::new(0),
        }
    }

    /// Waits until `units` are free in the lane's rule, then spends them.
    pub async fn take(&self, units: u32, lane: Lane) {
        let cost = f64::from(units);
        let mut waiting = None;
        loop {
            let wait = {
                let mut bucket = self.bucket.lock().await;
                self.refill(&mut bucket);
                let wait = match held(&bucket) {
                    Some(wait) => wait,
                    // Spends now, into debt: waits only for the units spent before it.
                    None if lane == Lane::Now => {
                        bucket.units -= cost;
                        if bucket.units >= 0.0 {
                            return;
                        }
                        let wait = Duration::from_secs_f64(-bucket.units / bucket.rate);
                        drop(bucket);
                        tokio::time::sleep(wait).await;
                        // The units are paid. A response from another request may have
                        // installed or extended a hold while this reservation slept.
                        loop {
                            let bucket = self.bucket.lock().await;
                            let Some(wait) = held(&bucket) else { return };
                            drop(bucket);
                            tokio::time::sleep(wait).await;
                        }
                    }
                    None => match self.spend_if_there(&mut bucket, cost, lane) {
                        None => return,
                        Some(wait) => wait,
                    },
                };
                if lane == Lane::Sync {
                    waiting.get_or_insert_with(|| Waiting::new(&self.sync_waiting));
                }
                wait
            };
            tokio::time::sleep(wait).await;
        }
    }

    /// Spends `units` of a `Sync` or `Background` lane only if its rule lets it spend them
    /// now; never waits. A download ahead of need asks this way, so it never holds a body that
    /// a person may open while it waits for units (HB-150).
    pub async fn try_take(&self, units: u32, lane: Lane) -> bool {
        let mut bucket = self.bucket.lock().await;
        self.refill(&mut bucket);
        held(&bucket).is_none()
            && self
                .spend_if_there(&mut bucket, f64::from(units), lane)
                .is_none()
    }

    /// Spends `units` now, also into debt, and never waits: for a cost known only after the
    /// request went out (the bytes of an IMAP answer). Later requests in every lane wait for
    /// the debt; a `take` of 0 units waits only for it.
    pub async fn spend(&self, units: u32) {
        let mut bucket = self.bucket.lock().await;
        self.refill(&mut bucket);
        bucket.units -= f64::from(units);
    }

    /// The provider answered "quota exceeded": halve the rate and spend nothing that is saved
    /// up.
    pub async fn slow_down(&self) {
        let mut bucket = self.bucket.lock().await;
        bucket.rate = (bucket.rate / 2.0).max(self.budget.min_rate);
        bucket.units = bucket.units.min(0.0);
        bucket.changed = Instant::now();
    }

    /// Holds every lane until `until`. A hold that ends later already stays.
    pub async fn throttle(&self, until: Instant) {
        let mut bucket = self.bucket.lock().await;
        bucket.held_until = bucket.held_until.max(until);
    }

    /// Spends the units if the lane's rule allows it now (None), or says how long to wait.
    fn spend_if_there(&self, bucket: &mut Bucket, cost: f64, lane: Lane) -> Option<Duration> {
        let burst = self.budget.burst;
        let need = match lane {
            // Spends only when the units are there; a cost above the burst needs a full bucket.
            Lane::Sync | Lane::Now => cost.min(burst),
            // Spends only when no sync waits and half the burst is left after it.
            Lane::Background => cost.min(burst / 2.0) + burst / 2.0,
        };
        let sync_waits = lane == Lane::Background && self.sync_waiting.load(Ordering::SeqCst) > 0;
        if !sync_waits && bucket.units >= need {
            bucket.units -= cost;
            return None;
        }
        // At least 1 ms: a wait that rounds to zero would never let time pass.
        let missing = (need - bucket.units).max(0.0);
        Some(Duration::from_secs_f64(missing / bucket.rate).max(MIN_WAIT))
    }

    /// Adds the units of the time since the last look, and raises the rate after a quiet
    /// minute.
    fn refill(&self, bucket: &mut Bucket) {
        let now = Instant::now();
        if bucket.rate < self.budget.rate && now.duration_since(bucket.changed) >= RECOVERY {
            bucket.rate = (bucket.rate * 1.1).min(self.budget.rate);
            bucket.changed = now;
        }
        let refill = now.duration_since(bucket.at).as_secs_f64() * bucket.rate;
        bucket.units = (bucket.units + refill).min(self.budget.burst);
        bucket.at = now;
    }

    #[cfg(test)]
    async fn rate(&self) -> f64 {
        self.bucket.lock().await.rate
    }
}

/// The time left in a throttle.
fn held(bucket: &Bucket) -> Option<Duration> {
    let now = Instant::now();
    (bucket.held_until > now).then(|| bucket.held_until - now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::StreamExt;

    /// Gmail's budget (`hyperbox-gmail` `quota.rs`): 80 % of 6,000 units a minute.
    const RATE: f64 = 80.0;
    const MIN_RATE: f64 = 20.0;
    const BURST: f64 = 100.0;

    fn limiter() -> Limiter {
        Limiter::new(Budget {
            rate: RATE,
            min_rate: MIN_RATE,
            burst: BURST,
        })
    }

    #[tokio::test(start_paused = true)]
    async fn a_reserved_now_request_observes_a_later_hold() {
        let limiter = limiter();
        let start = Instant::now();
        let install_hold = async {
            tokio::time::sleep(Duration::from_millis(10)).await;
            limiter.throttle(start + Duration::from_secs(30)).await;
        };
        tokio::join!(limiter.take(180, Lane::Now), install_hold);
        assert_eq!(start.elapsed(), Duration::from_secs(30));
    }

    #[tokio::test(start_paused = true)]
    async fn a_first_sync_never_spends_more_than_the_rate() {
        let limiter = limiter();
        let start = Instant::now();
        // Full message gets at full speed, 8 at a time as the first sync asks for them.
        let gets = 400;
        futures_util::stream::iter(0..gets)
            .for_each_concurrent(8, |_| limiter.take(60, Lane::Sync))
            .await;
        let spent = f64::from(gets * 60);
        let seconds = start.elapsed().as_secs_f64();
        // 15,000 units need (15,000 - burst) / rate seconds; Gmail allows 250 units per second.
        assert!(seconds >= (spent - BURST) / RATE - 0.01, "{seconds} s");
        assert!(
            spent / seconds <= 250.0,
            "{} units per second",
            spent / seconds
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_burst_goes_at_once_after_a_quiet_time() {
        let limiter = limiter();
        let start = Instant::now();
        for _ in 0..20 {
            limiter.take(5, Lane::Sync).await;
        }
        assert_eq!(start.elapsed(), Duration::ZERO);
    }

    #[tokio::test(start_paused = true)]
    async fn a_request_for_a_person_goes_before_the_sync_that_waits() {
        let limiter = limiter();
        let start = Instant::now();
        // The burst is spent: eight metadata gets wait for 160 units (2 s at the full rate).
        limiter.take(100, Lane::Sync).await;
        let sync = futures_util::stream::iter(0..8)
            .for_each_concurrent(8, |_| limiter.take(20, Lane::Sync));
        let body = async {
            // The reader opens a thread while the sync waits.
            tokio::time::sleep(Duration::from_millis(10)).await;
            limiter.take(60, Lane::Now).await;
            start.elapsed()
        };
        let (_, waited) = tokio::join!(sync, body);
        // 60 units at 80 per second after the 10 ms: not behind the 160 units of the sync.
        assert!(waited <= Duration::from_millis(760), "{waited:?}");
        // And the sync still keeps the rate.
        let spent = 100.0 + 8.0 * 20.0 + 60.0;
        let seconds = start.elapsed().as_secs_f64();
        assert!(seconds >= (spent - BURST) / RATE - 0.01, "{seconds} s");
    }

    #[tokio::test(start_paused = true)]
    async fn a_background_download_waits_behind_the_sync() {
        let limiter = limiter();
        let start = Instant::now();
        // The burst is spent; eight sync gets wait for their units.
        limiter.take(100, Lane::Sync).await;
        let sync = async {
            futures_util::stream::iter(0..8)
                .for_each_concurrent(8, |_| limiter.take(20, Lane::Sync))
                .await;
            start.elapsed()
        };
        let background = async {
            tokio::time::sleep(Duration::from_millis(10)).await;
            limiter.take(20, Lane::Background).await;
            start.elapsed()
        };
        let (synced, fetched) = tokio::join!(sync, background);
        assert!(fetched > synced, "background {fetched:?}, sync {synced:?}");
        // And it waited until half the burst was there again.
        assert!(
            fetched >= synced + Duration::from_millis(600),
            "{fetched:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_quota_answer_halves_the_rate_and_a_quiet_minute_raises_it() {
        let limiter = limiter();
        limiter.slow_down().await;
        assert_eq!(limiter.rate().await, RATE / 2.0);
        for _ in 0..4 {
            limiter.slow_down().await;
        }
        assert_eq!(limiter.rate().await, MIN_RATE);
        tokio::time::advance(RECOVERY).await;
        limiter.take(1, Lane::Sync).await;
        assert!((limiter.rate().await - MIN_RATE * 1.1).abs() < 1e-9);
    }

    #[tokio::test(start_paused = true)]
    async fn a_try_never_waits_and_gives_way_to_the_sync() {
        let limiter = limiter();
        // A first sync: 8 metadata gets at a time keep the bucket near empty for about 25 s.
        let sync = futures_util::stream::iter(0..100)
            .for_each_concurrent(8, |_| limiter.take(20, Lane::Sync));
        let ahead = async {
            tokio::time::sleep(Duration::from_secs(5)).await;
            let asked = Instant::now();
            let got = limiter.try_take(60, Lane::Sync).await;
            (got, asked.elapsed())
        };
        let ((), (got, waited)) = tokio::join!(sync, ahead);
        assert!(
            !got,
            "60 units are not there while the sync spends every 20"
        );
        assert_eq!(waited, Duration::ZERO);
        // After the sync the units are there again.
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert!(limiter.try_take(60, Lane::Sync).await);
    }

    /// Bytes counted after the answer: the next request of every lane waits until the debt
    /// is paid at the rate.
    #[tokio::test(start_paused = true)]
    async fn a_spent_debt_holds_the_next_request_of_every_lane() {
        let limiter = limiter();
        let start = Instant::now();
        limiter.spend(BURST as u32 + 160).await;
        assert_eq!(start.elapsed(), Duration::ZERO, "spend never waits");
        assert!(!limiter.try_take(0, Lane::Sync).await);
        limiter.take(0, Lane::Now).await;
        assert_eq!(start.elapsed(), Duration::from_secs(2));
        limiter.spend(80).await;
        limiter.take(0, Lane::Sync).await;
        assert_eq!(start.elapsed(), Duration::from_secs(3));
    }

    /// A 429 with `Retry-After: 30` on one request: the account's next requests in every lane
    /// wait those 30 s, with a full bucket, and a download ahead of need is refused meanwhile.
    #[tokio::test(start_paused = true)]
    async fn a_429_with_retry_after_holds_every_lane_for_that_long() {
        let limiter = limiter();
        let start = Instant::now();
        let retry_after = Duration::from_secs(30);
        limiter.throttle(start + retry_after).await;
        // A shorter hold that comes later does not end the first one early.
        limiter.throttle(start + Duration::from_secs(5)).await;
        assert!(!limiter.try_take(1, Lane::Sync).await);
        let limiter = &limiter;
        let lane = |lane| async move {
            limiter.take(1, lane).await;
            start.elapsed()
        };
        let (now, sync, background) =
            tokio::join!(lane(Lane::Now), lane(Lane::Sync), lane(Lane::Background));
        for (name, waited) in [("now", now), ("sync", sync), ("background", background)] {
            assert!(waited >= retry_after, "{name} went after {waited:?}");
            assert!(
                waited < retry_after + Duration::from_secs(1),
                "{name}: {waited:?}"
            );
        }
        assert!(limiter.try_take(1, Lane::Sync).await);
    }
}
