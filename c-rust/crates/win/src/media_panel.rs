//! The media panel under the bar's media and lyrics items (spec section 9): the player (cover,
//! title, progress with seeking, previous/play/next) and the lyrics (the current line kept in the
//! middle, a click seeks to a line). It grows out of the clicked item like the control panel and
//! closes on focus loss, Esc, a second click on its item, or when the media session ends.

use crate::canvas::{Canvas, Face, Font};
use crate::cover;
use crate::system::{Command, LyricsState, Media, Snapshot};
use island_core::bar::{Rgb, Spring};
use island_core::control_layout::{content_alpha, contains, morph, panel_left, Rect};
use island_core::lyrics::{current, until_next, Found};
use island_core::media::{clock, lyric_timer_ms, position_now, remaining};
use island_core::media_layout::{clamp_scroll, follow, seek_at, stack, Lyrics, Player, LIST, WIDTH};
use island_core::motion::{settle, HOVER_SECONDS};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, KillTimer, PostQuitMessage, RegisterClassW, SetForegroundWindow, SetTimer,
    ShowWindow, SW_HIDE, SW_SHOWNA, SW_SHOWNORMAL, WA_INACTIVE, WM_ACTIVATE, WM_CAPTURECHANGED, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

/// Not exported by the windows crate without the UI_Controls feature.
const WM_MOUSELEAVE: u32 = 0x02A3;
/// Animation frames.
const TIMER: usize = 1;
/// The progress (player) or the next lyric line (lyrics) while nothing animates.
const LIVE: usize = 2;
const FRAME_MS: u32 = 16;
// The same motion as the control panel.
const OPEN_X: f32 = 0.396;
const OPEN_Y: f32 = 0.468;
const CLOSE: f32 = 0.336;
const RADIUS: f32 = 16.0;
const BELOW_BAR: f32 = 8.0;
const SCREEN_EDGE: f32 = 8.0;
const BG: Rgb = Rgb(28, 28, 32);
const WHITE: Rgb = Rgb(255, 255, 255);
/// The cover's average colour over the background.
const TINT_ALPHA: f32 = 0.20;
/// Switching between player and lyrics resizes the panel smoothly.
const HEIGHT_SECONDS: f32 = 0.35;
const SCROLL_SECONDS: f32 = 0.45;
const WHEEL_STEP: f32 = 60.0;
/// The wheel pauses following the current line this long.
const MANUAL: Duration = Duration::from_secs(3);
/// After a seek the panel shows the asked position until the player reports it.
const WISH_SEEK: Duration = Duration::from_secs(2);
const SQUISH: f32 = 0.18;
const SQUISH_SECONDS: f32 = 0.1;
const LINE_GAP: f32 = 10.0;
const LINE_INSET: f32 = 8.0;
const LINE_MIN: f32 = 21.0;
const CURRENT_MIN: f32 = 26.0;
const LINE_RADIUS: f32 = 8.0;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

struct Panel {
    hwnd: HWND,
    canvas: Canvas,
    scale: f32,
    slot: Rect,
    corner: (f32, f32),
    inner: (f32, f32),
    px: Spring,
    py: Spring,
    /// The panel's height in DIPs, eased when the view changes.
    ph: Spring,
    open: bool,
    shown: bool,
    timer: bool,
    view: View,
    snap: Snapshot,
    lyrics_enabled: bool,
    /// The cover for the snapshot's bytes: bitmap of this canvas and its tint.
    cover: Option<(Arc<Vec<u8>>, Option<(ID2D1Bitmap, Rgb)>)>,
    hover: Option<Spot>,
    tracking: bool,
    pills: HashMap<Spot, Spring>,
    /// The button held down, and the one springing back.
    pressed: Option<Spot>,
    squished: Option<Spot>,
    squish: Spring,
    /// The position shown while the progress bar is dragged (seconds).
    drag: Option<f64>,
    seek_wish: Option<(f64, Instant)>,
    scroll: Spring,
    scroll_target: f32,
    /// Jump to the current line on the next frame (opening, switching to the lyrics).
    snap_scroll: bool,
    manual_until: Option<Instant>,
    /// Lyric lines' tops and heights (DIPs) for (lyrics, current line, scale), and the total.
    lines: Vec<(f32, f32)>,
    lines_key: (usize, Option<usize>, u32),
    total: f32,
    send: fn(Command),
    on_close: fn(),
}

thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
}

fn with<T>(f: impl FnOnce(&mut Panel) -> T) -> Option<T> {
    PANEL.with(|p| p.try_borrow_mut().ok()?.as_mut().map(f))
}

fn target_height(view: View) -> f32 {
    match view {
        View::Player => Player::new().height,
        View::Lyrics => Lyrics::new().height,
    }
}

fn lit(p: &Panel, spot: Spot) -> f32 {
    p.pills.get(&spot).map_or(0.0, |s| s.value.clamp(0.0, 1.0))
}

/// Where playback is as shown: the dragged spot, a fresh seek, or the player's report.
fn now(p: &Panel, m: &Media) -> f64 {
    if let Some(d) = p.drag {
        return d;
    }
    if let Some((at, when)) = p.seek_wish.filter(|(_, t)| t.elapsed() < WISH_SEEK) {
        return position_now(at, when.elapsed().as_secs_f64(), m.playing, m.duration);
    }
    position_now(m.position, m.updated.elapsed().as_secs_f64(), m.playing, m.duration)
}

/// The lyrics for the playing song, when found.
fn found(snap: &Snapshot) -> Option<Arc<Found>> {
    let m = snap.media.as_ref()?;
    match &snap.lyrics {
        (k, LyricsState::Found(f)) if *k == m.key && !f.instrumental && !f.lines.is_empty() => Some(f.clone()),
        _ => None,
    }
}

fn message(p: &Panel, m: &Media) -> &'static str {
    if !p.lyrics_enabled {
        return "Lirik dimatikan (lyrics.enabled)";
    }
    match &p.snap.lyrics {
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

/// Panel DIP rect → window px.
fn at(p: &Panel, r: Rect) -> Rect {
    let s = p.scale;
    (p.inner.0 + r.0 * s, p.inner.1 + r.1 * s, p.inner.0 + r.2 * s, p.inner.1 + r.3 * s)
}

fn label(p: &mut Panel, s: &str, font: Font, r: Rect, right: bool, alpha: f32) {
    let rr = at(p, r);
    p.canvas.text_in(s, font, rr, right, WHITE, alpha);
}

fn cover_of(p: &mut Panel, m: &Media) -> Option<(ID2D1Bitmap, Rgb)> {
    let bytes = m.cover.as_ref()?;
    if !matches!(&p.cover, Some((b, _)) if Arc::ptr_eq(b, bytes)) {
        let decoded = cover::decode(bytes).and_then(|c| p.canvas.bitmap(c.width, c.height, &c.bgra).map(|b| (b, c.tint)));
        p.cover = Some((bytes.clone(), decoded));
    }
    p.cover.as_ref()?.1.clone()
}

fn render(p: &mut Panel) {
    let s = p.scale;
    let panel = (p.corner.0, p.corner.1, p.corner.0 + WIDTH * s, p.corner.1 + p.ph.value * s);
    let (gx, gy) = (p.px.value.clamp(0.0, 1.0), p.py.value.clamp(0.0, 1.0));
    let shape = morph(p.slot, panel, gx, gy);
    let win = (p.slot.0.min(panel.0).floor(), p.slot.1.min(panel.1).floor(), p.slot.2.max(panel.2).ceil(), p.slot.3.max(panel.3).ceil());
    if p.canvas.begin((win.2 - win.0) as i32, (win.3 - win.1) as i32, s).is_err() {
        return;
    }
    let sh = (shape.0 - win.0, shape.1 - win.1, shape.2 - win.0, shape.3 - win.1);
    let radius = (RADIUS * s).min((sh.3 - sh.1) / 2.0).min((sh.2 - sh.0) / 2.0);
    p.canvas.rounded(sh, radius, BG, 0.3 + 0.7 * gy, Some((WHITE, 0.12 * gy)));
    let media = p.snap.media.clone();
    if let Some(tint) = media.as_ref().and_then(|m| cover_of(p, m)).map(|c| c.1) {
        p.canvas.rounded(sh, radius, tint, TINT_ALPHA * gy, None);
    }
    p.inner = (panel.0 - win.0, panel.1 - win.1);
    let a = content_alpha(gy);
    if let (true, Some(m)) = (a > 0.0, media) {
        p.canvas.clip(sh);
        match p.view {
            View::Player => draw_player(p, &m, a),
            View::Lyrics => draw_lyrics(p, &m, a),
        }
        p.canvas.unclip();
    }
    let _ = p.canvas.present(p.hwnd, win.0 as i32, win.1 as i32, 1.0);
    if (p.scroll.value - p.scroll_target).abs() > 0.5 {
        ensure_timer(p);
    }
}

/// A round button: hover circle, squish while pressed, the glyph dimmed when disabled.
fn button(p: &mut Panel, r: Rect, spot: Spot, glyph: &str, size: u16, enabled: bool, a: f32) {
    let rr = at(p, r);
    let center = ((rr.0 + rr.2) / 2.0, (rr.1 + rr.3) / 2.0);
    let k = if p.squished == Some(spot) { 1.0 - SQUISH * p.squish.value.clamp(0.0, 1.0) } else { 1.0 };
    p.canvas.scale_around(center, k);
    let hover = if enabled { lit(p, spot) } else { 0.0 };
    if hover > 0.001 {
        p.canvas.circle(center, (rr.2 - rr.0) / 2.0, WHITE, 0.12 * hover * a);
    }
    p.canvas.centered(glyph, Font::Sized(Face::Icons, false, size * 10), rr, WHITE, a * if enabled { 0.95 } else { 0.3 });
    p.canvas.scale_around((0.0, 0.0), 1.0);
}

fn draw_player(p: &mut Panel, m: &Media, a: f32) {
    let (l, s) = (Player::new(), p.scale);
    let cr = at(p, l.cover);
    let k = if p.squished == Some(Spot::Cover) { 1.0 - SQUISH * 0.3 * p.squish.value.clamp(0.0, 1.0) } else { 1.0 };
    p.canvas.scale_around(((cr.0 + cr.2) / 2.0, (cr.1 + cr.3) / 2.0), k);
    match cover_of(p, m) {
        Some((b, _)) => p.canvas.image_rounded(&b, cr, 10.0 * s, a),
        None => {
            p.canvas.rounded(cr, 10.0 * s, WHITE, 0.1 * a, None);
            p.canvas.centered(NOTE, Font::Sized(Face::Icons, false, 260), cr, WHITE, 0.6 * a);
        }
    }
    p.canvas.scale_around((0.0, 0.0), 1.0);
    button(p, l.lyrics, Spot::ToLyrics, LYRICS_GLYPH, 16, true, a);
    label(p, &m.title, TITLE_FONT, l.title, false, 0.95 * a);
    label(p, &m.artist, Font::Title, l.artist, false, 0.65 * a);
    label(p, &m.app, SMALL_FONT, l.app, false, 0.4 * a);
    if m.duration > 0.0 {
        let pos = now(p, m);
        let frac = (pos / m.duration).clamp(0.0, 1.0) as f32;
        let thick = 4.0 + 2.0 * if m.can_seek { lit(p, Spot::Bar).max(if p.drag.is_some() { 1.0 } else { 0.0 }) } else { 0.0 };
        let mid = (l.bar.1 + l.bar.3) / 2.0;
        let track = (l.bar.0, mid - thick / 2.0, l.bar.2, mid + thick / 2.0);
        let tr = at(p, track);
        p.canvas.rounded(tr, thick / 2.0 * s, WHITE, 0.18 * a, None);
        let fill = at(p, (track.0, track.1, track.0 + frac * (track.2 - track.0), track.3));
        if fill.2 - fill.0 > 0.5 {
            p.canvas.rounded(fill, thick / 2.0 * s, WHITE, 0.9 * a, None);
        }
        label(p, &clock(pos), SMALL_FONT, l.times, false, 0.5 * a);
        label(p, &remaining(pos, m.duration), SMALL_FONT, l.times, true, 0.5 * a);
    }
    button(p, l.prev, Spot::Prev, PREV, 18, m.can_prev, a);
    button(p, l.play, Spot::Play, if m.playing { PAUSE } else { PLAY }, 26, m.can_toggle, a);
    button(p, l.next, Spot::Next, NEXT, 18, m.can_next, a);
}

/// Lays the lyric lines out again when the lyrics, the current line or the scale changed.
fn ensure_lines(p: &mut Panel, f: &Arc<Found>, cur: Option<usize>) {
    let key = (Arc::as_ptr(f) as usize, cur, p.scale.to_bits());
    if p.lines_key == key && p.lines.len() == f.lines.len() {
        return;
    }
    let l = Lyrics::new();
    let s = p.scale;
    let width = (l.list.2 - l.list.0 - 2.0 * LINE_INSET) * s;
    let heights: Vec<f32> = f
        .lines
        .iter()
        .enumerate()
        .map(|(i, line)| {
            let (font, min) = if Some(i) == cur { (CURRENT_FONT, CURRENT_MIN) } else { (LINE_FONT, LINE_MIN) };
            (p.canvas.measure_wrapped(line_text(&line.text), font, width) / s).max(min)
        })
        .collect();
    let (tops, total) = stack(&heights, LINE_GAP);
    p.lines = tops.into_iter().zip(heights).collect();
    p.lines_key = key;
    p.total = total;
}

fn line_text(t: &str) -> &str {
    if t.trim().is_empty() {
        "♪"
    } else {
        t
    }
}

/// The current line while the lyrics are synced.
fn current_line(p: &Panel, m: &Media, f: &Found) -> Option<usize> {
    f.synced.then(|| current(&f.lines, now(p, m))).flatten()
}

fn draw_lyrics(p: &mut Panel, m: &Media, a: f32) {
    let l = Lyrics::new();
    let header_lit = lit(p, Spot::Header);
    if header_lit > 0.001 {
        let hr = at(p, (l.header.0 - 6.0, l.header.1 - 4.0, l.header.2 + 6.0, l.header.3 + 2.0));
        p.canvas.rounded(hr, LINE_RADIUS * p.scale, WHITE, 0.07 * header_lit * a, None);
    }
    label(p, &m.title, Font::Text, (l.header.0, l.header.1, l.header.2, l.header.1 + 20.0), false, 0.95 * a);
    label(p, &m.artist, CAPTION_FONT, (l.header.0, l.header.1 + 20.0, l.header.2, l.header.1 + 38.0), false, 0.6 * a);
    label(p, "Lirik dari lrclib.net", CAPTION_FONT, l.footer, false, 0.4 * a);
    let Some(f) = found(&p.snap) else {
        let msg = message(p, m);
        let r = at(p, l.list);
        p.canvas.text_wrapped(msg, Font::Title, r, true, WHITE, 0.5 * a);
        return;
    };
    let cur = current_line(p, m, &f);
    ensure_lines(p, &f, cur);
    let following = p.manual_until.is_none_or(|t| Instant::now() >= t);
    if following {
        p.manual_until = None;
        p.scroll_target = match cur {
            Some(i) => follow(p.lines[i].0, p.lines[i].1, LIST, p.total),
            None => clamp_scroll(p.scroll_target, LIST, p.total),
        };
    }
    if std::mem::take(&mut p.snap_scroll) {
        p.scroll = Spring { value: p.scroll_target, velocity: 0.0 };
    }
    let lr = at(p, l.list);
    p.canvas.clip(lr);
    let clickable = f.synced && m.can_seek;
    for i in 0..f.lines.len() {
        let (top, h) = p.lines[i];
        let y = l.list.1 + top - p.scroll.value;
        if y + h < l.list.1 || y > l.list.3 {
            continue;
        }
        let row = (l.list.0, y, l.list.2, y + h);
        let hover = if clickable { lit(p, Spot::Line(i)) } else { 0.0 };
        if hover > 0.001 {
            let rr = at(p, row);
            p.canvas.rounded(rr, LINE_RADIUS * p.scale, WHITE, 0.07 * hover * a, None);
        }
        let (font, base) = match cur {
            Some(c) if c == i => (CURRENT_FONT, 1.0),
            Some(c) if i < c => (LINE_FONT, 0.4),
            _ => (LINE_FONT, 0.65),
        };
        let tr = at(p, (row.0 + LINE_INSET, row.1, row.2 - LINE_INSET, row.3));
        p.canvas.text_wrapped(line_text(&f.lines[i].text), font, tr, false, WHITE, (base + 0.2 * hover).min(1.0) * a);
    }
    p.canvas.unclip();
}

fn spot_at(p: &Panel, x: f32, y: f32) -> Option<Spot> {
    if content_alpha(p.py.value) < 0.5 || !p.open {
        return None;
    }
    let m = p.snap.media.as_ref()?;
    let (x, y) = ((x - p.inner.0) / p.scale, (y - p.inner.1) / p.scale);
    match p.view {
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
            let f = found(&p.snap)?;
            if !(f.synced && m.can_seek && contains(l.list, x, y)) || p.lines.len() != f.lines.len() {
                return None;
            }
            let at = y - l.list.1 + p.scroll.value;
            p.lines.iter().position(|(top, h)| at >= *top && at < top + h).map(Spot::Line)
        }
    }
}

fn ensure_timer(p: &mut Panel) {
    if !p.timer {
        p.timer = true;
        // SAFETY: a timer on our own window.
        unsafe { SetTimer(p.hwnd, TIMER, FRAME_MS, None) };
    }
}

/// The slow redraw while open: each second for the progress, at the next line for the lyrics.
fn arm_live(p: &Panel) {
    let ms = match (p.open, p.view) {
        (false, _) => None,
        (true, View::Player) => Some(1000),
        (true, View::Lyrics) => Some(
            found(&p.snap)
                .zip(p.snap.media.as_ref())
                .filter(|(f, m)| f.synced && m.playing)
                .and_then(|(f, m)| until_next(&f.lines, now(p, m)))
                .map_or(1000, lyric_timer_ms),
        ),
    };
    // SAFETY: (re)arms or stops a timer on our own window.
    unsafe {
        match ms {
            Some(ms) => {
                SetTimer(p.hwnd, LIVE, ms, None);
            }
            None => {
                let _ = KillTimer(p.hwnd, LIVE);
            }
        }
    }
}

fn close(p: &mut Panel) {
    if p.open {
        p.open = false;
        (p.drag, p.hover, p.pressed) = (None, None, None);
        ensure_timer(p);
        arm_live(p);
        // Only posts a message: fine with the borrow held.
        (p.on_close)();
    }
}

fn tick(p: &mut Panel) {
    let dt = FRAME_MS as f32 / 1000.0;
    let (target, sx, sy) = if p.open { (1.0, OPEN_X, OPEN_Y) } else { (0.0, CLOSE, CLOSE) };
    let mut moving = settle(&mut p.px, target, sx, dt) | settle(&mut p.py, target, sy, dt);
    moving |= settle(&mut p.ph, target_height(p.view), HEIGHT_SECONDS, dt);
    moving |= settle(&mut p.scroll, p.scroll_target, SCROLL_SECONDS, dt);
    if settle(&mut p.squish, if p.pressed.is_some() { 1.0 } else { 0.0 }, SQUISH_SECONDS, dt) {
        moving = true;
    } else if p.pressed.is_none() {
        p.squished = None;
    }
    let hover = p.hover;
    if let Some(h) = hover {
        p.pills.entry(h).or_default();
    }
    p.pills.retain(|k, s| {
        let on = hover == Some(*k);
        let m = settle(s, if on { 1.0 } else { 0.0 }, HOVER_SECONDS, dt);
        moving |= m;
        m || on
    });
    let closed = !p.open && p.px.value < 0.01 && p.py.value < 0.01;
    if closed {
        moving = false;
        (p.px, p.py) = (Spring::default(), Spring::default());
        p.shown = false;
        p.pills.clear();
        // SAFETY: hides our own window.
        let _ = unsafe { ShowWindow(p.hwnd, SW_HIDE) };
    } else {
        render(p);
    }
    if !moving {
        p.timer = false;
        // SAFETY: stops the frame timer on our own window.
        let _ = unsafe { KillTimer(p.hwnd, TIMER) };
    }
}

/// Brings the player app forward (no error box when Windows doesn't know the id).
fn activate(aumid: &str) {
    let file = HSTRING::from(format!("shell:AppsFolder\\{aumid}"));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("open"),
        lpFile: PCWSTR(file.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: `info` and the string it points to live for the call.
    let _ = unsafe { ShellExecuteExW(&mut info) };
}

/// Acts on a click; returns an app id to bring forward once the borrow is released.
fn click(p: &mut Panel, spot: Spot) -> Option<String> {
    let m = p.snap.media.clone()?;
    match spot {
        Spot::Prev => (p.send)(Command::MediaPrev),
        Spot::Play => (p.send)(Command::MediaToggle),
        Spot::Next => (p.send)(Command::MediaNext),
        Spot::Cover => return Some(m.aumid),
        Spot::ToLyrics => {
            (p.view, p.hover, p.snap_scroll) = (View::Lyrics, None, true);
            ensure_timer(p);
        }
        Spot::Header => {
            (p.view, p.hover) = (View::Player, None);
            ensure_timer(p);
        }
        Spot::Line(i) => {
            if let Some(line) = found(&p.snap).and_then(|f| f.lines.get(i).cloned()) {
                let at = line.at + 0.05;
                p.seek_wish = Some((at, Instant::now()));
                p.manual_until = None;
                (p.send)(Command::MediaSeek(at));
            }
        }
        Spot::Bar => {}
    }
    render(p);
    arm_live(p);
    None
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    std::panic::catch_unwind(|| handle(hwnd, msg, wparam, lparam)).unwrap_or_else(|_| {
        // SAFETY: ends this thread's message loop with the panic code (the taskbar gets restored).
        unsafe { PostQuitMessage(crate::bar_window::PANIC_EXIT_CODE) };
        LRESULT(0)
    })
}

fn point(lparam: LPARAM) -> (f32, f32) {
    ((lparam.0 & 0xFFFF) as i16 as f32, ((lparam.0 >> 16) & 0xFFFF) as i16 as f32)
}

/// The seek position under window x while dragging.
fn drag_to(p: &mut Panel, x: f32) {
    if let Some(m) = &p.snap.media {
        p.drag = Some(seek_at(Player::new().bar, (x - p.inner.0) / p.scale, m.duration));
        render(p);
    }
}

fn handle(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER if wparam.0 == TIMER => {
            with(tick);
        }
        WM_TIMER if wparam.0 == LIVE => {
            with(|p| {
                if !p.timer {
                    render(p);
                }
                arm_live(p);
            });
        }
        WM_ACTIVATE if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE => {
            with(close);
        }
        WM_KEYDOWN if wparam.0 == VK_ESCAPE.0 as usize => {
            with(close);
        }
        WM_MOUSEMOVE => {
            let (x, y) = point(lparam);
            let arm = with(|p| {
                if p.drag.is_some() {
                    drag_to(p, x);
                } else {
                    let spot = spot_at(p, x, y);
                    if spot != p.hover {
                        p.hover = spot;
                        ensure_timer(p);
                    }
                }
                !std::mem::replace(&mut p.tracking, true)
            });
            if arm == Some(true) {
                let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                // SAFETY: asks for WM_MOUSELEAVE on our own window; `t` is a local.
                let _ = unsafe { TrackMouseEvent(&mut t) };
            }
        }
        WM_MOUSELEAVE => {
            with(|p| {
                p.tracking = false;
                if p.hover.take().is_some() {
                    ensure_timer(p);
                }
            });
        }
        WM_MOUSEWHEEL => {
            let notches = ((wparam.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
            with(|p| {
                if p.open && p.view == View::Lyrics && found(&p.snap).is_some() {
                    p.scroll_target = clamp_scroll(p.scroll_target - notches * WHEEL_STEP, LIST, p.total);
                    p.manual_until = Some(Instant::now() + MANUAL);
                    p.hover = None;
                    ensure_timer(p);
                }
            });
        }
        WM_LBUTTONDOWN => {
            let (x, y) = point(lparam);
            let grab = with(|p| match spot_at(p, x, y) {
                Some(Spot::Bar) => {
                    drag_to(p, x);
                    true
                }
                Some(spot) => {
                    (p.pressed, p.squished) = (Some(spot), Some(spot));
                    ensure_timer(p);
                    false
                }
                None => false,
            });
            if grab == Some(true) {
                // SAFETY: keeps mouse input on our window while the progress bar is dragged.
                unsafe { SetCapture(hwnd) };
            }
        }
        WM_LBUTTONUP => {
            let (x, y) = point(lparam);
            let seek = with(|p| {
                let to = p.drag.take();
                if let Some(at) = to {
                    p.seek_wish = Some((at, Instant::now()));
                    (p.send)(Command::MediaSeek(at));
                    render(p);
                }
                to.is_some()
            }) == Some(true);
            // SAFETY: reads and ends the capture taken on button down (also when Esc or focus loss
            // already ended the drag, or the bar on this thread would lose its mouse input).
            if unsafe { GetCapture() } == hwnd {
                let _ = unsafe { ReleaseCapture() };
            }
            let activate_id = if seek {
                None
            } else {
                with(|p| {
                    let pressed = p.pressed.take();
                    ensure_timer(p);
                    match (pressed, spot_at(p, x, y)) {
                        (Some(a), Some(b)) if a == b => click(p, b),
                        _ => None,
                    }
                })
                .flatten()
            };
            if let Some(id) = activate_id {
                activate(&id);
            }
        }
        WM_CAPTURECHANGED => {
            with(|p| p.drag = None);
        }
        // SAFETY: default handling with the arguments we were given.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}

fn create(send: fn(Command), on_close: fn()) -> windows::core::Result<()> {
    let canvas = Canvas::new()?;
    // SAFETY: class registration and window creation on this thread with static strings.
    let hwnd = unsafe {
        let instance = GetModuleHandleW(PCWSTR::null())?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: w!("IslandDockMediaPanel"),
            hCursor: crate::scene::arrow_cursor(),
            ..Default::default()
        };
        RegisterClassW(&class);
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("IslandDockMediaPanel"),
            w!("Island Dock"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            HWND::default(),
            None,
            instance,
            None,
        )?
    };
    PANEL.with(|p| {
        *p.borrow_mut() = Some(Panel {
            hwnd,
            canvas,
            scale: 1.0,
            slot: (0.0, 0.0, 0.0, 0.0),
            corner: (0.0, 0.0),
            inner: (0.0, 0.0),
            px: Spring::default(),
            py: Spring::default(),
            ph: Spring::default(),
            open: false,
            shown: false,
            timer: false,
            view: View::Player,
            snap: Snapshot::default(),
            lyrics_enabled: true,
            cover: None,
            hover: None,
            tracking: false,
            pills: HashMap::new(),
            pressed: None,
            squished: None,
            squish: Spring::default(),
            drag: None,
            seek_wish: None,
            scroll: Spring::default(),
            scroll_target: 0.0,
            snap_scroll: false,
            manual_until: None,
            lines: Vec::new(),
            lines_key: (0, None, 0),
            total: 0.0,
            send,
            on_close,
        })
    });
    Ok(())
}

/// Opens `view` out of `slot` (the bar item, screen px) below `bar_bottom`, kept inside `screen`
/// (left, right px). Open on the same view: closes; on the other view: switches to it.
/// Returns whether it is now open.
#[allow(clippy::too_many_arguments)]
pub fn toggle(slot: Rect, bar_bottom: f32, screen: (f32, f32), scale: f32, snap: Snapshot, view: View, lyrics_enabled: bool, send: fn(Command), on_close: fn()) -> bool {
    if snap.media.is_none() || (PANEL.with(|p| p.borrow().is_none()) && create(send, on_close).is_err()) {
        return false;
    }
    let opened = with(|p| {
        if p.open && p.view == view {
            close(p);
            return None;
        }
        p.snap = snap;
        p.lyrics_enabled = lyrics_enabled;
        if p.open {
            // The other view: the panel resizes in place and its item's pill moves over.
            (p.view, p.slot, p.hover, p.snap_scroll, p.manual_until) = (view, slot, None, true, None);
            ensure_timer(p);
            arm_live(p);
            return Some((p.hwnd, false));
        }
        if !p.shown {
            (p.px, p.py) = (Spring::default(), Spring::default());
            p.ph = Spring { value: target_height(view), velocity: 0.0 };
        }
        let w = WIDTH * scale;
        let left = panel_left((slot.0 + slot.2) / 2.0, w, screen, SCREEN_EDGE * scale);
        (p.slot, p.corner, p.scale) = (slot, (left.round(), (bar_bottom + BELOW_BAR * scale).round()), scale);
        (p.view, p.open, p.shown, p.hover, p.snap_scroll, p.manual_until, p.seek_wish) = (view, true, true, None, true, None, None);
        render(p);
        ensure_timer(p);
        arm_live(p);
        Some((p.hwnd, true))
    });
    match opened.flatten() {
        Some((hwnd, fresh)) => {
            if fresh {
                // SAFETY: shows our own window and gives it focus, so a click elsewhere closes it.
                unsafe {
                    let _ = ShowWindow(hwnd, SW_SHOWNA);
                    let _ = SetForegroundWindow(hwnd);
                }
            }
            true
        }
        None => false,
    }
}

/// A new snapshot from the workers; the panel closes when the media session is gone.
pub fn update(snap: Snapshot) {
    with(|p| {
        let gone = snap.media.is_none();
        // A report that reaches the asked position ends the seek wish early.
        if let (Some((at, when)), Some(m)) = (p.seek_wish, snap.media.as_ref()) {
            let asked = position_now(at, when.elapsed().as_secs_f64(), m.playing, m.duration);
            if (m.position - asked).abs() < 1.5 && m.updated > when {
                p.seek_wish = None;
            }
        }
        p.snap = snap;
        if gone {
            close(p);
        }
        if p.shown && !p.timer {
            render(p);
        }
        arm_live(p);
    });
}

/// Closes the window and drops its canvas now, before exit (see `tray_overflow::destroy`).
pub fn destroy() {
    if let Some(hwnd) = with(|p| p.hwnd) {
        // SAFETY: destroys our own window on its own thread; no borrow held.
        let _ = unsafe { DestroyWindow(hwnd) };
    }
    PANEL.with(|p| p.borrow_mut().take());
}
