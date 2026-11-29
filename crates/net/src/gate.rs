//! One account's gate (Thunderbird's "line", docs/adr/0016 D4).
//!
//! The runners of an account (the sync, the reader, the queue, the calendar) share its token and
//! its quota. When one of them gets `Auth` or `Server { retry_after }`, only that runner repairs
//! it (a token refresh, a sleep) while it holds the gate; the others wait at the gate and then
//! try again with the repaired state. Without the gate, two runners that both hit a 401 refresh
//! the token twice, and the second refresh can make the first new token invalid.
//!
//! A runner takes a [`Pass`] before each request. After a failure it asks [`Gate::hold`] with
//! that pass: `Some` means no other runner repaired since the pass, so this runner repairs;
//! `None` means one did while this request was out, so the runner only tries again.
//!
//! A runner never calls `pass` or `hold` while it holds a [`Hold`]: the lock is not reentrant.
//! A `Hold` dropped before its repair ends (a cancelled refresh) still counts as a repair, so the
//! waiting runners try once more with the old state and the next failure repairs.

use tokio::sync::{Mutex, MutexGuard};

#[derive(Debug, Default)]
pub struct Gate {
    /// The repairs done so far.
    repairs: Mutex<u64>,
}

/// What a runner saw at the gate before its request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pass(u64);

/// The gate, held by the runner that repairs. Dropping it counts the repair and lets the others
/// through.
pub struct Hold<'a>(MutexGuard<'a, u64>);

impl Gate {
    /// Waits while another runner holds the gate.
    pub async fn pass(&self) -> Pass {
        Pass(*self.repairs.lock().await)
    }

    /// After a failure of the request made with `pass`: the gate if this runner must repair,
    /// `None` if another runner repaired since `pass`. Waits while another runner holds it.
    pub async fn hold(&self, pass: Pass) -> Option<Hold<'_>> {
        let repairs = self.repairs.lock().await;
        (*repairs == pass.0).then(|| Hold(repairs))
    }

    /// After a 401 on a request made with `pass`: drops the refused token only if no other
    /// runner repaired since `pass`, then runs `fetch` while holding the gate (if this runner
    /// is the one repairing) so new callers wait for the fresh token before going out.
    pub async fn refresh<T, F: std::future::Future<Output = T>>(
        &self,
        pass: Pass,
        invalidate: impl FnOnce(),
        fetch: impl FnOnce() -> F,
    ) -> T {
        let hold = self.hold(pass).await;
        if hold.is_some() {
            invalidate();
        }
        let fresh = fetch().await;
        drop(hold);
        fresh
    }
}

impl Drop for Hold<'_> {
    fn drop(&mut self) {
        *self.0 += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Duration;
    use tokio::time::Instant;

    #[tokio::test]
    async fn stale_pass_does_not_count_another_repair() {
        let gate = Gate::default();
        let old = gate.pass().await;
        drop(gate.hold(old).await.unwrap());
        let current = gate.pass().await;
        assert!(gate.hold(old).await.is_none());
        assert!(gate.hold(current).await.is_some());
    }

    /// A token source and a server: the server takes only the newest token, and a refresh takes
    /// a second.
    #[derive(Default)]
    struct Account {
        /// The token the source gives now.
        given: AtomicU32,
        /// The token the server takes; starts newer than the given one (it expired).
        valid: AtomicU32,
        refreshes: AtomicU32,
    }

    impl Account {
        fn expired() -> Self {
            Self {
                valid: AtomicU32::new(1),
                ..Self::default()
            }
        }

        async fn request(&self, token: u32) -> bool {
            tokio::time::sleep(Duration::from_millis(100)).await;
            token == self.valid.load(Ordering::SeqCst)
        }

        async fn refresh(&self) {
            self.refreshes.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_secs(1)).await;
            // A new token makes every older one invalid.
            let new = self.valid.fetch_add(1, Ordering::SeqCst) + 1;
            self.given.store(new, Ordering::SeqCst);
        }
    }

    /// One runner: a request, and on a 401 a refresh only if nobody refreshed meanwhile.
    async fn run(gate: &Gate, account: &Account) {
        for _ in 0..3 {
            let pass = gate.pass().await;
            let token = account.given.load(Ordering::SeqCst);
            if account.request(token).await {
                return;
            }
            if let Some(_hold) = gate.hold(pass).await {
                account.refresh().await;
            }
        }
        panic!("no valid token after three tries");
    }

    #[tokio::test(start_paused = true)]
    async fn two_runners_hitting_a_401_refresh_once() {
        let gate = Gate::default();
        let account = Account::expired();
        tokio::join!(run(&gate, &account), run(&gate, &account));
        assert_eq!(account.refreshes.load(Ordering::SeqCst), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_runner_waits_while_another_sleeps_on_a_throttle() {
        let gate = Gate::default();
        let start = Instant::now();
        let retry_after = Duration::from_secs(30);
        let throttled = async {
            let pass = gate.pass().await;
            let hold = gate.hold(pass).await.expect("the first failure repairs");
            tokio::time::sleep(retry_after).await;
            drop(hold);
        };
        let other = async {
            tokio::time::sleep(Duration::from_millis(10)).await;
            gate.pass().await;
            start.elapsed()
        };
        let ((), waited) = tokio::join!(throttled, other);
        assert_eq!(waited, retry_after);
    }

    #[tokio::test(start_paused = true)]
    async fn refresh_invalidates_once_and_holds_new_callers_until_published() {
        let gate = Gate::default();
        let invalidations = AtomicU32::new(0);
        let start = Instant::now();
        let pass_a = gate.pass().await;
        let pass_b = gate.pass().await;

        let a = gate.refresh(
            pass_a,
            || {
                invalidations.fetch_add(1, Ordering::SeqCst);
            },
            || async {
                tokio::time::sleep(Duration::from_secs(1)).await;
                "fresh"
            },
        );
        let b = gate.refresh(
            pass_b,
            || {
                invalidations.fetch_add(1, Ordering::SeqCst);
            },
            || async { "fresh" },
        );
        let newcomer = async {
            tokio::time::sleep(Duration::from_millis(10)).await;
            gate.pass().await;
            start.elapsed()
        };

        let (ta, tb, waited) = tokio::join!(a, b, newcomer);
        assert_eq!((ta, tb), ("fresh", "fresh"));
        assert_eq!(invalidations.load(Ordering::SeqCst), 1);
        assert_eq!(waited, Duration::from_secs(1));
    }
}
