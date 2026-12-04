//! Desktop widgets (Musik & Lirik, Jam, ...): kinds, sizes, placement and the lyric highlight
//! palette. Sizes and offsets are DIP; work areas are pixels (left, top, right, bottom).

use crate::bar::Rgb;
use crate::control_layout::Rect;
use crate::sequoia;
use serde::{Deserialize, Serialize};

pub const SMALL: f32 = 170.0;
pub const MEDIUM_W: f32 = 364.0;
pub const RADIUS: f32 = 22.0;
pub const GAP: f32 = 16.0;
pub const PAD: f32 = 16.0;
pub const LYRIC_ROW: f32 = 26.0;
pub const LYRIC_TOP: f32 = 96.0;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    Music,
    Clock,
    Calendar,
    Weather,
    Reminders,
}

pub const ALL: [Kind; 5] = [Kind::Music, Kind::Clock, Kind::Calendar, Kind::Weather, Kind::Reminders];

impl Kind {
    /// The id in settings keys (`widget.<id>`, `widget.<id>.pos`).
    pub fn id(self) -> &'static str {
        match self {
            Kind::Music => "music",
            Kind::Clock => "clock",
            Kind::Calendar => "calendar",
            Kind::Weather => "weather",
            Kind::Reminders => "reminders",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Music => "Musik & Lirik",
            Kind::Clock => "Jam",
            Kind::Calendar => "Kalender",
            Kind::Weather => "Cuaca",
            Kind::Reminders => "Pengingat",
        }
    }

    /// Width and height; only Musik & Lirik depends on the lyric line count.
    pub fn size(self, lines: usize) -> (f32, f32) {
        match self {
            Kind::Music => (MEDIUM_W, music_height(lines)),
            _ => (SMALL, SMALL),
        }
    }
}

/// The player row and progress bar, then `lines` lyric rows and a bottom margin.
pub fn music_height(lines: usize) -> f32 {
    LYRIC_TOP + lines as f32 * LYRIC_ROW + 14.0
}

/// Right-aligned columns from the work area's top-right (Windows lays desktop icons out from the
/// top-left); a widget that would pass the bottom starts the next column to the left. DIP offsets
/// from the work-area origin.
pub fn default_positions(work: Rect, scale: f32, on: &[(Kind, (f32, f32))]) -> Vec<(Kind, (f32, f32))> {
    let bottom = (work.3 - work.1) / scale - GAP;
    let (mut right, mut y, mut column_w) = ((work.2 - work.0) / scale - GAP, GAP, 0.0f32);
    let mut out = Vec::with_capacity(on.len());
    for &(kind, (w, h)) in on {
        // A first widget taller than the area stays in its column rather than leaving it empty.
        if y + h > bottom && y > GAP {
            right -= column_w + GAP;
            y = GAP;
            column_w = 0.0;
        }
        out.push((kind, (right - w, y)));
        y += h + GAP;
        column_w = column_w.max(w);
    }
    out
}

/// Keeps the whole widget inside the work area (DIP from its origin); one larger than the area
/// pins to the origin.
pub fn clamp_position(pos: (f32, f32), size: (f32, f32), work: Rect, scale: f32) -> (f32, f32) {
    let max_x = (work.2 - work.0) / scale - size.0;
    let max_y = (work.3 - work.1) / scale - size.1;
    (pos.0.min(max_x).max(0.0), pos.1.min(max_y).max(0.0))
}

/// The lines to draw while scrolling: the `n` rows around `centre` plus one each side for the
/// lines sliding in and out, inside `0..len`.
pub fn lyric_window(len: usize, centre: f32, n: usize) -> std::ops::Range<usize> {
    let mid = middle_row(n);
    let first = (centre - mid).floor() - 1.0;
    let last = (centre + n.saturating_sub(1) as f32 - mid).ceil() + 1.0;
    let end = (last + 1.0).clamp(0.0, len as f32) as usize;
    let start = first.max(0.0) as usize;
    start.min(end)..end
}

/// The row the current line sits in; a whole row so an even count shows whole lines (one more below).
fn middle_row(n: usize) -> f32 {
    (n.saturating_sub(1) / 2) as f32
}

/// The line's top in the lyric block; the line at `centre` sits in the middle row.
pub fn row_y(i: usize, centre: f32, n: usize) -> f32 {
    ((i as f32 - centre) + middle_row(n)) * LYRIC_ROW
}

/// 1 on the current line, fading linearly to 0 at `(n + 1) / 2` rows away.
pub fn row_alpha(distance: f32, n: usize) -> f32 {
    (1.0 - distance.abs() / ((n + 1) as f32 / 2.0)).max(0.0)
}

/// Clockwise radians from 12 o'clock: hour (moving with the minutes), minute, second.
pub fn hand_angles(h: u32, m: u32, s: u32) -> (f32, f32, f32) {
    use std::f32::consts::TAU;
    ((h % 12) as f32 * TAU / 12.0 + m as f32 * TAU / 720.0, m as f32 * TAU / 60.0, s as f32 * TAU / 60.0)
}

/// `widget.lyricColor`: the highlight of the line being sung.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LyricColor {
    White,
    #[default]
    Pink,
    Orange,
    Yellow,
    Green,
    Teal,
    Blue,
    Purple,
}

/// The swatches in Settings, in order.
pub const PALETTE: [(LyricColor, &str, Rgb); 8] = [
    (LyricColor::White, "Putih", sequoia::WHITE),
    (LyricColor::Pink, "Merah Muda", sequoia::PINK),
    (LyricColor::Orange, "Oranye", sequoia::ORANGE),
    (LyricColor::Yellow, "Kuning", sequoia::YELLOW),
    (LyricColor::Green, "Hijau", sequoia::GREEN),
    (LyricColor::Teal, "Toska", sequoia::TEAL),
    (LyricColor::Blue, "Biru", sequoia::BLUE),
    (LyricColor::Purple, "Ungu", sequoia::PURPLE),
];

impl LyricColor {
    fn entry(self) -> &'static (LyricColor, &'static str, Rgb) {
        PALETTE.iter().find(|p| p.0 == self).unwrap_or(&PALETTE[1])
    }

    pub fn rgb(self) -> Rgb {
        self.entry().2
    }

    pub fn label(self) -> &'static str {
        self.entry().1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: Rect = (0.0, 40.0, 1920.0, 1040.0);

    #[test]
    fn default_positions_stacks_in_a_column_with_gaps() {
        let on = [(Kind::Music, Kind::Music.size(5)), (Kind::Clock, Kind::Clock.size(5))];
        let p = default_positions(WORK, 1.0, &on);
        let right = 1920.0 - GAP;
        assert_eq!(p, vec![(Kind::Music, (right - MEDIUM_W, GAP)), (Kind::Clock, (right - SMALL, GAP + 240.0 + GAP))]);
        // At 200% the area is half as tall in DIP; the column is the same.
        assert_eq!(default_positions((0.0, 0.0, 3840.0, 2000.0), 2.0, &on), p);
    }

    #[test]
    fn default_positions_wraps_to_a_new_column() {
        let on: Vec<_> = ALL.iter().map(|&k| (k, k.size(5))).collect();
        // 500 DIP tall: music (240) and clock (170) fit, the calendar starts a column past the music width.
        let p = default_positions((0.0, 0.0, 1920.0, 500.0), 1.0, &on);
        let right = 1920.0 - GAP;
        assert_eq!(p[1].1, (right - SMALL, GAP + 240.0 + GAP));
        let right = right - MEDIUM_W - GAP;
        assert_eq!(p[2].1, (right - SMALL, GAP));
        assert_eq!(p[3].1, (right - SMALL, GAP + SMALL + GAP));
        assert_eq!(p[4].1, (right - SMALL - GAP - SMALL, GAP));
    }

    #[test]
    fn clamp_position_keeps_widget_inside() {
        let s = (SMALL, SMALL);
        assert_eq!(clamp_position((100.0, 100.0), s, WORK, 1.0), (100.0, 100.0));
        assert_eq!(clamp_position((-50.0, -5.0), s, WORK, 1.0), (0.0, 0.0));
        assert_eq!(clamp_position((5000.0, 5000.0), s, WORK, 1.0), (1920.0 - SMALL, 1000.0 - SMALL));
        assert_eq!(clamp_position((5000.0, 5000.0), s, WORK, 2.0), (960.0 - SMALL, 500.0 - SMALL));
        assert_eq!(clamp_position((30.0, 30.0), (3000.0, 3000.0), WORK, 1.0), (0.0, 0.0));
    }

    #[test]
    fn lyric_window_centres_and_clamps() {
        assert_eq!(lyric_window(20, 0.0, 5), 0..4);
        assert_eq!(lyric_window(20, 10.0, 5), 7..14);
        assert_eq!(lyric_window(20, 9.5, 5), 6..14, "mid-scroll: one more line");
        assert_eq!(lyric_window(20, 19.0, 5), 16..20);
        assert_eq!(lyric_window(20, 10.0, 3), 8..13);
        assert_eq!(lyric_window(20, 10.0, 4), 8..14, "4 rows: one above, two below, plus the sliding ones");
        assert_eq!(lyric_window(2, 1.0, 5), 0..2);
        assert_eq!(lyric_window(0, 0.0, 5), 0..0);
    }

    #[test]
    fn row_y_puts_centre_in_middle_row() {
        assert_eq!(row_y(4, 4.0, 3), LYRIC_ROW);
        assert_eq!(row_y(3, 4.0, 3), 0.0);
        assert_eq!(row_y(4, 4.0, 5), 2.0 * LYRIC_ROW);
        assert_eq!(row_y(2, 4.0, 5), 0.0);
        assert_eq!(row_y(0, 0.0, 5), 2.0 * LYRIC_ROW, "the first line is not pinned to the top");
        assert_eq!(row_y(5, 4.5, 3), 1.5 * LYRIC_ROW);
        assert_eq!(row_y(4, 4.0, 4), LYRIC_ROW, "4 rows: whole lines, the current one second");
        assert_eq!(row_y(6, 4.0, 4), 3.0 * LYRIC_ROW);
    }

    #[test]
    fn row_alpha_is_one_at_centre_and_fades() {
        assert_eq!(row_alpha(0.0, 5), 1.0);
        assert!(row_alpha(1.0, 5) > row_alpha(2.0, 5) && row_alpha(2.0, 5) > 0.0);
        assert_eq!(row_alpha(-1.0, 5), row_alpha(1.0, 5));
        assert_eq!(row_alpha(3.0, 5), 0.0);
        assert_eq!(row_alpha(2.0, 3), 0.0);
        assert_eq!(row_alpha(1.0, 3), 0.5);
    }

    #[test]
    fn hand_angles_at_3_00_and_6_30() {
        use std::f32::consts::{PI, TAU};
        let close = |a: f32, b: f32| (a - b).abs() < 1e-5;
        let (h, m, s) = hand_angles(15, 0, 0);
        assert!(close(h, PI / 2.0) && close(m, 0.0) && close(s, 0.0));
        let (h, m, s) = hand_angles(6, 30, 45);
        assert!(close(h, PI + TAU / 24.0), "half way from 6 to 7");
        assert!(close(m, PI) && close(s, 1.5 * PI));
    }

    #[test]
    fn palette_has_eight_distinct_colours_and_default_is_pink() {
        for (i, a) in PALETTE.iter().enumerate() {
            for b in &PALETTE[i + 1..] {
                assert!(a.0 != b.0 && a.1 != b.1 && a.2 != b.2);
            }
            assert_eq!((a.0.rgb(), a.0.label()), (a.2, a.1));
        }
        assert_eq!(LyricColor::default(), LyricColor::Pink);
        assert_eq!(LyricColor::default().rgb(), sequoia::PINK);
        assert_eq!(serde_json::to_value(LyricColor::Teal).unwrap(), "teal");
    }

    #[test]
    fn music_height_grows_per_line() {
        assert_eq!((music_height(3), music_height(5)), (188.0, 240.0));
        assert_eq!(music_height(4) - music_height(3), LYRIC_ROW);
        assert_eq!(Kind::Clock.size(5), (SMALL, SMALL));
    }
}
