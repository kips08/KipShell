//! How much the glass dims what is behind it, so white text stays readable on bright backdrops.

/// The dim alpha over a backdrop of mean relative luminance `mean_luminance` (0..1): 0.28 on dark
/// backdrops (<= 0.15), rising linearly to 0.58 on bright ones (>= 0.9).
pub fn glass_dim(mean_luminance: f32) -> f32 {
    let u = ((mean_luminance - 0.15) / (0.9 - 0.15)).clamp(0.0, 1.0);
    0.28 + (0.58 - 0.28) * u
}

#[cfg(test)]
mod tests {
    use super::*;

    fn to_linear(c: f32) -> f32 {
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    }

    fn to_srgb(l: f32) -> f32 {
        if l <= 0.0031308 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 }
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

    #[test]
    fn white_text_on_a_bright_backdrop_reaches_4_5_to_1() {
        let backdrop = [to_srgb(0.9); 3];
        let dim = [18.0 / 255.0, 18.0 / 255.0, 22.0 / 255.0];
        let glass = over(dim, glass_dim(0.9), backdrop);
        let text = over([1.0; 3], 0.95, glass);
        let ratio = contrast(luminance(text), luminance(glass));
        assert!(ratio >= 4.5, "contrast {ratio}");
    }

    #[test]
    fn dark_backdrops_keep_the_light_dim() {
        assert_eq!(glass_dim(0.05), 0.28);
        assert_eq!(glass_dim(0.15), 0.28);
        assert_eq!(glass_dim(1.0), 0.58);
    }

    #[test]
    fn brighter_never_dims_less() {
        let steps: Vec<f32> = (0..=20).map(|i| glass_dim(i as f32 / 20.0)).collect();
        assert!(steps.windows(2).all(|w| w[1] >= w[0]), "{steps:?}");
        assert!(glass_dim(0.5) > glass_dim(0.15) && glass_dim(0.5) < glass_dim(0.9));
    }
}
