//! Bar status glyphs and texts (Segoe Fluent Icons), as the mod picks them.

use crate::symbols::Symbol;

/// Wi-Fi: signal bars by quality 0..100; a crossed icon when not connected.
pub fn wifi_symbol(connected: bool, signal: u32) -> Symbol {
    if !connected {
        return Symbol::WifiOff;
    }
    Symbol::Wifi((signal / 25).min(3) as u8)
}

/// Speaker: muted, or 0..3 waves by level 0..1.
pub fn volume_symbol(level: f32, muted: bool) -> Symbol {
    if muted {
        return Symbol::SpeakerMuted;
    }
    Symbol::Speaker(if level <= 0.001 { 0 } else { ((level * 3.0 + 1.0) as u8).clamp(1, 3) })
}

pub fn wifi_glyph(connected: bool, signal: u32) -> char {
    wifi_symbol(connected, signal).segoe()
}

pub fn volume_glyph(level: f32, muted: bool) -> char {
    volume_symbol(level, muted).segoe()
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

/// "Kondisi 92% · 312 siklus" from the design and full-charge capacities (mWh) and the cycle
/// count (0: the battery doesn't report one). None when the capacities make no sense.
pub fn battery_health(design: u32, full: u32, cycles: u32) -> Option<String> {
    if design == 0 || design == u32::MAX || full == 0 || full == u32::MAX {
        return None;
    }
    // Capped like macOS's Maximum Capacity: a fresh battery often reports a little over design.
    let pct = (full as u64 * 100 / design as u64).min(100);
    Some(match cycles {
        0 => format!("Kondisi {pct}%"),
        n => format!("Kondisi {pct}% · {n} siklus"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battery_health_is_full_over_design_with_cycles_when_known() {
        assert_eq!(battery_health(50_000, 46_000, 312).as_deref(), Some("Kondisi 92% · 312 siklus"));
        assert_eq!(battery_health(50_000, 46_000, 0).as_deref(), Some("Kondisi 92%"), "no cycle count reported");
        assert_eq!(battery_health(50_000, 52_000, 3).as_deref(), Some("Kondisi 100% · 3 siklus"), "a new battery can exceed its design");
        assert_eq!(battery_health(0, 46_000, 5), None, "no design capacity");
        assert_eq!(battery_health(50_000, 0, 5), None, "no full-charge capacity");
        // Relative-capacity batteries report BATTERY_UNKNOWN_CAPACITY (u32::MAX).
        assert_eq!(battery_health(u32::MAX, 46_000, 5), None);
    }

    #[test]
    fn wifi_symbol_maps_signal() {
        use crate::symbols::Symbol;
        assert_eq!(wifi_symbol(true, 0), Symbol::Wifi(0));
        assert_eq!(wifi_symbol(true, 60), Symbol::Wifi(2));
        assert_eq!(wifi_symbol(true, 100), Symbol::Wifi(3));
        assert_eq!(wifi_symbol(false, 90), Symbol::WifiOff);
    }

    #[test]
    fn volume_symbol_maps_level() {
        use crate::symbols::Symbol;
        assert_eq!(volume_symbol(0.9, true), Symbol::SpeakerMuted);
        assert_eq!(volume_symbol(0.0, false), Symbol::Speaker(0));
        assert_eq!(volume_symbol(0.1, false), Symbol::Speaker(1));
        assert_eq!(volume_symbol(1.0, false), Symbol::Speaker(3));
    }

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
