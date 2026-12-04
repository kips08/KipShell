//! Dock icon "attention" bounce: a gravity-like jump, a small rebound on landing, then a rest.

/// Duration of the main jump (up and down), seconds.
const JUMP_SECONDS: f32 = 0.5;
/// Duration of the landing rebound hop, seconds.
const REBOUND_SECONDS: f32 = 0.2;
/// Rebound peak as a fraction of the main jump's peak.
const REBOUND_HEIGHT: f32 = 0.2;
/// Rest at zero lift before the next cycle, seconds.
const REST_SECONDS: f32 = 0.4;

/// Seconds one bounce cycle lasts (jump + landing + rest).
pub const BOUNCE_CYCLE_SECONDS: f32 = JUMP_SECONDS + REBOUND_SECONDS + REST_SECONDS;

/// Ballistic arc over `0..=1`: zero at both ends, peak 1 at the middle, constant "gravity".
fn arc(u: f32) -> f32 {
    4.0 * u * (1.0 - u)
}

/// Lift 0..=1 (fraction of the max jump height) `t` seconds after the bouncing started; None once `cycles`
/// cycles are over (and for t < 0).
pub fn bounce(t: f32, cycles: u32) -> Option<f32> {
    if !(t >= 0.0) || t >= BOUNCE_CYCLE_SECONDS * cycles as f32 {
        return None; // also rejects NaN
    }
    let local = t % BOUNCE_CYCLE_SECONDS;
    let lift = if local < JUMP_SECONDS {
        arc(local / JUMP_SECONDS)
    } else if local < JUMP_SECONDS + REBOUND_SECONDS {
        REBOUND_HEIGHT * arc((local - JUMP_SECONDS) / REBOUND_SECONDS)
    } else {
        0.0
    };
    Some(lift.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples(cycles: u32) -> impl Iterator<Item = (f32, f32)> {
        let n = (BOUNCE_CYCLE_SECONDS * cycles as f32 * 1000.0) as u32;
        (0..n).filter_map(move |ms| {
            let t = ms as f32 / 1000.0;
            bounce(t, cycles).map(|v| (t, v))
        })
    }

    #[test]
    fn cycle_length_in_range() {
        assert!((0.9..=1.3).contains(&BOUNCE_CYCLE_SECONDS));
    }

    #[test]
    fn peak_reaches_one() {
        let peak = samples(1).map(|(_, v)| v).fold(0.0, f32::max);
        assert!((peak - 1.0).abs() < 0.01, "peak {peak}");
    }

    #[test]
    fn rebound_smaller_but_positive() {
        let rebound = samples(1)
            .filter(|(t, _)| *t >= JUMP_SECONDS)
            .map(|(_, v)| v)
            .fold(0.0, f32::max);
        assert!(rebound > 0.0 && rebound < 0.5, "rebound {rebound}");
    }

    #[test]
    fn rest_and_boundaries_are_zero() {
        assert_eq!(bounce(0.0, 2), Some(0.0));
        assert_eq!(bounce(BOUNCE_CYCLE_SECONDS, 2), Some(0.0));
        for (t, v) in samples(1) {
            if t >= JUMP_SECONDS + REBOUND_SECONDS + 0.001 {
                assert_eq!(v, 0.0, "t {t}");
            }
        }
    }

    #[test]
    fn none_outside_range() {
        assert_eq!(bounce(-0.01, 3), None);
        assert_eq!(bounce(0.0, 0), None);
        assert_eq!(bounce(BOUNCE_CYCLE_SECONDS * 3.0, 3), None);
        assert_eq!(bounce(f32::NAN, 3), None);
        assert!(bounce(BOUNCE_CYCLE_SECONDS * 3.0 - 0.01, 3).is_some());
    }

    #[test]
    fn continuous() {
        let mut prev = 0.0;
        for (t, v) in samples(3) {
            assert!((v - prev).abs() <= 0.1, "step at t {t}");
            prev = v;
        }
    }
}
