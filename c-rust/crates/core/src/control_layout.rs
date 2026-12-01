//! Where everything sits in the control panel (DIP, panel-relative), so drawing and hit
//! testing agree. Sizes from the mod's ControlPanel::Layout.

pub type Rect = (f32, f32, f32, f32);

/// Padding of the plain pages (lists, Wi-Fi, sound).
pub const PAD: f32 = 12.0;
pub const SLIDER: f32 = 26.0;
pub const ROW: f32 = 40.0;

// Control Center: a 4-column grid of rounded modules (macOS Tahoe style, our own sizes).
pub const CELL: f32 = 64.0;
pub const GRID_GAP: f32 = 12.0;
/// The panel's inner margin around the grid.
pub const EDGE: f32 = 16.0;
pub const COLUMNS: f32 = 4.0;
pub const WIDTH: f32 = COLUMNS * CELL + (COLUMNS - 1.0) * GRID_GAP + 2.0 * EDGE;
/// The panel's corner radius and its modules'; 1x1 modules are round.
pub const PANEL_RADIUS: f32 = 26.0;
pub const MODULE_RADIUS: f32 = 20.0;
/// A slider module's inner side margin.
pub const INSET: f32 = 14.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    /// The 2x2 module holding the Wi-Fi and Bluetooth rows.
    pub connectivity: Rect,
    pub wifi: Rect,
    pub bluetooth: Rect,
    /// Do Not Disturb (2x1) over the weather (2x1), beside it.
    pub focus: Rect,
    pub weather: Rect,
    pub display: Rect,
    pub display_slider: Rect,
    pub sound: Rect,
    pub sound_slider: Rect,
    /// The output name and chevron at the sound module's top right: opens the output list.
    pub device_row: Rect,
    /// Fokus (pomodoro), a wide module under the sound; the whole module starts and stops it.
    pub pomodoro: Rect,
    /// The bottom row of round 1x1 modules.
    pub battery: Option<Rect>,
    pub cpu: Rect,
    pub ram: Rect,
    /// Opens Windows' Quick Settings.
    pub settings: Rect,
    /// "Sedang Diputar", a wide module above the round row while something plays.
    pub media: Option<NowPlaying>,
    pub height: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NowPlaying {
    pub module: Rect,
    pub cover: Rect,
    /// Play/pause at the module's right end.
    pub button: Rect,
}

/// Grid cell (`col`, `row`) spanning `w` x `h` cells.
pub fn cell(col: f32, row: f32, w: f32, h: f32) -> Rect {
    let at = |i: f32| EDGE + i * (CELL + GRID_GAP);
    let span = |n: f32| n * CELL + (n - 1.0) * GRID_GAP;
    (at(col), at(row), at(col) + span(w), at(row) + span(h))
}

/// A slider module's label line and slider.
fn slider_in(m: Rect) -> Rect {
    (m.0 + INSET, m.3 - 8.0 - SLIDER, m.2 - INSET, m.3 - 8.0)
}

impl Layout {
    pub fn new(has_battery: bool, playing: bool) -> Layout {
        let connectivity = cell(0.0, 0.0, 2.0, 2.0);
        let mid = (connectivity.1 + connectivity.3) / 2.0;
        let display = cell(0.0, 2.0, 4.0, 1.0);
        let sound = cell(0.0, 3.0, 4.0, 1.0);
        // The round modules: battery first when there is one; settings always in the last column.
        let first = if has_battery { 1.0 } else { 0.0 };
        let round = if playing { 6.0 } else { 5.0 };
        let settings = cell(3.0, round, 1.0, 1.0);
        let media = playing.then(|| {
            let m = cell(0.0, 5.0, 4.0, 1.0);
            let (side, mid) = (CELL - 2.0 * 12.0, (m.1 + m.3) / 2.0);
            NowPlaying { module: m, cover: (m.0 + 12.0, m.1 + 12.0, m.0 + 12.0 + side, m.3 - 12.0), button: (m.2 - 12.0 - 36.0, mid - 18.0, m.2 - 12.0, mid + 18.0) }
        });
        Layout {
            connectivity,
            wifi: (connectivity.0, connectivity.1, connectivity.2, mid),
            bluetooth: (connectivity.0, mid, connectivity.2, connectivity.3),
            focus: cell(2.0, 0.0, 2.0, 1.0),
            weather: cell(2.0, 1.0, 2.0, 1.0),
            display,
            display_slider: slider_in(display),
            sound,
            sound_slider: slider_in(sound),
            device_row: (sound.2 - INSET - 150.0, sound.1 + 4.0, sound.2 - 6.0, sound.1 + 26.0),
            pomodoro: cell(0.0, 4.0, 4.0, 1.0),
            battery: has_battery.then(|| cell(0.0, round, 1.0, 1.0)),
            cpu: cell(first, round, 1.0, 1.0),
            ram: cell(first + 1.0, round, 1.0, 1.0),
            settings,
            media,
            height: settings.3 + EDGE,
        }
    }
}

/// The device list that replaces the panel's contents: header row, one row per output.
pub fn device_list(count: usize) -> (Rect, Vec<Rect>, f32) {
    let header = (PAD, PAD, WIDTH - PAD, PAD + ROW);
    let rows = (0..count).map(|i| {
        let t = PAD + ROW + 4.0 + i as f32 * ROW;
        (PAD, t, WIDTH - PAD, t + ROW)
    });
    let rows: Vec<Rect> = rows.collect();
    let bottom = rows.last().map_or(header.3, |r| r.3);
    (header, rows, bottom + PAD)
}

/// Slider level 0..1 under x: the knob's centre runs from left + h/2 to right - h/2.
pub fn slider_value(r: Rect, x: f32) -> f32 {
    let h = r.3 - r.1;
    ((x - r.0 - h / 2.0) / (r.2 - r.0 - h)).clamp(0.0, 1.0)
}

/// The panel's shape while it grows out of the bar item `from`: left/right edges follow
/// progress `px`, top/bottom follow `py` (the mod springs them apart, y a little slower).
pub fn morph(from: Rect, to: Rect, px: f32, py: f32) -> Rect {
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    (lerp(from.0, to.0, px), lerp(from.1, to.1, py), lerp(from.2, to.2, px), lerp(from.3, to.3, py))
}

/// The panel's left edge (px): centred under the item at `center`, kept `edge` inside
/// `screen` (left, right); pinned to the left edge on a screen narrower than the panel.
pub fn panel_left(center: f32, width: f32, screen: (f32, f32), edge: f32) -> f32 {
    (center - width / 2.0).min(screen.1 - edge - width).max(screen.0 + edge)
}

/// Rows of `heights` stacked down a page `width` wide, `gap` apart inside the padding; the rows
/// and the page height.
pub fn column(width: f32, heights: &[f32], gap: f32) -> (Vec<Rect>, f32) {
    let mut y = PAD;
    let rows = heights
        .iter()
        .enumerate()
        .map(|(i, h)| {
            if i > 0 {
                y += gap;
            }
            let r = (PAD, y, width - PAD, y + h);
            y += h;
            r
        })
        .collect();
    (rows, y + PAD)
}

pub const WIFI_ROW: f32 = 32.0;
/// The password field and its buttons under an expanded network row.
pub const WIFI_FIELD: f32 = 74.0;
const WIFI_VISIBLE: usize = 8;

/// The Wi-Fi page's network list starting at `top`: each row (scrolled by `scroll`), the
/// password area under row `expanded`, the visible height (up to 8 rows plus the field) and the
/// full content height.
pub fn wifi_list(rows: usize, expanded: Option<usize>, scroll: f32, top: f32) -> (Vec<Rect>, Option<Rect>, f32, f32) {
    let width = WIFI_WIDTH;
    let mut y = top - scroll;
    let mut field = None;
    let mut out = Vec::with_capacity(rows);
    for i in 0..rows {
        out.push((PAD, y, width - PAD, y + WIFI_ROW));
        y += WIFI_ROW;
        if expanded == Some(i) {
            field = Some((PAD, y, width - PAD, y + WIFI_FIELD));
            y += WIFI_FIELD;
        }
    }
    let extra = if field.is_some() { WIFI_FIELD } else { 0.0 };
    let content = rows as f32 * WIFI_ROW + extra;
    let view = rows.min(WIFI_VISIBLE) as f32 * WIFI_ROW + extra;
    (out, field, view, content)
}

pub const WIFI_WIDTH: f32 = 300.0;

/// `a` moved towards `b` by `u` (0..1), each edge on its own.
pub fn lerp_rect(a: Rect, b: Rect, u: f32) -> Rect {
    morph(a, b, u, u)
}

pub fn contains(r: Rect, x: f32, y: f32) -> bool {
    x >= r.0 && x < r.2 && y >= r.1 && y < r.3
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn column_stacks_without_overlap_and_grows() {
        let (rows, h) = column(300.0, &[20.0, 26.0, 32.0], 8.0);
        assert_eq!(rows[0], (PAD, PAD, 300.0 - PAD, PAD + 20.0));
        for w in rows.windows(2) {
            assert!(w[1].1 >= w[0].3 + 8.0 - 1e-4);
        }
        assert_eq!(h, rows[2].3 + PAD);
        let (_, taller) = column(300.0, &[20.0, 26.0, 32.0, 32.0], 8.0);
        assert!(taller > h);
        assert_eq!(column(300.0, &[], 8.0).1, 2.0 * PAD);
    }

    #[test]
    fn wifi_rows_scroll_and_expand() {
        let (rows, field, view, content) = wifi_list(12, None, 0.0, 100.0);
        assert_eq!(rows.len(), 12);
        assert_eq!(field, None);
        assert_eq!(view, 8.0 * WIFI_ROW);
        assert_eq!(content, 12.0 * WIFI_ROW);
        assert_eq!(rows[0].1, 100.0);
        let (rows2, field2, view2, content2) = wifi_list(12, Some(1), 0.0, 100.0);
        let f = field2.unwrap();
        assert_eq!(f.1, rows2[1].3);
        assert_eq!(rows2[2].1, f.3);
        assert_eq!(view2, view + WIFI_FIELD);
        assert_eq!(content2, content + WIFI_FIELD);
        let (scrolled, ..) = wifi_list(12, None, 40.0, 100.0);
        assert_eq!(scrolled[0].1, 60.0);
        let (_, _, few, _) = wifi_list(2, None, 0.0, 0.0);
        assert_eq!(few, 2.0 * WIFI_ROW);
    }

    #[test]
    fn location_row_when_denied() {
        // A single message row (denied, searching) is one row in the list area.
        let (rows, _, view, _) = wifi_list(1, None, 0.0, 0.0);
        assert_eq!(rows.len(), 1);
        assert_eq!(view, WIFI_ROW);
    }

    #[test]
    fn switch_rect_interpolates() {
        let (a, b) = ((0.0, 10.0, 100.0, 210.0), (50.0, 10.0, 350.0, 110.0));
        assert_eq!(lerp_rect(a, b, 0.0), a);
        assert_eq!(lerp_rect(a, b, 1.0), b);
        assert_eq!(lerp_rect(a, b, 0.5), (25.0, 10.0, 225.0, 160.0));
    }

    #[test]
    fn popover_left_stays_on_screen() {
        assert_eq!(panel_left(1900.0, 300.0, (0.0, 1920.0), 8.0), 1612.0);
        assert_eq!(panel_left(10.0, 300.0, (0.0, 1920.0), 8.0), 8.0);
        assert_eq!(panel_left(960.0, 300.0, (0.0, 1920.0), 8.0), 810.0);
    }

    #[test]
    fn morph_grows_from_the_slot() {
        let (slot, panel) = ((100.0, 4.0, 140.0, 24.0), (0.0, 36.0, 340.0, 536.0));
        assert_eq!(morph(slot, panel, 0.0, 0.0), slot);
        assert_eq!(morph(slot, panel, 1.0, 1.0), panel);
        assert_eq!(morph(slot, panel, 0.5, 0.0), (50.0, 4.0, 240.0, 24.0));
    }
    #[test]
    fn panel_left_stays_on_screen_and_never_panics_on_a_narrow_one() {
        assert_eq!(panel_left(1700.0, 425.0, (0.0, 1920.0), 10.0), 1485.0);
        assert_eq!(panel_left(20.0, 425.0, (0.0, 1920.0), 10.0), 10.0);
        // Narrower than the panel: pinned to the left edge.
        assert_eq!(panel_left(500.0, 1246.0, (0.0, 1080.0), 28.0), 28.0);
    }
    fn overlaps(a: Rect, b: Rect) -> bool {
        a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
    }

    #[test]
    fn grid_is_four_columns_of_cells_inside_the_margin() {
        assert_eq!(WIDTH, 4.0 * CELL + 3.0 * GRID_GAP + 2.0 * EDGE);
        assert_eq!(cell(0.0, 0.0, 1.0, 1.0), (EDGE, EDGE, EDGE + CELL, EDGE + CELL));
        assert_eq!(cell(0.0, 0.0, 4.0, 1.0).2, WIDTH - EDGE);
        assert_eq!(cell(2.0, 0.0, 2.0, 2.0).0, cell(2.0, 4.0, 1.0, 1.0).0, "columns line up across rows");
    }

    #[test]
    fn focus_sits_over_weather_beside_connectivity() {
        let l = Layout::new(true, false);
        assert_eq!(l.focus, cell(2.0, 0.0, 2.0, 1.0));
        assert_eq!(l.weather, cell(2.0, 1.0, 2.0, 1.0));
        assert_eq!((l.focus.1, l.weather.3), (l.connectivity.1, l.connectivity.3), "together as tall as connectivity");
    }

    #[test]
    fn modules_never_overlap_and_the_height_covers_them() {
        for battery in [true, false] {
            let l = Layout::new(battery, false);
            let mut all = vec![l.connectivity, l.focus, l.weather, l.display, l.sound, l.pomodoro, l.cpu, l.ram, l.settings];
            all.extend(l.battery);
            for (i, a) in all.iter().enumerate() {
                assert!(a.0 >= EDGE && a.2 <= WIDTH - EDGE, "{a:?}");
                for b in &all[i + 1..] {
                    assert!(!overlaps(*a, *b), "{a:?} overlaps {b:?}");
                }
            }
            assert_eq!(l.height, l.settings.3 + EDGE);
        }
        assert_eq!(Layout::new(true, false).height, Layout::new(false, false).height, "battery takes a round slot, not a row");
    }

    #[test]
    fn rows_sliders_and_the_output_button_sit_inside_their_modules() {
        let l = Layout::new(true, false);
        for (inner, outer) in [(l.wifi, l.connectivity), (l.bluetooth, l.connectivity), (l.display_slider, l.display), (l.sound_slider, l.sound), (l.device_row, l.sound)] {
            assert!(inner.0 >= outer.0 && inner.1 >= outer.1 && inner.2 <= outer.2 && inner.3 <= outer.3, "{inner:?} not in {outer:?}");
        }
        assert!(!overlaps(l.wifi, l.bluetooth));
        assert!(!overlaps(l.sound_slider, l.device_row));
    }

    #[test]
    fn now_playing_takes_a_wide_row_above_the_round_buttons() {
        let (plain, playing) = (Layout::new(true, false), Layout::new(true, true));
        assert!(plain.media.is_none());
        let m = playing.media.expect("a module while something plays");
        assert_eq!(m.module, cell(0.0, 5.0, 4.0, 1.0));
        assert_eq!(playing.settings, cell(3.0, 6.0, 1.0, 1.0), "the round row moves down one");
        assert_eq!(playing.pomodoro, plain.pomodoro, "Fokus stays put");
        assert_eq!(playing.height, plain.height + CELL + GRID_GAP);
        for inner in [m.cover, m.button] {
            assert!(inner.0 >= m.module.0 && inner.1 >= m.module.1 && inner.2 <= m.module.2 && inner.3 <= m.module.3, "{inner:?}");
        }
        assert!(!overlaps(m.cover, m.button));
    }

    #[test]
    fn fokus_is_a_wide_row_under_the_sound() {
        let l = Layout::new(true, false);
        assert_eq!(l.pomodoro, cell(0.0, 4.0, 4.0, 1.0));
        assert_eq!(l.settings, cell(3.0, 5.0, 1.0, 1.0));
    }

    #[test]
    fn slider_value_follows_the_knob_centre_and_clamps() {
        let r = (12.0, 0.0, 328.0, 26.0);
        assert_eq!(slider_value(r, 25.0), 0.0);
        assert_eq!(slider_value(r, 315.0), 1.0);
        assert!((slider_value(r, 170.0) - 0.5).abs() < 1e-6);
        assert_eq!(slider_value(r, -50.0), 0.0);
        assert_eq!(slider_value(r, 999.0), 1.0);
    }

    #[test]
    fn device_list_rows_follow_the_header() {
        let (header, rows, height) = device_list(3);
        assert_eq!(rows.len(), 3);
        assert!(rows[0].1 >= header.3);
        assert_eq!(height, rows[2].3 + PAD);
        assert_eq!(device_list(0).2, header.3 + PAD);
    }
}
