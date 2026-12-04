//! Musik & Lirik: the cover, title and controls over a seekable progress bar, then 3-5 lyric
//! lines scrolling with the song, the line being sung in the highlight colour from Settings.

use super::Widget;
use crate::canvas::{Face, Font};
use crate::popover::media::{cover_of, found, message};
use crate::popover::ui::{Hovers, Ui, WHITE};
use crate::system::{Command, LyricsState, Media, Snapshot};
use island_core::bar::Rgb;
use island_core::control_layout::{contains, Rect};
use island_core::lyrics::{current, until_next};
use island_core::media::{lyric_timer_ms, position_now};
use island_core::media_layout::seek_at;
use island_core::motion::{ease_out_cubic, Tween};
use island_core::sequoia::{LABEL, SECONDARY};
use island_core::settings::Settings;
use island_core::widgets::{fit_points, line_points, lyric_row, lyric_window, row_alpha, row_y, tenths, Kind, LyricColor, LINE_POINTS, LYRIC_TOP, MEDIUM_W, PAD, RADIUS};
use std::sync::Arc;
use std::time::Instant;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;

const COVER: Rect = (PAD, PAD, PAD + 56.0, PAD + 56.0);
const BUTTON: f32 = 28.0;
/// The buttons' row, centred on the cover.
const BUTTONS_Y: (f32, f32) = (PAD + 28.0 - BUTTON / 2.0, PAD + 28.0 + BUTTON / 2.0);
const BAR_Y: f32 = 80.0;
const TEXT_LEFT: f32 = COVER.2 + 12.0;
const SCROLL: f32 = 0.35;
const TINT_ALPHA: f32 = 0.20;
/// Lines beside the current one never pass this alpha.
const NEAR_ALPHA: f32 = 0.55;
/// The least alpha of a line inside the block.
const FAR_ALPHA: f32 = 0.3;
const PAST: f32 = 0.8;
const PLAIN_ALPHA: f32 = 0.75;
// Segoe Fluent Icons (drawn as SF Symbols when SF Pro has them).
const PREV: &str = "\u{E892}";
const PLAY: &str = "\u{E768}";
const PAUSE: &str = "\u{E769}";
const NEXT: &str = "\u{E893}";
const NOTE: &str = "\u{E8D6}";
const TITLE_FONT: Font = Font::Sized(Face::Text, true, 140);
const LINE_FONT: Font = Font::Sized(Face::Text, false, 135);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Spot {
    Prev,
    Play,
    Next,
    Bar,
}

pub struct Music {
    lines: usize,
    color: LyricColor,
    lyrics_on: bool,
    /// The media and lyrics last drawn from: a redraw only when they change.
    seen: (Option<Media>, (String, LyricsState)),
    cover: Option<(Arc<Vec<u8>>, Option<(ID2D1Bitmap, Rgb)>)>,
    /// The line in the middle row (synced) or the top row (plain), scrolling between lines.
    shown: Tween,
    /// The line being sung at the last frame.
    last: Option<usize>,
    hovers: Hovers<Spot>,
}

impl Music {
    pub fn new() -> Music {
        Music {
            lines: 5,
            color: LyricColor::default(),
            lyrics_on: true,
            seen: Default::default(),
            cover: None,
            shown: Tween::rest(0.0),
            last: None,
            hovers: Hovers::default(),
        }
    }

    fn buttons() -> [(Spot, Rect); 3] {
        let r = |i: f32| (MEDIUM_W - PAD - BUTTON * (i + 1.0), BUTTONS_Y.0, MEDIUM_W - PAD - BUTTON * i, BUTTONS_Y.1);
        [(Spot::Prev, r(2.0)), (Spot::Play, r(1.0)), (Spot::Next, r(0.0))]
    }

    fn bar() -> Rect {
        (PAD, BAR_Y - 2.0, MEDIUM_W - PAD, BAR_Y + 2.0)
    }

    fn block(&self) -> Rect {
        (PAD, LYRIC_TOP, MEDIUM_W - PAD, LYRIC_TOP + self.lines as f32 * lyric_row(self.lines))
    }

    fn spot_at(&self, snap: &Snapshot, (x, y): (f32, f32)) -> Option<Spot> {
        let m = snap.media.as_ref()?;
        let [prev, play, next] = Self::buttons();
        let bar = Self::bar();
        let checks = [
            (prev.1, prev.0, m.can_prev),
            (play.1, play.0, m.can_toggle),
            (next.1, next.0, m.can_next),
            ((bar.0, bar.1 - 6.0, bar.2, bar.3 + 6.0), Spot::Bar, m.duration > 0.0 && m.can_seek),
        ];
        checks.iter().find(|(r, _, ok)| *ok && contains(*r, x, y)).map(|(_, s, _)| *s)
    }

    fn draw_player(&mut self, ui: &mut Ui, m: &Media, pos: f64) {
        let s = ui.scale;
        let [prev, play, next] = Self::buttons();
        for (spot, r) in [prev, play, next] {
            let (glyph, enabled) = match spot {
                Spot::Prev => (PREV, m.can_prev),
                Spot::Next => (NEXT, m.can_next),
                _ => (if m.playing { PAUSE } else { PLAY }, m.can_toggle),
            };
            if enabled {
                ui.hover_box(r, self.hovers.lit(spot, ui.now));
            }
            let size = if spot == Spot::Play { 220 } else { 160 };
            ui.centered(glyph, Font::Sized(Face::Icons, false, size), r, WHITE, if enabled { 0.95 } else { 0.3 });
        }
        let right = prev.1 .0 - 8.0;
        ui.label(&m.title, TITLE_FONT, (TEXT_LEFT, COVER.1 + 8.0, right, COVER.1 + 28.0), false, LABEL);
        ui.label(&m.artist, Font::Title, (TEXT_LEFT, COVER.1 + 28.0, right, COVER.1 + 46.0), false, SECONDARY);
        if m.duration > 0.0 {
            let frac = (pos / m.duration).clamp(0.0, 1.0) as f32;
            let lit = if m.can_seek { self.hovers.lit(Spot::Bar, ui.now).min(1.0) } else { 0.0 };
            let thick = 4.0 + 2.0 * lit;
            let bar = Self::bar();
            let track = (bar.0, BAR_Y - thick / 2.0, bar.2, BAR_Y + thick / 2.0);
            let tr = ui.at(track);
            ui.canvas.rounded(tr, thick / 2.0 * s, WHITE, 0.18 * ui.alpha, None);
            let fill = ui.at((track.0, track.1, track.0 + frac * (track.2 - track.0), track.3));
            if fill.2 - fill.0 > 0.5 {
                ui.canvas.rounded(fill, thick / 2.0 * s, WHITE, 0.9 * ui.alpha, None);
            }
        }
    }

    /// One lyric line in a `row` tall row at `top`, cut to one line with an ellipsis.
    fn line(ui: &mut Ui, text: &str, top: f32, row: f32, font: Font, rgb: Rgb, alpha: f32) {
        let text = if text.trim().is_empty() { "♪" } else { text };
        let r = ui.at((PAD, top, MEDIUM_W - PAD, top + row));
        ui.canvas.text_in(text, font, r, false, rgb, alpha * ui.alpha);
    }

    /// A synced line `distance` rows from the middle, zoomed as it nears it; the one being sung
    /// is bold. A zoomed line too long for the row shrinks back towards the others' size.
    fn zoomed_font(ui: &mut Ui, text: &str, distance: f32, n: usize, sung: bool) -> Font {
        let points = line_points(distance, n);
        if points <= LINE_POINTS {
            return if sung { Font::Sized(Face::Display, true, tenths(LINE_POINTS)) } else { LINE_FONT };
        }
        let face = if sung { Face::Display } else { Face::Text };
        // Fitted from the size actually measured, and rounded down, so it never passes the row.
        let measured = tenths(points);
        let width = ui.canvas.measure(text, Font::Sized(face, sung, measured));
        Font::Sized(face, sung, tenths(fit_points(measured as f32 / 10.0, width, (MEDIUM_W - 2.0 * PAD) * ui.scale)))
    }

    fn draw_lyrics(&mut self, ui: &mut Ui, snap: &Snapshot, m: &Media, pos: f64) {
        let block = self.block();
        let say = |ui: &mut Ui, msg: &str| ui.centered(msg, Font::Title, block, WHITE, SECONDARY);
        if !self.lyrics_on {
            return say(ui, "Lirik nonaktif di Pengaturan");
        }
        let Some(f) = found(snap) else {
            let msg = match &snap.lyrics {
                (k, LyricsState::Instrumental) if *k == m.key => "♪ Instrumental",
                (k, LyricsState::Found(f)) if *k == m.key && f.instrumental => "♪ Instrumental",
                (k, LyricsState::Off | LyricsState::Searching) if *k == m.key => "Mencari lirik…",
                // The popover's longer reason does not fit the widget's one line.
                (k, LyricsState::Skipped) if *k == m.key => "Lirik tidak dicari untuk audio ini",
                _ => message(snap, m),
            };
            return say(ui, msg);
        };
        let (n, now, row) = (self.lines, ui.now, lyric_row(self.lines));
        let br = ui.at(block);
        ui.canvas.clip(br);
        if f.synced {
            let cur = current(&f.lines, pos);
            if cur != self.last {
                // The first line seen (start-up, widget on, lyrics late) is shown at once, not scrolled to.
                if self.last.is_none() {
                    self.shown = Tween::rest(cur.unwrap_or(0) as f32);
                } else {
                    self.shown.to(cur.unwrap_or(0) as f32, island_core::motion::moving(SCROLL, 0.0), ease_out_cubic, now);
                }
                self.last = cur;
            }
            let centre = self.shown.value(now);
            let highlight = self.color.rgb();
            for i in lyric_window(f.lines.len(), centre, n) {
                let top = LYRIC_TOP + row_y(i, centre, n);
                let text = &f.lines[i].text;
                let sung = cur == Some(i);
                let font = Self::zoomed_font(ui, text, i as f32 - centre, n, sung);
                if sung {
                    Self::line(ui, text, top, row, font, highlight, 1.0);
                } else {
                    let past = if cur.is_some_and(|c| i < c) { PAST } else { 1.0 };
                    // Lines inside the block keep a floor so the far ones stay readable.
                    let y = top - LYRIC_TOP;
                    let floor = if y > -row / 2.0 && y < (n as f32 - 0.5) * row { FAR_ALPHA } else { 0.0 };
                    let alpha = row_alpha(i as f32 - centre, n).max(floor).min(NEAR_ALPHA) * past;
                    Self::line(ui, text, top, row, font, WHITE, alpha);
                }
            }
        } else {
            let first = self.shown.value(now);
            let end = (first.ceil() as usize + n).min(f.lines.len());
            for i in first.floor() as usize..end {
                Self::line(ui, &f.lines[i].text, LYRIC_TOP + (i as f32 - first) * row, row, LINE_FONT, WHITE, PLAIN_ALPHA);
            }
        }
        ui.canvas.unclip();
    }
}

/// Where the song is now, from the player's last report.
fn position(m: &Media) -> f64 {
    position_now(m.position, m.updated.elapsed().as_secs_f64(), m.playing, m.duration)
}

impl Widget for Music {
    fn kind(&self) -> Kind {
        Kind::Music
    }

    fn size(&self) -> (f32, f32) {
        Kind::Music.size()
    }

    fn settings(&mut self, s: &Settings) {
        (self.lines, self.color, self.lyrics_on) = (s.lyric_lines(), s.widget_lyric_color, s.lyrics);
    }

    fn draw(&mut self, ui: &mut Ui, snap: &Snapshot, _now: Instant) {
        let (w, h) = self.size();
        let Some(m) = snap.media.as_ref() else {
            let cr = ui.at(COVER);
            ui.canvas.rounded(cr, 10.0 * ui.scale, WHITE, 0.1, None);
            ui.centered(NOTE, Font::Sized(Face::Icons, false, 260), COVER, WHITE, 0.6);
            ui.centered("Tidak ada yang diputar", Font::Title, self.block(), WHITE, SECONDARY);
            return;
        };
        let cover = cover_of(&mut self.cover, ui.canvas, m);
        if let Some((_, tint)) = &cover {
            let r = ui.at((0.0, 0.0, w, h));
            ui.canvas.rounded(r, RADIUS * ui.scale, *tint, TINT_ALPHA, None);
        }
        let cr = ui.at(COVER);
        match &cover {
            Some((b, _)) => ui.canvas.image_rounded(b, cr, 10.0 * ui.scale, 1.0),
            None => {
                ui.canvas.rounded(cr, 10.0 * ui.scale, WHITE, 0.1, None);
                ui.centered(NOTE, Font::Sized(Face::Icons, false, 260), COVER, WHITE, 0.6);
            }
        }
        let pos = position(m);
        self.draw_player(ui, m, pos);
        self.draw_lyrics(ui, snap, m, pos);
    }

    fn snapshot(&mut self, snap: &Snapshot) -> bool {
        let seen = (snap.media.clone(), snap.lyrics.clone());
        if seen == self.seen {
            return false;
        }
        let key = |s: &(Option<Media>, _)| s.0.as_ref().map(|m| m.key.clone());
        if key(&seen) != key(&self.seen) {
            // A new song starts from its first line, without scrolling there.
            (self.shown, self.last) = (Tween::rest(0.0), None);
        }
        if seen.0.is_none() {
            self.cover = None;
            self.hovers.clear();
        }
        self.seen = seen;
        true
    }

    fn live_ms(&self, snap: &Snapshot) -> Option<u32> {
        let m = snap.media.as_ref().filter(|m| m.playing)?;
        // The progress bar moves about once a second; a lyric line may come sooner.
        let next = found(snap).filter(|f| f.synced && self.lyrics_on).and_then(|f| until_next(&f.lines, position(m))).map_or(1000, lyric_timer_ms);
        Some(next.min(1000))
    }

    fn busy(&mut self, now: Instant) -> bool {
        let hovering = self.hovers.busy(now);
        hovering || !self.shown.done(now)
    }

    fn hover(&mut self, pt: Option<(f32, f32)>, snap: &Snapshot, now: Instant) -> bool {
        let spot = pt.and_then(|p| self.spot_at(snap, p));
        self.hovers.set(spot, now)
    }

    fn up(&mut self, pt: (f32, f32), snap: &Snapshot) -> Option<Command> {
        let m = snap.media.as_ref()?;
        match self.spot_at(snap, pt)? {
            Spot::Prev => Some(Command::MediaPrev),
            Spot::Play => Some(Command::MediaToggle),
            Spot::Next => Some(Command::MediaNext),
            // shortcut: no seek wish as in the popover, so the bar shows the old spot until the player reports.
            Spot::Bar => Some(Command::MediaSeek(seek_at(Self::bar(), pt.0, m.duration))),
        }
    }

    fn wheel(&mut self, notches: f32, now: Instant) -> bool {
        // Only unsynced lyrics scroll by hand; synced ones follow the song.
        let Some(f) = found(&Snapshot { media: self.seen.0.clone(), lyrics: self.seen.1.clone(), ..Default::default() }) else { return false };
        if f.synced || !self.lyrics_on {
            return false;
        }
        let max = f.lines.len().saturating_sub(self.lines) as f32;
        let target = (self.shown.target() - notches).round().clamp(0.0, max);
        if target == self.shown.target() {
            return false;
        }
        self.shown.to(target, island_core::motion::moving(SCROLL, 0.0), ease_out_cubic, now);
        true
    }

    fn closed(&mut self) {
        // The cover bitmap belongs to the window's canvas.
        self.cover = None;
        self.hovers.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use island_core::lyrics::{Found, Line};

    fn song(lyrics: LyricsState) -> Snapshot {
        let media = Media {
            key: "a|b|c".into(),
            aumid: String::new(),
            app: String::new(),
            title: String::new(),
            artist: String::new(),
            playing: true,
            position: 0.0,
            duration: 100.0,
            updated: Instant::now(),
            can_prev: true,
            can_toggle: true,
            can_next: true,
            can_seek: true,
            video: false,
            cover: None,
        };
        Snapshot { media: Some(media), lyrics: ("a|b|c".into(), lyrics), ..Default::default() }
    }

    fn lyrics(synced: bool, n: usize) -> LyricsState {
        let lines = (0..n).map(|i| Line { at: if synced { i as f64 * 5.0 } else { -1.0 }, text: format!("{i}") }).collect();
        LyricsState::Found(Arc::new(Found { lines, synced, instrumental: false }))
    }

    #[test]
    fn redraws_only_when_the_song_or_lyrics_change() {
        let mut m = Music::new();
        let snap = song(LyricsState::Searching);
        assert!(m.snapshot(&snap));
        assert!(!m.snapshot(&snap), "cpu or clock changes alone leave the widget alone");
        let mut next = snap.clone();
        next.lyrics.1 = lyrics(true, 3);
        assert!(m.snapshot(&next), "new lyrics for the same song");
    }

    #[test]
    fn controls_map_to_media_commands() {
        let mut m = Music::new();
        let snap = song(LyricsState::Searching);
        let mid = |r: Rect| ((r.0 + r.2) / 2.0, (r.1 + r.3) / 2.0);
        let [prev, play, next] = Music::buttons();
        assert_eq!(m.up(mid(prev.1), &snap), Some(Command::MediaPrev));
        assert_eq!(m.up(mid(play.1), &snap), Some(Command::MediaToggle));
        assert_eq!(m.up(mid(next.1), &snap), Some(Command::MediaNext));
        let bar = Music::bar();
        assert_eq!(m.up((bar.0 + (bar.2 - bar.0) / 4.0, BAR_Y), &snap), Some(Command::MediaSeek(25.0)));
        assert_eq!(m.up((PAD + 4.0, LYRIC_TOP + 10.0), &snap), None);
        assert_eq!(m.up(mid(play.1), &Snapshot::default()), None, "nothing playing: no controls");
    }

    #[test]
    fn wheel_scrolls_plain_lyrics_only_and_clamps() {
        let now = Instant::now();
        let mut m = Music::new();
        m.snapshot(&song(lyrics(true, 20)));
        assert!(!m.wheel(-1.0, now), "synced lyrics follow the song");
        m.snapshot(&song(lyrics(false, 7)));
        assert!(!m.wheel(1.0, now), "already at the top");
        assert!(m.wheel(-5.0, now));
        assert_eq!(m.shown.target(), 2.0, "7 lines, 5 shown: the last top line is 2");
    }

    #[test]
    fn paused_or_nothing_playing_needs_no_timer() {
        let m = Music::new();
        let mut snap = song(lyrics(true, 20));
        assert!(m.live_ms(&snap).is_some_and(|ms| ms <= 1000));
        snap.media.as_mut().unwrap().playing = false;
        assert_eq!(m.live_ms(&snap), None);
        assert_eq!(m.live_ms(&Snapshot::default()), None);
    }
}
