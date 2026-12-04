//! What the watchdog does when the island stops: restart it, wait out a cool-down after
//! too many crashes in a short time, and give up when that happens again.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// No answer to a ping for this long counts as a hang.
pub const HANG_TIMEOUT: Duration = Duration::from_secs(10);
/// More crashes than this within `CRASH_WINDOW` and the watchdog gives up.
pub const MAX_CRASHES: u32 = 3;
pub const CRASH_WINDOW: Duration = Duration::from_secs(5 * 60);
/// The first crash run waits this long and tries again; the second gives up.
pub const COOL_DOWN: Duration = Duration::from_secs(10 * 60);
pub const PING_INTERVAL: Duration = Duration::from_secs(2);
/// Until its first answer the island is still starting: at sign-in its start took over 10 s and
/// was killed as hung, flashing the Windows taskbar back (watchdog.log, 3 Dec 11:22).
pub const STARTUP_GRACE: Duration = Duration::from_secs(30);
/// This long without a crash and an earlier cool-down is forgotten: a bad run days later cools
/// down again instead of leaving the Windows taskbar until the next sign-in.
pub const CALM: Duration = Duration::from_secs(60 * 60);

/// How long to wait before opening `data.db` again after `attempt` (0-based) failed opens:
/// a brief lock at login clears fast, a lasting one is not hammered.
pub fn open_backoff(attempt: u32) -> Duration {
    Duration::from_secs(match attempt {
        0 => 2,
        1 => 10,
        2 => 30,
        _ => 60,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitKind {
    Clean,
    Crash,
    Hang,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Restart,
    /// Too many crashes: wait this long, then start it again (once, until a `CALM` stretch).
    CoolDown(Duration),
    GiveUp,
    Stop,
}

pub struct RestartPolicy {
    max_crashes: u32,
    window: Duration,
    crashes: VecDeque<Instant>,
    cooled: bool,
    last_crash: Option<Instant>,
}

impl RestartPolicy {
    pub fn new(max_crashes: u32, window: Duration) -> Self {
        RestartPolicy { max_crashes, window, crashes: VecDeque::new(), cooled: false, last_crash: None }
    }

    pub fn on_exit(&mut self, now: Instant, kind: ExitKind) -> Decision {
        if kind == ExitKind::Clean {
            return Decision::Stop;
        }
        if self.last_crash.is_some_and(|t| now.saturating_duration_since(t) > CALM) {
            self.cooled = false;
        }
        self.last_crash = Some(now);
        self.crashes.push_back(now);
        while self.crashes.front().is_some_and(|&t| now.duration_since(t) > self.window) {
            self.crashes.pop_front();
        }
        if self.crashes.len() as u32 <= self.max_crashes {
            Decision::Restart
        } else if self.cooled {
            Decision::GiveUp
        } else {
            self.cooled = true;
            self.crashes.clear();
            Decision::CoolDown(COOL_DOWN)
        }
    }
}

/// Tracks ping answers, ignoring time the watchdog itself was suspended (sleep).
pub struct HangClock {
    last_answer: Instant,
    last_tick: Instant,
    /// The first answer is still to come: `STARTUP_GRACE` applies instead of `HANG_TIMEOUT`.
    starting: bool,
}

impl HangClock {
    pub fn new(now: Instant) -> Self {
        HangClock { last_answer: now, last_tick: now, starting: false }
    }

    /// For an island just started: it gets `STARTUP_GRACE` to answer the first time.
    pub fn starting(now: Instant) -> Self {
        HangClock { starting: true, ..HangClock::new(now) }
    }

    /// True when this tick comes long after the last one: the PC slept.
    pub fn resumed(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.last_tick) > PING_INTERVAL * 3
    }

    pub fn answered(&mut self, now: Instant) {
        self.last_answer = now;
        self.last_tick = now;
        self.starting = false;
    }

    /// Records a ping without answer; true when the island counts as hung.
    pub fn missed(&mut self, now: Instant) -> bool {
        if self.resumed(now) {
            self.last_answer = now;
        }
        self.last_tick = now;
        now.saturating_duration_since(self.last_answer) >= if self.starting { STARTUP_GRACE } else { HANG_TIMEOUT }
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
    fn open_backoff_grows_then_holds() {
        let got: Vec<u64> = (0..6).map(|n| open_backoff(n).as_secs()).collect();
        assert_eq!(got, [2, 10, 30, 60, 60, 60]);
        assert_eq!(open_backoff(u32::MAX), secs(60));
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
        assert_eq!(p.on_exit(t0 + secs(40), ExitKind::Crash), Decision::CoolDown(COOL_DOWN));
    }

    #[test]
    fn a_second_crash_run_after_the_cool_down_gives_up() {
        let t0 = Instant::now();
        let mut p = policy();
        for i in 0..4 {
            p.on_exit(t0 + secs(i), ExitKind::Crash);
        }
        // Back after the cool-down with a fresh count: three more crashes still restart.
        let t1 = t0 + COOL_DOWN + secs(10);
        for i in 0..3 {
            assert_eq!(p.on_exit(t1 + secs(i), ExitKind::Crash), Decision::Restart);
        }
        assert_eq!(p.on_exit(t1 + secs(3), ExitKind::Crash), Decision::GiveUp);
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
        assert_eq!(p.on_exit(t0 + secs(3), ExitKind::Hang), Decision::CoolDown(COOL_DOWN));
    }

    fn tick(base: Instant, n: u64) -> Instant {
        base + secs(n)
    }

    #[test]
    fn missed_pings_hang_after_timeout() {
        let t0 = Instant::now();
        let mut c = HangClock::new(t0);
        for n in [2, 4, 6, 8] {
            assert!(!c.missed(tick(t0, n)), "hung too early at {n}s");
        }
        assert!(c.missed(tick(t0, 10)));
    }

    #[test]
    fn sleep_gap_is_not_a_hang() {
        let t0 = Instant::now();
        let mut c = HangClock::new(t0);
        c.answered(t0);
        assert!(!c.missed(tick(t0, 60)), "one miss after sleep must not kill");
        for n in [62, 64, 66, 68] {
            assert!(!c.missed(tick(t0, n)), "hung too early at {n}s");
        }
        assert!(c.missed(tick(t0, 70)));
    }

    #[test]
    fn answer_resets_the_clock() {
        let t0 = Instant::now();
        let mut c = HangClock::new(t0);
        for n in [2, 4, 6, 8] {
            c.missed(tick(t0, n));
        }
        c.answered(tick(t0, 9));
        assert!(!c.missed(tick(t0, 11)));
        assert!(!c.missed(tick(t0, 17)));
        assert!(c.missed(tick(t0, 19)));
    }

    #[test]
    fn startup_gets_a_longer_grace_before_the_first_answer() {
        let t0 = Instant::now();
        let mut c = HangClock::starting(t0);
        for n in (2..STARTUP_GRACE.as_secs()).step_by(2) {
            assert!(!c.missed(tick(t0, n)), "killed while still starting at {n}s");
        }
        assert!(c.missed(tick(t0, STARTUP_GRACE.as_secs())));
    }

    #[test]
    fn after_the_first_answer_the_normal_timeout_applies() {
        let t0 = Instant::now();
        let mut c = HangClock::starting(t0);
        c.answered(tick(t0, 4));
        for n in [6, 8, 10, 12] {
            assert!(!c.missed(tick(t0, n)), "hung too early at {n}s");
        }
        assert!(c.missed(tick(t0, 14)));
    }

    #[test]
    fn a_calm_hour_forgets_the_cool_down() {
        let t0 = Instant::now();
        let mut p = policy();
        for i in 0..4 {
            p.on_exit(t0 + secs(i), ExitKind::Crash);
        }
        // Long after: a new burst cools down again instead of giving up for good.
        let t1 = t0 + COOL_DOWN + CALM + secs(10);
        for i in 0..3 {
            assert_eq!(p.on_exit(t1 + secs(i), ExitKind::Crash), Decision::Restart);
        }
        assert_eq!(p.on_exit(t1 + secs(3), ExitKind::Crash), Decision::CoolDown(COOL_DOWN));
    }
}