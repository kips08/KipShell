//! The Settings window's layout: sidebar sections, the rows of each, where a click lands and
//! what it changes in `Settings`. Window DIP, (0, 0) at the window's top-left; drawn by the win crate.

use crate::bar_items::{ItemId, DEFAULT_ITEMS};
use crate::dock::Edge;
use crate::control_layout::Rect;
use crate::settings::{DockHide, Settings};
use crate::widgets::{Kind, PALETTE};

pub const WIDTH: f32 = 680.0;
pub const HEIGHT: f32 = 690.0;
pub const SIDEBAR: f32 = 190.0;
/// The draggable title strip.
pub const HEADER: f32 = 52.0;
pub const PAD: f32 = 20.0;
const ROW: f32 = 46.0;
const ITEM_ROW: f32 = 30.0;
const HEADING: f32 = 34.0;
const NOTE: f32 = 40.0;
const SIDE_ROW: f32 = 32.0;
pub const CLOSE_CENTER: (f32, f32) = (22.0, 22.0);
pub const CLOSE_RADIUS: f32 = 6.0;
pub const CITY_MAX: usize = 60;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Section {
    General,
    Bar,
    Dock,
    Weather,
    Lyrics,
    Widgets,
    Todo,
    Shortcuts,
}

/// Each section's name and Segoe Fluent Icons glyph, top to bottom in the sidebar.
pub const SECTIONS: [(Section, &str, &str); 8] = [
    (Section::General, "Umum", "\u{E713}"),
    (Section::Bar, "Bar", "\u{E7F4}"),
    (Section::Dock, "Dock", "\u{E8A9}"),
    (Section::Weather, "Cuaca", "\u{E753}"),
    (Section::Lyrics, "Lirik", "\u{E8D6}"),
    (Section::Widgets, "Widget", "\u{F0E2}"),
    (Section::Todo, "To-do", "\u{E73A}"),
    (Section::Shortcuts, "Pintasan", "\u{E765}"),
];

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Switch {
    HideWhenMaximized,
    Weather,
    Usage,
    BatteryPercent,
    Lyrics,
    ShowDone,
    ReminderSound,
    FocusDnd,
    /// A desktop widget on or off.
    Widget(Kind),
}

/// A row of segmented options.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Choice {
    /// Solid | Kaca blur.
    Appearance,
    DockEdge,
    /// Selalu | Saat ada jendela.
    DockHide,
    DockSize,
    DockMagnify,
    /// The reminders a new deadline gets.
    Reminders,
    /// The time a deadline without one gets.
    DueTime,
    /// Lines in the Musik & Lirik widget.
    LyricLines,
}

const EDGES: [Edge; 3] = [Edge::Bottom, Edge::Left, Edge::Right];
const HIDES: [DockHide; 2] = [DockHide::Always, DockHide::Windows];
const DOCK_SIZES: [f32; 3] = [32.0, 40.0, 48.0];
const DOCK_MAGNIFY: [f32; 4] = [1.0, 1.35, 1.7, 2.1];
/// Tanpa, Tepat (at the deadline), and at it plus 15 minutes or an hour before.
const REMINDERS: [&[i64]; 4] = [&[], &[0], &[0, 15], &[0, 60]];
const DUE_TIMES: [u32; 4] = [8 * 60, 9 * 60, 12 * 60, 17 * 60];
const LYRIC_LINES: [u32; 3] = [3, 4, 5];
/// A swatch's diameter and the space between swatches.
const SWATCH: f32 = 20.0;
const SWATCH_GAP: f32 = 8.0;
/// A choice control's width, shared by its options.
pub const CHOICE_WIDTH: f32 = 228.0;

impl Choice {
    pub fn title(self) -> (&'static str, &'static str) {
        match self {
            Choice::Appearance => ("Tampilan", "Bar, popover dan dock"),
            Choice::DockEdge => ("Posisi di layar", "Tepi tempat dock muncul"),
            Choice::DockHide => ("Sembunyikan dock", "Kapan dock menyingkir"),
            Choice::DockSize => ("Ukuran ikon", "Besar ikon saat diam"),
            Choice::DockMagnify => ("Perbesaran", "Ikon membesar di bawah kursor"),
            Choice::Reminders => ("Pengingat bawaan", "Untuk tenggat yang baru diisi"),
            Choice::DueTime => ("Jam tenggat bawaan", "Untuk tanggal tanpa jam"),
            Choice::LyricLines => ("Baris lirik", "Jumlah baris di widget Musik & Lirik"),
        }
    }

    pub fn options(self) -> &'static [&'static str] {
        match self {
            Choice::Appearance => &["Solid", "Kaca blur"],
            Choice::DockEdge => &["Bawah", "Kiri", "Kanan"],
            Choice::DockHide => &["Selalu", "Saat ada jendela"],
            Choice::DockSize => &["Kecil", "Sedang", "Besar"],
            Choice::DockMagnify => &["Mati", "Kecil", "Sedang", "Besar"],
            Choice::Reminders => &["Tanpa", "Tepat", "15 mnt", "1 jam"],
            Choice::DueTime => &["08.00", "09.00", "12.00", "17.00"],
            Choice::LyricLines => &["3", "4", "5"],
        }
    }

    /// The option matching the settings; None for a hand-written value between options.
    pub fn selected(self, s: &Settings) -> Option<usize> {
        match self {
            Choice::Appearance => Some(s.glass as usize),
            Choice::DockEdge => EDGES.iter().position(|e| *e == s.dock_edge),
            Choice::DockHide => HIDES.iter().position(|h| *h == s.dock_hide),
            Choice::DockSize => DOCK_SIZES.iter().position(|v| *v == s.dock_icon),
            Choice::DockMagnify => DOCK_MAGNIFY.iter().position(|v| *v == s.dock_magnify),
            Choice::Reminders => REMINDERS.iter().position(|v| *v == s.todo_offsets()),
            Choice::DueTime => DUE_TIMES.iter().position(|v| *v == s.todo_due_min()),
            Choice::LyricLines => LYRIC_LINES.iter().position(|v| *v as usize == s.lyric_lines()),
        }
    }

    /// Picks option `i`; true when the settings changed.
    fn choose(self, s: &mut Settings, i: usize) -> bool {
        if i >= self.options().len() || self.selected(s) == Some(i) {
            return false;
        }
        match self {
            Choice::Appearance => s.glass = i == 1,
            Choice::DockEdge => s.dock_edge = EDGES[i],
            Choice::DockHide => s.dock_hide = HIDES[i],
            Choice::DockSize => s.dock_icon = DOCK_SIZES[i],
            Choice::DockMagnify => s.dock_magnify = DOCK_MAGNIFY[i],
            Choice::Reminders => s.todo_reminders = REMINDERS[i].to_vec(),
            Choice::DueTime => s.todo_due_time = DUE_TIMES[i],
            Choice::LyricLines => s.widget_lyric_lines = LYRIC_LINES[i],
        }
        true
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Row {
    Switch(Switch, &'static str, &'static str),
    Choice(Choice),
    Heading(&'static str),
    /// Position in the order, the item, and whether a switch hides it now.
    Item(usize, ItemId, bool),
    City,
    Note(&'static str),
    /// Read-only: the keys (None: the quick-search shortcut, whichever registered) and what they do.
    Shortcut(Option<&'static str>, &'static str),
    /// The lyric highlight colours, one swatch per `PALETTE` entry: title and subtitle.
    Swatches(&'static str, &'static str),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Hit {
    Close,
    Section(Section),
    Switch(Switch),
    /// A choice row's option.
    Choice(Choice, usize),
    Up(usize),
    Down(usize),
    City,
    /// A lyric highlight swatch, by `PALETTE` index.
    Swatch(usize),
    /// The title strip: drags the window.
    Caption,
}

/// The quick-search row's keys and subtitle from the shortcut that registered ("" for none).
pub fn search_shortcut(active: &str) -> (&str, &'static str) {
    match active {
        "" => ("Tidak aktif", "Semua pintasan pencarian dipakai aplikasi lain"),
        a if a == crate::search::HOTKEYS[0].1 => (a, "Buka dari mana saja"),
        a => (a, "Alt+Spasi dipakai aplikasi lain"),
    }
}

pub fn get(s: &Settings, w: Switch) -> bool {
    match w {
        Switch::HideWhenMaximized => s.hide_when_maximized,
        Switch::Weather => s.weather,
        Switch::Usage => s.usage,
        Switch::BatteryPercent => s.battery_percent,
        Switch::Lyrics => s.lyrics,
        Switch::ShowDone => s.todo_show_done,
        Switch::ReminderSound => s.todo_sound,
        Switch::FocusDnd => s.focus_dnd,
        Switch::Widget(k) => s.widget_on(k),
    }
}

fn slot(s: &mut Settings, w: Switch) -> &mut bool {
    match w {
        Switch::HideWhenMaximized => &mut s.hide_when_maximized,
        Switch::Weather => &mut s.weather,
        Switch::Usage => &mut s.usage,
        Switch::BatteryPercent => &mut s.battery_percent,
        Switch::Lyrics => &mut s.lyrics,
        Switch::ShowDone => &mut s.todo_show_done,
        Switch::ReminderSound => &mut s.todo_sound,
        Switch::FocusDnd => &mut s.focus_dnd,
        Switch::Widget(Kind::Music) => &mut s.widget_music,
        Switch::Widget(Kind::Clock) => &mut s.widget_clock,
        Switch::Widget(Kind::Calendar) => &mut s.widget_calendar,
        Switch::Widget(Kind::Weather) => &mut s.widget_weather,
        Switch::Widget(Kind::Reminders) => &mut s.widget_reminders,
    }
}

/// Every item in `bar.items` order (or the default), switched-off ones included.
pub fn order(s: &Settings) -> Vec<ItemId> {
    let ids: Vec<ItemId> = match &s.items {
        None => DEFAULT_ITEMS.to_vec(),
        Some(l) => l.iter().filter_map(|n| ItemId::parse(n)).collect(),
    };
    let mut out = Vec::new();
    for id in ids {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

fn widget_subtitle(k: Kind) -> &'static str {
    match k {
        Kind::Music => "Sampul, kontrol, dan lirik yang berjalan",
        Kind::Clock => "Jam analog",
        Kind::Calendar => "Bulan ini",
        Kind::Weather => "Suhu dan perkiraan",
        Kind::Reminders => "To-do berikutnya",
    }
}

pub fn rows(section: Section, s: &Settings) -> Vec<Row> {
    match section {
        Section::General => vec![
            Row::Choice(Choice::Appearance),
            Row::Switch(Switch::HideWhenMaximized, "Sembunyikan bar saat jendela penuh", "Muncul lagi saat kursor di tepi atas"),
            Row::Switch(Switch::FocusDnd, "Jangan Ganggu saat Fokus", "Nyala selama sesi fokus, kembali seperti semula setelahnya"),
        ],
        Section::Bar => {
            let mut v = vec![
                Row::Switch(Switch::Weather, "Cuaca", "Suhu dan kondisi dari Open-Meteo"),
                Row::Switch(Switch::Usage, "CPU dan RAM", "Pemakaian prosesor dan memori"),
                Row::Switch(Switch::BatteryPercent, "Persen baterai", "Angka di samping ikon baterai"),
                Row::Heading("Urutan item, kiri ke kanan"),
            ];
            for (i, id) in order(s).into_iter().enumerate() {
                let off = (id == ItemId::Weather && !s.weather) || (id == ItemId::Usage && !s.usage);
                v.push(Row::Item(i, id, off));
            }
            v
        }
        Section::Dock => vec![
            Row::Choice(Choice::DockEdge),
            Row::Choice(Choice::DockHide),
            Row::Choice(Choice::DockSize),
            Row::Choice(Choice::DockMagnify),
        ],
        Section::Weather => vec![
            Row::City,
            Row::Note("Kosongkan untuk memakai lokasi Windows. Tekan Enter untuk menyimpan."),
        ],
        Section::Lyrics => vec![
            Row::Switch(Switch::Lyrics, "Cari lirik online", "Lirik tersinkron di bar dan pemutar"),
            Row::Note("Judul dan artis lagu dikirim ke lrclib.net untuk mencari liriknya."),
        ],
        Section::Widgets => {
            let mut v = vec![Row::Heading("Widget desktop")];
            v.extend(crate::widgets::ALL.map(|k| Row::Switch(Switch::Widget(k), k.name(), widget_subtitle(k))));
            v.extend([
                Row::Heading("Musik & Lirik"),
                Row::Choice(Choice::LyricLines),
                Row::Swatches("Warna sorotan lirik", "Baris yang sedang dinyanyikan"),
                Row::Note("Seret widget untuk memindahkannya."),
            ]);
            v
        }
        Section::Todo => vec![
            Row::Choice(Choice::Reminders),
            Row::Choice(Choice::DueTime),
            Row::Switch(Switch::ShowDone, "Tampilkan yang selesai", "Terbuka di jendela Notes & To-do, tidak dilipat"),
            Row::Switch(Switch::ReminderSound, "Suara pengingat", "Bunyi notifikasi Windows saat pengingat muncul"),
        ],
        Section::Shortcuts => vec![
            Row::Heading("Global"),
            Row::Shortcut(None, "Pencarian cepat"),
            Row::Heading("Di panel pencarian"),
            Row::Shortcut(Some("↑  ↓"), "Pilih hasil"),
            Row::Shortcut(Some("Enter"), "Buka hasil yang dipilih"),
            Row::Shortcut(Some("Esc"), "Hapus teks, lalu tutup"),
            Row::Heading("Popover dan Pengaturan"),
            Row::Shortcut(Some("Esc"), "Tutup"),
            Row::Note("Cadangan bila Alt+Spasi dipakai: Ctrl+Alt+Spasi, lalu Win+Alt+Spasi."),
        ],
    }
}

fn height(r: &Row) -> f32 {
    match r {
        Row::Switch(..) | Row::Choice(_) | Row::City | Row::Swatches(..) => ROW,
        Row::Heading(_) => HEADING,
        Row::Item(..) => ITEM_ROW,
        Row::Shortcut(None, _) => ROW,
        Row::Shortcut(..) => ITEM_ROW,
        Row::Note(_) => NOTE,
    }
}

/// Each row's rect in the content column.
pub fn row_rects(rows: &[Row]) -> Vec<Rect> {
    let (l, r) = (SIDEBAR + PAD, WIDTH - PAD);
    let mut y = HEADER + 8.0;
    rows.iter()
        .map(|row| {
            let h = height(row);
            let rect = (l, y, r, y + h);
            y += h;
            rect
        })
        .collect()
}

pub fn side_rect(i: usize) -> Rect {
    let y = HEADER + i as f32 * SIDE_ROW;
    (10.0, y, SIDEBAR - 10.0, y + SIDE_ROW - 4.0)
}

/// The switch at a row's right end.
pub fn switch_rect(row: Rect) -> Rect {
    let cy = (row.1 + row.3) / 2.0;
    (row.2 - 14.0 - 38.0, cy - 11.0, row.2 - 14.0, cy + 11.0)
}

/// The options of a choice row, left to right, ending at the row's right padding.
pub fn choice_rects(row: Rect, n: usize) -> Vec<Rect> {
    let cy = (row.1 + row.3) / 2.0;
    let (left, w) = (row.2 - 14.0 - CHOICE_WIDTH, CHOICE_WIDTH / n.max(1) as f32);
    (0..n).map(|i| (left + i as f32 * w, cy - 13.0, left + (i + 1) as f32 * w, cy + 13.0)).collect()
}

/// Up and down buttons at an order row's right end.
pub fn move_rects(row: Rect) -> (Rect, Rect) {
    let cy = (row.1 + row.3) / 2.0;
    let r = row.2 - 10.0;
    ((r - 56.0, cy - 12.0, r - 30.0, cy + 12.0), (r - 26.0, cy - 12.0, r, cy + 12.0))
}

/// The colour swatches of a swatch row, left to right, ending at the row's right padding.
pub fn swatch_rects(row: Rect, n: usize) -> Vec<Rect> {
    let cy = (row.1 + row.3) / 2.0;
    let left = row.2 - 14.0 - n as f32 * SWATCH - n.saturating_sub(1) as f32 * SWATCH_GAP;
    (0..n)
        .map(|i| {
            let x = left + i as f32 * (SWATCH + SWATCH_GAP);
            (x, cy - SWATCH / 2.0, x + SWATCH, cy + SWATCH / 2.0)
        })
        .collect()
}

pub fn field_rect(row: Rect) -> Rect {
    let cy = (row.1 + row.3) / 2.0;
    (row.2 - 14.0 - 240.0, cy - 14.0, row.2 - 14.0, cy + 14.0)
}

fn inside(r: Rect, p: (f32, f32)) -> bool {
    p.0 >= r.0 && p.0 < r.2 && p.1 >= r.1 && p.1 < r.3
}

pub fn hit(section: Section, s: &Settings, p: (f32, f32)) -> Option<Hit> {
    let (cx, cy) = CLOSE_CENTER;
    if inside((cx - 10.0, cy - 10.0, cx + 10.0, cy + 10.0), p) {
        return Some(Hit::Close);
    }
    if let Some(i) = (0..SECTIONS.len()).find(|&i| inside(side_rect(i), p)) {
        return Some(Hit::Section(SECTIONS[i].0));
    }
    let rows = rows(section, s);
    for (row, r) in rows.iter().zip(row_rects(&rows)) {
        if !inside(r, p) {
            continue;
        }
        return match row {
            Row::Switch(w, ..) => Some(Hit::Switch(*w)),
            Row::Choice(c) => choice_rects(r, c.options().len()).into_iter().position(|o| inside(o, p)).map(|i| Hit::Choice(*c, i)),
            Row::Item(i, ..) => {
                let (up, down) = move_rects(r);
                if inside(up, p) {
                    Some(Hit::Up(*i))
                } else {
                    inside(down, p).then_some(Hit::Down(*i))
                }
            }
            Row::City => inside(field_rect(r), p).then_some(Hit::City),
            Row::Swatches(..) => swatch_rects(r, PALETTE.len()).into_iter().position(|o| inside(o, p)).map(Hit::Swatch),
            Row::Heading(_) | Row::Note(_) | Row::Shortcut(..) => None,
        };
    }
    (p.1 < HEADER).then_some(Hit::Caption)
}

/// What a click changes; true when `s` changed (then save and apply it).
pub fn apply(s: &mut Settings, h: Hit) -> bool {
    match h {
        Hit::Switch(w) => {
            let v = slot(s, w);
            *v = !*v;
            true
        }
        Hit::Choice(c, i) => c.choose(s, i),
        Hit::Up(i) | Hit::Down(i) => {
            let mut ids = order(s);
            let j = if matches!(h, Hit::Up(_)) { i.checked_sub(1) } else { Some(i + 1) };
            match j {
                Some(j) if i < ids.len() && j < ids.len() => {
                    ids.swap(i, j);
                    s.items = Some(ids.iter().map(|id| id.name().to_string()).collect());
                    true
                }
                _ => false,
            }
        }
        Hit::Swatch(i) => match PALETTE.get(i) {
            Some(&(c, ..)) if c != s.widget_lyric_color => {
                s.widget_lyric_color = c;
                true
            }
            _ => false,
        },
        Hit::Close | Hit::Section(_) | Hit::City | Hit::Caption => false,
    }
}

/// The typed city: trimmed, empty means none (Windows location).
pub fn set_city(s: &mut Settings, typed: &str) -> bool {
    let city = Some(typed.trim()).filter(|c| !c.is_empty()).map(str::to_string);
    std::mem::replace(&mut s.city, city.clone()) != city
}

/// A character the city field takes: printable, not a control.
pub fn city_char(c: char, len: usize) -> bool {
    !c.is_control() && len < CITY_MAX
}

#[cfg(test)]
mod tests {
    use super::*;

    fn center(r: Rect) -> (f32, f32) {
        ((r.0 + r.2) / 2.0, (r.1 + r.3) / 2.0)
    }

    fn rect_of(section: Section, s: &Settings, pick: impl Fn(&Row) -> bool) -> Rect {
        let rows = rows(section, s);
        let rects = row_rects(&rows);
        rects[rows.iter().position(pick).unwrap()]
    }

    #[test]
    fn sidebar_and_close_are_hit() {
        let s = Settings::default();
        assert_eq!(hit(Section::General, &s, center(side_rect(3))), Some(Hit::Section(Section::Weather)));
        assert_eq!(hit(Section::General, &s, CLOSE_CENTER), Some(Hit::Close));
        assert_eq!(hit(Section::General, &s, (400.0, 10.0)), Some(Hit::Caption));
    }

    #[test]
    fn a_switch_row_flips_its_setting() {
        let mut s = Settings::default();
        let r = rect_of(Section::Bar, &s, |r| matches!(r, Row::Switch(Switch::Weather, ..)));
        let h = hit(Section::Bar, &s, center(r)).unwrap();
        assert_eq!(h, Hit::Switch(Switch::Weather));
        assert!(apply(&mut s, h));
        assert!(!s.weather);
        assert!(apply(&mut s, h));
        assert!(s.weather);
    }

    #[test]
    fn appearance_halves_pick_solid_or_glass() {
        let mut s = Settings { glass: false, ..Settings::default() };
        let opts = choice_rects(rect_of(Section::General, &s, |r| *r == Row::Choice(Choice::Appearance)), 2);
        assert_eq!(hit(Section::General, &s, center(opts[1])), Some(Hit::Choice(Choice::Appearance, 1)));
        assert!(apply(&mut s, Hit::Choice(Choice::Appearance, 1)));
        assert!(s.glass);
        assert!(!apply(&mut s, Hit::Choice(Choice::Appearance, 1)), "already glass");
        assert_eq!(hit(Section::General, &s, center(opts[0])), Some(Hit::Choice(Choice::Appearance, 0)));
    }

    #[test]
    fn dock_choices_set_edge_size_and_magnification() {
        let mut s = Settings::default();
        assert_eq!(Choice::DockEdge.selected(&s), Some(0));
        assert_eq!(Choice::DockSize.selected(&s), Some(0), "the default 32 is Kecil");
        assert_eq!(Choice::DockMagnify.selected(&s), Some(2), "the default 1.7 is Sedang");
        let opts = choice_rects(rect_of(Section::Dock, &s, |r| *r == Row::Choice(Choice::DockEdge)), 3);
        let h = hit(Section::Dock, &s, center(opts[2])).unwrap();
        assert!(apply(&mut s, h));
        assert_eq!(s.dock_edge, Edge::Right);
        assert!(apply(&mut s, Hit::Choice(Choice::DockMagnify, 0)));
        assert_eq!(s.dock_magnify, 1.0);
        assert!(!apply(&mut s, Hit::Choice(Choice::DockSize, 9)), "no such option");
        s.dock_icon = 37.0;
        assert_eq!(Choice::DockSize.selected(&s), None, "a hand-written size selects nothing");
    }

    #[test]
    fn dock_hide_choice_sits_after_the_position_and_switches_the_mode() {
        let mut s = Settings::default();
        let dock = rows(Section::Dock, &s);
        assert_eq!(dock[1], Row::Choice(Choice::DockHide));
        assert_eq!(Choice::DockHide.selected(&s), Some(1), "the default hides only for windows");
        let opts = choice_rects(rect_of(Section::Dock, &s, |r| *r == Row::Choice(Choice::DockHide)), 2);
        let h = hit(Section::Dock, &s, center(opts[0])).unwrap();
        assert!(apply(&mut s, h));
        assert_eq!(s.dock_hide, DockHide::Always);
        assert!(!apply(&mut s, Hit::Choice(Choice::DockHide, 0)), "already Selalu");
    }

    #[test]
    fn moving_items_rewrites_bar_items_by_name() {
        let mut s = Settings::default();
        assert!(!apply(&mut s, Hit::Up(0)), "first cannot go up");
        assert!(!apply(&mut s, Hit::Down(DEFAULT_ITEMS.len() - 1)), "last cannot go down");
        assert_eq!(s.items, None);
        let (_, down) = move_rects(rect_of(Section::Bar, &s, |r| matches!(r, Row::Item(0, ..))));
        assert_eq!(hit(Section::Bar, &s, center(down)), Some(Hit::Down(0)));
        assert!(apply(&mut s, Hit::Down(0)));
        assert_eq!(order(&s)[..2], [ItemId::Lyrics, ItemId::Tray]);
        let names = s.items.clone().unwrap();
        assert_eq!(names.len(), DEFAULT_ITEMS.len());
        assert!(names.iter().all(|n| ItemId::parse(n).is_some()));
    }

    #[test]
    fn switched_off_items_stay_in_the_order_list() {
        let s = Settings { weather: false, ..Settings::default() };
        let rows = rows(Section::Bar, &s);
        assert!(rows.contains(&Row::Item(3, ItemId::Weather, true)));
    }

    #[test]
    fn every_section_fits_the_window() {
        let s = Settings::default();
        for (section, ..) in SECTIONS {
            let rects = row_rects(&rows(section, &s));
            assert!(rects.last().unwrap().3 <= HEIGHT - PAD, "{section:?}");
        }
        assert!(side_rect(SECTIONS.len() - 1).3 <= HEIGHT);
        // Every choice control ends at the same right edge, whatever its option count.
        let row = (0.0, 0.0, 500.0, 46.0);
        assert_eq!(choice_rects(row, 2)[1].2, choice_rects(row, 4)[3].2);
        assert_eq!(choice_rects(row, 2)[0].0, choice_rects(row, 4)[0].0);
    }

    #[test]
    fn todo_page_sets_reminders_due_time_done_and_sound() {
        let mut s = Settings::default();
        assert_eq!(Choice::Reminders.selected(&s), Some(2), "the default 0 and 15 is \"15 mnt\"");
        assert_eq!(Choice::DueTime.selected(&s), Some(1), "the default is 09.00");
        let opts = choice_rects(rect_of(Section::Todo, &s, |r| *r == Row::Choice(Choice::Reminders)), 4);
        assert_eq!(hit(Section::Todo, &s, center(opts[3])), Some(Hit::Choice(Choice::Reminders, 3)));
        assert!(apply(&mut s, Hit::Choice(Choice::Reminders, 3)));
        assert_eq!(s.todo_offsets(), [0, 60]);
        assert!(apply(&mut s, Hit::Choice(Choice::Reminders, 0)));
        assert!(s.todo_offsets().is_empty(), "Tanpa: no reminders");
        assert!(apply(&mut s, Hit::Choice(Choice::DueTime, 3)));
        assert_eq!(s.todo_due_min(), 17 * 60);
        assert!(apply(&mut s, Hit::Switch(Switch::ShowDone)) && s.todo_show_done);
        assert!(apply(&mut s, Hit::Switch(Switch::ReminderSound)) && !s.todo_sound);
    }

    #[test]
    fn shortcuts_page_lists_the_search_shortcut_in_use_and_is_read_only() {
        assert_eq!(search_shortcut("Alt+Spasi"), ("Alt+Spasi", "Buka dari mana saja"));
        assert_eq!(search_shortcut("Ctrl+Alt+Spasi"), ("Ctrl+Alt+Spasi", "Alt+Spasi dipakai aplikasi lain"));
        assert_eq!(search_shortcut(""), ("Tidak aktif", "Semua pintasan pencarian dipakai aplikasi lain"));
        let s = Settings::default();
        let rows = rows(Section::Shortcuts, &s);
        assert_eq!(rows.iter().filter(|r| matches!(r, Row::Shortcut(None, _))).count(), 1, "one global shortcut");
        for r in row_rects(&rows) {
            assert_eq!(hit(Section::Shortcuts, &s, center(r)), None, "nothing to click");
        }
    }

    #[test]
    fn fokus_do_not_disturb_is_a_general_switch_on_by_default() {
        let mut s = Settings::default();
        assert!(s.focus_dnd);
        let r = rect_of(Section::General, &s, |r| matches!(r, Row::Switch(Switch::FocusDnd, ..)));
        assert_eq!(hit(Section::General, &s, center(r)), Some(Hit::Switch(Switch::FocusDnd)));
        assert!(apply(&mut s, Hit::Switch(Switch::FocusDnd)) && !s.focus_dnd);
    }

    #[test]
    fn widget_page_toggles_each_widget() {
        let mut s = Settings::default();
        for k in crate::widgets::ALL {
            let r = rect_of(Section::Widgets, &s, |r| matches!(r, Row::Switch(Switch::Widget(w), ..) if *w == k));
            let h = hit(Section::Widgets, &s, center(r)).unwrap();
            assert_eq!(h, Hit::Switch(Switch::Widget(k)));
            let was = s.widget_on(k);
            assert!(apply(&mut s, h));
            assert_eq!(s.widget_on(k), !was, "{k:?}");
        }
    }

    #[test]
    fn lyric_lines_choice_sets_3_4_5() {
        let mut s = Settings::default();
        assert_eq!(Choice::LyricLines.selected(&s), Some(2), "the default is 5");
        let opts = choice_rects(rect_of(Section::Widgets, &s, |r| *r == Row::Choice(Choice::LyricLines)), 3);
        for (i, n) in [(0, 3), (1, 4), (2, 5)] {
            let h = hit(Section::Widgets, &s, center(opts[i])).unwrap();
            assert_eq!(h, Hit::Choice(Choice::LyricLines, i));
            apply(&mut s, h);
            assert_eq!(s.lyric_lines(), n);
        }
    }

    #[test]
    fn swatch_click_sets_colour_and_repeat_is_no_change() {
        let mut s = Settings::default();
        let r = rect_of(Section::Widgets, &s, |r| matches!(r, Row::Swatches(..)));
        let sw = swatch_rects(r, PALETTE.len());
        let h = hit(Section::Widgets, &s, center(sw[6])).unwrap();
        assert_eq!(h, Hit::Swatch(6));
        assert!(apply(&mut s, h));
        assert_eq!(s.widget_lyric_color, PALETTE[6].0);
        assert!(!apply(&mut s, h), "already that colour");
        assert!(!apply(&mut s, Hit::Swatch(99)), "no such swatch");
        assert_eq!(hit(Section::Widgets, &s, (sw[0].0 - 4.0, center(sw[0]).1)), None, "left of the swatches");
    }

    #[test]
    fn swatch_rects_share_the_right_edge() {
        let row = (0.0, 0.0, 500.0, 46.0);
        let sw = swatch_rects(row, 8);
        assert_eq!(sw[7].2, choice_rects(row, 3)[2].2);
        assert!(sw[7].2 - sw[0].0 <= CHOICE_WIDTH);
        assert!(sw.windows(2).all(|p| p[1].0 - p[0].2 == SWATCH_GAP));
    }

    #[test]
    fn city_field_trims_and_empty_means_windows_location() {
        let mut s = Settings::default();
        let r = field_rect(rect_of(Section::Weather, &s, |r| *r == Row::City));
        assert_eq!(hit(Section::Weather, &s, center(r)), Some(Hit::City));
        assert!(set_city(&mut s, "  Bandung "));
        assert_eq!(s.city.as_deref(), Some("Bandung"));
        assert!(!set_city(&mut s, "Bandung"));
        assert!(set_city(&mut s, "   "));
        assert_eq!(s.city, None);
        assert!(!city_char('\u{8}', 0) && city_char('é', 0) && !city_char('a', CITY_MAX));
    }
}
