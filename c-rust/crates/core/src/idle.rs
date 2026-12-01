//! When to hand the process's pages back to Windows: once per quiet stretch, never while anything is open.

use std::time::{Duration, Instant};

/// How long nothing may be open before the working set is trimmed.
pub const QUIET: Duration = Duration::from_secs(15);
/// The first trim after startup (startup touches many pages once).
pub const STARTUP: Duration = Duration::from_secs(30);

/// Tracks one idle period at a time.
pub struct IdleTrim {
    /// When the current idle period began (None while something is open).
    since: Option<Instant>,
    /// This idle period was already trimmed.
    done: bool,
}

impl IdleTrim {
    /// Counts as idle from `STARTUP - QUIET` after `now`, so the first trim comes `STARTUP` in.
    pub fn new(now: Instant) -> Self {
        Self { since: Some(now + (STARTUP - QUIET)), done: false }
    }

    /// Called regularly with whether a popover or window is open; true once per idle period, `QUIET` in.
    pub fn poll(&mut self, busy: bool, now: Instant) -> bool {
        if busy {
            *self = Self { since: None, done: false };
            return false;
        }
        let since = *self.since.get_or_insert(now);
        if self.done || now < since + QUIET {
            return false;
        }
        self.done = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_trim_comes_at_startup_delay() {
        let t0 = Instant::now();
        let mut t = IdleTrim::new(t0);
        assert!(!t.poll(false, t0 + STARTUP - Duration::from_secs(1)));
        assert!(t.poll(false, t0 + STARTUP));
        assert!(!t.poll(false, t0 + STARTUP + Duration::from_secs(60)), "once per idle period");
    }

    #[test]
    fn opening_something_cancels_and_closing_restarts_the_wait() {
        let t0 = Instant::now();
        let mut t = IdleTrim::new(t0);
        assert!(!t.poll(true, t0 + STARTUP));
        let closed = t0 + Duration::from_secs(100);
        assert!(!t.poll(false, closed));
        assert!(!t.poll(false, closed + QUIET - Duration::from_millis(1)));
        assert!(t.poll(false, closed + QUIET));
    }

    #[test]
    fn a_new_idle_period_trims_again() {
        let t0 = Instant::now();
        let mut t = IdleTrim::new(t0);
        assert!(t.poll(false, t0 + STARTUP));
        let open = t0 + Duration::from_secs(40);
        assert!(!t.poll(true, open));
        assert!(!t.poll(false, open + Duration::from_secs(1)));
        assert!(t.poll(false, open + Duration::from_secs(1) + QUIET));
    }

    #[test]
    fn never_while_busy() {
        let t0 = Instant::now();
        let mut t = IdleTrim::new(t0);
        assert!(!t.poll(true, t0 + Duration::from_secs(3600)));
    }
}
