//! Motion shared by the bar and the control panel: the mod's critically damped spring
//! (hover fades, panel growth) and the press "squish" on a clicked glyph.

use crate::bar::Spring;
use crate::dock::spring_out;
use std::time::Instant;

/// Hover pill fade: 0.2 s × 0.8 (animation speed 125 %).
pub const HOVER_SECONDS: f32 = 0.16;
pub const PRESS_DOWN: f32 = 0.072;
pub const PRESS_BACK: f32 = 0.336;

/// Critically damped spring towards `target`, integrated in 1/480 s steps like the mod so a
/// 16 ms frame stays stable. Returns false once settled (value is then exactly `target`).
pub fn settle(s: &mut Spring, target: f32, seconds: f32, dt: f32) -> bool {
    let steps = ((dt * 480.0).ceil() as u32).max(1);
    let h = dt / steps as f32;
    for _ in 0..steps {
        if !s.step(target, seconds, 1.0, h) {
            return false;
        }
    }
    true
}

pub fn ease_out_cubic(u: f32) -> f32 {
    1.0 - (1.0 - u.clamp(0.0, 1.0)).powi(3)
}

pub fn ease_out_quint(u: f32) -> f32 {
    1.0 - (1.0 - u.clamp(0.0, 1.0)).powi(5)
}

pub fn linear(u: f32) -> f32 {
    u.clamp(0.0, 1.0)
}

// The macOS-style timings (seconds) and hover alphas from the popover design.
pub const HOVER_FADE: f32 = 0.09;
pub const HOVER_ALPHA: f32 = 0.18;
pub const PRESS_ALPHA: f32 = 0.26;
pub const OPEN_FADE: f32 = 0.22;
pub const OPEN_SCALE: f32 = 0.32;
pub const CLOSE: f32 = 0.18;
pub const SWITCH: f32 = 0.2;
pub const CROSSFADE: f32 = 0.12;
pub const TEXT_CHANGE: f32 = 0.3;
pub const APPEAR: f32 = 0.25;
pub const DISAPPEAR: f32 = 0.2;

/// A value moving from `from` to `to` over `seconds` along `ease`; time-based, never overshoots.
#[derive(Clone, Copy, Debug)]
pub struct Tween {
    from: f32,
    to: f32,
    start: Instant,
    seconds: f32,
    ease: fn(f32) -> f32,
}

impl Tween {
    pub fn rest(v: f32) -> Tween {
        Tween { from: v, to: v, start: Instant::now(), seconds: 0.0, ease: linear }
    }

    pub fn target(&self) -> f32 {
        self.to
    }

    fn progress(&self, now: Instant) -> f32 {
        if self.seconds <= 0.0 {
            return 1.0;
        }
        (now.saturating_duration_since(self.start).as_secs_f32() / self.seconds).min(1.0)
    }

    pub fn value(&self, now: Instant) -> f32 {
        let u = self.progress(now);
        if u >= 1.0 {
            self.to
        } else {
            self.from + (self.to - self.from) * (self.ease)(u)
        }
    }

    pub fn done(&self, now: Instant) -> bool {
        self.progress(now) >= 1.0
    }

    /// Heads for `target` from wherever it is now; the same target keeps the running motion.
    pub fn to(&mut self, target: f32, seconds: f32, ease: fn(f32) -> f32, now: Instant) {
        if target == self.to {
            return;
        }
        *self = Tween { from: self.value(now), to: target, start: now, seconds, ease };
    }
}

/// Popover (opacity, scale) `t` s after it began opening.
pub fn pop_open(t: f32) -> (f32, f32) {
    let o = ease_out_cubic(t / OPEN_FADE);
    let s = 0.94 + 0.06 * ease_out_quint(t / OPEN_SCALE);
    (o, if t >= OPEN_SCALE { 1.0 } else { s.min(1.0) })
}

/// Popover (opacity, scale) `t` s after it began closing from `from`.
pub fn pop_close(t: f32, from: (f32, f32)) -> (f32, f32) {
    let u = ease_out_cubic(t / CLOSE);
    if t >= CLOSE {
        return (0.0, 0.97);
    }
    (from.0 * (1.0 - u), from.1 + (0.97 - from.1) * u)
}

/// How far a pressed glyph is pushed in (1 = fully) `since_down` s after the press, and
/// `since_up` s after the release; slightly negative while it springs back past rest.
/// The second value is false once the animation is over.
pub fn press_amount(since_down: f32, since_up: Option<f32>) -> (f32, bool) {
    match since_up {
        None => (ease_out_cubic(since_down / PRESS_DOWN), true),
        Some(up) => {
            let held = (since_down - up).max(0.0);
            let from = ease_out_cubic(held / PRESS_DOWN);
            let u = up / PRESS_BACK;
            if u >= 1.0 {
                return (0.0, false);
            }
            (from * (1.0 - spring_out(u)), true)
        }
    }
}

/// Glyph scale for a press amount.
pub fn press_scale(amount: f32) -> f32 {
    1.0 - 0.24 * amount.clamp(-0.3, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::time::{Duration, Instant};

    fn at(t0: Instant, s: f32) -> Instant {
        t0 + Duration::from_secs_f32(s)
    }

    #[test]
    fn tween_reaches_target_exactly_at_its_duration() {
        let t0 = Instant::now();
        let mut tw = Tween::rest(0.0);
        tw.to(1.0, 0.2, ease_out_cubic, t0);
        assert!(tw.value(at(t0, 0.1)) > 0.5 && tw.value(at(t0, 0.1)) < 1.0);
        assert!(!tw.done(at(t0, 0.19)));
        assert_eq!(tw.value(at(t0, 0.2)), 1.0);
        assert!(tw.done(at(t0, 0.2)));
    }

    #[test]
    fn retarget_starts_from_current_value() {
        let t0 = Instant::now();
        let mut tw = Tween::rest(0.0);
        tw.to(1.0, 0.2, linear, t0);
        let mid = at(t0, 0.1);
        let v = tw.value(mid);
        tw.to(0.0, 0.2, linear, mid);
        assert!((tw.value(mid) - v).abs() < 1e-5);
        assert_eq!(tw.value(at(t0, 0.3)), 0.0);
    }

    #[test]
    fn same_target_does_not_restart() {
        let t0 = Instant::now();
        let mut tw = Tween::rest(0.0);
        tw.to(1.0, 0.2, linear, t0);
        tw.to(1.0, 0.2, linear, at(t0, 0.1));
        assert_eq!(tw.value(at(t0, 0.2)), 1.0);
    }

    #[test]
    fn pop_open_ends_at_one_and_never_overshoots() {
        let (mut last_o, mut last_s) = (0.0f32, 0.0f32);
        for ms in 0..=400 {
            let (o, s) = pop_open(ms as f32 / 1000.0);
            assert!(o <= 1.0 && s <= 1.0, "overshoot at {ms}");
            assert!(o >= last_o && s >= last_s, "not monotonic at {ms}");
            (last_o, last_s) = (o, s);
        }
        assert_eq!(pop_open(0.0), (0.0, 0.94));
        assert_eq!(pop_open(OPEN_SCALE), (1.0, 1.0));
    }

    #[test]
    fn pop_close_reaches_zero_at_018() {
        assert_eq!(pop_close(0.0, (1.0, 1.0)), (1.0, 1.0));
        assert_eq!(pop_close(CLOSE, (1.0, 1.0)), (0.0, 0.97));
        let (o, _) = pop_close(0.09, (0.5, 0.96));
        assert!(o < 0.5 && o > 0.0);
    }

    #[test]
    fn critical_spring_reaches_target_without_overshoot() {
        let mut s = Spring::default();
        let mut t = 0.0;
        let mut max = 0.0f32;
        while settle(&mut s, 1.0, HOVER_SECONDS, 0.016) {
            max = max.max(s.value);
            t += 0.016;
            assert!(t < 1.0, "never settled");
        }
        assert_eq!(s.value, 1.0);
        assert!(max <= 1.0005, "overshot to {max}");
        assert!(t < 0.4, "too slow: {t}");
    }

    #[test]
    fn large_frames_stay_stable() {
        let mut s = Spring::default();
        settle(&mut s, 1.0, HOVER_SECONDS, 0.1);
        assert!(s.value > 0.5 && s.value <= 1.0);
    }

    #[test]
    fn press_pushes_in_then_springs_back_past_rest() {
        assert_eq!(press_amount(0.0, None).0, 0.0);
        assert!((press_amount(PRESS_DOWN, None).0 - 1.0).abs() < 1e-6);
        assert!((press_scale(1.0) - 0.76).abs() < 1e-6);
        // Released after a full press: goes below zero (scale above 1) before settling.
        let min = (1..100).map(|i| press_amount(PRESS_DOWN + i as f32 * 0.003, Some(i as f32 * 0.003)).0).fold(1.0f32, f32::min);
        assert!(min < 0.0 && min > -0.3, "min {min}");
        assert_eq!(press_amount(1.0, Some(PRESS_BACK)), (0.0, false));
    }
}
