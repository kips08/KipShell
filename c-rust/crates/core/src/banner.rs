//! The bar's notification banner (Dynamic Island style): which new notice to announce, and how
//! the pill springs open, holds and folds away.

/// A notice older than this when first read is not announced (read after sleep, or late).
pub const FRESH_SECS: i64 = 60;
/// Seconds the spring takes to settle; the pill is exactly full width after it.
pub const GROW: f32 = 0.5;
/// Seconds from the start until the pill begins to fold.
pub const HOLD: f32 = 4.0;
/// Seconds the fold takes.
pub const FOLD: f32 = 0.3;

/// The notice to announce, by id: the newest in `after` (id, unix seconds) that `before` did
/// not have and that arrived within FRESH_SECS of `unix`. None on the first read (`before`
/// None), while `quiet` (Do Not Disturb, or the panel that lists them is open).
pub fn fresh(before: Option<&[(u32, i64)]>, after: &[(u32, i64)], unix: i64, quiet: bool) -> Option<u32> {
    let before = before.filter(|_| !quiet)?;
    after
        .iter()
        .filter(|(id, time)| unix - time <= FRESH_SECS && !before.iter().any(|b| b.0 == *id))
        .max_by_key(|n| n.1)
        .map(|n| n.0)
}

/// (pill width 0..~1.04 of its full width, content alpha 0..1) `t` s after the banner began;
/// None once it has folded away.
pub fn phase(t: f32) -> Option<(f32, f32)> {
    use crate::motion::{ease_out_cubic, linear};
    if !(0.0..HOLD + FOLD).contains(&t) {
        return None;
    }
    if t >= HOLD {
        let u = (t - HOLD) / FOLD;
        return Some((1.0 - ease_out_cubic(u), 1.0 - linear(u / 0.6)));
    }
    let alpha = linear((t - 0.1) / 0.2);
    if t >= GROW {
        return Some((1.0, alpha));
    }
    // An underdamped spring (about 4% overshoot), settled to within 1% by GROW.
    let (omega, zeta) = (14.0f32, 0.72f32);
    let wd = omega * (1.0 - zeta * zeta).sqrt();
    let w = 1.0 - (-zeta * omega * t).exp() * ((wd * t).cos() + zeta * omega / wd * (wd * t).sin());
    Some((w, alpha))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn announces_the_newest_notice_that_was_not_there_before() {
        let before = [(1, 100)];
        assert_eq!(fresh(Some(&before), &[(3, 130), (2, 120), (1, 100)], 140, false), Some(3));
        assert_eq!(fresh(Some(&before), &[(1, 100)], 140, false), None, "nothing new");
        assert_eq!(fresh(Some(&[]), &[(2, 120)], 140, false), Some(2));
    }

    #[test]
    fn stays_silent_on_the_first_read_old_notices_and_while_quiet() {
        assert_eq!(fresh(None, &[(2, 120)], 140, false), None, "startup lists what was already there");
        assert_eq!(fresh(Some(&[]), &[(2, 10)], 140, false), None, "arrived long ago (read after sleep)");
        assert_eq!(fresh(Some(&[]), &[(2, 120)], 140, true), None, "Jangan Ganggu");
        assert_eq!(fresh(Some(&[]), &[(2, 10), (3, 130)], 140, false), Some(3));
    }

    #[test]
    fn pill_springs_open_with_a_small_overshoot_then_holds_full() {
        let (w0, a0) = phase(0.0).unwrap();
        assert!(w0 < 0.05 && a0 == 0.0);
        let peak = (1..50).map(|i| phase(i as f32 * GROW / 50.0).unwrap().0).fold(0.0, f32::max);
        assert!(peak > 1.0 && peak < 1.06, "a light spring: {peak}");
        assert_eq!(phase(GROW).unwrap(), (1.0, 1.0));
        assert_eq!(phase(HOLD - 0.01).unwrap(), (1.0, 1.0));
    }

    #[test]
    fn pill_folds_away_and_is_gone_after_the_fold() {
        let (w, a) = phase(HOLD + FOLD * 0.5).unwrap();
        assert!(w > 0.0 && w < 1.0 && a < 0.5, "{w} {a}");
        assert!(phase(HOLD + FOLD).is_none());
        assert!(phase(-0.1).is_none());
        // Width never jumps: small steps everywhere.
        let mut last = phase(0.0).unwrap().0;
        for i in 1..430 {
            let Some((w, a)) = phase(i as f32 * 0.01) else { break };
            assert!((w - last).abs() < 0.2 && (0.0..=1.0).contains(&a), "t {}: {last} -> {w}", i as f32 * 0.01);
            last = w;
        }
    }
}
