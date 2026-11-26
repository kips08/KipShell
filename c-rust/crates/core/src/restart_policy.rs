//! What the watchdog does when the island stops: restart it, or give up after
//! too many crashes in a short time.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// No answer to a ping for this long counts as a hang.
pub const HANG_TIMEOUT: Duration = Duration::from_secs(10);
/// More crashes than this within `CRASH_WINDOW` and the watchdog gives up.
pub const MAX_CRASHES: u32 = 3;
pub const CRASH_WINDOW: Duration = Duration::from_secs(5 * 60);
pub const PING_INTERVAL: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitKind {
    Clean,
    Crash,
    Hang,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Restart,
    GiveUp,
    Stop,
}

pub struct RestartPolicy {
    max_crashes: u32,
    window: Duration,
    crashes: VecDeque<Instant>,
}

impl RestartPolicy {
    pub fn new(max_crashes: u32, window: Duration) -> Self {
        RestartPolicy { max_crashes, window, crashes: VecDeque::new() }
    }

    pub fn on_exit(&mut self, now: Instant, kind: ExitKind) -> Decision {
        if kind == ExitKind::Clean {
            return Decision::Stop;
        }
        self.crashes.push_back(now);
        while self.crashes.front().is_some_and(|&t| now.duration_since(t) > self.window) {
            self.crashes.pop_front();
        }
        if self.crashes.len() as u32 > self.max_crashes {
            Decision::GiveUp
        } else {
            Decision::Restart
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy() -> RestartPolicy {
        RestartPolicy::new(MAX_CRASHES, CRASH_WINDOW)
    }

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn clean_exit_stops() {
        assert_eq!(policy().on_exit(Instant::now(), ExitKind::Clean), Decision::Stop);
    }

    #[test]
    fn three_crashes_restart() {
        let t0 = Instant::now();
        let mut p = policy();
        for i in 0..3 {
            assert_eq!(p.on_exit(t0 + secs(i * 10), ExitKind::Crash), Decision::Restart);
        }
    }

    #[test]
    fn fourth_crash_within_window_gives_up() {
        let t0 = Instant::now();
        let mut p = policy();
        for i in 0..3 {
            p.on_exit(t0 + secs(i * 10), ExitKind::Crash);
        }
        assert_eq!(p.on_exit(t0 + secs(40), ExitKind::Crash), Decision::GiveUp);
    }

    #[test]
    fn old_crashes_expire() {
        let t0 = Instant::now();
        let mut p = policy();
        for i in 0..3 {
            p.on_exit(t0 + secs(i * 10), ExitKind::Crash);
        }
        assert_eq!(p.on_exit(t0 + secs(6 * 60), ExitKind::Crash), Decision::Restart);
    }

    #[test]
    fn hang_counts_as_crash() {
        let t0 = Instant::now();
        let mut p = policy();
        for i in 0..3 {
            p.on_exit(t0 + secs(i), ExitKind::Hang);
        }
        assert_eq!(p.on_exit(t0 + secs(3), ExitKind::Hang), Decision::GiveUp);
    }
}
