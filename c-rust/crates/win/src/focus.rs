//! Fokus (pomodoro) on the bar's thread: started and stopped from Control Center, ticked once a
//! second by the bar's clock, shown as a countdown in the bar. Its Do Not Disturb changes and
//! phase-end toasts go to the slow worker (`Command::FocusPhase`).

use crate::system::Command;
use island_core::focus::{Change, Focus, Phase};
use island_core::settings::Settings;
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

thread_local! {
    static FOCUS: RefCell<Option<Focus>> = const { RefCell::new(None) };
    /// Started or stopped since the bar's last tick (its countdown appears or goes).
    static CHANGED: Cell<bool> = const { Cell::new(false) };
}

fn apply(c: Change, send: fn(Command)) {
    if c.dnd.is_some() || c.toast.is_some() {
        send(Command::FocusPhase { dnd: c.dnd, toast: c.toast });
    }
}

/// Starts a session, or stops the one running; `dnd` is Do Not Disturb now.
pub fn toggle(dnd: Option<bool>, send: fn(Command)) {
    let running = FOCUS.with(|f| f.borrow_mut().take());
    let change = match running {
        Some(f) => f.stop(),
        None => {
            let auto = Settings::load(&Settings::file(&island_core::paths::data_dir())).focus_dnd;
            let (f, c) = Focus::start(Instant::now(), auto, dnd);
            FOCUS.with(|cell| *cell.borrow_mut() = Some(f));
            c
        }
    };
    CHANGED.with(|c| c.set(true));
    apply(change, send);
}

/// From the bar's clock: moves to the next phase when one ends; true when the bar should redraw.
pub fn tick(dnd: Option<bool>, send: fn(Command)) -> bool {
    let (running, change) = FOCUS.with(|f| match f.borrow_mut().as_mut() {
        Some(f) => (true, f.tick(Instant::now(), dnd)),
        None => (false, None),
    });
    if let Some(c) = change {
        apply(c, send);
    }
    running | CHANGED.with(|c| c.replace(false))
}

/// The phase and what is left of it, while a session runs.
pub fn state() -> Option<(Phase, Duration)> {
    FOCUS.with(|f| f.borrow().as_ref().map(|f| (f.phase, f.left(Instant::now()))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refuse(c: Command) {
        panic!("unknown Do Not Disturb asks for nothing: {c:?}");
    }

    #[test]
    fn toggle_starts_and_stops_and_the_bar_redraws_once_after_the_stop() {
        toggle(None, refuse);
        assert_eq!(state().map(|s| s.0), Some(Phase::Work));
        assert!(tick(None, refuse));
        toggle(None, refuse);
        assert_eq!(state(), None);
        assert!(tick(None, refuse), "the countdown must go");
        assert!(!tick(None, refuse));
    }
}
