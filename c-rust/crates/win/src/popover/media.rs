//! Media page (spec section 9): the player (cover, title, progress with seeking,
//! previous/play/next) and the lyrics (the current line kept in the middle, a click seeks to a
//! line). Switching between the two crossfades inside the page while the window resizes.

use super::ui::{Hovers, Ui, WHITE};
use super::{Action, Page, PageId, RADIUS};
use crate::canvas::{Canvas, Face, Font};
use crate::cover;
use crate::system::{Command, LyricsState, Media, Snapshot};
use island_core::bar::Rgb;
use island_core::control_layout::{contains, Rect};
use island_core::lyrics::{current, until_next, Found};
use island_core::media::{clock, lyric_timer_ms, position_now, remaining};
use island_core::media_layout::{clamp_scroll, follow, seek_at, stack, Lyrics, Player, LIST, WIDTH};
use island_core::motion::{ease_out_cubic, linear, Tween, CROSSFADE, TEXT_CHANGE};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;

const TINT_ALPHA: f32 = 0.20;
const WHEEL_STEP: f32 = 60.0;
/// Auto-follow pauses this long after a manual scroll.
const MANUAL: Duration = Duration::from_secs(3);
/// A seek shows at once and wins over the player's reports for this long.
const WISH_SEEK: Duration = Duration::from_secs(2);
const LINE_GAP: f32 = 10.0;
const LINE_INSET: f32 = 8.0;
const LINE_MIN: f32 = 21.0;
const CURRENT_MIN: f32 = 26.0;
// Segoe Fluent Icons.
const PREV: &str = "\u{E892}";
const PLAY: &str = "\u{E768}";
const PAUSE: &str = "\u{E769}";
const NEXT: &str = "\u{E893}";
const NOTE: &str = "\u{E8D6}";
const LYRICS_GLYPH: &str = "\u{E8FD}";
const TITLE_FONT: Font = Font::Sized(Face::Text, true, 140);
const SMALL_FONT: Font = Font::Sized(Face::Text, false, 110);
const CAPTION_FONT: Font = Font::Sized(Face::Text, false, 115);
const LINE_FONT: Font = Font::Sized(Face::Text, false, 150);
const CURRENT_FONT: Font = Font::Sized(Face::Display, true, 190);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum View {
    Player,
    Lyrics,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Spot {
    Cover,
    Bar,
    Prev,
    Play,
    Next,
    ToLyrics,
    Header,
    Line(usize),
}

pub struct MediaPage {
    send: fn(Command),
    view: View,
    /// The view fading out after a switch, and when the switch began.
    old_view: Option<(View, Instant)>,
    lyrics_enabled: bool,
    /// The cover for the snapshot's bytes: bitmap of the popover canvas and its tint.
    cover: Option<(Arc<Vec<u8>>, Option<(ID2D1Bitmap, Rgb)>)>,
    hovers: Hovers<Spot>,
    /// The position shown while the progress bar is dragged (seconds).
    drag: Option<f64>,
    seek_wish: Option<(f64, Instant)>,
    scroll: Tween,
    /// Jump to the current line on the next frame (opening, switching to the lyrics).
    snap_scroll: bool,
    manual_until: Option<Instant>,
    /// Lyric lines' tops and heights (DIPs) for (lyrics, current line, scale), and the total.
    lines: Vec<(f32, f32)>,
    lines_key: (usize, Option<usize>, u32),
    total: f32,
}

impl MediaPage {
    pub fn new(send: fn(Command), view: View, lyrics_enabled: bool) -> MediaPage {
        MediaPage {
            send,
            view,
            old_view: None,
            lyrics_enabled,
            cover: None,
            hovers: Hovers::default(),
            drag: None,
            seek_wish: None,
            scroll: Tween::rest(0.0),
            snap_scroll: true,
            manual_until: None,
            lines: Vec::new(),
            lines_key: (0, None, 0),
            total: 0.0,
        }
    }

    /// Where playback is as shown: the dragged spot, a fresh seek, or the player's report.
    fn now(&self, m: &Media) -> f64 {
        if let Some(d) = self.drag {
            return d;
        }
        if let Some((at, when)) = self.seek_wish.filter(|(_, t)| t.elapsed() < WISH_SEEK) {
            return position_now(at, when.elapsed().as_secs_f64(), m.playing, m.duration);
        }
        position_now(m.position, m.updated.elapsed().as_secs_f64(), m.playing, m.duration)
    }

    fn message(&self, v: &Snapshot, m: &Media) -> &'static str {
        if !self.lyrics_enabled {
            return "Lirik dimatikan (lyrics.enabled)";
        }
        message(v, m)
    }

    fn cover_of(&mut self, ui: &mut Ui, m: &Media) -> Option<(ID2D1Bitmap, Rgb)> {
        cover_of(&mut self.cover, ui.canvas, m)
    }

    fn set_view(&mut self, view: View, now: Instant) {
        if view != self.view {
            self.old_view = Some((self.view, now));
            self.view = view;
            self.hovers.clear();
            self.snap_scroll = view == View::Lyrics;
            self.manual_until = None;
        }
    }

    /// A round button: hover box, the glyph dimmed when disabled.
    fn button(&self, ui: &mut Ui, r: Rect, spot: Spot, glyph: &str, size: u16, enabled: bool) {
        if enabled {
            ui.hover_box(r, self.hovers.lit(spot, ui.now));
        }
        ui.centered(glyph, Font::Sized(Face::Icons, false, size * 10), r, WHITE, if enabled { 0.95 } else { 0.3 });
    }

    fn draw_player(&mut self, ui: &mut Ui, m: &Media) {
        let (l, s) = (Player::new(), ui.scale);
        let cr = ui.at(l.cover);
        match self.cover_of(ui, m) {
            Some((b, _)) => ui.canvas.image_rounded(&b, cr, 10.0 * s, ui.alpha),
            None => {
                ui.canvas.rounded(cr, 10.0 * s, WHITE, 0.1 * ui.alpha, None);
                ui.canvas.centered(NOTE, Font::Sized(Face::Icons, false, 260), cr, WHITE, 0.6 * ui.alpha);
            }
        }
        self.button(ui, l.lyrics, Spot::ToLyrics, LYRICS_GLYPH, 16, true);
        ui.label(&m.title, TITLE_FONT, l.title, false, 0.95);
        ui.label(&m.artist, Font::Title, l.artist, false, 0.65);
        ui.label(&m.app, SMALL_FONT, l.app, false, 0.4);
        if m.duration > 0.0 {
            let pos = self.now(m);
            let frac = (pos / m.duration).clamp(0.0, 1.0) as f32;
            let grow = if self.drag.is_some() { 1.0 } else { self.hovers.lit(Spot::Bar, ui.now).min(1.0) };
            let thick = 4.0 + 2.0 * if m.can_seek { grow } else { 0.0 };
            let mid = (l.bar.1 + l.bar.3) / 2.0;
            let track = (l.bar.0, mid - thick / 2.0, l.bar.2, mid + thick / 2.0);
            let tr = ui.at(track);
            ui.canvas.rounded(tr, thick / 2.0 * s, WHITE, 0.18 * ui.alpha, None);
            let fill = ui.at((track.0, track.1, track.0 + frac * (track.2 - track.0), track.3));
            if fill.2 - fill.0 > 0.5 {
                ui.canvas.rounded(fill, thick / 2.0 * s, WHITE, 0.9 * ui.alpha, None);
            }
            ui.label(&clock(pos), SMALL_FONT, l.times, false, 0.5);
            ui.label(&remaining(pos, m.duration), SMALL_FONT, l.times, true, 0.5);
        }
        self.button(ui, l.prev, Spot::Prev, PREV, 18, m.can_prev);
        self.button(ui, l.play, Spot::Play, if m.playing { PAUSE } else { PLAY }, 26, m.can_toggle);
        self.button(ui, l.next, Spot::Next, NEXT, 18, m.can_next);
    }

    /// Lays the lyric lines out again when the lyrics, the current line or the scale changed.
    fn ensure_lines(&mut self, ui: &mut Ui, f: &Arc<Found>, cur: Option<usize>) {
        let key = (Arc::as_ptr(f) as usize, cur, ui.scale.to_bits());
        if self.lines_key == key && self.lines.len() == f.lines.len() {
            return;
        }
        let l = Lyrics::new();
        let s = ui.scale;
        let width = (l.list.2 - l.list.0 - 2.0 * LINE_INSET) * s;
        let heights: Vec<f32> = f
            .lines
            .iter()
            .enumerate()
            .map(|(i, line)| {
                let (font, min) = if Some(i) == cur { (CURRENT_FONT, CURRENT_MIN) } else { (LINE_FONT, LINE_MIN) };
                (ui.canvas.measure_wrapped(line_text(&line.text), font, width) / s).max(min)
            })
            .collect();
        let (tops, total) = stack(&heights, LINE_GAP);
        self.lines = tops.into_iter().zip(heights).collect();
        self.lines_key = key;
        self.total = total;
    }

    /// The current line while the lyrics are synced.
    fn current_line(&self, m: &Media, f: &Found) -> Option<usize> {
        f.synced.then(|| current(&f.lines, self.now(m))).flatten()
    }

    fn draw_lyrics(&mut self, ui: &mut Ui, v: &Snapshot, m: &Media) {
        let l = Lyrics::new();
        let now = ui.now;
        ui.hover_box((l.header.0 - 6.0, l.header.1 - 4.0, l.header.2 + 6.0, l.header.3 + 2.0), self.hovers.lit(Spot::Header, now));
        ui.label(&m.title, Font::Text, (l.header.0, l.header.1, l.header.2, l.header.1 + 20.0), false, 0.95);
        ui.label(&m.artist, CAPTION_FONT, (l.header.0, l.header.1 + 20.0, l.header.2, l.header.1 + 38.0), false, 0.6);
        ui.label("Lirik dari lrclib.net", CAPTION_FONT, l.footer, false, 0.4);
        let Some(f) = found(v) else {
            let msg = self.message(v, m);
            let r = ui.at(l.list);
            ui.canvas.text_wrapped(msg, Font::Title, r, true, WHITE, 0.5 * ui.alpha);
            return;
        };
        let cur = self.current_line(m, &f);
        self.ensure_lines(ui, &f, cur);
        if self.manual_until.is_none_or(|t| now >= t) {
            self.manual_until = None;
            let target = match cur {
                Some(i) => follow(self.lines[i].0, self.lines[i].1, LIST, self.total),
                None => clamp_scroll(self.scroll.target(), LIST, self.total),
            };
            self.scroll.to(target, island_core::motion::moving(TEXT_CHANGE, 0.0), ease_out_cubic, now);
        }
        if std::mem::take(&mut self.snap_scroll) {
            self.scroll = Tween::rest(self.scroll.target());
        }
        let scroll = self.scroll.value(now);
        let lr = ui.at(l.list);
        ui.canvas.clip(lr);
        let clickable = f.synced && m.can_seek;
        for i in 0..f.lines.len() {
            let (top, h) = self.lines[i];
            let y = l.list.1 + top - scroll;
            if y + h < l.list.1 || y > l.list.3 {
                continue;
            }
            let row = (l.list.0, y, l.list.2, y + h);
            let lit = if clickable { self.hovers.lit(Spot::Line(i), now) } else { 0.0 };
            ui.hover_box(row, lit);
            let (font, base) = match cur {
                Some(c) if c == i => (CURRENT_FONT, 1.0),
                Some(c) if i < c => (LINE_FONT, 0.4),
                _ => (LINE_FONT, 0.65),
            };
            let tr = ui.at((row.0 + LINE_INSET, row.1, row.2 - LINE_INSET, row.3));
            ui.canvas.text_wrapped(line_text(&f.lines[i].text), font, tr, false, WHITE, base * ui.alpha);
        }
        ui.canvas.unclip();
    }

    fn draw_view(&mut self, ui: &mut Ui, v: &Snapshot, m: &Media, view: View) {
        match view {
            View::Player => self.draw_player(ui, m),
            View::Lyrics => self.draw_lyrics(ui, v, m),
        }
    }

    fn spot_at(&self, v: &Snapshot, x: f32, y: f32) -> Option<Spot> {
        let m = v.media.as_ref()?;
        match self.view {
            View::Player => {
                let l = Player::new();
                let bar = (l.bar.0, l.bar.1 - 8.0, l.bar.2, l.bar.3 + 8.0);
                let checks = [
                    (l.cover, Spot::Cover, true),
                    (l.lyrics, Spot::ToLyrics, true),
                    (bar, Spot::Bar, m.duration > 0.0 && m.can_seek),
                    (l.prev, Spot::Prev, m.can_prev),
                    (l.play, Spot::Play, m.can_toggle),
                    (l.next, Spot::Next, m.can_next),
                ];
                checks.iter().find(|(r, _, ok)| *ok && contains(*r, x, y)).map(|(_, s, _)| *s)
            }
            View::Lyrics => {
                let l = Lyrics::new();
                if contains(l.header, x, y) {
                    return Some(Spot::Header);
                }
                let f = found(v)?;
                if !(f.synced && m.can_seek && contains(l.list, x, y)) || self.lines.len() != f.lines.len() {
                    return None;
                }
                let at = y - l.list.1 + self.scroll.value(Instant::now());
                self.lines.iter().position(|(top, h)| at >= *top && at < top + h).map(Spot::Line)
            }
        }
    }
}

/// What the lyrics area says for the playing song when no lines show.
pub(crate) fn message(v: &Snapshot, m: &Media) -> &'static str {
    match &v.lyrics {
        (k, state) if *k == m.key => match state {
            LyricsState::Off | LyricsState::Searching => "Mencari lirik…",
            LyricsState::Skipped => "Lirik hanya dicari untuk lagu (dengan artis, 45 detik–20 menit)",
            LyricsState::Offline => "Tidak bisa terhubung ke lrclib.net",
            LyricsState::Instrumental => "Instrumental",
            LyricsState::NotFound | LyricsState::Found(_) => "Lirik tidak ditemukan",
        },
        _ => "Mencari lirik…",
    }
}

/// The cover for the snapshot's bytes, decoded once per cover into `cache` (bitmap of `canvas`, tint).
pub(crate) fn cover_of(cache: &mut Option<(Arc<Vec<u8>>, Option<(ID2D1Bitmap, Rgb)>)>, canvas: &Canvas, m: &Media) -> Option<(ID2D1Bitmap, Rgb)> {
    let bytes = m.cover.as_ref()?;
    if !matches!(cache, Some((b, _)) if Arc::ptr_eq(b, bytes)) {
        let decoded = cover::decode(bytes).and_then(|c| canvas.bitmap(c.width, c.height, &c.bgra).map(|b| (b, c.tint)));
        *cache = Some((bytes.clone(), decoded));
    }
    cache.as_ref()?.1.clone()
}

/// The lyrics for the playing song, when found.
pub(crate) fn found(snap: &Snapshot) -> Option<Arc<Found>> {
    let m = snap.media.as_ref()?;
    match &snap.lyrics {
        (k, LyricsState::Found(f)) if *k == m.key && !f.instrumental && !f.lines.is_empty() => Some(f.clone()),
        _ => None,
    }
}

fn line_text(t: &str) -> &str {
    if t.trim().is_empty() {
        "♪"
    } else {
        t
    }
}

fn height_of(view: View) -> f32 {
    match view {
        View::Player => Player::new().height,
        View::Lyrics => Lyrics::new().height,
    }
}

/// Brings the player forward: its own window when one matches the session's app id (by window
/// app id or exe name), else the app through Explorer. We run elevated, so never launched from
/// here: the app would inherit the admin token.
pub fn activate(aumid: &str) {
    let exe_name = |path: &str| path.rsplit(['\\', '/']).next().unwrap_or("").to_owned();
    let window = crate::apps::windows()
        .into_iter()
        .find(|w| w.app_id.eq_ignore_ascii_case(aumid) || exe_name(&w.exe).eq_ignore_ascii_case(aumid));
    match window {
        Some(w) => crate::apps::focus(w.hwnd),
        None => crate::apps::open_path(&format!("shell:AppsFolder\\{aumid}")),
    }
}

impl Page for MediaPage {
    fn id(&self) -> PageId {
        PageId::Media(self.view)
    }

    fn retarget(&mut self, id: PageId, now: Instant) -> bool {
        match id {
            PageId::Media(view) => {
                self.set_view(view, now);
                true
            }
            _ => false,
        }
    }

    fn width(&self) -> f32 {
        WIDTH
    }

    fn height(&self, _v: &Snapshot) -> f32 {
        height_of(self.view)
    }

    fn draw(&mut self, ui: &mut Ui, v: &Snapshot) {
        let Some(m) = v.media.clone() else { return };
        let tint = self.cover_of(ui, &m).map(|c| c.1);
        if let Some(tint) = tint {
            let r = ui.at((0.0, 0.0, WIDTH, height_of(self.view).max(self.old_view.map_or(0.0, |(o, _)| height_of(o)))));
            ui.canvas.rounded(r, RADIUS * ui.scale, tint, TINT_ALPHA * ui.alpha, None);
        }
        let base = ui.alpha;
        if let Some((old, at)) = self.old_view {
            let u = linear((ui.now - at).as_secs_f32() / CROSSFADE);
            if u >= 1.0 {
                self.old_view = None;
            } else {
                ui.alpha = base * (1.0 - u);
                self.draw_view(ui, v, &m, old);
                ui.alpha = base * u;
            }
        }
        let view = self.view;
        self.draw_view(ui, v, &m, view);
        ui.alpha = base;
    }

    fn hover(&mut self, pt: Option<(f32, f32)>, v: &Snapshot, now: Instant) -> bool {
        let spot = pt.and_then(|(x, y)| self.spot_at(v, x, y));
        self.hovers.set(spot, now)
    }

    fn down(&mut self, (x, y): (f32, f32), v: &Snapshot, _now: Instant) -> bool {
        let spot = self.spot_at(v, x, y);
        self.hovers.pressed = spot;
        if spot == Some(Spot::Bar) {
            self.drag(( x, y), v);
            return true;
        }
        false
    }

    fn drag(&mut self, (x, _): (f32, f32), v: &Snapshot) {
        if let Some(m) = &v.media {
            self.drag = Some(seek_at(Player::new().bar, x, m.duration));
        }
    }

    fn up(&mut self, (x, y): (f32, f32), v: &Snapshot, now: Instant) -> Action {
        let pressed = self.hovers.pressed.take();
        if let Some(at) = self.drag.take() {
            self.seek_wish = Some((at, now));
            (self.send)(Command::MediaSeek(at));
            return Action::None;
        }
        let Some(m) = v.media.clone() else { return Action::None };
        let spot = self.spot_at(v, x, y);
        if pressed != spot {
            return Action::None;
        }
        match spot {
            Some(Spot::Prev) => (self.send)(Command::MediaPrev),
            Some(Spot::Play) => (self.send)(Command::MediaToggle),
            Some(Spot::Next) => (self.send)(Command::MediaNext),
            Some(Spot::Cover) => return Action::Activate(m.aumid),
            Some(Spot::ToLyrics) => self.set_view(View::Lyrics, now),
            Some(Spot::Header) => self.set_view(View::Player, now),
            Some(Spot::Line(i)) => {
                if let Some(line) = found(v).and_then(|f| f.lines.get(i).cloned()) {
                    let at = line.at + 0.05;
                    self.seek_wish = Some((at, now));
                    self.manual_until = None;
                    (self.send)(Command::MediaSeek(at));
                }
            }
            Some(Spot::Bar) | None => {}
        }
        Action::None
    }

    fn wheel(&mut self, _pt: (f32, f32), notches: f32, v: &Snapshot, now: Instant) -> bool {
        if self.view != View::Lyrics || found(v).is_none() {
            return false;
        }
        let target = clamp_scroll(self.scroll.target() - notches * WHEEL_STEP, LIST, self.total);
        self.scroll.to(target, island_core::motion::moving(TEXT_CHANGE, 0.0), ease_out_cubic, now);
        self.manual_until = Some(now + MANUAL);
        self.hovers.set(None, now);
        true
    }

    fn busy(&mut self, now: Instant) -> bool {
        let hovering = self.hovers.busy(now);
        hovering || !self.scroll.done(now) || self.old_view.is_some()
    }

    fn live_ms(&self, v: &Snapshot) -> Option<u32> {
        let m = v.media.as_ref()?;
        Some(match self.view {
            View::Player => 1000,
            View::Lyrics => found(v)
                .filter(|f| f.synced && m.playing)
                .and_then(|f| until_next(&f.lines, self.now(m)))
                .map_or(1000, lyric_timer_ms),
        })
    }

    fn snapshot(&mut self, v: &Snapshot) -> bool {
        // A report that reaches the asked position ends the seek wish early.
        if let (Some((at, when)), Some(m)) = (self.seek_wish, v.media.as_ref()) {
            let asked = position_now(at, when.elapsed().as_secs_f64(), m.playing, m.duration);
            if (m.position - asked).abs() < 1.5 && m.updated > when {
                self.seek_wish = None;
            }
        }
        v.media.is_some()
    }

    fn closed(&mut self) {
        self.drag = None;
        self.hovers.clear();
        // The cover bitmap belongs to the canvas dropped once the popover hides.
        self.cover = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_lets_go_of_the_cover_bitmap() {
        let mut m = MediaPage::new(|_| {}, View::Player, false);
        m.cover = Some((Arc::new(Vec::new()), None));
        m.closed();
        assert!(m.cover.is_none(), "a hidden popover keeps no bitmap of its dropped canvas");
    }
}
