//! Desktop widgets (Musik & Lirik, Jam, ...): kinds, sizes, placement and the lyric highlight
//! palette. Sizes and offsets are DIP; work areas are pixels (left, top, right, bottom).

use crate::bar::Rgb;
use crate::control_layout::Rect;
use crate::sequoia;
use serde::{Deserialize, Serialize};

/// The grid step: widgets are whole cells (`n * UNIT - GAP`) and snap to it when dragged.
pub const UNIT: f32 = 93.0;
pub const GAP: f32 = 16.0;
pub const SMALL: f32 = 2.0 * UNIT - GAP;
pub const MEDIUM_W: f32 = 4.0 * UNIT - GAP;
pub const MUSIC_H: f32 = 3.0 * UNIT - GAP;
pub const RADIUS: f32 = 22.0;
pub const PAD: f32 = 16.0;
pub const LYRIC_TOP: f32 = 96.0;
pub const LYRIC_BOTTOM: f32 = 14.0;
/// Lyric lines away from the one being sung (points).
pub const LINE_POINTS: f32 = 13.5;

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

    /// Width and height, whole grid cells.
    pub fn size(self) -> (f32, f32) {
        match self {
            Kind::Music => (MEDIUM_W, MUSIC_H),
            _ => (SMALL, SMALL),
        }
    }
}

/// One lyric row when `n` lines share the block under the player.
pub fn lyric_row(n: usize) -> f32 {
    (MUSIC_H - LYRIC_TOP - LYRIC_BOTTOM) / n.max(1) as f32
}

/// The size of a lyric line `distance` rows from the one being sung: zoomed on it, growing
/// smoothly as a line scrolls into the middle. Fewer rows leave room for a bigger line.
pub fn line_points(distance: f32, n: usize) -> f32 {
    let big = match n {
        0..=3 => 24.0,
        4 => 21.0,
        _ => 18.0,
    };
    LINE_POINTS + (big - LINE_POINTS) * (1.0 - distance.abs()).max(0.0)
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

/// The size a line of `points` gets when it measured `width` at that size and `room` is
/// available: shrunk to fit, but never below the other lines (cut with an ellipsis then).
pub fn fit_points(points: f32, width: f32, room: f32) -> f32 {
    if width <= room {
        return points;
    }
    (points * room / width).max(LINE_POINTS)
}

/// Font tenths of `points` in half-point steps down, so a zoom reuses a few text formats and a
/// size fitted to a width never rounds past it.
pub fn tenths(points: f32) -> u16 {
    // The small nudge keeps an exact step (18.0) from flooring to the one below on float error.
    ((points * 2.0 + 1e-3).floor() * 5.0) as u16
}

/// The grid cell nearest `pos` (DIP from the work-area origin) that keeps the widget GAP inside
/// the area. Columns are counted from the right edge, rows from the top, like `default_positions`;
/// a widget too big for the area is only clamped.
pub fn snap_position(pos: (f32, f32), size: (f32, f32), work: Rect, scale: f32) -> (f32, f32) {
    let (aw, ah) = ((work.2 - work.0) / scale, (work.3 - work.1) / scale);
    let (last_col, last_row) = (((aw - size.0 - 2.0 * GAP) / UNIT).floor(), ((ah - size.1 - 2.0 * GAP) / UNIT).floor());
    if last_col < 0.0 || last_row < 0.0 {
        return clamp_position(pos, size, work, scale);
    }
    let right = aw - GAP - size.0;
    let col = ((right - pos.0) / UNIT).round().clamp(0.0, last_col);
    let row = ((pos.1 - GAP) / UNIT).round().clamp(0.0, last_row);
    (right - col * UNIT, GAP + row * UNIT)
}

/// Whether two rects share some area (touching edges do not).
pub fn overlaps(a: Rect, b: Rect) -> bool {
    a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
}

/// Like `snap_position`, but the nearest cell that covers none of `others` (DIP rects from the
/// work-area origin); the plain snap when every cell is taken.
pub fn snap_free(pos: (f32, f32), size: (f32, f32), work: Rect, scale: f32, others: &[Rect]) -> (f32, f32) {
    let first = snap_position(pos, size, work, scale);
    let free = |p: (f32, f32)| !others.iter().any(|&o| overlaps((p.0, p.1, p.0 + size.0, p.1 + size.1), o));
    if free(first) {
        return first;
    }
    let (aw, ah) = ((work.2 - work.0) / scale, (work.3 - work.1) / scale);
    let (cols, rows) = (((aw - size.0 - 2.0 * GAP) / UNIT).floor(), ((ah - size.1 - 2.0 * GAP) / UNIT).floor());
    if cols < 0.0 || rows < 0.0 {
        return first;
    }
    let right = aw - GAP - size.0;
    let mut best: Option<((f32, f32), f32)> = None;
    for c in 0..=cols as u32 {
        for r in 0..=rows as u32 {
            let p = (right - c as f32 * UNIT, GAP + r as f32 * UNIT);
            let d = (p.0 - pos.0).powi(2) + (p.1 - pos.1).powi(2);
            if free(p) && best.is_none_or(|(_, bd)| d < bd) {
                best = Some((p, d));
            }
        }
    }
    best.map_or(first, |(p, _)| p)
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
    ((i as f32 - centre) + middle_row(n)) * lyric_row(n)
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
        let on = [(Kind::Music, Kind::Music.size()), (Kind::Clock, Kind::Clock.size())];
        let p = default_positions(WORK, 1.0, &on);
        let right = 1920.0 - GAP;
        assert_eq!(p, vec![(Kind::Music, (right - MEDIUM_W, GAP)), (Kind::Clock, (right - SMALL, GAP + MUSIC_H + GAP))]);
        // At 200% the area is half as tall in DIP; the column is the same.
        assert_eq!(default_positions((0.0, 0.0, 3840.0, 2000.0), 2.0, &on), p);
    }

    #[test]
    fn default_positions_wraps_to_a_new_column() {
        let on: Vec<_> = ALL.iter().map(|&k| (k, k.size())).collect();
        // 500 DIP tall: music (263) and clock (170) fit, the calendar starts a column past the music width.
        let p = default_positions((0.0, 0.0, 1920.0, 500.0), 1.0, &on);
        let right = 1920.0 - GAP;
        assert_eq!(p[1].1, (right - SMALL, GAP + MUSIC_H + GAP));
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
        let (r3, r4, r5) = (lyric_row(3), lyric_row(4), lyric_row(5));
        assert_eq!(row_y(4, 4.0, 3), r3);
        assert_eq!(row_y(3, 4.0, 3), 0.0);
        assert_eq!(row_y(4, 4.0, 5), 2.0 * r5);
        assert_eq!(row_y(2, 4.0, 5), 0.0);
        assert_eq!(row_y(0, 0.0, 5), 2.0 * r5, "the first line is not pinned to the top");
        assert_eq!(row_y(5, 4.5, 3), 1.5 * r3);
        assert_eq!(row_y(4, 4.0, 4), r4, "4 rows: whole lines, the current one second");
        assert_eq!(row_y(6, 4.0, 4), 3.0 * r4);
    }

    #[test]
    fn lyric_rows_fill_the_block_for_every_count() {
        for n in 3..=5 {
            assert!((lyric_row(n) * n as f32 - (MUSIC_H - LYRIC_TOP - LYRIC_BOTTOM)).abs() < 1e-3);
        }
        assert!(lyric_row(3) > lyric_row(5));
    }

    #[test]
    fn the_sung_line_zooms_in_as_it_reaches_the_middle() {
        for n in 3..=5 {
            let (big, normal) = (line_points(0.0, n), line_points(2.0, n));
            assert_eq!(normal, LINE_POINTS);
            assert!(big >= 1.3 * normal, "{n} lines: {big} is not much bigger than {normal}");
            assert!(line_points(0.5, n) < big && line_points(0.5, n) > normal, "grows smoothly while scrolling in");
            assert_eq!(line_points(-0.5, n), line_points(0.5, n));
            assert_eq!(line_points(1.0, n), normal);
            // The zoomed line still fits its row (line height about 1.35 em; pt * 4/3 is DIP).
            assert!(big * 4.0 / 3.0 * 1.35 <= lyric_row(n) + 2.0, "{n} lines: {big} pt overflows a {} row", lyric_row(n));
        }
        assert!(line_points(0.0, 3) > line_points(0.0, 5), "fewer lines, bigger current line");
    }

    #[test]
    fn a_long_zoomed_line_shrinks_to_fit_but_not_below_the_others() {
        assert_eq!(fit_points(24.0, 200.0, 300.0), 24.0, "fits: unchanged");
        assert_eq!(fit_points(24.0, 400.0, 300.0), 18.0, "scaled by the width over");
        assert_eq!(fit_points(24.0, 2000.0, 300.0), LINE_POINTS, "never below the other lines; cut with an ellipsis then");
        assert_eq!(fit_points(24.0, 0.0, 300.0), 24.0);
    }

    #[test]
    fn point_tenths_step_down_by_half_points() {
        assert_eq!(tenths(13.5), 135);
        assert_eq!(tenths(17.62), 175);
        assert_eq!(tenths(17.8), 175, "down, so a size fitted to the width never grows past it");
        assert_eq!(tenths(18.0), 180);
    }

    #[test]
    fn sizes_are_whole_grid_cells() {
        let cells = |v: f32| (v + GAP) / UNIT;
        for k in ALL {
            let (w, h) = k.size();
            assert_eq!(cells(w).fract(), 0.0, "{k:?} width");
            assert_eq!(cells(h).fract(), 0.0, "{k:?} height");
        }
        assert_eq!(MEDIUM_W, 2.0 * SMALL + GAP);
    }

    #[test]
    fn snap_position_moves_to_the_nearest_cell_inside_the_area() {
        let small = (SMALL, SMALL);
        // The grid starts GAP from the top and ends GAP from the right edge.
        let right = 1920.0 - GAP - SMALL;
        assert_eq!(snap_position((right - 20.0, GAP + 30.0), small, WORK, 1.0), (right, GAP));
        assert_eq!(snap_position((right - 60.0, GAP + 60.0), small, WORK, 1.0), (right - UNIT, GAP + UNIT));
        // Off the area: the last cell inside, never past an edge.
        let (x, y) = snap_position((-500.0, 5000.0), small, WORK, 1.0);
        assert!(x >= 0.0 && x < UNIT && y + SMALL <= 1000.0 && y + SMALL > 1000.0 - UNIT, "({x}, {y})");
        assert_eq!(snap_position((9000.0, -50.0), small, WORK, 1.0), (right, GAP));
        // At 200% the area is half as wide in DIP.
        assert_eq!(snap_position((1700.0, 0.0), small, (0.0, 0.0, 3840.0, 2000.0), 2.0), (1920.0 - GAP - SMALL, GAP));
        // Larger than the area: pinned like clamp_position.
        assert_eq!(snap_position((30.0, 30.0), (3000.0, 3000.0), WORK, 1.0), (0.0, 0.0));
    }

    #[test]
    fn a_drop_on_another_widget_takes_the_nearest_free_cell() {
        let right = 1920.0 - GAP - SMALL;
        let music = (1920.0 - GAP - MEDIUM_W, GAP, 1920.0 - GAP, GAP + MUSIC_H);
        // A clock saved under a 3-line music widget (y 220) no longer covers the taller one.
        let p = snap_free((right, 220.0), (SMALL, SMALL), WORK, 1.0, &[music]);
        assert!(!overlaps((p.0, p.1, p.0 + SMALL, p.1 + SMALL), music), "{p:?}");
        assert_eq!(p, (right, GAP + 3.0 * UNIT), "the cell right under it");
        // Free spots are kept as they are.
        assert_eq!(snap_free((right - 400.0, 500.0), (SMALL, SMALL), WORK, 1.0, &[music]), snap_position((right - 400.0, 500.0), (SMALL, SMALL), WORK, 1.0));
        // Touching edges (the GAP between cells) is not an overlap.
        assert!(!overlaps((0.0, 0.0, 10.0, 10.0), (10.0, 0.0, 20.0, 10.0)));
        // No free cell at all: the plain snap.
        let all = (0.0, 0.0, 1920.0, 1000.0);
        assert_eq!(snap_free((100.0, 100.0), (SMALL, SMALL), WORK, 1.0, &[all]), snap_position((100.0, 100.0), (SMALL, SMALL), WORK, 1.0));
    }

    #[test]
    fn default_positions_are_already_on_the_grid() {
        let on: Vec<_> = ALL.iter().map(|&k| (k, k.size())).collect();
        for (k, p) in default_positions(WORK, 1.0, &on) {
            assert_eq!(snap_position(p, k.size(), WORK, 1.0), p, "{k:?}");
        }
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
    fn music_is_two_cells_wide_and_three_rows_tall() {
        assert_eq!(Kind::Music.size(), (4.0 * UNIT - GAP, 3.0 * UNIT - GAP));
        assert_eq!(Kind::Clock.size(), (SMALL, SMALL));
    }
}
