//! Fokus (pomodoro): 25 minutes of work, 5 of rest, round and round until stopped. Optionally
//! Do Not Disturb during the work phases, giving back the owner's own setting after each one.

use std::time::{Duration, Instant};

pub const WORK: Duration = Duration::from_secs(25 * 60);
pub const REST: Duration = Duration::from_secs(5 * 60);
/// settings.json key: true while Fokus has Do Not Disturb on that the owner had off, so a
/// KipShell that quit mid-session turns it off at its next start.
pub const DND_OWED: &str = "focus.dndOwed";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Work,
    Rest,
}

/// What the shell does at a change: the Do Not Disturb to set (None: leave it) and a toast.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Change {
    pub dnd: Option<bool>,
    pub toast: Option<(&'static str, &'static str)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Focus {
    pub phase: Phase,
    pub ends: Instant,
    auto_dnd: bool,
    /// We turned Do Not Disturb on for this work phase (it was off), so we turn it off after.
    turned_on: bool,
}

impl Focus {
    /// A work phase from `now`; `dnd` is Do Not Disturb now (None: unknown, left alone).
    pub fn start(now: Instant, auto_dnd: bool, dnd: Option<bool>) -> (Focus, Change) {
        let mut f = Focus { phase: Phase::Work, ends: now + WORK, auto_dnd, turned_on: false };
        let dnd = f.enter_work(dnd);
        (f, Change { dnd, toast: None })
    }

    fn enter_work(&mut self, dnd: Option<bool>) -> Option<bool> {
        self.turned_on = self.auto_dnd && dnd == Some(false);
        self.turned_on.then_some(true)
    }

    fn leave_work(&mut self) -> Option<bool> {
        std::mem::take(&mut self.turned_on).then_some(false)
    }

    /// At a phase's end: the next phase from `now` (a late tick, after sleep, starts it fresh)
    /// and what to do; None while the phase runs.
    pub fn tick(&mut self, now: Instant, dnd: Option<bool>) -> Option<Change> {
        if now < self.ends {
            return None;
        }
        Some(match self.phase {
            Phase::Work => {
                (self.phase, self.ends) = (Phase::Rest, now + REST);
                Change { dnd: self.leave_work(), toast: Some(("Waktunya istirahat", "Fokus 25 menit selesai. Istirahat 5 menit dulu.")) }
            }
            Phase::Rest => {
                (self.phase, self.ends) = (Phase::Work, now + WORK);
                Change { dnd: self.enter_work(dnd), toast: Some(("Kembali fokus", "Istirahat selesai. Fokus 25 menit lagi.")) }
            }
        })
    }

    /// Stopped by the owner: no toast, their Do Not Disturb back.
    pub fn stop(mut self) -> Change {
        Change { dnd: self.leave_work(), toast: None }
    }

    pub fn left(&self, now: Instant) -> Duration {
        self.ends.saturating_duration_since(now)
    }
}

/// "24:59": minutes and seconds left, rounded up so a fresh phase shows "25:00".
pub fn countdown(left: Duration) -> String {
    let secs = left.as_millis().div_ceil(1000) as u64;
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

pub fn phase_label(phase: Phase) -> &'static str {
    match phase {
        Phase::Work => "Fokus",
        Phase::Rest => "Istirahat",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mins(m: u64) -> Duration {
        Duration::from_secs(m * 60)
    }

    #[test]
    fn work_then_rest_then_work_with_a_toast_at_each_end() {
        let t0 = Instant::now();
        let (mut f, start) = Focus::start(t0, false, Some(false));
        assert_eq!(start, Change::default(), "no DND asked, no toast for the owner's own click");
        assert_eq!((f.phase, f.left(t0)), (Phase::Work, WORK));
        assert_eq!(f.tick(t0 + mins(24), Some(false)), None);
        let rest = f.tick(t0 + mins(25), Some(false)).expect("work ends");
        assert_eq!(rest.toast.map(|t| t.0), Some("Waktunya istirahat"));
        assert_eq!((f.phase, f.left(t0 + mins(25))), (Phase::Rest, REST));
        let work = f.tick(t0 + mins(30), Some(false)).expect("rest ends");
        assert_eq!(work.toast.map(|t| t.0), Some("Kembali fokus"));
        assert_eq!(f.phase, Phase::Work);
    }

    #[test]
    fn a_late_tick_starts_the_next_phase_fresh() {
        let t0 = Instant::now();
        let (mut f, _) = Focus::start(t0, false, None);
        let late = t0 + mins(90);
        assert!(f.tick(late, None).is_some());
        assert_eq!((f.phase, f.left(late)), (Phase::Rest, REST), "one change, not three, after a long sleep");
    }

    #[test]
    fn auto_dnd_turns_on_for_work_and_gives_back_off_after() {
        let t0 = Instant::now();
        let (mut f, start) = Focus::start(t0, true, Some(false));
        assert_eq!(start.dnd, Some(true));
        let rest = f.tick(t0 + WORK, Some(true)).unwrap();
        assert_eq!(rest.dnd, Some(false), "the owner had it off");
        let work = f.tick(t0 + WORK + REST, Some(false)).unwrap();
        assert_eq!(work.dnd, Some(true));
        assert_eq!(f.stop().dnd, Some(false), "stopping mid-work gives it back too");
    }

    #[test]
    fn auto_dnd_leaves_an_owner_who_had_it_on_or_unknown_alone() {
        let t0 = Instant::now();
        let (mut f, start) = Focus::start(t0, true, Some(true));
        assert_eq!(start.dnd, None);
        assert_eq!(f.tick(t0 + WORK, Some(true)).unwrap().dnd, None, "it was theirs: stays on");
        let (f, start) = Focus::start(t0, true, None);
        assert_eq!((start.dnd, f.stop().dnd), (None, None), "no DND service: never touched");
        let (f, _) = Focus::start(t0, false, Some(false));
        assert_eq!(f.stop(), Change::default());
    }

    #[test]
    fn stopping_during_rest_has_nothing_to_give_back() {
        let t0 = Instant::now();
        let (mut f, _) = Focus::start(t0, true, Some(false));
        f.tick(t0 + WORK, Some(true));
        assert_eq!(f.stop(), Change::default());
    }

    #[test]
    fn countdown_rounds_up_to_whole_seconds() {
        assert_eq!(countdown(WORK), "25:00");
        assert_eq!(countdown(Duration::from_millis(1_499_200)), "25:00");
        assert_eq!(countdown(Duration::from_secs(61)), "01:01");
        assert_eq!(countdown(Duration::from_millis(300)), "00:01");
        assert_eq!(countdown(Duration::ZERO), "00:00");
    }
}
