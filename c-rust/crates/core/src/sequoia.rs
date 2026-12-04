//! macOS Sequoia's dark-mode look in one place: colours, label alphas, radii, shadow. Every
//! surface takes its values from here instead of its own constants.

use crate::bar::Rgb;

// System colours, dark-mode values.
pub const BLUE: Rgb = Rgb(10, 132, 255);
pub const RED: Rgb = Rgb(255, 69, 58);
pub const ORANGE: Rgb = Rgb(255, 159, 10);
pub const GREEN: Rgb = Rgb(48, 209, 88);
pub const YELLOW: Rgb = Rgb(255, 214, 10);
pub const PINK: Rgb = Rgb(255, 55, 95);
pub const TEAL: Rgb = Rgb(64, 200, 224);
pub const PURPLE: Rgb = Rgb(191, 90, 242);
pub const GRAY: Rgb = Rgb(142, 142, 147);
pub const WHITE: Rgb = Rgb(255, 255, 255);
pub const BLACK: Rgb = Rgb(0, 0, 0);
pub const SELECTION: Rgb = BLUE;

// Label alphas on white text: primary, secondary, tertiary (placeholders, disabled).
pub const LABEL: f32 = 0.85;
pub const SECONDARY: f32 = 0.55;
pub const TERTIARY: f32 = 0.25;
/// White fill alpha under a hovered and a pressed row or button.
pub const HOVER: f32 = 0.10;
pub const PRESSED: f32 = 0.16;

/// The tint laid over live acrylic, and the panel colour without any glass.
pub const PANEL_TINT: Rgb = Rgb(30, 30, 30);
pub const PANEL_TINT_ALPHA: f32 = 0.55;
pub const SOLID_PANEL: Rgb = Rgb(36, 36, 38);
/// The panel rim: a white hairline inside, a dark hairline outside.
pub const RIM_INNER: f32 = 0.15;
pub const RIM_OUTER: f32 = 0.35;

pub const RADIUS_MENU: f32 = 10.0;
pub const RADIUS_POPOVER: f32 = 16.0;
pub const RADIUS_MODULE: f32 = 12.0;
pub const RADIUS_TOOLTIP: f32 = 6.0;
pub const SHADOW_ALPHA: f32 = 0.35;

/// The dock shelf's corner radius for an icon size (DIP).
pub fn dock_radius(icon: f32) -> f32 {
    (icon * 0.375).clamp(10.0, 24.0)
}

/// The first of `wanted` that `available` has; the last one is the unconditional fallback.
pub fn choose_family<'a>(wanted: &[&'a str], available: impl Fn(&str) -> bool) -> &'a str {
    let (last, rest) = wanted.split_last().expect("at least one family");
    rest.iter().find(|f| available(f)).copied().unwrap_or(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_radius_scales_with_icon_size() {
        assert_eq!(dock_radius(48.0), 18.0);
        assert_eq!(dock_radius(32.0), 12.0);
        assert_eq!(dock_radius(8.0), 10.0);
        assert_eq!(dock_radius(200.0), 24.0);
    }

    #[test]
    fn label_alphas_are_ordered() {
        assert!(LABEL > SECONDARY && SECONDARY > TERTIARY);
        assert!(HOVER < PRESSED);
    }

    #[test]
    fn missing_families_fall_back_to_the_last_one() {
        let wanted = ["SF Pro Text", "Segoe UI Variable Text"];
        assert_eq!(choose_family(&wanted, |_| false), "Segoe UI Variable Text");
        assert_eq!(choose_family(&wanted, |f| f == "SF Pro Text"), "SF Pro Text");
    }
}
