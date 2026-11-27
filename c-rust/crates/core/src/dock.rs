//! Dock geometry and motion, matching the Windhawk mod's values (see the Stage 1B plan).

/// Shelf size in DIP for a given icon size and maximum corner radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DockMetrics {
    pub pad_top: f32,
    pub pad_side: f32,
    pub pad_bottom: f32,
    pub dot_room: f32,
    pub height: f32,
    pub radius: f32,
}

pub fn metrics(icon: f32, corner_radius: f32) -> DockMetrics {
    let f = icon / 46.0;
    let (pad_top, pad_bottom, dot_room) = (12.0 * f, 9.0 * f, 7.0);
    let height = pad_top + icon + dot_room + pad_bottom;
    let r = corner_radius.min(height / 2.0);
    // Side padding keeps the icon clear of the rounded corner.
    let curve = r - (r * r - (r - pad_top).powi(2)).max(0.0).sqrt() + pad_top;
    DockMetrics { pad_top, pad_side: (10.0 * f).max(curve), pad_bottom, dot_room, height, radius: r }
}

/// Target magnification per icon from the cursor (DIP), measured from each icon's resting centre.
pub fn magnify(rest_centers: &[f32], cursor_x: Option<f32>, max_scale: f32, range: f32) -> Vec<f32> {
    rest_centers
        .iter()
        .map(|&c| match cursor_x {
            Some(x) if (x - c).abs() < range => {
                1.0 + (max_scale - 1.0) * (0.5 + 0.5 * (std::f32::consts::PI * (x - c).abs() / range).cos())
            }
            _ => 1.0,
        })
        .collect()
}

/// Smooths one value toward its target, snapping when within 0.002.
pub fn follow(current: f32, target: f32, dt: f32) -> f32 {
    let next = current + (target - current) * (1.0 - (-18.0 * dt).exp());
    if (target - next).abs() < 0.002 { target } else { next }
}

/// Centres after magnification: neighbours move outward, the row widens on both sides.
pub fn layout(rest_centers: &[f32], icon: f32, scales: &[f32]) -> Vec<f32> {
    let extra: Vec<f32> = scales.iter().map(|s| icon * (s - 1.0)).collect();
    let half_total = extra.iter().sum::<f32>() / 2.0;
    let mut before = 0.0;
    rest_centers
        .iter()
        .zip(&extra)
        .map(|(&c, &e)| {
            let x = c + before + e / 2.0 - half_total;
            before += e;
            x
        })
        .collect()
}

pub const BOUNCE_HOP_SECONDS: f32 = 0.336;
pub const BOUNCE_PAUSE_SECONDS: f32 = 0.2;
pub const BOUNCE_GROUP_SECONDS: f32 = 3.0 * BOUNCE_HOP_SECONDS + BOUNCE_PAUSE_SECONDS;

/// Bounce lift 0..1 at `t` seconds since it started; None once `groups` groups are over.
pub fn bounce(t: f32, groups: u32) -> Option<f32> {
    if t < 0.0 || t >= groups as f32 * BOUNCE_GROUP_SECONDS {
        return None;
    }
    let in_group = t % BOUNCE_GROUP_SECONDS;
    let hop = (in_group / BOUNCE_HOP_SECONDS).floor();
    if hop >= 3.0 {
        return Some(0.0); // the pause between groups
    }
    let p = in_group / BOUNCE_HOP_SECONDS - hop;
    Some((1.0 - 0.18 * hop) * 4.0 * p * (1.0 - p))
}

/// The icon under `x`, given the centres and scales from `layout`/`magnify` (gaps count as no icon).
pub fn hit(centers: &[f32], scales: &[f32], icon: f32, x: f32) -> Option<usize> {
    centers.iter().zip(scales).position(|(c, s)| (x - c).abs() <= icon * s / 2.0)
}

/// The hover name label: `h` tall, `gap` above the icon's top, `pad` around the text,
/// centred on the icon and slid inside `0..win_w`. (left, top, right, bottom)
pub fn label_box(icon_center: f32, icon_top: f32, text_w: f32, win_w: f32, pad: f32, h: f32, gap: f32) -> (f32, f32, f32, f32) {
    let w = (text_w + 2.0 * pad).min(win_w);
    let left = (icon_center - w / 2.0).clamp(0.0, win_w - w);
    let bottom = icon_top - gap;
    (left, bottom - h, left + w, bottom)
}

/// Hide: cubic ease-in-out over u = 0..1 of the hide duration.
pub fn ease_in_out_cubic(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    if u < 0.5 {
        4.0 * u * u * u
    } else {
        1.0 - (-2.0 * u + 2.0).powi(3) / 2.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f32, b: f32, tol: f32) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn metrics_for_32px_icon_match_the_mod() {
        let m = metrics(32.0, 22.0);
        assert!(near(m.height, 53.6, 0.1), "{m:?}");
        assert!(near(m.pad_side, 13.1, 0.1), "{m:?}");
        assert_eq!(m.radius, 22.0);
    }

    #[test]
    fn magnify_peaks_under_the_cursor_and_fades_to_one_at_range() {
        let c = [0.0, 75.0, 150.0, 300.0];
        let s = magnify(&c, Some(0.0), 1.7, 150.0);
        assert!(near(s[0], 1.7, 1e-4));
        assert!(near(s[1], 1.35, 0.001));
        assert!(near(s[2], 1.0, 1e-4));
        assert_eq!(s[3], 1.0);
        assert!(magnify(&c, None, 1.7, 150.0).iter().all(|&v| v == 1.0));
    }

    #[test]
    fn follow_moves_part_way_and_snaps_when_close() {
        let v = follow(1.0, 1.7, 0.016);
        assert!(v > 1.0 && v < 1.7);
        assert_eq!(follow(1.699, 1.7, 0.016), 1.7);
    }

    #[test]
    fn layout_without_magnification_keeps_rest_centres() {
        let c = [10.0, 50.0, 90.0];
        assert_eq!(layout(&c, 32.0, &[1.0; 3]), c.to_vec());
    }

    #[test]
    fn layout_pushes_neighbours_out_symmetrically() {
        let c = [10.0, 50.0, 90.0];
        let out = layout(&c, 32.0, &[1.0, 1.7, 1.0]);
        assert!(near(out[0], 10.0 - 11.2, 1e-3), "{out:?}");
        assert!(near(out[1], 50.0, 1e-3), "{out:?}");
        assert!(near(out[2], 90.0 + 11.2, 1e-3), "{out:?}");
    }

    #[test]
    fn hit_finds_the_icon_under_x_and_not_the_gap() {
        let c = [16.0, 56.0];
        assert_eq!(hit(&c, &[1.0, 1.0], 32.0, 1.0), Some(0));
        assert_eq!(hit(&c, &[1.0, 1.0], 32.0, 36.0), None);
        assert_eq!(hit(&c, &[1.0, 1.7], 32.0, 36.0), Some(1));
    }

    #[test]
    fn label_box_centres_and_clamps() {
        // Centred above the icon: text 60 + pad 10 each side, 22 tall, 6 above the icon top.
        assert_eq!(label_box(500.0, 100.0, 60.0, 1000.0, 10.0, 22.0, 6.0), (460.0, 72.0, 540.0, 94.0));
        // Near the left and right edges it slides inside the window.
        assert_eq!(label_box(10.0, 100.0, 60.0, 1000.0, 10.0, 22.0, 6.0).0, 0.0);
        assert_eq!(label_box(995.0, 100.0, 60.0, 1000.0, 10.0, 22.0, 6.0).2, 1000.0);
    }

    #[test]
    fn easings_start_at_zero_and_end_at_one() {
        assert_eq!(ease_in_out_cubic(0.0), 0.0);
        assert_eq!(ease_in_out_cubic(1.0), 1.0);
        assert_eq!(ease_in_out_cubic(2.0), 1.0);
        assert!(near(ease_in_out_cubic(0.5), 0.5, 1e-6));
    }

    #[test]
    fn bounce_runs_three_shrinking_hops_per_group_then_stops() {
        let h = BOUNCE_HOP_SECONDS;
        assert!(near(bounce(0.5 * h, 1).unwrap(), 1.0, 1e-4));
        assert!(near(bounce(1.5 * h, 1).unwrap(), 0.82, 1e-4));
        assert!(near(bounce(2.5 * h, 1).unwrap(), 0.64, 1e-4));
        assert_eq!(bounce(3.0 * h + 0.1, 1), Some(0.0));
        assert!(near(bounce(BOUNCE_GROUP_SECONDS + 0.5 * h, 2).unwrap(), 1.0, 1e-4));
        assert_eq!(bounce(2.0 * BOUNCE_GROUP_SECONDS + 0.01, 2), None);
    }
}
