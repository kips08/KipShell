//! KipShell's own Settings window (macOS System Settings style): a sidebar of sections, rows of
//! switches and choices on the right. Every change is saved to settings.json at once and applied
//! to the bar live. Opens with a short fade and grow; the window and its canvas are dropped when
//! it closes (it is rarely open, and a canvas costs ~14 MB).

use crate::canvas::{panel_point, shadow_margin, Canvas, Face, Font};
use crate::popover::ui::{clipboard_text, Hovers, ACCENT, WHITE};
use island_core::bar::Rgb;
use island_core::control_layout::Rect;
use island_core::motion::{moving, ease_out_cubic, linear, Tween, HOVER_ALPHA, PRESS_ALPHA};
use island_core::settings::Settings;
use island_core::settings_form::{self as form, Hit, Row, Section, Switch};
use island_core::widgets::{LyricColor, PALETTE};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_BACK, VK_CONTROL, VK_ESCAPE, VK_RETURN};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowRect, KillTimer, PostQuitMessage, RegisterClassW, SetForegroundWindow,
    SetTimer, ShowWindow, HTCAPTION, HTCLIENT, SW_SHOWNORMAL, WA_INACTIVE, WM_ACTIVATE, WM_CHAR, WM_CLOSE, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOVE, WM_NCHITTEST, WM_TIMER, WNDCLASSW, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_POPUP,
};

const WM_MOUSELEAVE: u32 = 0x02A3;
const TIMER: usize = 1;
/// The city caret's blink, while the field has focus.
const BLINK: usize = 2;
const FRAME_MS: u32 = 16;
const RADIUS: f32 = 12.0;
const BG: Rgb = Rgb(30, 30, 34);
const OPEN: f32 = 0.22;
const CLOSE: f32 = 0.16;
const KNOB: f32 = 0.18;
const SECTION_FADE: f32 = 0.16;
const RED: Rgb = Rgb(255, 95, 87);
const ERROR: Rgb = Rgb(255, 120, 110);
/// Regular-weight small text (subtitles, notes), like macOS.
const SMALL: Font = Font::Sized(Face::Text, false, 115);

struct Win {
    hwnd: HWND,
    canvas: Canvas,
    scale: f32,
    path: PathBuf,
    settings: Settings,
    section: Section,
    /// Content fade-in after a section change.
    content: Tween,
    /// Whole-window presence 0..1 (opening and closing).
    presence: Tween,
    closing: bool,
    knobs: HashMap<Switch, Tween>,
    hovers: Hovers<Hit>,
    tracking: bool,
    /// The city being typed while the field has focus.
    editing: Option<String>,
    /// Last keystroke in the city field, for the caret's blink.
    typed: Instant,
    save_failed: bool,
    timer: bool,
}

thread_local! {
    static WIN: RefCell<Option<Win>> = const { RefCell::new(None) };
}

fn with<T>(f: impl FnOnce(&mut Win) -> T) -> Option<T> {
    WIN.with(|w| w.try_borrow_mut().ok()?.as_mut().map(f))
}

pub fn is_open() -> bool {
    WIN.with(|w| w.try_borrow().map_or(true, |w| w.is_some()))
}

/// Opens the window (or brings it forward when open). Call with no borrow held.
pub fn open() {
    if let Some(hwnd) = with(|w| {
        if w.closing {
            w.closing = false;
            w.presence.to(1.0, OPEN, ease_out_cubic, Instant::now());
            ensure_timer(w);
        }
        w.hwnd
    }) {
        // SAFETY: brings our own window forward.
        let _ = unsafe { SetForegroundWindow(hwnd) };
        return;
    }
    let path = Settings::file(&island_core::paths::data_dir());
    let _ = create(path);
}

fn create(path: PathBuf) -> windows::core::Result<()> {
    let canvas = Canvas::new()?;
    // The glass behind it, before it shows.
    crate::glass::capture(crate::bar_window::metrics().2, &[]);
    let (scale, _, screen) = crate::bar_window::metrics();
    let (w, h) = ((form::WIDTH * scale).round() as i32, (form::HEIGHT * scale).round() as i32);
    let (x, y) = (screen.left + (screen.right - screen.left - w) / 2, screen.top + (screen.bottom - screen.top - h) / 2);
    // The window also holds the panel's shadow; the panel itself stays centred.
    let (side, top, bottom) = shadow_margin(scale);
    let (x, y, w, h) = (x - side as i32, y - top as i32, w + 2 * side as i32, h + (top + bottom) as i32);
    // SAFETY: class registration and window creation on this thread with static strings.
    let hwnd = unsafe {
        let instance = GetModuleHandleW(PCWSTR::null())?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: w!("KipShellSettings"),
            hCursor: crate::scene::arrow_cursor(),
            ..Default::default()
        };
        RegisterClassW(&class);
        CreateWindowExW(WS_EX_LAYERED | WS_EX_APPWINDOW, w!("KipShellSettings"), w!("Pengaturan KipShell"), WS_POPUP, x, y, w, h, HWND::default(), None, instance, None)?
    };
    let now = Instant::now();
    let mut presence = Tween::rest(0.0);
    presence.to(1.0, OPEN, ease_out_cubic, now);
    let settings = Settings::load(&path);
    WIN.with(|cell| {
        *cell.borrow_mut() = Some(Win {
            hwnd,
            canvas,
            scale,
            path,
            settings,
            section: Section::General,
            content: Tween::rest(1.0),
            presence,
            closing: false,
            knobs: HashMap::new(),
            hovers: Hovers::default(),
            tracking: false,
            editing: None,
            typed: now,
            save_failed: false,
            timer: false,
        })
    });
    with(|w| {
        render(w, now);
        ensure_timer(w);
    });
    // SAFETY: shows and focuses our own window (it takes typing for the city).
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(hwnd);
    }
    Ok(())
}

/// Closes the window and drops its canvas now (before exit, like the other windows).
pub fn destroy() {
    if let Some(hwnd) = with(|w| w.hwnd) {
        // SAFETY: destroys our own window on its own thread; no borrow held.
        let _ = unsafe { DestroyWindow(hwnd) };
    }
    WIN.with(|w| w.borrow_mut().take());
}

fn ensure_timer(w: &mut Win) {
    if !w.timer {
        w.timer = true;
        // SAFETY: a timer on our own window.
        unsafe { SetTimer(w.hwnd, TIMER, FRAME_MS, None) };
    }
}

/// Restarts the city caret's blink from now (lit first).
fn blink(w: &mut Win) {
    w.typed = Instant::now();
    // SAFETY: a timer on our own window; setting it again restarts it.
    unsafe { SetTimer(w.hwnd, BLINK, island_core::motion::BLINK_MS, None) };
}

fn knob(w: &Win, s: Switch, now: Instant) -> f32 {
    w.knobs.get(&s).map_or(if form::get(&w.settings, s) { 1.0 } else { 0.0 }, |t| t.value(now))
}

fn px(s: f32, r: Rect) -> Rect {
    (r.0 * s, r.1 * s, r.2 * s, r.3 * s)
}

fn lit_alpha(lit: f32) -> f32 {
    if lit > 1.0 {
        PRESS_ALPHA
    } else {
        HOVER_ALPHA * lit
    }
}

fn render(w: &mut Win, now: Instant) {
    let s = w.scale;
    let (width, height) = ((form::WIDTH * s).round(), (form::HEIGHT * s).round());
    let (side, top, bottom) = shadow_margin(s);
    if w.canvas.begin((width + 2.0 * side) as i32, (height + top + bottom) as i32, s).is_err() {
        return;
    }
    let p = w.presence.value(now);
    let k = moving(0.96 + 0.04 * p, 1.0);
    // The panel draws from (0, 0) as before, moved inside the shadow margin.
    w.canvas.scale_around_at((width / 2.0, height / 2.0), k, (side, top));
    let shape = (0.0, 0.0, width, height);
    w.canvas.shadow(shape, RADIUS * s, 1.0);
    let mut at = RECT::default();
    // SAFETY: reads our own window's rect into a local (it moves when dragged by its title strip).
    let _ = unsafe { GetWindowRect(w.hwnd, &mut at) };
    crate::glass::panel(&mut w.canvas, shape, RADIUS * s, BG, (at.left + side as i32, at.top + top as i32));
    w.canvas.line((form::SIDEBAR * s, 0.0), (form::SIDEBAR * s, height), WHITE, 0.08, 1.0);

    // Close button, macOS red; its x shows on hover.
    let close_lit = w.hovers.lit(Hit::Close, now);
    let (cx, cy) = form::CLOSE_CENTER;
    w.canvas.circle((cx * s, cy * s), form::CLOSE_RADIUS * s, RED, 1.0);
    if close_lit > 0.0 {
        let r = (cx - 6.0, cy - 6.0, cx + 6.0, cy + 6.0);
        w.canvas.centered("\u{E8BB}", Font::Sized(Face::Icons, false, 70), px(s, r), Rgb(80, 20, 15), close_lit.min(1.0));
    }

    for (i, (section, name, glyph)) in form::SECTIONS.iter().enumerate() {
        let r = form::side_rect(i);
        let selected = *section == w.section;
        if selected {
            w.canvas.rounded(px(s, r), 6.0 * s, ACCENT, 1.0, None);
        } else {
            let a = lit_alpha(w.hovers.lit(Hit::Section(*section), now));
            if a > 0.001 {
                w.canvas.rounded(px(s, r), 6.0 * s, WHITE, a * 0.6, None);
            }
        }
        w.canvas.centered(glyph, Font::Icon, px(s, (r.0 + 4.0, r.1, r.0 + 30.0, r.3)), WHITE, 0.95);
        w.canvas.text_in(name, Font::Title, px(s, (r.0 + 34.0, r.1, r.2 - 6.0, r.3)), false, WHITE, 0.95);
    }

    let fade = w.content.value(now);
    let title = form::SECTIONS.iter().find(|(sec, ..)| *sec == w.section).map_or("", |(_, n, _)| n);
    let title_rect = (form::SIDEBAR + form::PAD, 12.0, form::WIDTH - form::PAD, form::HEADER - 8.0);
    w.canvas.text_in(title, Font::Sized(Face::Display, true, 200), px(s, title_rect), false, WHITE, fade);

    let rows = form::rows(w.section, &w.settings);
    let rects = form::row_rects(&rows);
    draw_cards(w, &rows, &rects, fade);
    for (row, r) in rows.iter().zip(rects) {
        draw_row(w, row, r, fade, now);
    }
    if w.save_failed {
        let r = (form::SIDEBAR + form::PAD, form::HEIGHT - 30.0, form::WIDTH - form::PAD, form::HEIGHT - 10.0);
        w.canvas.text_in("Pengaturan tidak bisa disimpan; berlaku sampai KipShell ditutup.", Font::Body, px(s, r), false, ERROR, 1.0);
    }
    w.canvas.scale_around((0.0, 0.0), 1.0);
    let _ = w.canvas.present(w.hwnd, at.left, at.top, p);
}

/// A rounded card behind each run of setting rows, with hairlines between them (macOS grouped rows).
fn draw_cards(w: &mut Win, rows: &[Row], rects: &[Rect], fade: f32) {
    let s = w.scale;
    let mut i = 0;
    while i < rows.len() {
        if matches!(rows[i], Row::Heading(_) | Row::Note(_)) {
            i += 1;
            continue;
        }
        let start = i;
        while i < rows.len() && !matches!(rows[i], Row::Heading(_) | Row::Note(_)) {
            i += 1;
        }
        let (a, b) = (rects[start], rects[i - 1]);
        w.canvas.rounded(px(s, (a.0, a.1, b.2, b.3)), 10.0 * s, WHITE, 0.05 * fade, None);
        for r in &rects[start + 1..i] {
            w.canvas.line(((r.0 + 14.0) * s, r.1 * s), ((r.2 - 14.0) * s, r.1 * s), WHITE, 0.07 * fade, 1.0);
        }
    }
}

/// A row's title (and subtitle), clipped before `right` where the row's control starts.
fn label(w: &mut Win, title: &str, sub: Option<&str>, r: Rect, right: f32, alpha: f32) {
    let s = w.scale;
    let (l, right) = (r.0 + 14.0, right - 10.0);
    match sub {
        Some(sub) => {
            let mid = (r.1 + r.3) / 2.0;
            w.canvas.text_in(title, Font::Title, px(s, (l, mid - 17.0, right, mid + 1.0)), false, WHITE, 0.95 * alpha);
            w.canvas.text_in(sub, SMALL, px(s, (l, mid + 1.0, right, mid + 16.0)), false, WHITE, 0.55 * alpha);
        }
        None => w.canvas.text_in(title, Font::Title, px(s, (l, r.1, right, r.3)), false, WHITE, 0.95 * alpha),
    }
}

fn draw_row(w: &mut Win, row: &Row, r: Rect, fade: f32, now: Instant) {
    let s = w.scale;
    match row {
        Row::Switch(sw, title, sub) => {
            let t = form::switch_rect(r);
            label(w, title, Some(sub), r, t.0, fade);
            let k = knob(w, *sw, now);
            let t = form::switch_rect(r);
            let h = t.3 - t.1;
            // Track blends from grey to the accent as the knob travels.
            w.canvas.rounded(px(s, t), h / 2.0 * s, WHITE, 0.18 * (1.0 - k) * fade, None);
            w.canvas.rounded(px(s, t), h / 2.0 * s, ACCENT, k * fade, None);
            let cx = t.0 + h / 2.0 + k * (t.2 - t.0 - h);
            let hover = w.hovers.lit(Hit::Switch(*sw), now).min(1.0);
            w.canvas.circle((cx * s, (t.1 + h / 2.0) * s), (h / 2.0 - 2.0 - 0.5 * hover) * s, WHITE, fade);
        }
        Row::Choice(c) => {
            let (title, sub) = c.title();
            let opts = form::choice_rects(r, c.options().len());
            label(w, title, Some(sub), r, opts[0].0, fade);
            let (first, last) = (opts[0], opts[opts.len() - 1]);
            w.canvas.rounded(px(s, (first.0, first.1, last.2, last.3)), 7.0 * s, WHITE, 0.08 * fade, None);
            let picked = c.selected(&w.settings);
            for (i, (rect, text)) in opts.iter().zip(c.options()).enumerate() {
                let inner = (rect.0 + 2.0, rect.1 + 2.0, rect.2 - 2.0, rect.3 - 2.0);
                if picked == Some(i) {
                    w.canvas.rounded(px(s, inner), 5.0 * s, WHITE, 0.22 * fade, None);
                } else {
                    let a = lit_alpha(w.hovers.lit(Hit::Choice(*c, i), now));
                    if a > 0.001 {
                        w.canvas.rounded(px(s, inner), 5.0 * s, WHITE, a * 0.5 * fade, None);
                    }
                }
                w.canvas.centered(text, Font::Body, px(s, *rect), WHITE, 0.95 * fade);
            }
        }
        Row::Swatches(title, sub) => {
            let sw = form::swatch_rects(r, PALETTE.len());
            label(w, title, Some(sub), r, sw[0].0, fade);
            for (i, (rect, (color, _, rgb))) in sw.iter().zip(PALETTE).enumerate() {
                let c = ((rect.0 + rect.2) / 2.0 * s, (rect.1 + rect.3) / 2.0 * s);
                w.canvas.circle(c, 10.0 * s, rgb, fade);
                if color == LyricColor::White {
                    // A faint rim keeps the white swatch apart from a bright glass blur behind the panel.
                    w.canvas.circle_outline(c, 10.0 * s, Rgb(0, 0, 0), 0.3 * fade, 1.0 * s);
                }
                if color == w.settings.widget_lyric_color {
                    w.canvas.circle_outline(c, 13.0 * s, WHITE, 0.9 * fade, 2.0 * s);
                } else {
                    let a = lit_alpha(w.hovers.lit(Hit::Swatch(i), now));
                    if a > 0.001 {
                        w.canvas.circle_outline(c, 13.0 * s, WHITE, a * 0.5 * fade, 2.0 * s);
                    }
                }
            }
        }
        Row::Heading(text) => {
            let hr = (r.0 + 4.0, r.1 + 12.0, r.2, r.3 - 4.0);
            w.canvas.text_in(text, SMALL, px(s, hr), false, WHITE, 0.55 * fade);
        }
        Row::Item(i, id, off) => {
            let a = if *off { 0.45 } else { 1.0 };
            let name = if *off { format!("{} (mati)", id.label()) } else { id.label().to_string() };
            let (up, down) = form::move_rects(r);
            label(w, &name, None, r, up.0, fade * a);
            let count = form::order(&w.settings).len();
            for (rect, hit, glyph, usable) in [(up, Hit::Up(*i), "\u{E70E}", *i > 0), (down, Hit::Down(*i), "\u{E70D}", *i + 1 < count)] {
                if usable {
                    let la = lit_alpha(w.hovers.lit(hit, now));
                    if la > 0.001 {
                        w.canvas.rounded(px(s, rect), 5.0 * s, WHITE, la * fade, None);
                    }
                }
                let ga = if usable { 0.85 } else { 0.2 };
                w.canvas.centered(glyph, Font::Sized(Face::Icons, false, 100), px(s, rect), WHITE, ga * fade);
            }
        }
        Row::City => {
            let f = form::field_rect(r);
            label(w, "Kota", Some("Untuk prakiraan cuaca"), r, f.0, fade);
            let focused = w.editing.is_some();
            let border = if focused { Some((ACCENT, 1.0 * fade)) } else { Some((WHITE, 0.12 * fade)) };
            w.canvas.rounded(px(s, f), 6.0 * s, WHITE, 0.07 * fade, border);
            if focused {
                w.canvas.focus_ring(px(s, f), 6.0 * s, ACCENT, fade);
            }
            let text_rect = (f.0 + 10.0, f.1, f.2 - 10.0, f.3);
            match &w.editing {
                Some(typed) => {
                    let typed = typed.clone();
                    let width = w.canvas.measure(&typed, Font::Title) / s;
                    w.canvas.text_in(&typed, Font::Title, px(s, text_rect), false, WHITE, 0.95 * fade);
                    let x = (text_rect.0 + width + 1.0).min(text_rect.2);
                    let lit = island_core::motion::caret_on(now.saturating_duration_since(w.typed));
                    w.canvas.line((x * s, (f.1 + 7.0) * s), (x * s, (f.3 - 7.0) * s), ACCENT, if lit { fade } else { 0.0 }, 1.5 * s);
                }
                None => {
                    let (text, a) = match &w.settings.city {
                        Some(c) => (c.clone(), 0.95),
                        None => ("Lokasi Windows".to_string(), 0.4),
                    };
                    w.canvas.text_in(&text, Font::Title, px(s, text_rect), false, WHITE, a * fade);
                }
            }
        }
        Row::Shortcut(keys, what) => {
            let (keys, sub) = match keys {
                Some(k) => (*k, None),
                None => {
                    let (k, sub) = form::search_shortcut(crate::search_window::hotkey());
                    (k, Some(sub))
                }
            };
            // The keys in a keycap-like pill at the row's right end.
            let cy = (r.1 + r.3) / 2.0;
            let kw = w.canvas.measure(keys, Font::Body) / s + 16.0;
            let pill = (r.2 - 14.0 - kw, cy - 11.0, r.2 - 14.0, cy + 11.0);
            label(w, what, sub, r, pill.0, fade);
            w.canvas.rounded(px(s, pill), 6.0 * s, WHITE, 0.1 * fade, Some((WHITE, 0.12 * fade)));
            w.canvas.centered(keys, Font::Body, px(s, pill), WHITE, 0.9 * fade);
        }
        Row::Note(text) => {
            let nr = (r.0 + 4.0, r.1 + 6.0, r.2, r.3);
            w.canvas.text_wrapped(text, SMALL, px(s, nr), false, WHITE, 0.5 * fade);
        }
    }
}

fn tick(w: &mut Win) -> bool {
    let now = Instant::now();
    if w.closing && w.presence.done(now) {
        return true;
    }
    render(w, now);
    let busy = !w.presence.done(now) || !w.content.done(now) || w.knobs.values().any(|t| !t.done(now)) | w.hovers.busy(now);
    if !busy {
        w.timer = false;
        // SAFETY: stops the timer on our own window.
        let _ = unsafe { KillTimer(w.hwnd, TIMER) };
    }
    false
}

fn begin_close(w: &mut Win) -> Option<Settings> {
    let saved = commit_city(w);
    if !w.closing {
        w.closing = true;
        w.presence.to(0.0, CLOSE, linear, Instant::now());
        ensure_timer(w);
    }
    saved
}

/// Saves `w.settings`; the caller applies the returned copy once no borrow is held.
fn save(w: &mut Win) -> Settings {
    w.save_failed = w.settings.save(&w.path).is_err();
    w.settings.clone()
}

/// Ends typing in the city field; Some when the city changed (saved).
fn commit_city(w: &mut Win) -> Option<Settings> {
    let typed = w.editing.take()?;
    ensure_timer(w);
    form::set_city(&mut w.settings, &typed).then(|| save(w))
}

/// What is under client px (`x`, `y`); nothing in the shadow around the panel.
fn hit_at(w: &Win, x: f32, y: f32) -> Option<Hit> {
    let panel = ((form::WIDTH * w.scale).round(), (form::HEIGHT * w.scale).round());
    let (pt, on) = panel_point((x, y), w.scale, panel);
    on.then(|| form::hit(w.section, &w.settings, pt)).flatten()
}

fn client_hit(w: &Win, lparam: LPARAM) -> Option<Hit> {
    hit_at(w, (lparam.0 & 0xFFFF) as i16 as f32, ((lparam.0 >> 16) & 0xFFFF) as i16 as f32)
}

/// A click on `hit`; Some(settings) when they changed and were saved.
fn click(w: &mut Win, hit: Hit) -> Option<Settings> {
    let now = Instant::now();
    if hit == Hit::City {
        if w.editing.is_none() {
            w.editing = Some(w.settings.city.clone().unwrap_or_default());
        }
        blink(w);
        return None;
    }
    let committed = commit_city(w);
    match hit {
        Hit::Close => return begin_close(w).or(committed),
        Hit::Section(sec) if sec != w.section => {
            w.section = sec;
            w.content = Tween::rest(0.0);
            w.content.to(1.0, SECTION_FADE, ease_out_cubic, now);
            w.hovers.clear();
        }
        Hit::Switch(sw) => {
            let from = knob(w, sw, now);
            form::apply(&mut w.settings, hit);
            let to = if form::get(&w.settings, sw) { 1.0 } else { 0.0 };
            let mut t = Tween::rest(from);
            t.to(to, KNOB, ease_out_cubic, now);
            w.knobs.insert(sw, t);
            return Some(save(w));
        }
        _ => {
            if form::apply(&mut w.settings, hit) {
                return Some(save(w));
            }
        }
    }
    committed
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    std::panic::catch_unwind(|| handle(hwnd, msg, wparam, lparam)).unwrap_or_else(|_| {
        // SAFETY: ends this thread's message loop with the panic code (the taskbar gets restored).
        unsafe { PostQuitMessage(crate::bar_window::PANIC_EXIT_CODE) };
        LRESULT(0)
    })
}

fn handle(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // Applied after the borrow ends: the bar's update can make cross-process appbar calls.
    let mut changed: Option<Settings> = None;
    match msg {
        WM_NCHITTEST => {
            let mut pt = POINT { x: (lparam.0 & 0xFFFF) as i16 as i32, y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32 };
            // SAFETY: converts a screen point to our own window's client coordinates in a local.
            let _ = unsafe { ScreenToClient(hwnd, &mut pt) };
            // shortcut: the faint shadow is HTCLIENT too, so a click there does nothing rather than reach
            // the window behind (a layered window passes only zero-alpha pixels); fine for a rarely open window.
            let caption = with(|w| hit_at(w, pt.x as f32, pt.y as f32) == Some(Hit::Caption));
            return LRESULT(if caption == Some(true) { HTCAPTION } else { HTCLIENT } as isize);
        }
        WM_TIMER if wparam.0 == BLINK => {
            with(|w| match (w.editing.is_some(), w.timer) {
                (true, false) => render(w, Instant::now()),
                (true, true) => {}
                // SAFETY: stops a timer on our own window.
                (false, _) => drop(unsafe { KillTimer(w.hwnd, BLINK) }),
            });
        }
        WM_TIMER if wparam.0 == TIMER => {
            if with(tick) == Some(true) {
                destroy();
            }
        }
        WM_MOVE => {
            with(|w| {
                if !w.timer {
                    render(w, Instant::now());
                }
            });
        }
        WM_ACTIVATE if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE => {
            changed = with(commit_city).flatten();
        }
        WM_CLOSE => {
            changed = with(begin_close).flatten();
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            changed = with(|w| {
                ensure_timer(w);
                if w.editing.is_some() {
                    blink(w);
                }
                match (vk, w.editing.is_some()) {
                    (v, true) if v == VK_RETURN.0 => commit_city(w),
                    (v, true) if v == VK_ESCAPE.0 => {
                        w.editing = None;
                        None
                    }
                    (v, true) if v == VK_BACK.0 => {
                        w.editing.as_mut().map(String::pop);
                        None
                    }
                    // SAFETY: reads the keyboard state of this thread.
                    (v, true) if v == u16::from(b'V') && unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0 => {
                        let pasted = clipboard_text(w.hwnd).unwrap_or_default();
                        if let Some(typed) = w.editing.as_mut() {
                            for c in pasted.chars() {
                                if form::city_char(c, typed.chars().count()) {
                                    typed.push(c);
                                }
                            }
                        }
                        None
                    }
                    (v, false) if v == VK_ESCAPE.0 => begin_close(w),
                    _ => None,
                }
            })
            .flatten();
        }
        WM_CHAR => {
            if let Some(c) = char::from_u32(wparam.0 as u32) {
                with(|w| {
                    if w.editing.is_some() {
                        blink(w);
                    }
                    if let Some(typed) = w.editing.as_mut() {
                        if form::city_char(c, typed.chars().count()) {
                            typed.push(c);
                            ensure_timer(w);
                        }
                    }
                });
            }
        }
        WM_MOUSEMOVE => {
            let arm = with(|w| {
                let hit = client_hit(w, lparam).filter(|h| *h != Hit::Caption);
                if w.hovers.set(hit, Instant::now()) {
                    ensure_timer(w);
                }
                !std::mem::replace(&mut w.tracking, true)
            });
            if arm == Some(true) {
                let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                // SAFETY: asks for WM_MOUSELEAVE on our own window; `t` is a local.
                let _ = unsafe { TrackMouseEvent(&mut t) };
            }
        }
        WM_MOUSELEAVE => {
            with(|w| {
                w.tracking = false;
                if w.hovers.set(None, Instant::now()) {
                    ensure_timer(w);
                }
            });
        }
        WM_LBUTTONDOWN => {
            with(|w| {
                w.hovers.pressed = client_hit(w, lparam);
                ensure_timer(w);
            });
        }
        WM_LBUTTONUP => {
            changed = with(|w| {
                let hit = client_hit(w, lparam);
                let pressed = w.hovers.pressed.take();
                ensure_timer(w);
                match hit {
                    Some(h) if pressed == Some(h) => click(w, h),
                    // A click outside the field ends typing, like macOS.
                    _ => commit_city(w),
                }
            })
            .flatten();
        }
        // SAFETY: default handling with the arguments we were given.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    if let Some(s) = changed {
        crate::bar_window::apply_settings(&s);
        // Glass may have just been turned on here: take the picture behind this window now.
        if s.glass {
            crate::glass::capture(crate::bar_window::metrics().2, &[hwnd]);
        }
    }
    LRESULT(0)
}
