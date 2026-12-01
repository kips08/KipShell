//! Motion shared by the bar and the popovers: eased tweens, no bounce (the notification
//! banner's light spring is its own, in `banner`).

use std::time::{Duration, Instant};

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
/// A text field's caret: lit this long, then dark this long.
pub const BLINK_MS: u32 = 530;

static REDUCED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Windows' "Animation effects" is off: scale and slide motion stops, fades stay.
pub fn set_reduced(on: bool) {
    REDUCED.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// `v` (a scale, distance or duration) with full motion, `still` under reduced motion.
pub fn moving(v: f32, still: f32) -> f32 {
    if REDUCED.load(std::sync::atomic::Ordering::Relaxed) { still } else { v }
}

/// Whether the caret shows `since` the last keystroke (solid right after typing, then blinking).
pub fn caret_on(since: Duration) -> bool {
    since.as_millis() / u128::from(BLINK_MS) % 2 == 0
}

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

/// Page switch `t` s in: (outgoing alpha, incoming alpha). The outgoing page fades from `start`,
/// the alpha it had when the switch began (below 1 when it was still fading in itself).
pub fn crossfade(start: f32, t: f32) -> (f32, f32) {
    let u = linear(t / CROSSFADE);
    (start * (1.0 - u), u)
}

/// Popover (opacity, scale) `t` s after it began opening.
pub fn pop_open(t: f32) -> (f32, f32) {
    let o = ease_out_cubic(t / OPEN_FADE);
    let s = 0.94 + 0.06 * ease_out_quint(t / OPEN_SCALE);
    (o, if t >= OPEN_SCALE { 1.0 } else { s.min(1.0) })
}

/// How far into opening the popover is when it shows `opacity`: reopening while it fades out
/// carries on from what is on screen instead of starting from nothing.
pub fn open_time_for(opacity: f32) -> f32 {
    (1.0 - (1.0 - opacity.clamp(0.0, 1.0)).cbrt()) * OPEN_FADE
}

/// Popover (opacity, scale) `t` s after it began closing from `from`.
pub fn pop_close(t: f32, from: (f32, f32)) -> (f32, f32) {
    let u = ease_out_cubic(t / CLOSE);
    if t >= CLOSE {
        return (0.0, 0.97);
    }
    (from.0 * (1.0 - u), from.1 + (0.97 - from.1) * u)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduced_motion_keeps_values_still_but_full_motion_passes_them() {
        set_reduced(true);
        let still = (moving(0.94, 1.0), moving(10.0, 0.0), moving(TEXT_CHANGE, 0.0));
        set_reduced(false);
        assert_eq!(still, (1.0, 0.0, 0.0));
        assert_eq!(moving(0.94, 1.0), 0.94);
    }

    #[test]
    fn caret_is_solid_after_a_keystroke_then_blinks() {
        let ms = |m: u64| Duration::from_millis(m);
        assert!(caret_on(ms(0)) && caret_on(ms(u64::from(BLINK_MS) - 1)));
        assert!(!caret_on(ms(u64::from(BLINK_MS))));
        assert!(caret_on(ms(2 * u64::from(BLINK_MS) + 10)));
    }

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
    fn crossfade_starts_the_outgoing_page_where_it_was() {
        // Switched again while the last page was only half in: no jump to full alpha.
        assert_eq!(crossfade(0.5, 0.0), (0.5, 0.0));
        assert_eq!(crossfade(0.5, CROSSFADE), (0.0, 1.0));
        assert_eq!(crossfade(1.0, CROSSFADE / 2.0), (0.5, 0.5));
    }

    #[test]
    fn reopening_mid_close_starts_from_the_opacity_shown() {
        for o in [0.0, 0.3, 0.5, 0.9, 1.0] {
            assert!((pop_open(open_time_for(o)).0 - o).abs() < 1e-4, "{o}");
        }
    }

    #[test]
    fn pop_close_reaches_zero_at_018() {
        assert_eq!(pop_close(0.0, (1.0, 1.0)), (1.0, 1.0));
        assert_eq!(pop_close(CLOSE, (1.0, 1.0)), (0.0, 0.97));
        let (o, _) = pop_close(0.09, (0.5, 0.96));
        assert!(o < 0.5 && o > 0.0);
    }
}
