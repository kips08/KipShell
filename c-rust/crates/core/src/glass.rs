//! How much the glass dims what is behind it, so white text stays readable on bright backdrops.

/// What a panel is drawn on: live acrylic under it, a still capture of the screen, or a plain fill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlassMaterial {
    Live,
    Captured,
    Solid,
}

/// Glass `enabled` in Settings; Windows "Transparency effects" on; the acrylic accent API found.
pub fn material(enabled: bool, transparency: bool, accent: bool) -> GlassMaterial {
    match (enabled, transparency && accent) {
        (false, _) => GlassMaterial::Solid,
        (true, true) => GlassMaterial::Live,
        (true, false) => GlassMaterial::Captured,
    }
}

/// How bright the backdrop counts as (0..1): 0 at mean luminance <= 0.05, 1 at >= 0.6.
fn brightness(mean_luminance: f32) -> f32 {
    ((mean_luminance - 0.05) / (0.6 - 0.05)).clamp(0.0, 1.0)
}

/// The dim at the brightest backdrop: held low so the blur and vibrancy still show on light
/// wallpapers; the sheen and cards soften instead (`glass_white`).
const DIM_MAX: f32 = 0.68;
/// What the 0.6 secondary style is lifted to on the brightest backdrop (its 4.5:1 floor).
const SECONDARY_MAX: f32 = 0.82;

/// The dim alpha over a backdrop of mean luminance `mean_luminance` (0..1): 0.28 on dark
/// backdrops (<= 0.05), rising linearly to DIM_MAX on bright ones (>= 0.6).
pub fn glass_dim(mean_luminance: f32) -> f32 {
    0.28 + (DIM_MAX - 0.28) * brightness(mean_luminance)
}

/// How strong the white sheen and cards are on that glass (1 on dark, 0.2 on bright), so the
/// text keeps its contrast without dimming the glass to a grey slab.
pub fn glass_white(mean_luminance: f32) -> f32 {
    1.0 - 0.8 * brightness(mean_luminance)
}

/// Text drawn at `alpha` over that glass, lifted toward white as the backdrop brightens: the
/// 0.6 secondary style just to its 4.5:1 floor, everything scaled along one curve through 0 and
/// 1, so fades still reach 0 and placeholder or done text stays dimmer than titles.
pub fn text_alpha(alpha: f32, mean_luminance: f32) -> f32 {
    let floor = 0.6 + (SECONDARY_MAX - 0.6) * brightness(mean_luminance);
    if alpha <= 0.6 { alpha * floor / 0.6 } else { floor + (1.0 - floor) * (alpha - 0.6) / 0.4 }
}

/// The 1 px specular rim as (position, white alpha) stops from the top edge (0) to the bottom
/// (1): bright within `bend` (the corner radius over the height) so the curve seems to catch
/// light, faint down the sides, a smaller glint where light leaves at the bottom.
pub fn rim_stops(bend: f32) -> [(f32, f32); 5] {
    [(0.0, 0.75), (bend, 0.36), (0.5, 0.06), (1.0 - bend, 0.10), (1.0, 0.30)]
}

/// The refraction ring, a soft band just inside the rim, as stops along the diagonal from the
/// top-left corner (0) to the bottom-right (1): the light bent through the glass's curved edge,
/// strongest top-left, gone across the middle, a faint answer bottom-right.
pub fn ring_stops() -> [(f32, f32); 4] {
    [(0.0, 0.22), (0.35, 0.05), (0.6, 0.0), (1.0, 0.09)]
}

/// How strong the edge light is over a backdrop of `mean_luminance`: it softens less than the
/// sheen (`glass_white`), since on a bright page the rim is what still outlines the glass.
pub fn edge_strength(mean_luminance: f32) -> f32 {
    1.0 - 0.35 * brightness(mean_luminance)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn to_linear(c: f32) -> f32 {
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    }

    fn luminance(rgb: [f32; 3]) -> f32 {
        0.2126 * to_linear(rgb[0]) + 0.7152 * to_linear(rgb[1]) + 0.0722 * to_linear(rgb[2])
    }

    /// `top` at `alpha` over `under`, blended in sRGB like Direct2D does.
    fn over(top: [f32; 3], alpha: f32, under: [f32; 3]) -> [f32; 3] {
        [0, 1, 2].map(|i| top[i] * alpha + under[i] * (1.0 - alpha))
    }

    fn contrast(a: f32, b: f32) -> f32 {
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// The glass as the screen shows it over a grey `backdrop` (0..255): the dim, then the
    /// panel's top sheen (white 0.10) and a Control Center card (white 0.10), the worst stack.
    fn glass_over(backdrop: u8) -> [f32; 3] {
        let b = [backdrop as f32 / 255.0; 3];
        let dim = [18.0 / 255.0, 18.0 / 255.0, 22.0 / 255.0];
        // The capture is measured on gamma values (win glass::Shot::mean_luminance).
        let lum = backdrop as f32 / 255.0;
        let glass = over(dim, glass_dim(lum), b);
        let white = 0.10 * glass_white(lum);
        over([1.0; 3], white, over([1.0; 3], white, glass))
    }

    #[test]
    fn text_on_glass_reaches_4_5_to_1_on_every_backdrop() {
        // 0.92 to-do titles, 0.65 section headers, 0.6 subtitles and times.
        for alpha in [0.92, 0.65, 0.6] {
            for backdrop in 0..=255u8 {
                let glass = glass_over(backdrop);
                let text = over([1.0; 3], text_alpha(alpha, backdrop as f32 / 255.0), glass);
                let ratio = contrast(luminance(text), luminance(glass));
                assert!(ratio >= 4.5, "alpha {alpha} on backdrop {backdrop}: contrast {ratio}");
            }
        }
    }

    #[test]
    fn dark_backdrops_keep_the_light_dim_and_the_text_as_drawn() {
        assert_eq!(glass_dim(0.0), 0.28);
        assert_eq!(glass_dim(0.05), 0.28);
        assert!(glass_dim(1.0) <= 0.7, "bright glass must still show the backdrop");
        assert_eq!(text_alpha(0.6, 0.05), 0.6);
    }

    #[test]
    fn brighter_never_dims_less_and_lifted_text_keeps_its_order() {
        let steps: Vec<f32> = (0..=20).map(|i| glass_dim(i as f32 / 20.0)).collect();
        assert!(steps.windows(2).all(|w| w[1] >= w[0]), "{steps:?}");
        assert!(glass_dim(0.3) > glass_dim(0.05) && glass_dim(0.3) < glass_dim(0.6));
        let lifted: Vec<f32> = [0.4, 0.6, 0.65, 0.95].iter().map(|&a| text_alpha(a, 1.0)).collect();
        assert!(lifted.windows(2).all(|w| w[1] > w[0]) && lifted[3] <= 1.0, "{lifted:?}");
    }

    #[test]
    fn fades_still_reach_zero_on_bright_glass() {
        for lum in [0.0, 0.5, 1.0] {
            assert_eq!(text_alpha(0.0, lum), 0.0);
            assert!(text_alpha(0.1, lum) < 0.2, "lum {lum}");
        }
    }

    #[test]
    fn placeholder_and_done_text_stay_visibly_dimmer_on_bright_glass() {
        let open = text_alpha(0.92, 1.0);
        for dim in [0.4, 0.5, 0.55] {
            assert!(open - text_alpha(dim, 1.0) >= 0.2, "alpha {dim}: {} vs {open}", text_alpha(dim, 1.0));
        }
    }

    #[test]
    fn card_and_sheen_white_soften_on_bright_glass() {
        assert_eq!(glass_white(0.0), 1.0);
        assert!(glass_white(1.0) < 1.0 && glass_white(1.0) > 0.0);
    }

    #[test]
    fn rim_is_brightest_at_the_top_and_fades_down_the_sides() {
        let rim = rim_stops(0.1);
        let top = rim[0].1;
        assert!(rim.iter().all(|s| s.1 <= top), "{rim:?}");
        let side = rim.iter().find(|s| s.0 == 0.5).unwrap().1;
        assert!(side <= 0.1 && side < rim[4].1 && rim[4].1 < top, "sides faint, a smaller glint at the bottom: {rim:?}");
        assert!(rim.windows(2).all(|w| w[0].0 < w[1].0), "stops in order: {rim:?}");
    }

    #[test]
    fn refraction_ring_is_softer_than_the_rim_and_lit_top_left() {
        let (rim, ring) = (rim_stops(0.1), ring_stops());
        let max = |s: &[(f32, f32)]| s.iter().map(|s| s.1).fold(0.0, f32::max);
        assert!(max(&ring) < max(&rim) && max(&ring) > 0.0);
        assert_eq!(ring[0].1, max(&ring), "top-left catches the light");
        assert!(ring.iter().any(|s| s.1 == 0.0), "fades out between the corners");
        assert!(ring.windows(2).all(|w| w[0].0 < w[1].0), "stops in order: {ring:?}");
    }

    #[test]
    fn material_falls_back_in_order() {
        assert_eq!(material(true, true, true), GlassMaterial::Live);
        assert_eq!(material(true, false, true), GlassMaterial::Captured, "Windows transparency effects off");
        assert_eq!(material(true, true, false), GlassMaterial::Captured, "no accent API");
        assert_eq!(material(false, true, true), GlassMaterial::Solid);
    }

    #[test]
    fn edge_light_stays_visible_on_bright_glass() {
        assert_eq!(edge_strength(0.0), 1.0);
        assert!(edge_strength(1.0) >= 0.6, "the rim is what outlines glass on a white page");
        assert!(edge_strength(1.0) > glass_white(1.0));
    }
}
