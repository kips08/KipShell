//! The clock's panel, macOS Notification Center style: today's date, a month calendar (weeks
//! from Monday; ‹ › or the wheel change month, the title returns to today) and two widgets,
//! weather and what's playing. The bell opens Windows' own notifications.

use super::ui::{Hovers, Ui, ACCENT, CHEVRON_LEFT, CHEVRON_RIGHT, WHITE};
use super::{Action, Page, PageId};
use crate::canvas::{Face, Font};
use crate::system::{Snapshot, WeatherState};
use island_core::calendar::{grid, long_date, shift, DAYS, INITIALS, MONTHS};
use island_core::control_layout::Rect;
use island_core::motion::{ease_out_cubic, Tween};
use island_core::weather::{degrees, emoji, label};
use std::time::Instant;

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
const BELL: &str = "\u{EA8F}";
const MUSIC: &str = "\u{EC4F}";
/// The month slides this far (DIP) as it changes, and how long that takes.
const SLIDE: f32 = 14.0;
const SLIDE_SECS: f32 = 0.24;

const HEADER: Rect = (EDGE, EDGE, WIDTH - EDGE, 68.0);
const BELL_BUTTON: Rect = (WIDTH - EDGE - 36.0, 24.0, WIDTH - EDGE, 60.0);
const MONTH_CARD: Rect = (EDGE, 80.0, WIDTH - EDGE, 80.0 + 14.0 + 26.0 + 22.0 + 6.0 * ROW + 10.0);
const ROW: f32 = 32.0;
const INSET: f32 = 12.0;
const GAP: f32 = 12.0;
const WIDGET_H: f32 = 104.0;

fn title_row() -> Rect {
    (MONTH_CARD.0 + INSET, MONTH_CARD.1 + 14.0, MONTH_CARD.2 - INSET, MONTH_CARD.1 + 40.0)
}
fn prev_button() -> Rect {
    let t = title_row();
    (t.2 - 60.0, t.1, t.2 - 30.0, t.3)
}
fn next_button() -> Rect {
    let t = title_row();
    (t.2 - 30.0, t.1, t.2, t.3)
}
fn month_title() -> Rect {
    let t = title_row();
    (t.0 - 6.0, t.1, t.2 - 66.0, t.3)
}
/// Column `c` (0 = Monday) of the day grid, between `top` and `bottom`.
fn cell(c: usize, top: f32, bottom: f32) -> Rect {
    let left = MONTH_CARD.0 + INSET;
    let w = (MONTH_CARD.2 - MONTH_CARD.0 - 2.0 * INSET) / 7.0;
    (left + c as f32 * w, top, left + (c + 1) as f32 * w, bottom)
}
fn weather_widget() -> Rect {
    let top = MONTH_CARD.3 + GAP;
    (EDGE, top, (WIDTH - GAP) / 2.0, top + WIDGET_H)
}
fn media_widget() -> Rect {
    let w = weather_widget();
    ((WIDTH + GAP) / 2.0, w.1, WIDTH - EDGE, w.3)
}
fn inside(r: Rect, (x, y): (f32, f32)) -> bool {
    x >= r.0 && x < r.2 && y >= r.1 && y < r.3
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Spot {
    Bell,
    Prev,
    Next,
    Title,
    Media,
}

pub struct Calendar {
    /// The month shown.
    month: (i32, u32),
    hovers: Hovers<Spot>,
    /// The month slide: progress and its direction (-1 back, 1 forward).
    slide: (Tween, f32),
}

impl Calendar {
    pub fn new() -> Calendar {
        let (y, m, _) = crate::clock::today();
        Calendar { month: (y, m), hovers: Hovers::default(), slide: (Tween::rest(1.0), 0.0) }
    }

    fn go(&mut self, delta: i32, now: Instant) {
        self.month = shift(self.month.0, self.month.1, delta);
        self.slide.0 = Tween::rest(0.0);
        self.slide.0.to(1.0, SLIDE_SECS, ease_out_cubic, now);
        self.slide.1 = delta.signum() as f32;
    }

    fn spot_at(&self, v: &Snapshot, pt: (f32, f32)) -> Option<Spot> {
        [(BELL_BUTTON, Spot::Bell), (prev_button(), Spot::Prev), (next_button(), Spot::Next), (month_title(), Spot::Title)]
            .into_iter()
            .chain(v.media.as_ref().map(|_| (media_widget(), Spot::Media)))
            .find(|(r, _)| inside(*r, pt))
            .map(|(_, s)| s)
    }

    fn draw_header(&self, ui: &mut Ui, today: (i32, u32, u32)) {
        let (y, m, d) = today;
        let wd = island_core::calendar::weekday(y, m, d) as usize;
        ui.label(DAYS[wd], Font::Value, (HEADER.0, HEADER.1, HEADER.2 - 48.0, HEADER.1 + 18.0), false, 0.6);
        ui.label(&long_date(y, m, d), DATE, (HEADER.0, HEADER.1 + 18.0, HEADER.2 - 48.0, HEADER.3), false, 1.0);
        let lit = self.hovers.lit(Spot::Bell, ui.now).min(2.0);
        let b = ui.at(BELL_BUTTON);
        let c = ((b.0 + b.2) / 2.0, (b.1 + b.3) / 2.0);
        ui.canvas.circle(c, (b.2 - b.0) / 2.0, WHITE, (0.12 + 0.07 * lit) * ui.alpha);
        ui.centered(BELL, Font::Icon, BELL_BUTTON, WHITE, 0.9);
    }

    fn draw_month(&self, ui: &mut Ui, today: (i32, u32, u32)) {
        let now = ui.now;
        ui.module(MONTH_CARD, MODULE_RADIUS, 0.0);
        let (y, m) = self.month;
        let t = self.slide.0.value(now);
        let (dx, fade) = ((1.0 - t) * SLIDE * self.slide.1, 0.35 + 0.65 * t);
        let title = month_title();
        ui.hover_box(title, self.hovers.lit(Spot::Title, now));
        let shifted = |r: Rect| (r.0 + dx, r.1, r.2 + dx, r.3);
        ui.label(&format!("{} {y}", MONTHS[m as usize - 1]), MONTH, shifted((title.0 + 6.0, title.1, title.2, title.3)), false, fade);
        for (r, glyph, spot) in [(prev_button(), CHEVRON_LEFT, Spot::Prev), (next_button(), CHEVRON_RIGHT, Spot::Next)] {
            ui.hover_box(r, self.hovers.lit(spot, now));
            ui.centered(glyph, Font::Icon, r, WHITE, 0.8);
        }
        let initials_top = title_row().3 + 6.0;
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

    fn draw_weather(&self, ui: &mut Ui, v: &Snapshot) {
        let r = weather_widget();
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

    fn draw_media(&self, ui: &mut Ui, v: &Snapshot) {
        let r = media_widget();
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

    fn height(&self, _v: &Snapshot) -> f32 {
        weather_widget().3 + EDGE
    }

    fn draw(&mut self, ui: &mut Ui, v: &Snapshot) {
        let today = crate::clock::today();
        self.draw_header(ui, today);
        self.draw_month(ui, today);
        self.draw_weather(ui, v);
        self.draw_media(ui, v);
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
        match spot {
            Some(Spot::Bell) => return Action::Notifications,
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

    /// Redraws once a minute so the date and today's circle move on at midnight.
    fn live_ms(&self, _v: &Snapshot) -> Option<u32> {
        Some(60_000)
    }
}
