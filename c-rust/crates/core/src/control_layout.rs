//! Where everything sits in the control panel (DIP, panel-relative), so drawing and hit
//! testing agree. Sizes from the mod's ControlPanel::Layout.

pub type Rect = (f32, f32, f32, f32);

pub const WIDTH: f32 = 340.0;
pub const PAD: f32 = 12.0;
pub const GAP: f32 = 10.0;
pub const TILE: f32 = 62.0;
pub const DISPLAY: f32 = 72.0;
pub const SOUND: f32 = 92.0;
pub const BATTERY: f32 = 50.0;
pub const USAGE: f32 = 100.0;
pub const WEATHER: f32 = 64.0;
pub const FOOTER: f32 = 30.0;
pub const SLIDER: f32 = 26.0;
pub const ROW: f32 = 40.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub wifi: Rect,
    pub bluetooth: Rect,
    pub display: Rect,
    pub display_slider: Rect,
    pub sound: Rect,
    pub sound_slider: Rect,
    pub device_row: Rect,
    pub battery: Option<Rect>,
    pub usage: Rect,
    pub cpu_graph: Rect,
    pub ram_graph: Rect,
    pub weather: Rect,
    pub footer: Rect,
    pub height: f32,
}

fn slider_in(section: Rect) -> Rect {
    (section.0 + PAD, section.1 + 34.0, section.2 - PAD, section.1 + 34.0 + SLIDER)
}

impl Layout {
    pub fn new(has_battery: bool) -> Layout {
        let (l, r) = (PAD, WIDTH - PAD);
        let half = (r - l - GAP) / 2.0;
        let mut y = PAD;
        let mut take = |h: f32| {
            let top = y;
            y += h + GAP;
            top
        };
        let t = take(TILE);
        let (wifi, bluetooth) = ((l, t, l + half, t + TILE), (r - half, t, r, t + TILE));
        let t = take(DISPLAY);
        let display = (l, t, r, t + DISPLAY);
        let t = take(SOUND);
        let sound = (l, t, r, t + SOUND);
        let battery = has_battery.then(|| {
            let t = take(BATTERY);
            (l, t, r, t + BATTERY)
        });
        let t = take(USAGE);
        let usage = (l, t, r, t + USAGE);
        let t = take(WEATHER);
        let weather = (l, t, r, t + WEATHER);
        let t = take(FOOTER);
        let footer = (l, t, r, t + FOOTER);
        let sound_slider = slider_in(sound);
        let graph_top = usage.1 + 28.0;
        Layout {
            wifi,
            bluetooth,
            display,
            display_slider: slider_in(display),
            sound,
            sound_slider,
            device_row: (sound.0 + PAD, sound_slider.3 + 6.0, sound.2 - PAD, sound.3 - 6.0),
            battery,
            usage,
            cpu_graph: (usage.0 + PAD, graph_top, usage.0 + (usage.2 - usage.0) / 2.0 - GAP / 2.0, usage.3 - PAD),
            ram_graph: (usage.0 + (usage.2 - usage.0) / 2.0 + GAP / 2.0, graph_top, usage.2 - PAD, usage.3 - PAD),
            weather,
            footer,
            height: footer.3 + PAD,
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

/// Contents show once the shape is past 45 % of its growth, fully at 100 %.
pub fn content_alpha(py: f32) -> f32 {
    ((py - 0.45) / 0.55).clamp(0.0, 1.0)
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
    fn morph_grows_from_the_slot_and_contents_wait_for_045() {
        let (slot, panel) = ((100.0, 4.0, 140.0, 24.0), (0.0, 36.0, 340.0, 536.0));
        assert_eq!(morph(slot, panel, 0.0, 0.0), slot);
        assert_eq!(morph(slot, panel, 1.0, 1.0), panel);
        assert_eq!(morph(slot, panel, 0.5, 0.0), (50.0, 4.0, 240.0, 24.0));
        assert_eq!(content_alpha(0.45), 0.0);
        assert_eq!(content_alpha(1.0), 1.0);
        assert!((content_alpha(0.725) - 0.5).abs() < 1e-6);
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
    fn sections_stack_without_overlap_and_height_covers_them() {
        for battery in [true, false] {
            let l = Layout::new(battery);
            let mut all = vec![l.wifi, l.bluetooth, l.display, l.sound, l.usage, l.weather, l.footer];
            all.extend(l.battery);
            for (i, a) in all.iter().enumerate() {
                assert!(a.0 >= PAD && a.2 <= WIDTH - PAD);
                for b in &all[i + 1..] {
                    assert!(!overlaps(*a, *b), "{a:?} overlaps {b:?}");
                }
            }
            assert_eq!(l.height, l.footer.3 + PAD);
        }
        assert_eq!(Layout::new(true).height - Layout::new(false).height, BATTERY + GAP);
    }

    #[test]
    fn sliders_and_rows_sit_inside_their_sections() {
        let l = Layout::new(true);
        for (inner, outer) in [(l.display_slider, l.display), (l.sound_slider, l.sound), (l.device_row, l.sound), (l.cpu_graph, l.usage), (l.ram_graph, l.usage)] {
            assert!(inner.0 >= outer.0 && inner.1 >= outer.1 && inner.2 <= outer.2 && inner.3 <= outer.3, "{inner:?} not in {outer:?}");
        }
        assert!(!overlaps(l.sound_slider, l.device_row));
        assert!(!overlaps(l.cpu_graph, l.ram_graph));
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
