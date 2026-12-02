//! The clock's panel, macOS Notification Center style: today's date, Windows' notifications
//! (newest first; a click opens the app, ✕ or "Hapus semua" removes them), a month calendar
//! (weeks from Monday; ‹ › or the wheel change month, the title returns to today) and two
//! widgets, weather and what's playing. Without notification access a bell opens Windows' own.
//! Days with to-dos carry a dot (red when one is overdue); a clicked day lists its to-dos in the
//! agenda under the month, today by default.

use super::ui::{Hovers, Ui, ACCENT, CHECK, CHEVRON_LEFT, CHEVRON_RIGHT, WHITE};
use super::{Action, Page, PageId};
use crate::canvas::{Face, Font};
use crate::system::{Command, Notice, Snapshot, WeatherState};
use island_core::bar::Rgb;
use island_core::calendar::{ago, days_in_month, grid, long_date, shift, weekday, DAYS, INITIALS, MONTHS};
use island_core::control_layout::Rect;
use island_core::motion::{ease_out_cubic, Tween};
use island_core::todo::{self, Edit, Task};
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
const CAPTION: Font = Font::Sized(Face::Text, true, 100);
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
/// The one-line "Tidak ada notifikasi" in place of the cards.
const EMPTY_NOTICES: f32 = SECTION_H + CARD_GAP;
/// Cards shown; the rest are counted in the section title.
/// shortcut: no scrolling list, upgrade when people keep more than a handful.
const MAX_CARDS: usize = 4;
const CLOSE_SIZE: f32 = 20.0;
/// Today's circle and the selected day's ring.
const DAY_RADIUS: f32 = 14.0;
/// Overdue dots and times, and Minggu's numbers.
const RED: Rgb = Rgb(255, 105, 97);
/// Agenda rows shown; "+N lainnya" opens the Notes & To-do window for the rest.
const AGENDA_ROWS: usize = 4;
/// From the agenda module's top edge to its first row (the title line).
const AGENDA_HEAD: f32 = INSET + 22.0;
const CHECK_RING: f32 = 8.0;
/// As on the to-do page: the check circle fills, the row holds a moment, then `SetDone` goes out.
const FILL: f32 = 0.2;
const HOLD: f32 = 0.15;
const CHECK_W: f32 = 32.0;
const TIME_W: f32 = 44.0;
/// The tallest the panel gets: agenda rows give way first, then notification cards.
/// shortcut: the owner's 1080p at 125% (864 DIP less the bar and its gap), upgrade by giving pages the work area.
const MAX_H: f32 = 824.0;

fn notices(v: &Snapshot) -> &[Notice] {
    v.notices.as_deref().unwrap_or(&[])
}

/// The notification section's height (0 when there are none) — everything below moves down by it.
fn section_height(v: &Snapshot) -> f32 {
    match v.notices.as_deref() {
        Some([]) => EMPTY_NOTICES,
        _ => cards_height(cards_shown(notices(v).len())),
    }
}
fn cards_height(n: usize) -> f32 {
    if n == 0 { 0.0 } else { SECTION_H + CARD_GAP + n as f32 * (CARD_H + CARD_GAP) + 4.0 }
}
fn agenda_height(rows: usize) -> f32 {
    AGENDA_HEAD + rows.max(1) as f32 * ROW + 6.0
}
/// The panel's height with the notification section at `dy` and `rows` agenda rows.
fn panel_height(dy: f32, rows: usize) -> f32 {
    weather_widget(dy + agenda_height(rows) + GAP).3 + EDGE
}
/// Notification cards that fit under `MAX_H` beside a one-row agenda.
fn cards_shown(n: usize) -> usize {
    (0..=n.min(MAX_CARDS)).rev().find(|&c| panel_height(cards_height(c), 1) <= MAX_H).unwrap_or(0)
}
/// Agenda rows that fit under `MAX_H` below a notification section of `dy`.
fn rows_shown(dy: f32) -> usize {
    (1..=AGENDA_ROWS).rev().find(|&k| panel_height(dy, k) <= MAX_H).unwrap_or(1)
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
/// Day grid cell `i` (0..42) of the month card at `dy`.
fn day_cell(i: usize, dy: f32) -> Rect {
    let top = title_row(dy).3 + 6.0 + 22.0 + (i / 7) as f32 * ROW;
    cell(i % 7, top, top + ROW)
}
/// The agenda module under the month, for `n` to-dos (one row at least, for the empty line).
fn agenda_card(dy: f32, n: usize) -> Rect {
    let top = month_card(dy).3 + GAP;
    (EDGE, top, WIDTH - EDGE, top + agenda_height(n.min(rows_shown(dy))))
}
fn agenda_row(dy: f32, i: usize) -> Rect {
    let a = agenda_card(dy, 1);
    let top = a.1 + AGENDA_HEAD + i as f32 * ROW;
    (a.0 + 6.0, top, a.2 - 6.0, top + ROW)
}
fn more_link(dy: f32) -> Rect {
    let a = agenda_card(dy, 1);
    (a.2 - INSET - 84.0, a.1 + INSET - 4.0, a.2 - INSET + 4.0, a.1 + INSET + 18.0)
}
/// The weather and media widgets; here `dy` also counts the agenda (`Calendar::widgets_dy`).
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
    /// A day of the month shown (1-based).
    Day(u32),
    Check(usize),
    More,
}

pub struct Calendar {
    send: fn(Command),
    /// The month shown.
    month: (i32, u32),
    hovers: Hovers<Spot>,
    /// The month slide: progress and its direction (-1 back, 1 forward).
    slide: (Tween, f32),
    /// The day of `month` the agenda lists.
    selected: Option<u32>,
    /// Ticked rows: task id, when, and whether `SetDone` went out. Rows keep their place
    /// until it does, so a second click lands on the same to-do and undoes it.
    ticked: Vec<(String, Instant, bool)>,
    /// The bell's panel: the notifications alone, without the month, agenda and widgets.
    only_notices: bool,
}

impl Calendar {
    pub fn new(send: fn(Command)) -> Calendar {
        let (y, m, d) = crate::clock::today();
        Calendar { send, month: (y, m), hovers: Hovers::default(), slide: (Tween::rest(1.0), 0.0), selected: Some(d), ticked: Vec::new(), only_notices: false }
    }

    pub fn bell(send: fn(Command)) -> Calendar {
        Calendar { only_notices: true, ..Calendar::new(send) }
    }

    /// Notification cards drawn: the bell's panel takes as many as fit the screen.
    fn shown(&self, v: &Snapshot) -> usize {
        let n = notices(v).len();
        if !self.only_notices {
            return cards_shown(n);
        }
        (0..=n).rev().find(|&c| BODY_TOP + cards_height(c) + EDGE <= MAX_H).unwrap_or(0)
    }

    fn go(&mut self, delta: i32, now: Instant) {
        self.month = shift(self.month.0, self.month.1, delta);
        self.slide.0 = Tween::rest(0.0);
        self.slide.0.to(1.0, SLIDE_SECS, ease_out_cubic, now);
        self.slide.1 = delta.signum() as f32;
        let (y, m, d) = crate::clock::today();
        self.selected = (self.month == (y, m)).then_some(d);
    }

    /// Sends `SetDone` for ticks whose animation is over (all of them when `all`).
    fn flush(&mut self, now: Instant, all: bool) {
        for (id, at, sent) in &mut self.ticked {
            if !*sent && (all || (now - *at).as_secs_f32() >= FILL + HOLD) {
                *sent = true;
                (self.send)(Command::Todo(Edit::SetDone { id: id.clone(), done: true }));
            }
        }
    }

    /// 0..1: how far a row's check circle has filled.
    fn fill(&self, id: &str, now: Instant) -> f32 {
        self.ticked.iter().find(|(t, ..)| t == id).map_or(0.0, |(_, at, _)| ease_out_cubic(((now - *at).as_secs_f32() / FILL).min(1.0)))
    }

    /// All of the selected day's to-dos (the agenda shows `rows_shown`).
    fn agenda<'a>(&self, v: &'a Snapshot) -> Vec<&'a Task> {
        match (&v.board, self.selected) {
            (Some(b), Some(d)) => todo::on_day(b, self.month.0, self.month.1, d, crate::clock::local_offset()),
            _ => Vec::new(),
        }
    }

    /// The notification section's `dy` plus the agenda module: where the widgets go.
    fn widgets_dy(&self, v: &Snapshot, dy: f32) -> f32 {
        let a = agenda_card(dy, self.agenda(v).len());
        dy + a.3 - a.1 + GAP
    }

    fn spot_at(&self, v: &Snapshot, pt: (f32, f32)) -> Option<Spot> {
        let dy = section_height(v);
        let shown = self.shown(v);
        let mut spots = Vec::new();
        if !self.only_notices {
            spots.extend([(prev_button(dy), Spot::Prev), (next_button(dy), Spot::Next), (month_title(dy), Spot::Title)]);
        }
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
        if self.only_notices {
            return spots.into_iter().find(|(r, _)| inside(*r, pt)).map(|(_, s)| s);
        }
        let (y, m) = self.month;
        let lead = weekday(y, m, 1) as usize;
        for d in 1..=days_in_month(y, m) {
            spots.push((day_cell(lead + d as usize - 1, dy), Spot::Day(d)));
        }
        let (rows, fit) = (self.agenda(v).len(), rows_shown(dy));
        for i in 0..rows.min(fit) {
            let r = agenda_row(dy, i);
            spots.push(((r.0, r.1, r.0 + CHECK_W, r.3), Spot::Check(i)));
        }
        if rows > fit {
            spots.push((more_link(dy), Spot::More));
        }
        if v.media.is_some() {
            spots.push((media_widget(self.widgets_dy(v, dy)), Spot::Media));
        }
        spots.into_iter().find(|(r, _)| inside(*r, pt)).map(|(_, s)| s)
    }

    fn draw_header(&self, ui: &mut Ui, v: &Snapshot, today: (i32, u32, u32)) {
        let (y, m, d) = today;
        let wd = island_core::calendar::weekday(y, m, d) as usize;
        let (small, big) = if self.only_notices {
            let count = match notices(v).len() {
                0 => String::new(),
                n => format!("{n} notifikasi"),
            };
            (count, "Notifikasi".to_owned())
        } else {
            (DAYS[wd].to_owned(), long_date(y, m, d))
        };
        ui.label(&small, Font::Body, (HEADER.0, HEADER.1, HEADER.2 - 48.0, HEADER.1 + 18.0), false, 0.6);
        ui.label(&big, DATE, (HEADER.0, HEADER.1 + 18.0, HEADER.2 - 48.0, HEADER.3), false, 1.0);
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
            let line = (EDGE, BODY_TOP, WIDTH - EDGE, BODY_TOP + SECTION_H);
            if v.notices.is_some() {
                ui.empty(line, BELL, "Tidak ada notifikasi");
            } else if self.only_notices {
                ui.empty(line, BELL, "Lonceng membuka notifikasi Windows");
            }
            return;
        }
        let now = ui.now;
        let shown = self.shown(v);
        let name = if self.only_notices { "Terbaru" } else { "Notifikasi" };
        let title = if all.len() > shown { format!("{name} · {}", all.len()) } else { name.to_owned() };
        ui.label(&title, MONTH, (EDGE + 4.0, BODY_TOP, WIDTH - EDGE - 100.0, BODY_TOP + SECTION_H), false, 1.0);
        let link = clear_link();
        ui.hover_box(link, self.hovers.lit(Spot::Clear, now));
        ui.label("Hapus semua", CAPTION, (link.0, link.1, link.2 - 8.0, link.3), true, 0.75);
        let unix = unix_now();
        for (i, n) in all.iter().take(shown).enumerate() {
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

    fn draw_month(&self, ui: &mut Ui, dy: f32, v: &Snapshot, today: (i32, u32, u32)) {
        let now = ui.now;
        ui.module(month_card(dy), MODULE_RADIUS, 0.0);
        let (y, m) = self.month;
        let t = self.slide.0.value(now);
        let (dx, fade) = (island_core::motion::moving((1.0 - t) * SLIDE * self.slide.1, 0.0), 0.35 + 0.65 * t);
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
        let this_month = (y, m) == (today.0, today.1);
        let dots = v.board.as_ref().map(|b| todo::due_days(b, y, m, unix_now(), crate::clock::local_offset()));
        let s = ui.scale;
        for (i, (day, current)) in grid(y, m).into_iter().enumerate() {
            let r = shifted(day_cell(i, dy));
            let p = ui.at(r);
            let center = ((p.0 + p.2) / 2.0, (p.1 + p.3) / 2.0);
            let is_today = current && this_month && day == today.2;
            let lit = if current { self.hovers.lit(Spot::Day(day), now).min(1.0) } else { 0.0 };
            if is_today {
                ui.canvas.circle(center, DAY_RADIUS * s, ACCENT, fade * ui.alpha);
            } else if lit > 0.0 {
                ui.canvas.circle(center, DAY_RADIUS * s, WHITE, 0.1 * lit * fade * ui.alpha);
            }
            if current && !is_today && self.selected == Some(day) {
                ui.canvas.circle_outline(center, DAY_RADIUS * s, ACCENT, fade * ui.alpha, 1.5 * s);
            }
            let (rgb, alpha) = match (is_today, current) {
                (true, _) => (WHITE, 1.0),
                (false, true) if i % 7 == 6 => (RED, 0.75),
                (false, true) => (WHITE, 0.88),
                (false, false) => (WHITE, 0.28),
            };
            ui.centered(&day.to_string(), if is_today { DAY_TODAY } else { DAY }, r, rgb, alpha * fade);
            // 4 DIP, 3 DIP under the number; white on today's accent circle, where an overdue
            // dot stays red inside a thin white ring so it still reads.
            if let Some(overdue) = dots.and_then(|d| d[i]) {
                let rgb = if overdue { RED } else if is_today { WHITE } else { ACCENT };
                let dot = (center.0, center.1 + 12.0 * s);
                ui.canvas.circle(dot, 2.0 * s, rgb, fade * ui.alpha);
                if is_today && overdue {
                    ui.canvas.circle_outline(dot, 2.5 * s, WHITE, fade * ui.alpha, 1.0 * s);
                }
            }
        }
    }

    fn draw_agenda(&self, ui: &mut Ui, dy: f32, v: &Snapshot, today: (i32, u32, u32)) {
        let now = ui.now;
        let tasks = self.agenda(v);
        let a = agenda_card(dy, tasks.len());
        ui.module(a, MODULE_RADIUS, 0.0);
        let head = (a.0 + INSET, a.1 + INSET, a.2 - INSET - 90.0, a.1 + INSET + 14.0);
        let first = agenda_row(dy, 0);
        let message = (first.0 + 6.0, first.1, first.2, first.3);
        let (y, m) = self.month;
        let Some(d) = self.selected else {
            ui.label("Agenda", CAPTION, head, false, 0.6);
            ui.label("Pilih tanggal untuk melihat to-do", BODY, message, false, 0.55);
            return;
        };
        let title = format!("Agenda · {}, {d} {}", DAYS[weekday(y, m, d) as usize], &MONTHS[m as usize - 1][..3]);
        ui.label(&title, CAPTION, head, false, 0.6);
        if v.board.is_none() {
            let why = if v.store_error { "Data catatan belum bisa dibuka" } else { "Notes & To-do belum siap" };
            ui.label(why, BODY, message, false, 0.55);
            return;
        }
        if tasks.is_empty() {
            let empty = if (y, m, d) == today { "Tidak ada to-do pada hari ini" } else { "Tidak ada to-do" };
            ui.empty(message, "\u{E787}", empty);
            return;
        }
        let fit = rows_shown(dy);
        if tasks.len() > fit {
            let link = more_link(dy);
            ui.hover_box(link, self.hovers.lit(Spot::More, now));
            ui.label(&format!("+{} lainnya", tasks.len() - fit), CAPTION, (link.0, link.1, link.2 - 8.0, link.3), true, 0.75);
        }
        let (unix, offset, s) = (unix_now(), crate::clock::local_offset(), ui.scale);
        for (i, t) in tasks.iter().take(fit).enumerate() {
            let r = agenda_row(dy, i);
            // The check circle, drawn as on the to-do page.
            let (cx, cy) = (r.0 + 8.0 + CHECK_RING, (r.1 + r.3) / 2.0);
            let box_ = (cx - CHECK_RING, cy - CHECK_RING, cx + CHECK_RING, cy + CHECK_RING);
            let lit = self.hovers.lit(Spot::Check(i), now).min(1.0);
            ui.canvas.rounded(ui.at(box_), CHECK_RING * s, WHITE, 0.08 * lit * ui.alpha, Some((WHITE, (0.55 + 0.3 * lit) * ui.alpha)));
            let fill = self.fill(&t.id, now);
            if fill > 0.0 {
                ui.canvas.circle(ui.point(cx, cy), CHECK_RING * fill * s, ACCENT, ui.alpha);
                ui.centered(CHECK, Font::Sized(Face::Icons, false, 100), box_, WHITE, fill);
            }
            let ticked = fill > 0.0;
            let due = t.due.unwrap_or_default();
            let (_, _, _, hh, mm) = todo::local_parts(due, offset);
            let (rgb, ta) = if due < unix { (RED, 1.0) } else { (WHITE, crate::glass::text_alpha(0.9)) };
            let tr = ui.at((r.0 + CHECK_W, r.1, r.0 + CHECK_W + TIME_W, r.3));
            ui.canvas.text_in(&format!("{hh:02}.{mm:02}"), Font::Body, tr, false, rgb, ta * ui.alpha);
            ui.label(&t.title, BODY, (r.0 + CHECK_W + TIME_W, r.1, r.2 - 8.0, r.3), false, if ticked { 0.5 } else { 0.92 });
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
        let panel = ui.canvas.push_scale(center, 1.5);
        ui.centered(icon, Font::Emoji, (cx - 11.0, cy - 11.0, cx + 11.0, cy + 11.0), WHITE, 1.0);
        ui.canvas.set_transform(&panel);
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
        if self.only_notices { PageId::Notifications } else { PageId::Calendar }
    }

    fn width(&self) -> f32 {
        WIDTH
    }

    fn radius(&self) -> f32 {
        PANEL_RADIUS
    }

    fn height(&self, v: &Snapshot) -> f32 {
        if self.only_notices {
            let list = if self.shown(v) == 0 { EMPTY_NOTICES } else { cards_height(self.shown(v)) };
            return BODY_TOP + list + EDGE;
        }
        weather_widget(self.widgets_dy(v, section_height(v))).3 + EDGE
    }

    fn draw(&mut self, ui: &mut Ui, v: &Snapshot) {
        let today = crate::clock::today();
        let dy = section_height(v);
        self.draw_header(ui, v, today);
        self.draw_notices(ui, v);
        if self.only_notices {
            return;
        }
        self.draw_month(ui, dy, v, today);
        self.draw_agenda(ui, dy, v, today);
        let wy = self.widgets_dy(v, dy);
        self.draw_weather(ui, wy, v);
        self.draw_media(ui, wy, v);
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
            Some(Spot::Day(d)) => self.selected = Some(d),
            Some(Spot::Check(i)) => {
                if let Some(t) = self.agenda(v).get(i) {
                    // A second click undoes the tick: before it went out it is just dropped.
                    match self.ticked.iter().position(|(id, ..)| *id == t.id) {
                        None => self.ticked.push((t.id.clone(), now, false)),
                        Some(k) => {
                            if self.ticked.remove(k).2 {
                                (self.send)(Command::Todo(Edit::SetDone { id: t.id.clone(), done: false }));
                            }
                        }
                    }
                }
            }
            // The window opens on the first to-do the agenda had no room for.
            Some(Spot::More) => {
                let first_hidden = self.agenda(v).get(rows_shown(section_height(v))).map(|t| t.id.clone());
                return Action::OpenTodo(first_hidden);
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
        if delta == 0.0 || self.only_notices {
            return false;
        }
        // Wheel down (negative) moves on to the next month, like scrolling a list of months.
        self.go(if delta < 0.0 { 1 } else { -1 }, now);
        true
    }

    fn busy(&mut self, now: Instant) -> bool {
        self.flush(now, false);
        let hover = self.hovers.busy(now);
        hover || !self.slide.0.done(now) || self.ticked.iter().any(|(_, _, sent)| !sent)
    }

    fn snapshot(&mut self, v: &Snapshot) -> bool {
        // A tick stays drawn until the board shows the task done (or gone), so a reopened one draws open.
        let undone = |id: &str| v.board.as_ref().is_some_and(|b| b.tasks.iter().any(|t| t.id == id && t.done_at.is_none()));
        self.ticked.retain(|(id, _, sent)| !sent || undone(id));
        true
    }

    fn closed(&mut self) {
        self.flush(Instant::now(), true);
    }

    /// Redraws every 30 s so "5 mnt lalu", the date and today's circle stay current.
    fn live_ms(&self, _v: &Snapshot) -> Option<u32> {
        Some(30_000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::sync::Arc;

    thread_local! {
        static SENT: RefCell<Vec<Command>> = const { RefCell::new(Vec::new()) };
    }

    fn capture(c: Command) {
        SENT.with(|s| s.borrow_mut().push(c));
    }

    fn sent() -> Vec<Command> {
        SENT.with(|s| s.borrow_mut().drain(..).collect())
    }

    /// `n` to-dos due today at 12:00 + i minutes, and `notes` notifications.
    fn snap(n: usize, notes: usize, done: bool) -> Snapshot {
        let (y, m, d) = crate::clock::today();
        let noon = todo::from_local((y, m, d, 12, 0), crate::clock::local_offset());
        let tasks = (0..n)
            .map(|i| Task {
                id: format!("t{i}"),
                group: crate::store::TUGAS.into(),
                parent: None,
                title: "Contoh".into(),
                description: String::new(),
                due: Some(noon + i as i64 * 60),
                priority: todo::Priority::None,
                done_at: done.then_some(1),
                created_at: 1,
                updated_at: 1,
                deleted_at: None,
                repeat: todo::Repeat::None,
            })
            .collect();
        let notice = |i| Notice { id: i, app: String::new(), aumid: String::new(), title: String::new(), body: String::new(), time: 0 };
        Snapshot { board: Some(Arc::new(todo::Board { tasks, ..Default::default() })), notices: Some((0..notes as u32).map(notice).collect()), ..Snapshot::default() }
    }

    fn click(c: &mut Calendar, v: &Snapshot, r: Rect) -> Action {
        let pt = (r.0 + 4.0, (r.1 + r.3) / 2.0);
        c.down(pt, v, Instant::now());
        c.up(pt, v, Instant::now())
    }

    #[test]
    fn no_notifications_take_one_line_but_no_access_takes_none() {
        assert_eq!(section_height(&snap(0, 0, false)), EMPTY_NOTICES);
        assert_eq!(section_height(&Snapshot { notices: None, ..snap(0, 0, false) }), 0.0);
    }

    #[test]
    fn the_panel_never_outgrows_the_screen() {
        for notes in 0..=6 {
            for n in 0..=8 {
                let v = snap(n, notes, false);
                let h = Calendar::new(capture).height(&v);
                assert!(h <= MAX_H, "{notes} notices, {n} to-dos: {h}");
            }
        }
        // Agenda rows give way first, then cards.
        assert_eq!(rows_shown(section_height(&snap(0, 1, false))), AGENDA_ROWS);
        assert_eq!(rows_shown(section_height(&snap(0, 2, false))), 3);
        assert_eq!(cards_shown(4), 2);
    }

    #[test]
    fn a_tick_waits_for_its_fill_and_a_second_click_cancels_it() {
        let mut c = Calendar::new(capture);
        let v = snap(2, 0, false);
        sent();
        let r = agenda_row(section_height(&v), 0);
        let later = || Instant::now() + std::time::Duration::from_secs_f32(FILL + HOLD + 0.1);
        click(&mut c, &v, r);
        assert!(c.busy(Instant::now()) && sent().is_empty(), "nothing goes out while the circle fills");
        // Nothing was sent, so the board still lists t0 at row 0: the second click undoes it.
        c.snapshot(&v);
        click(&mut c, &v, r);
        c.busy(later());
        assert!(sent().is_empty(), "the undo cancels t0 and never ticks t1");
        assert!(c.ticked.is_empty());
        // Left alone, the tick goes out once the fill is over and clears when the board has it done.
        click(&mut c, &v, r);
        c.busy(later());
        assert!(matches!(&sent()[..], [Command::Todo(Edit::SetDone { id, done: true })] if id == "t0"));
        c.snapshot(&snap(1, 0, true));
        assert!(c.ticked.is_empty(), "done on the board: reopened later, it draws unticked");
    }

    #[test]
    fn the_bell_panel_lists_notifications_only() {
        let c = Calendar::bell(capture);
        assert_eq!(c.id(), PageId::Notifications);
        let v = snap(3, 3, false);
        assert_eq!(c.height(&v), BODY_TOP + cards_height(3) + EDGE, "no month, agenda or widgets");
        assert!(c.spot_at(&v, (day_cell(20, section_height(&v)).0 + 4.0, day_cell(20, section_height(&v)).1 + 4.0)).is_none());
        // More cards than the clock's panel, still within the screen; none at all is one line.
        for notes in 0..=12 {
            assert!(c.height(&snap(0, notes, false)) <= MAX_H, "{notes} notices");
        }
        assert!(c.shown(&snap(0, 12, false)) > MAX_CARDS);
        assert_eq!(c.height(&snap(0, 0, false)), BODY_TOP + EMPTY_NOTICES + EDGE);
    }

    #[test]
    fn more_focuses_the_first_hidden_to_do() {
        let mut c = Calendar::new(capture);
        let v = snap(AGENDA_ROWS + 2, 0, false);
        let a = click(&mut c, &v, more_link(section_height(&v)));
        assert!(matches!(a, Action::OpenTodo(Some(ref id)) if id == "t4"), "{:?}", matches!(a, Action::OpenTodo(None)));
    }
}
