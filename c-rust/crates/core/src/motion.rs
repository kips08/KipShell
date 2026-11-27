//! Motion shared by the bar and the control panel: the mod's critically damped spring
//! (hover fades, panel growth) and the press "squish" on a clicked glyph.

use crate::bar::Spring;
use crate::dock::spring_out;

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
