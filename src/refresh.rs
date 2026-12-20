//! Slow, continuous republishing of the retained state.
//!
//! A client that subscribes gets every retained topic at once. Small clients can't take that
//! burst: ESPHome queues 32 inbound messages and drops the rest, so a value that rarely changes
//! (a shield face, the quantum destination, a quiet annunciator) stayed blank on a display until
//! it next changed. The bridge therefore also walks through the current state at a steady rate,
//! so every value reaches every subscriber within one pass, and never in a burst.

use std::time::Duration;

/// Picks which entries of the state to republish on each tick, at `rate` messages a second.
#[derive(Debug, Clone)]
pub struct Refresher {
    rate: u32,
    cursor: usize,
    /// Messages owed, in thousandths.
    budget: u64,
}

impl Refresher {
    /// A refresher sending `rate` messages a second; 0 turns it off.
    #[must_use]
    pub fn new(rate: u32) -> Self {
        Self {
            rate,
            cursor: 0,
            budget: 0,
        }
    }

    /// Whether it sends anything at all.
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.rate > 0
    }

    /// The indices (into a state of `len` entries) to republish after `elapsed`, continuing
    /// where the previous call stopped and wrapping around. A state that grew or shrank is fine:
    /// the cursor wraps.
    pub fn take(&mut self, len: usize, elapsed: Duration) -> Vec<usize> {
        if self.rate == 0 || len == 0 {
            return Vec::new();
        }
        let millis = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
        self.budget = self
            .budget
            .saturating_add(u64::from(self.rate).saturating_mul(millis));
        // Never more than one full pass at once, so a stalled loop can't cause a burst.
        let count = usize::try_from(self.budget / 1000).map_or(len, |c| c.min(len));
        self.budget %= 1000;
        let start = self.cursor % len;
        self.cursor = (start + count) % len;
        (0..count).map(|i| (start + i) % len).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICK: Duration = Duration::from_millis(100);

    #[test]
    fn off_sends_nothing() {
        let mut r = Refresher::new(0);
        assert!(!r.enabled());
        assert_eq!(r.take(10, Duration::from_secs(60)), Vec::<usize>::new());
    }

    #[test]
    fn ten_a_second_is_one_per_tick_and_wraps() {
        let mut r = Refresher::new(10);
        let taken: Vec<usize> = (0..5).flat_map(|_| r.take(3, TICK)).collect();
        assert_eq!(taken, vec![0, 1, 2, 0, 1]);
    }

    #[test]
    fn slow_rates_carry_the_remainder() {
        // 4 a second: 0.4 per tick, so 4 messages over 10 ticks.
        let mut r = Refresher::new(4);
        let total: usize = (0..10).map(|_| r.take(100, TICK).len()).sum();
        assert_eq!(total, 4);
    }

    #[test]
    fn a_stall_sends_at_most_one_pass() {
        let mut r = Refresher::new(10);
        let taken = r.take(5, Duration::from_secs(30));
        assert_eq!(taken, vec![0, 1, 2, 3, 4]);
    }

    #[test]
    fn a_shrinking_state_keeps_indices_in_range() {
        let mut r = Refresher::new(10);
        for _ in 0..7 {
            r.take(10, TICK);
        }
        let taken = r.take(3, Duration::from_millis(300));
        assert!(taken.iter().all(|&i| i < 3));
        assert_eq!(taken.len(), 3);
    }
}
