//! Bar status glyphs and texts (Segoe Fluent Icons), as the mod picks them.

/// Wi-Fi: signal bars by quality 0..100; a crossed icon when not connected.
pub fn wifi_glyph(connected: bool, signal: u32) -> char {
    if !connected {
        return '\u{EB5E}';
    }
    ['\u{E872}', '\u{E873}', '\u{E874}', '\u{E701}'][(signal / 25).min(3) as usize]
}

/// Speaker: muted, or 0..3 waves by level 0..1.
pub fn volume_glyph(level: f32, muted: bool) -> char {
    if muted {
        return '\u{E74F}';
    }
    let i = if level <= 0.001 { 0 } else { ((level * 3.0 + 1.0) as u32).clamp(1, 3) };
    char::from_u32(0xE992 + i).unwrap_or('\u{E995}')
}

/// An output's name without the driver in brackets: "Speakers (Realtek(R) Audio)" -> "Speakers".
pub fn short_device_name(name: &str) -> &str {
    let short = name.split('(').next().unwrap_or("").trim();
    if short.is_empty() { name } else { short }
}

/// "Sisa ±2 j 15 mnt" from seconds of battery left.
pub fn time_left(secs: u32) -> String {
    let (h, m) = (secs / 3600, secs % 3600 / 60);
    if h == 0 {
        format!("Sisa ±{m} mnt")
    } else {
        format!("Sisa ±{h} j {m} mnt")
    }
}

/// "39%" from 0..1.
pub fn percent_text(v: f32) -> String {
    format!("{}%", (v.clamp(0.0, 1.0) * 100.0).round() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wifi_bars_follow_signal_and_disconnected_is_crossed() {
        assert_eq!(wifi_glyph(true, 88), '\u{E701}');
        assert_eq!(wifi_glyph(true, 100), '\u{E701}');
        assert_eq!(wifi_glyph(true, 10), '\u{E872}');
        assert_eq!(wifi_glyph(true, 60), '\u{E874}');
        assert_eq!(wifi_glyph(false, 90), '\u{EB5E}');
    }

    #[test]
    fn volume_waves_follow_level_and_mute_wins() {
        assert_eq!(volume_glyph(0.0, false), '\u{E992}');
        assert_eq!(volume_glyph(0.1, false), '\u{E993}');
        assert_eq!(volume_glyph(0.5, false), '\u{E994}');
        assert_eq!(volume_glyph(1.0, false), '\u{E995}');
        assert_eq!(volume_glyph(0.9, true), '\u{E74F}');
    }

    #[test]
    fn short_device_name_drops_the_driver_in_brackets() {
        assert_eq!(short_device_name("Speakers (Realtek(R) Audio)"), "Speakers");
        assert_eq!(short_device_name("Headphones"), "Headphones");
        assert_eq!(short_device_name("(Realtek Audio)"), "(Realtek Audio)", "nothing before the bracket: keep it all");
        assert_eq!(short_device_name("  Speaker Laptop  (USB)"), "Speaker Laptop");
    }

    #[test]
    fn time_left_in_hours_and_minutes() {
        assert_eq!(time_left(2 * 3600 + 15 * 60 + 20), "Sisa ±2 j 15 mnt");
        assert_eq!(time_left(42 * 60), "Sisa ±42 mnt");
        assert_eq!(time_left(3600), "Sisa ±1 j 0 mnt");
    }

    #[test]
    fn percent_rounds_and_clamps() {
        assert_eq!(percent_text(0.394), "39%");
        assert_eq!(percent_text(1.7), "100%");
        assert_eq!(percent_text(-1.0), "0%");
    }
}
