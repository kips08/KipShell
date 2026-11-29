//! The clock's panel, macOS Notification Center style: today's date, Windows' notifications
//! (newest first; a click opens the app, ✕ or "Hapus semua" removes them), a month calendar
//! (weeks from Monday; ‹ › or the wheel change month, the title returns to today) and two
//! widgets, weather and what's playing. Without notification access a bell opens Windows' own.

use super::ui::{Hovers, Ui, ACCENT, CHEVRON_LEFT, CHEVRON_RIGHT, WHITE};
use super::{Action, Page, PageId};
use crate::canvas::{Face, Font};
use crate::system::{Command, Notice, Snapshot, WeatherState};
use island_core::calendar::{ago, grid, long_date, shift, DAYS, INITIALS, MONTHS};
use island_core::control_layout::Rect;
use island_core::motion::{ease_out_cubic, Tween};
use island_core::weather::{degrees, emoji, label};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const WIDTH: f32 = 324.0;
const EDGE: f32 = 16.0;
const PANEL_RADIUS: f32 = 26.0;
const MODULE_RADIUS: f32 = 20.0;
const DATE: Font = Font::Sized(Face::Display, true, 200);
const MONTH: Font = Font::Sized(Face::Text, true, 135);
const DAY: Font = Font::Sized(Face::Text, false, 120);
const DAY_TODAY: Font = Font::Sized(Face::Text, true, 120);
const TEMP: Font = Font::Sized(Face::Display, true, 220);
/// Weekday initials and the widgets' small lines.
const CAPTION: Font = Font::Sized(Face::Text, true, 95);
const BODY: Font = Font::Sized(Face::Text, false, 115);
const BELL: &str = "\u{EA8F}";
const MUSIC: &str = "\u{EC4F}";
const CLOSE: &str = "\u{E711}";
/// The month slides this far (DIP) as it changes, and how long that takes.
const SLIDE: f32 = 14.0;
const SLIDE_SECS: f32 = 0.24;

const HEADER: Rect = (EDGE, EDGE, WIDTH - EDGE, 68.0);
const BELL_BUTTON: Rect = (WIDTH - EDGE - 36.0, 24.0, WIDTH - EDGE, 60.0);
/// Where the content under the header starts.
const BODY_TOP: f32 = 80.0;
const ROW: f32 = 32.0;
const MONTH_H: f32 = 14.0 + 26.0 + 22.0 + 6.0 * ROW + 10.0;
const INSET: f32 = 12.0;
const GAP: f32 = 12.0;
const WIDGET_H: f32 = 104.0;
const SECTION_H: f32 = 24.0;
const CARD_H: f32 = 70.0;
const CARD_GAP: f32 = 8.0;
/// Cards shown; the rest are counted in the section title.
/// shortcut: no scrolling list, upgrade when people keep more than a handful.
const MAX_CARDS: usize = 4;
const CLOSE_SIZE: f32 = 20.0;

fn notices(v: &Snapshot) -> &[Notice] {
    v.notices.as_deref().unwrap_or(&[])
}

/// The notification section's height (0 when there are none) — everything below moves down by it.
fn section_height(v: &Snapshot) -> f32 {
    match notices(v).len().min(MAX_CARDS) {
        0 => 0.0,
        n => SECTION_H + CARD_GAP + n as f32 * (CARD_H + CARD_GAP) + 4.0,
    }
}
fn clear_link() -> Rect {
    (WIDTH - EDGE - 96.0, BODY_TOP, WIDTH - EDGE, BODY_TOP + SECTION_H)
}
fn card(i: usize) -> Rect {
    let top = BODY_TOP + SECTION_H + CARD_GAP + i as f32 * (CARD_H + CARD_GAP);
    (EDGE, top, WIDTH - EDGE, top + CARD_H)
}
fn close_button(i: usize) -> Rect {
    let c = card(i);
    (c.2 - 8.0 - CLOSE_SIZE, c.1 + 8.0, c.2 - 8.0, c.1 + 8.0 + CLOSE_SIZE)
}
fn month_card(dy: f32) -> Rect {
    (EDGE, BODY_TOP + dy, WIDTH - EDGE, BODY_TOP + dy + MONTH_H)
}
fn title_row(dy: f32) -> Rect {
    let m = month_card(dy);
    (m.0 + INSET, m.1 + 14.0, m.2 - INSET, m.1 + 40.0)
}
fn prev_button(dy: f32) -> Rect {
    let t = title_row(dy);
    (t.2 - 60.0, t.1, t.2 - 30.0, t.3)
}
fn next_button(dy: f32) -> Rect {
    let t = title_row(dy);
    (t.2 - 30.0, t.1, t.2, t.3)
}
fn month_title(dy: f32) -> Rect {
    let t = title_row(dy);
    (t.0 - 6.0, t.1, t.2 - 66.0, t.3)
}
/// Column `c` (0 = Monday) of the day grid, between `top` and `bottom`.
fn cell(c: usize, top: f32, bottom: f32) -> Rect {
    let left = EDGE + INSET;
    let w = (WIDTH - 2.0 * (EDGE + INSET)) / 7.0;
    (left + c as f32 * w, top, left + (c + 1) as f32 * w, bottom)
}
fn weather_widget(dy: f32) -> Rect {
    let top = month_card(dy).3 + GAP;
    (EDGE, top, (WIDTH - GAP) / 2.0, top + WIDGET_H)
}
fn media_widget(dy: f32) -> Rect {
    let w = weather_widget(dy);
    ((WIDTH + GAP) / 2.0, w.1, WIDTH - EDGE, w.3)
}
fn inside(r: Rect, (x, y): (f32, f32)) -> bool {
    x >= r.0 && x < r.2 && y >= r.1 && y < r.3
}
fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Spot {
    Bell,
    Clear,
    Card(usize),
    Close(usize),
    Prev,
    Next,
    Title,
    Media,
}

pub struct Calendar {
    send: fn(Command),
    /// The month shown.
    month: (i32, u32),
    hovers: Hovers<Spot>,
    /// The month slide: progress and its direction (-1 back, 1 forward).
    slide: (Tween, f32),
}

impl Calendar {
    pub fn new(send: fn(Command)) -> Calendar {
        let (y, m, _) = crate::clock::today();
        Calendar { send, month: (y, m), hovers: Hovers::default(), slide: (Tween::rest(1.0), 0.0) }
    }

    fn go(&mut self, delta: i32, now: Instant) {
        self.month = shift(self.month.0, self.month.1, delta);
        self.slide.0 = Tween::rest(0.0);
        self.slide.0.to(1.0, SLIDE_SECS, ease_out_cubic, now);
        self.slide.1 = delta.signum() as f32;
    }

    fn spot_at(&self, v: &Snapshot, pt: (f32, f32)) -> Option<Spot> {
        let dy = section_height(v);
        let shown = notices(v).len().min(MAX_CARDS);
        let mut spots = vec![(prev_button(dy), Spot::Prev), (next_button(dy), Spot::Next), (month_title(dy), Spot::Title)];
        if v.notices.is_none() {
            spots.push((BELL_BUTTON, Spot::Bell));
        }
        if shown > 0 {
            spots.push((clear_link(), Spot::Clear));
        }
        // The ✕ before its card, so it wins inside the card.
        for i in 0..shown {
            spots.push((close_button(i), Spot::Close(i)));
            spots.push((card(i), Spot::Card(i)));
        }
        if v.media.is_some() {
            spots.push((media_widget(dy), Spot::Media));
        }
        spots.into_iter().find(|(r, _)| inside(*r, pt)).map(|(_, s)| s)
    }

    fn draw_header(&self, ui: &mut Ui, v: &Snapshot, today: (i32, u32, u32)) {
        let (y, m, d) = today;
        let wd = island_core::calendar::weekday(y, m, d) as usize;
        ui.label(DAYS[wd], Font::Value, (HEADER.0, HEADER.1, HEADER.2 - 48.0, HEADER.1 + 18.0), false, 0.6);
        ui.label(&long_date(y, m, d), DATE, (HEADER.0, HEADER.1 + 18.0, HEADER.2 - 48.0, HEADER.3), false, 1.0);
        if v.notices.is_none() {
            let lit = self.hovers.lit(Spot::Bell, ui.now).min(2.0);
            let b = ui.at(BELL_BUTTON);
            let c = ((b.0 + b.2) / 2.0, (b.1 + b.3) / 2.0);
            ui.canvas.circle(c, (b.2 - b.0) / 2.0, WHITE, (0.12 + 0.07 * lit) * ui.alpha);
            ui.centered(BELL, Font::Icon, BELL_BUTTON, WHITE, 0.9);
        }
    }

    fn draw_notices(&self, ui: &mut Ui, v: &Snapshot) {
        let all = notices(v);
        if all.is_empty() {
            return;
        }
        let now = ui.now;
        let title = if all.len() > MAX_CARDS { format!("Notifikasi · {}", all.len()) } else { "Notifikasi".to_owned() };
        ui.label(&title, MONTH, (EDGE + 4.0, BODY_TOP, WIDTH - EDGE - 100.0, BODY_TOP + SECTION_H), false, 1.0);
        let link = clear_link();
        ui.hover_box(link, self.hovers.lit(Spot::Clear, now));
        ui.label("Hapus semua", CAPTION, (link.0, link.1, link.2 - 8.0, link.3), true, 0.75);
        let unix = unix_now();
        for (i, n) in all.iter().take(MAX_CARDS).enumerate() {
            let r = card(i);
            let lit = self.hovers.lit(Spot::Card(i), now).max(self.hovers.lit(Spot::Close(i), now)).min(1.0);
            ui.module(r, MODULE_RADIUS, lit);
            let inner = (r.0 + 14.0, r.1 + 10.0, r.2 - 14.0, r.3 - 10.0);
            let app = if n.app.is_empty() { "Aplikasi" } else { &n.app };
            ui.label(&app.to_uppercase(), CAPTION, (inner.0, inner.1, inner.2 - 70.0, inner.1 + 14.0), false, 0.55);
            // The ✕ takes the time's place while the card is under the cursor.
            if lit > 0.0 {
                let b = close_button(i);
                let p = ui.at(b);
                let held = self.hovers.lit(Spot::Close(i), now).min(2.0);
                ui.canvas.circle(((p.0 + p.2) / 2.0, (p.1 + p.3) / 2.0), (p.2 - p.0) / 2.0, WHITE, (0.14 + 0.08 * held) * lit * ui.alpha);
                ui.centered(CLOSE, Font::Sized(Face::Icons, false, 80), b, WHITE, 0.9 * lit);
            }
            ui.label(&ago(unix, n.time), CAPTION, (inner.0, inner.1, inner.2, inner.1 + 14.0), true, 0.5 * (1.0 - lit));
            ui.label(&n.title, Font::Value, (inner.0, inner.1 + 17.0, inner.2, inner.1 + 33.0), false, 1.0);
            let body = n.body.lines().next().unwrap_or("");
            ui.label(body, BODY, (inner.0, inner.1 + 34.0, inner.2, inner.3), false, 0.75);
        }
    }

    fn draw_month(&self, ui: &mut Ui, dy: f32, today: (i32, u32, u32)) {
        let now = ui.now;
        ui.module(month_card(dy), MODULE_RADIUS, 0.0);
        let (y, m) = self.month;
        let t = self.slide.0.value(now);
        let (dx, fade) = ((1.0 - t) * SLIDE * self.slide.1, 0.35 + 0.65 * t);
        let title = month_title(dy);
        ui.hover_box(title, self.hovers.lit(Spot::Title, now));
        let shifted = |r: Rect| (r.0 + dx, r.1, r.2 + dx, r.3);
        ui.label(&format!("{} {y}", MONTHS[m as usize - 1]), MONTH, shifted((title.0 + 6.0, title.1, title.2, title.3)), false, fade);
        for (r, glyph, spot) in [(prev_button(dy), CHEVRON_LEFT, Spot::Prev), (next_button(dy), CHEVRON_RIGHT, Spot::Next)] {
            ui.hover_box(r, self.hovers.lit(spot, now));
            ui.centered(glyph, Font::Icon, r, WHITE, 0.8);
        }
        let initials_top = title_row(dy).3 + 6.0;
        for (c, initial) in INITIALS.iter().enumerate() {
            ui.centered(initial, CAPTION, cell(c, initials_top, initials_top + 16.0), WHITE, 0.45);
        }
        let rows_top = initials_top + 22.0;
        let this_month = (y, m) == (today.0, today.1);
        for (i, (day, current)) in grid(y, m).into_iter().enumerate() {
            let top = rows_top + (i / 7) as f32 * ROW;
            let r = shifted(cell(i % 7, top, top + ROW));
            let is_today = current && this_month && day == today.2;
            if is_today {
                let p = ui.at(r);
                let radius = 14.0 * ui.scale;
                ui.canvas.circle(((p.0 + p.2) / 2.0, (p.1 + p.3) / 2.0), radius, ACCENT, fade * ui.alpha);
            }
            let alpha = if is_today { 1.0 } else if current { 0.88 } else { 0.28 };
            ui.centered(&day.to_string(), if is_today { DAY_TODAY } else { DAY }, r, WHITE, alpha * fade);
        }
    }

    fn draw_weather(&self, ui: &mut Ui, dy: f32, v: &Snapshot) {
        let r = weather_widget(dy);
        ui.module(r, MODULE_RADIUS, 0.0);
        let inner = (r.0 + 14.0, r.1 + 12.0, r.2 - 12.0, r.3 - 12.0);
        let (icon, big, line, place) = match &v.weather {
            WeatherState::Ready(w) => (emoji(w.code, w.is_day), degrees(w.temp_c), label(w.code).to_owned(), w.place.as_str()),
            WeatherState::Waiting => ("⏳", "—".to_owned(), "Memuat cuaca…".to_owned(), ""),
            WeatherState::Failed(_) => ("🌐", "—".to_owned(), "Cuaca tidak tersedia".to_owned(), ""),
            WeatherState::Off => ("🌤️", "—".to_owned(), "Cuaca dimatikan".to_owned(), ""),
        };
        ui.label(place, CAPTION, (inner.0 + 30.0, inner.1 + 3.0, inner.2, inner.1 + 19.0), false, 0.65);
        let (cx, cy) = (inner.0 + 11.0, inner.1 + 11.0);
        let center = ui.point(cx, cy);
        ui.canvas.scale_around(center, 1.5);
        ui.centered(icon, Font::Emoji, (cx - 11.0, cy - 11.0, cx + 11.0, cy + 11.0), WHITE, 1.0);
        ui.canvas.scale_around(center, 1.0);
        ui.label(&big, TEMP, (inner.0, inner.1 + 28.0, inner.2, inner.1 + 58.0), false, 1.0);
        ui.label(&line, CAPTION, (inner.0, inner.3 - 16.0, inner.2, inner.3), false, 0.65);
    }

    fn draw_media(&self, ui: &mut Ui, dy: f32, v: &Snapshot) {
        let r = media_widget(dy);
        ui.module(r, MODULE_RADIUS, self.hovers.lit(Spot::Media, ui.now).min(1.0));
        let inner = (r.0 + 14.0, r.1 + 12.0, r.2 - 12.0, r.3 - 12.0);
        ui.label(MUSIC, Font::Icon, (inner.0, inner.1, inner.2, inner.1 + 22.0), false, 0.85);
        match &v.media {
            Some(m) => {
                let state = if m.playing { "Sedang diputar" } else { "Dijeda" };
                ui.label(state, CAPTION, (inner.0, inner.1 + 28.0, inner.2, inner.1 + 40.0), false, 0.55);
                ui.label(&m.title, Font::Value, (inner.0, inner.1 + 42.0, inner.2, inner.1 + 60.0), false, 1.0);
                let by = if m.artist.is_empty() { &m.app } else { &m.artist };
                ui.label(by, CAPTION, (inner.0, inner.3 - 16.0, inner.2, inner.3), false, 0.65);
            }
            None => ui.label("Tidak ada yang diputar", CAPTION, (inner.0, inner.3 - 16.0, inner.2, inner.3), false, 0.5),
        }
    }
}

impl Page for Calendar {
    fn id(&self) -> PageId {
        PageId::Calendar
    }

    fn width(&self) -> f32 {
        WIDTH
    }

    fn radius(&self) -> f32 {
        PANEL_RADIUS
    }

    fn height(&self, v: &Snapshot) -> f32 {
        weather_widget(section_height(v)).3 + EDGE
    }

    fn draw(&mut self, ui: &mut Ui, v: &Snapshot) {
        let today = crate::clock::today();
        let dy = section_height(v);
        self.draw_header(ui, v, today);
        self.draw_notices(ui, v);
        self.draw_month(ui, dy, today);
        self.draw_weather(ui, dy, v);
        self.draw_media(ui, dy, v);
    }

    fn hover(&mut self, pt: Option<(f32, f32)>, v: &Snapshot, now: Instant) -> bool {
        let spot = pt.and_then(|p| self.spot_at(v, p));
        self.hovers.set(spot, now)
    }

    fn down(&mut self, pt: (f32, f32), v: &Snapshot, _now: Instant) -> bool {
        self.hovers.pressed = self.spot_at(v, pt);
        false
    }

    fn up(&mut self, pt: (f32, f32), v: &Snapshot, now: Instant) -> Action {
        let pressed = self.hovers.pressed.take();
        let spot = self.spot_at(v, pt).filter(|s| Some(*s) == pressed);
        let shown = notices(v);
        match spot {
            Some(Spot::Bell) => return Action::Notifications,
            Some(Spot::Clear) => (self.send)(Command::NoticeClear),
            Some(Spot::Close(i)) => {
                if let Some(n) = shown.get(i) {
                    (self.send)(Command::NoticeDismiss(n.id));
                }
            }
            // Like macOS: the app opens and its notification is done.
            Some(Spot::Card(i)) => {
                if let Some(n) = shown.get(i) {
                    (self.send)(Command::NoticeDismiss(n.id));
                    if !n.aumid.is_empty() {
                        return Action::Activate(n.aumid.clone());
                    }
                }
            }
            Some(Spot::Prev) => self.go(-1, now),
            Some(Spot::Next) => self.go(1, now),
            Some(Spot::Title) => {
                let (y, m, _) = crate::clock::today();
                let delta = (y * 12 + m as i32) - (self.month.0 * 12 + self.month.1 as i32);
                if delta != 0 {
                    self.go(delta, now);
                }
            }
            Some(Spot::Media) => {
                if let Some(m) = &v.media {
                    return Action::Activate(m.aumid.clone());
                }
            }
            None => {}
        }
        Action::None
    }

    fn wheel(&mut self, _pt: (f32, f32), delta: f32, _v: &Snapshot, now: Instant) -> bool {
        if delta == 0.0 {
            return false;
        }
        // Wheel down (negative) moves on to the next month, like scrolling a list of months.
        self.go(if delta < 0.0 { 1 } else { -1 }, now);
        true
    }

    fn busy(&mut self, now: Instant) -> bool {
        let hover = self.hovers.busy(now);
        hover || !self.slide.0.done(now)
    }

    /// Redraws every 30 s so "5 mnt lalu", the date and today's circle stay current.
    fn live_ms(&self, _v: &Snapshot) -> Option<u32> {
        Some(30_000)
    }
}
