//! A fake provider quota for other crates' tests: a limit of units in any window of time, as
//! Google counts its per-user quotas ("units per minute per user").
//!
//! A fake server runs on its own thread and cannot see a test's paused tokio clock, so the
//! caller gives the time of each request in ms (Gmail's tests carry it in the token).

use std::time::Duration;

pub struct Ledger {
    limit: u64,
    window_ms: u64,
    /// (time in ms, units), by time.
    spent: Vec<(u64, u64)>,
    refused: u64,
}

impl Ledger {
    pub fn new(limit: u64, window: Duration) -> Self {
        Self {
            limit,
            window_ms: window.as_millis() as u64,
            spent: Vec::new(),
            refused: 0,
        }
    }

    /// Spends `units` at `at` ms unless a window that holds `at` would pass the limit.
    pub fn spend(&mut self, at: u64, units: u64) -> bool {
        let i = self.spent.partition_point(|&(t, _)| t <= at);
        self.spent.insert(i, (at, units));
        // Every window that holds the new request ends at it or at a later request.
        let over = self.spent[i..]
            .iter()
            .take_while(|&&(t, _)| t < at + self.window_ms)
            .any(|&(end, _)| self.window_before(end) > self.limit);
        if over {
            self.spent.remove(i);
            self.refused += 1;
        }
        !over
    }

    /// The requests refused so far.
    pub fn refused(&self) -> u64 {
        self.refused
    }

    /// The units spent so far.
    pub fn spent(&self) -> u64 {
        self.spent.iter().map(|&(_, units)| units).sum()
    }

    /// Units spent in the window that ends at `end`.
    fn window_before(&self, end: u64) -> u64 {
        let from = self
            .spent
            .partition_point(|&(t, _)| t + self.window_ms <= end);
        let to = self.spent.partition_point(|&(t, _)| t <= end);
        self.spent[from..to].iter().map(|&(_, units)| units).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ledger_refuses_the_unit_past_6000_in_any_minute() {
        let mut ledger = Ledger::new(6_000, Duration::from_secs(60));
        assert!(ledger.spend(1_000, 5_990));
        assert!(ledger.spend(30_000, 10));
        assert!(!ledger.spend(59_999, 1), "6,001 units in one minute");
        assert!(ledger.spend(61_000, 1), "the first request left the minute");
        // A request that arrives late still counts in the minutes after it.
        assert!(!ledger.spend(500, 1));
        assert_eq!(ledger.refused(), 2);
        assert_eq!(ledger.spent(), 6_001);
    }
}
