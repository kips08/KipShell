//! How much the glass dims what is behind it, so white text stays readable on bright backdrops.

/// How bright the backdrop counts as (0..1): 0 at mean luminance <= 0.05, 1 at >= 0.6.
fn brightness(mean_luminance: f32) -> f32 {
    ((mean_luminance - 0.05) / (0.6 - 0.05)).clamp(0.0, 1.0)
}

/// The dim alpha over a backdrop of mean luminance `mean_luminance` (0..1): 0.28 on dark
/// backdrops (<= 0.05), rising linearly to 0.76 on bright ones (>= 0.6). Strong enough that
/// text stays >= 4.5:1 with the sheen and a card's white on top of the dim.
pub fn glass_dim(mean_luminance: f32) -> f32 {
    0.28 + (0.76 - 0.28) * brightness(mean_luminance)
}

/// Text drawn at `alpha` over that glass: secondary text is lifted toward white as the backdrop
/// brightens (0.6 -> 0.9 on white), so it stays readable and keeps its order under the titles.
pub fn text_alpha(alpha: f32, mean_luminance: f32) -> f32 {
    alpha + (1.0 - alpha) * 0.75 * brightness(mean_luminance)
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
        let glass = over(dim, glass_dim(backdrop as f32 / 255.0), b);
        over([1.0; 3], 0.10, over([1.0; 3], 0.10, glass))
    }

    #[test]
    fn text_on_glass_reaches_4_5_to_1_on_every_backdrop() {
        // 0.95 titles, 0.65 section headers, 0.6 subtitles and times.
        for alpha in [0.95, 0.65, 0.6] {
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
        assert_eq!(glass_dim(1.0), 0.76);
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
}
