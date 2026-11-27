//! The top bar: see-through when nothing is maximized, hidden over a maximized window
//! until the cursor reaches the top edge, never over a fullscreen app.
//! Its window class is what the watchdog pings to tell "alive" from "hung".
//!
//! Re-entrancy rule: no RefCell borrow is held while calling anything that can pump
//! messages (appbar calls are cross-process sends, menus and message boxes are modal).

use crate::canvas::{Canvas, Font, CLEAR_ALPHA};
use crate::icons::Icons;
use crate::system::{self, LyricsState, Media, Snapshot, System, WeatherState};
use crate::{appbar, clock, cover, dock_window, media_panel, popover, power, scene, taskbar, tray_host, tray_overflow};
use island_core::motion::{press_amount, press_scale, settle, HOVER_SECONDS};
use island_core::status::{battery_glyph, percent_text, volume_glyph, wifi_glyph};
use island_core::tray_pins::{decode_mod_list, is_pinned, tray_key, TrayPins};
use island_core::lyrics::{current, until_next, Found};
use island_core::media::{bar_title, lyric_timer_ms, position_now};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use island_core::tray_protocol::TrayIconData;
use std::path::PathBuf;
use island_core::bar::{app_label, look, text_color, Fill, Look, Rgb, Spring};
use island_core::settings::Settings;
use std::cell::{Cell, RefCell};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    IsWindow, KillTimer, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SetTimer, TranslateMessage, MSG,
    MSGFLT_ALLOW, WM_APP, WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ENDSESSION, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE, MA_NOACTIVATE,
};

pub const CLASS_NAME: &str = "IslandDockBar";
/// `run` returns this when a callback panicked (the taskbar must still be restored).
pub const PANIC_EXIT_CODE: i32 = 101;

// Values from the mod (L14743, L104587, L27403, L27316-17).
const BAR_HEIGHT: f32 = 28.0;
const PADDING: f32 = 12.0;
const SPACING: f32 = 6.0;
const LOGO: f32 = 13.0;
const LABEL_MAX: f32 = 280.0;
const LABEL_MAX_NAME_ONLY: f32 = 140.0;
const APPEAR_SECONDS: f32 = 1.25;
const DISAPPEAR_SECONDS: f32 = 0.95;
const DAMPING: f32 = 0.62;

const CHECK_TIMER: usize = 1;
const CHECK_MS: u32 = 120;
const CLOCK_TIMER: usize = 2;
const ANIM_TIMER: usize = 3;
const ANIM_MS: u32 = 16;
const MSG_FOREGROUND: u32 = WM_APP + 1;
const MSG_APPBAR: u32 = WM_APP + 2;
const MSG_RESCALE: u32 = WM_APP + 3;
/// Explorer's appbar notification: another appbar or the taskbar moved.
const ABN_POSCHANGED: usize = 1;
const OFFSCREEN: i32 = -32000;
const TASKBAR_TIMER: usize = 4;
/// Explorer restarts or another program can show the taskbar again; hide it within a second.
const TASKBAR_MS: u32 = 1000;
const MSG_TRAY: u32 = WM_APP + 4;
const TRAY_SLOT: f32 = 26.0;
const TRAY_ICON: f32 = 16.0;
const NIS_HIDDEN: u32 = 0x1;
/// The workers' "snapshot changed" note.
const MSG_SYSTEM: u32 = WM_APP + 5;
/// Not in the windows crate's WindowsAndMessaging module.
const WM_MOUSELEAVE: u32 = 0x02A3;
/// The control panel finished closing.
const MSG_PANEL_CLOSED: u32 = WM_APP + 6;
/// The media panel finished closing.
const MSG_MEDIA_CLOSED: u32 = WM_APP + 7;
// Hover pill from the mod's menubar: 20 px tall, fully rounded, foreground at 16 %.
const PILL_HEIGHT: f32 = 20.0;
const PILL_ALPHA: f32 = 0.16;
/// Room between an item's content and its pill edge.
const PILL_PAD: f32 = 6.0;
/// Gap between neighbouring pills so two lit pills never merge.
const ITEM_GAP: f32 = 2.0;
/// Each CPU/RAM column.
const USAGE_SLOT: f32 = 34.0;
/// Between the glyphs of the status group.
const STATUS_GAP: f32 = 5.0;
/// Segoe Fluent Icons chevron-down: opens the grid of every tray icon.
const CHEVRON_GLYPH: &str = "\u{E70D}";
// The media item, from the mod's media group: 15 px cover with radius 4, title 60..150 px
// ("title · artist" when the title is under 90), Segoe Fluent play/pause.
const COVER: f32 = 15.0;
const COVER_RADIUS: f32 = 4.0;
const COVER_INSET: f32 = 4.0;
const TITLE_GAP: f32 = 6.0;
const TITLE_MIN: f32 = 60.0;
const TITLE_MAX: f32 = 150.0;
const TITLE_SHORT: f32 = 90.0;
const PLAY_GLYPH: &str = "\u{E768}";
const PAUSE_GLYPH: &str = "\u{E769}";
/// Song change: the old title rises 10 px and fades while the new one rises in (spring, critical).
const TITLE_SECONDS: f32 = 0.55;
const RISE: f32 = 10.0;
/// The lyric line on the bar: at most 360 px; a line change is a 0.3 s linear rise.
const LYRIC_MAX: f32 = 360.0;
const LYRIC_SECONDS: f32 = 0.3;
const LYRIC_TIMER: usize = 5;

type Callback = RefCell<Option<Box<dyn FnMut()>>>;

/// Something on the bar that lights up under the cursor and reacts to a click.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Hit {
    Logo,
    Chevron,
    /// A pinned tray icon, by its key (indexes shift when icons come and go).
    Tray(String),
    Weather,
    Usage,
    /// Wi-Fi, volume and battery: one pill.
    Status,
    Clock,
    /// Cover and title: opens the player.
    Media,
    MediaToggle,
    /// The current lyric line: opens the lyrics.
    Lyrics,
}

struct Bar {
    canvas: Canvas,
    scale: f32,
    height: i32,
    monitor: RECT,
    look: Look,
    /// The fill last shown; kept while fading out so the bar doesn't turn clear mid-fade.
    fill: Fill,
    opacity: Spring,
    reserved: i32,
    /// Where Explorer put our strip (below any other top appbar).
    top: i32,
    label: String,
    clock: String,
    animating: bool,
    // shortcut: read once at start; edit settings.json and restart the island to apply.
    hide_when_maximized: bool,
    tray: Vec<TrayIconData>,
    /// Each tray icon's key (see `tray_pins`), parallel to `tray`.
    tray_keys: Vec<String>,
    /// Program path by icon window, so frequent icon updates don't reopen processes.
    tray_exes: HashMap<u32, String>,
    tray_pins: TrayPins,
    tray_pins_path: PathBuf,
    icons: Icons,
    /// Click and hover areas from the last frame: x from, x to.
    items: Vec<(f32, f32, Hit)>,
    hover: Option<Hit>,
    /// TrackMouseEvent is armed (WM_MOUSELEAVE will come).
    tracking: bool,
    /// Each lit (or fading) pill's brightness 0..1.
    pills: HashMap<Hit, Spring>,
    /// The pressed item, when it went down and when it was let go.
    press: Option<(Hit, Instant, Option<Instant>)>,
    snap: Snapshot,
    system: Option<System>,
    show_usage: bool,
    battery_percent: bool,
    /// The item whose control panel is open (kept lit).
    panel_origin: Option<Hit>,
    /// Where the taskbar state is saved while we keep it hidden (None: leave the taskbar alone).
    taskbar_file: Option<PathBuf>,
    /// The decoded cover for the snapshot's bytes (the same Arc means the same cover).
    cover: Option<(Arc<Vec<u8>>, Option<ID2D1Bitmap>)>,
    /// The previous song's title and its width while the new one rises in (`title_in` 0 -> 1).
    title_old: Option<(String, f32)>,
    title_in: Spring,
    /// The lyric line shown: song key, line index, text.
    lyric: Option<(String, usize, String)>,
    /// The line leaving and when the change began.
    lyric_old: Option<String>,
    lyric_since: Option<Instant>,
    /// `lyrics.enabled`, for the lyrics view's empty state.
    lyrics_enabled: bool,
}

thread_local! {
    static END_SESSION: Callback = const { RefCell::new(None) };
    static TASKBAR_CREATED_MSG: Cell<u32> = const { Cell::new(0) };
    static BAR: RefCell<Option<Bar>> = const { RefCell::new(None) };
    /// Tray icons handed over by the tray host, picked up on MSG_TRAY.
    static PENDING_TRAY: RefCell<Option<Vec<TrayIconData>>> = const { RefCell::new(None) };
    static BAR_HWND: Cell<HWND> = Cell::new(HWND(std::ptr::null_mut()));
}

/// Runs a callback with no borrow held: a message re-entering wndproc while it runs
/// (any cross-process send can dispatch one) finds the slot empty and skips it.
fn call(slot: &'static std::thread::LocalKey<Callback>) {
    let Some(mut f) = slot.with(|s| s.borrow_mut().take()) else { return };
    f();
    slot.with(|s| *s.borrow_mut() = Some(f));
}

/// Short borrow of the bar state; returns None when re-entered while borrowed or not created.
fn with_bar<T>(f: impl FnOnce(&mut Bar) -> T) -> Option<T> {
    BAR.with(|b| b.try_borrow_mut().ok()?.as_mut().map(f))
}

/// Scale from the primary monitor, not our window: the window parks off-screen when hidden.
fn metrics() -> (f32, i32, RECT) {
    let (mut dpi, mut unused) = (96u32, 0u32);
    // SAFETY: reads the effective DPI of the primary monitor into locals.
    unsafe {
        let primary = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let _ = GetDpiForMonitor(primary, MDT_EFFECTIVE_DPI, &mut dpi, &mut unused);
    }
    let dpi = dpi.max(96);
    let scale = dpi as f32 / 96.0;
    (scale, (BAR_HEIGHT * scale).round() as i32, scene::primary_rect())
}

fn render(hwnd: HWND, bar: &mut Bar) {
    let s = bar.scale;
    let width = bar.monitor.right - bar.monitor.left;
    let (w, h) = (width as f32, bar.height as f32);
    let c = &mut bar.canvas;
    if c.begin(width, bar.height, s).is_err() {
        return;
    }
    match bar.fill {
        Fill::Clear => c.fill((0.0, 0.0, w, h), Rgb(0, 0, 0), CLEAR_ALPHA),
        Fill::Solid(rgb) => {
            c.fill((0.0, 0.0, w, h), rgb, 1.0);
            c.fill((0.0, h - 1.0, w, h), text_color(bar.fill), 0.08);
        }
    }
    c.text_shadow = bar.fill == Fill::Clear;
    let fg = text_color(bar.fill);
    let pad = PILL_PAD * s;
    bar.items.clear();

    let logo_x = PADDING * s;
    let logo = (logo_x - pad, logo_x + LOGO * s + pad);
    begin_item(bar, &Hit::Logo, logo, fg);
    bar.canvas.windows_logo(logo_x, LOGO * s, fg, 0.95);
    end_item(bar, (0.0, logo.1), Hit::Logo);
    let x = logo_x + LOGO * s + 10.0 * s;

    // Right side, right to left: clock, status, CPU/RAM, weather, pinned tray icons, arrow.
    let mut right = w - PADDING * s + pad;
    let clock_w = bar.canvas.measure(&bar.clock, Font::Text);
    let r = (right - clock_w - 2.0 * pad, right);
    begin_item(bar, &Hit::Clock, r, fg);
    bar.canvas.text(&bar.clock, Font::Text, r.0 + pad, clock_w + 1.0, fg, 0.95);
    end_item(bar, r, Hit::Clock);
    right = r.0 - ITEM_GAP * s;

    let status = status_parts(&bar.snap, bar.battery_percent);
    if !status.is_empty() {
        let widths: Vec<f32> = status.iter().map(|(t, f)| bar.canvas.measure(t, *f)).collect();
        let content = widths.iter().sum::<f32>() + STATUS_GAP * s * (status.len() - 1) as f32;
        let r = (right - content - 2.0 * pad, right);
        begin_item(bar, &Hit::Status, r, fg);
        let mut gx = r.0 + pad;
        for ((t, f), wd) in status.iter().zip(&widths) {
            bar.canvas.text(t, *f, gx, wd + 1.0, fg, 0.95);
            gx += wd + STATUS_GAP * s;
        }
        end_item(bar, r, Hit::Status);
        right = r.0 - ITEM_GAP * s;
    }

    if let (true, Some(cpu), Some(ram)) = (bar.show_usage, bar.snap.cpu, bar.snap.ram) {
        let col = USAGE_SLOT * s;
        let r = (right - 2.0 * col - 2.0 * pad, right);
        begin_item(bar, &Hit::Usage, r, fg);
        for (n, (caption, v)) in [("CPU", cpu), ("RAM", ram)].into_iter().enumerate() {
            let x0 = r.0 + pad + n as f32 * col;
            bar.canvas.centered(caption, Font::Small, (x0, 3.0 * s, x0 + col, 11.0 * s), fg, 0.7);
            bar.canvas.centered(&percent_text(v), Font::Value, (x0, 10.0 * s, x0 + col, 25.0 * s), fg, 0.95);
        }
        end_item(bar, r, Hit::Usage);
        right = r.0 - ITEM_GAP * s;
    }

    if let WeatherState::Ready(wx) = &bar.snap.weather {
        let (icon, temp) = (island_core::weather::emoji(wx.code, wx.is_day), island_core::weather::degrees(wx.temp_c));
        let (iw, tw) = (bar.canvas.measure(icon, Font::Emoji), bar.canvas.measure(&temp, Font::Text));
        let r = (right - iw - 3.0 * s - tw - 2.0 * pad, right);
        begin_item(bar, &Hit::Weather, r, fg);
        bar.canvas.text(icon, Font::Emoji, r.0 + pad, iw + 1.0, fg, 1.0);
        bar.canvas.text(&temp, Font::Text, r.0 + pad + iw + 3.0 * s, tw + 1.0, fg, 0.95);
        end_item(bar, r, Hit::Weather);
        right = r.0 - ITEM_GAP * s;
    }

    if let Some(m) = bar.snap.media.clone() {
        right = media_item(bar, &m, right, fg);
    }
    right = lyric_item(bar, right, fg);

    // Pinned tray icons, in the order the apps added them; the arrow before them opens the rest.
    let shown: Vec<usize> = (0..bar.tray.len()).filter(|&i| shows(&bar.tray[i])).collect();
    let visible: Vec<usize> = shown.iter().copied().filter(|&i| is_pinned(&bar.tray_pins.pinned, &bar.tray_keys[i])).collect();
    let (slot, icon) = (TRAY_SLOT * s, (TRAY_ICON * s).round());
    let icons_x = right + ITEM_GAP * s - SPACING * s - visible.len() as f32 * slot;
    for (n, &i) in visible.iter().enumerate() {
        let x0 = icons_x + n as f32 * slot;
        let hit = Hit::Tray(bar.tray_keys[i].clone());
        begin_item(bar, &hit, (x0, x0 + slot), fg);
        if let Some(bitmap) = bar.icons.for_hicon(&bar.canvas, bar.tray[i].hicon as isize).cloned() {
            let (ix, iy) = ((x0 + (slot - icon) / 2.0).round(), ((h - icon) / 2.0).round());
            bar.canvas.image(&bitmap, (ix, iy, ix + icon, iy + icon), 1.0);
        }
        end_item(bar, (x0, x0 + slot), hit);
    }
    let mut left_end = icons_x;
    if !shown.is_empty() {
        let cw = bar.canvas.measure(CHEVRON_GLYPH, Font::Icon);
        let r = (icons_x - ITEM_GAP * s - cw - 2.0 * pad, icons_x - ITEM_GAP * s);
        begin_item(bar, &Hit::Chevron, r, fg);
        bar.canvas.text(CHEVRON_GLYPH, Font::Icon, r.0 + pad, cw + 1.0, fg, 0.85);
        end_item(bar, r, Hit::Chevron);
        left_end = r.0;
    }
    let c = &mut bar.canvas;
    let limit = if bar.label.contains(" · ") { LABEL_MAX } else { LABEL_MAX_NAME_ONLY };
    let room = left_end - 2.0 * SPACING * s - x;
    c.text(&bar.label, Font::Text, x, (limit * s).min(room), fg, 0.95);
    let (px, py) = if bar.opacity.value <= 0.0 { (OFFSCREEN, OFFSCREEN) } else { (bar.monitor.left, bar.top) };
    let _ = c.present(hwnd, px, py, bar.opacity.value);
}

/// The media title text and its width on the bar.
fn media_text(c: &mut Canvas, m: &Media, s: f32) -> (String, f32) {
    let short = c.measure(&m.title, Font::Title) < TITLE_SHORT * s;
    let text = bar_title(&m.title, &m.artist, short);
    let w = c.measure(&text, Font::Title).clamp(TITLE_MIN * s, TITLE_MAX * s);
    (text, w)
}

/// The cover as a bitmap of the bar's canvas, decoded once per cover.
fn cover_bitmap(bar: &mut Bar, m: &Media) -> Option<ID2D1Bitmap> {
    let bytes = m.cover.as_ref()?;
    if !matches!(&bar.cover, Some((b, _)) if Arc::ptr_eq(b, bytes)) {
        let bitmap = cover::decode(bytes).and_then(|c| bar.canvas.bitmap(c.width, c.height, &c.bgra));
        bar.cover = Some((bytes.clone(), bitmap));
    }
    bar.cover.as_ref()?.1.clone()
}

/// Play/pause, then cover and title, right to left; returns the new right edge.
fn media_item(bar: &mut Bar, m: &Media, right: f32, fg: Rgb) -> f32 {
    let (s, h, pad) = (bar.scale, bar.height as f32, PILL_PAD * bar.scale);
    let glyph = if m.playing { PAUSE_GLYPH } else { PLAY_GLYPH };
    let gw = bar.canvas.measure(glyph, Font::Icon);
    let r = (right - gw - 2.0 * pad, right);
    begin_item(bar, &Hit::MediaToggle, r, fg);
    bar.canvas.text(glyph, Font::Icon, r.0 + pad, gw + 1.0, fg, if m.can_toggle { 0.92 } else { 0.4 });
    end_item(bar, r, Hit::MediaToggle);
    let right = r.0 - ITEM_GAP * s;

    let (text, tw) = media_text(&mut bar.canvas, m, s);
    let p = bar.title_in.value.clamp(0.0, 1.0);
    let old = bar.title_old.clone();
    let w = old.as_ref().map_or(tw, |(_, ow)| ow + (tw - ow) * p);
    let (cover, inset, gap) = (COVER * s, COVER_INSET * s, TITLE_GAP * s);
    let r = (right - inset - cover - gap - w - pad, right);
    begin_item(bar, &Hit::Media, r, fg);
    let (cx, cy) = ((r.0 + inset).round(), ((h - cover) / 2.0).round());
    match cover_bitmap(bar, m) {
        Some(b) => bar.canvas.image_rounded(&b, (cx, cy, cx + cover, cy + cover), COVER_RADIUS * s, 1.0),
        None => bar.canvas.rounded((cx, cy, cx + cover, cy + cover), COVER_RADIUS * s, fg, 0.18, None),
    }
    let tx = cx + cover + gap;
    bar.canvas.clip((tx, 0.0, tx + w, h));
    if let Some((o, ow)) = &old {
        bar.canvas.text_at(o, Font::Title, tx, -RISE * s * p, *ow, fg, 0.92 * (1.0 - p));
    }
    bar.canvas.text_at(&text, Font::Title, tx, RISE * s * (1.0 - p), tw, fg, 0.92 * p);
    bar.canvas.unclip();
    end_item(bar, r, Hit::Media);
    r.0 - ITEM_GAP * s
}

/// The current lyric line (and the one leaving), centred; returns the new right edge.
fn lyric_item(bar: &mut Bar, right: f32, fg: Rgb) -> f32 {
    let (s, h, pad) = (bar.scale, bar.height as f32, PILL_PAD * bar.scale);
    let t = bar.lyric_since.map_or(1.0, |at| (at.elapsed().as_secs_f32() / LYRIC_SECONDS).min(1.0));
    let new = bar.lyric.as_ref().map(|l| l.2.clone()).filter(|l| !l.is_empty());
    let old = bar.lyric_old.clone().filter(|_| t < 1.0);
    if new.is_none() && old.is_none() {
        return right;
    }
    let max = LYRIC_MAX * s;
    let mut width = |l: &Option<String>| l.as_ref().map_or(0.0, |l| bar.canvas.measure(l, Font::Text).min(max) + 1.0);
    let (nw, ow) = (width(&new), width(&old));
    let w = if old.is_some() { ow + (nw - ow) * t } else { nw };
    let r = (right - w - 2.0 * pad, right);
    begin_item(bar, &Hit::Lyrics, r, fg);
    let (x0, x1) = (r.0 + pad, r.1 - pad);
    bar.canvas.clip((x0, 0.0, x1, h));
    if let Some(o) = &old {
        let dy = -RISE * s * t;
        bar.canvas.centered(o, Font::Text, (x0, dy, x1, h + dy), fg, 0.95 * (1.0 - t));
    }
    if let Some(n) = &new {
        let dy = RISE * s * (1.0 - t);
        bar.canvas.centered(n, Font::Text, (x0, dy, x1, h + dy), fg, 0.95 * t);
    }
    bar.canvas.unclip();
    end_item(bar, r, Hit::Lyrics);
    r.0 - ITEM_GAP * s
}

/// The playing song with synced lyrics, while it plays.
fn synced(snap: &Snapshot) -> Option<(&Media, &Found)> {
    let m = snap.media.as_ref().filter(|m| m.playing)?;
    match &snap.lyrics {
        (k, LyricsState::Found(f)) if *k == m.key && f.synced => Some((m, f)),
        _ => None,
    }
}

/// Moves the bar's lyric line on when it changed and sets the one-shot timer for the next one.
fn lyric_tick(hwnd: HWND) {
    let Some((changed, wait)) = with_bar(|bar| {
        let (line, wait) = match synced(&bar.snap) {
            Some((m, f)) => {
                let now = position_now(m.position, m.updated.elapsed().as_secs_f64(), m.playing, m.duration);
                (current(&f.lines, now).map(|i| (m.key.clone(), i, f.lines[i].text.clone())), until_next(&f.lines, now))
            }
            None => (None, None),
        };
        let changed = bar.lyric != line;
        if changed {
            bar.lyric_old = bar.lyric.take().map(|l| l.2).filter(|t| !t.is_empty());
            bar.lyric_since = Some(Instant::now());
            bar.lyric = line;
        }
        (changed, wait)
    }) else {
        return;
    };
    if changed {
        start_animation(hwnd);
    }
    // SAFETY: (re)arms or stops a timer on our own window.
    unsafe {
        match wait {
            Some(secs) => {
                SetTimer(hwnd, LYRIC_TIMER, lyric_timer_ms(secs), None);
            }
            None => {
                let _ = KillTimer(hwnd, LYRIC_TIMER);
            }
        }
    }
}

/// Draws `hit`'s pill over `r` (x from, x to) and squishes what follows while it is pressed.
fn begin_item(bar: &mut Bar, hit: &Hit, r: (f32, f32), fg: Rgb) {
    let (s, h) = (bar.scale, bar.height as f32);
    let lit = bar.pills.get(hit).map_or(0.0, |p| p.value.clamp(0.0, 1.0));
    if lit > 0.001 {
        let ph = PILL_HEIGHT * s;
        let top = ((h - ph) / 2.0).round();
        bar.canvas.rounded((r.0, top, r.1, top + ph), ph / 2.0, fg, PILL_ALPHA * lit, None);
    }
    let k = match &bar.press {
        Some((p, down, up)) if p == hit => press_scale(press_amount(down.elapsed().as_secs_f32(), up.map(|u| u.elapsed().as_secs_f32())).0),
        _ => 1.0,
    };
    bar.canvas.scale_around(((r.0 + r.1) / 2.0, h / 2.0), k);
}

/// Ends an item: undoes the squish and records where it can be hovered and clicked.
fn end_item(bar: &mut Bar, r: (f32, f32), hit: Hit) {
    bar.canvas.scale_around((0.0, 0.0), 1.0);
    bar.items.push((r.0, r.1, hit));
}

/// The status group's glyphs left to right: Wi-Fi, volume, battery, then the percent text.
fn status_parts(snap: &Snapshot, battery_percent: bool) -> Vec<(String, Font)> {
    let mut parts = Vec::new();
    if let Some(w) = &snap.wifi {
        parts.push((wifi_glyph(w.connected, w.signal).to_string(), Font::Icon));
    }
    if let Some((level, muted)) = snap.volume {
        parts.push((volume_glyph(level, muted).to_string(), Font::Icon));
    }
    if let Some((percent, charging)) = snap.battery {
        parts.push((battery_glyph(percent, charging).to_string(), Font::Icon));
        if battery_percent {
            parts.push((format!("{percent}%"), Font::Text));
        }
    }
    parts
}

/// The control panel's way to the workers (called from its window, no bar borrow held).
fn send_command(cmd: system::Command) {
    with_bar(|bar| bar.system.as_ref().map(|s| s.send(cmd)));
}

fn panel_closed() {
    // SAFETY: posts a plain message to our own bar.
    BAR_HWND.with(|h| unsafe { PostMessageW(h.get(), MSG_PANEL_CLOSED, WPARAM(0), LPARAM(0)) }).ok();
}

fn media_closed() {
    // SAFETY: posts a plain message to our own bar.
    BAR_HWND.with(|h| unsafe { PostMessageW(h.get(), MSG_MEDIA_CLOSED, WPARAM(0), LPARAM(0)) }).ok();
}

/// A panel's bar item in screen px: the pill's box.
fn slot_of(bar: &Bar, a: f32, b: f32) -> (f32, f32, f32, f32) {
    let (h, ph) = (bar.height as f32, PILL_HEIGHT * bar.scale);
    let (left, top) = (bar.monitor.left as f32, bar.top as f32 + ((h - ph) / 2.0).round());
    (left + a, top, left + b, top + ph)
}

fn hit_at(bar: &Bar, x: f32) -> Option<Hit> {
    bar.items.iter().find(|(a, b, _)| x >= *a && x < *b).map(|(_, _, h)| h.clone())
}

fn shows(icon: &TrayIconData) -> bool {
    icon.hicon != 0 && icon.state & NIS_HIDDEN == 0
}

/// The grid's entries: every shown tray icon, pinned ones marked.
fn overflow_entries(bar: &Bar) -> Vec<tray_overflow::Entry> {
    (0..bar.tray.len())
        .filter(|&i| shows(&bar.tray[i]))
        .map(|i| tray_overflow::Entry {
            icon: bar.tray[i].clone(),
            key: bar.tray_keys[i].clone(),
            pinned: is_pinned(&bar.tray_pins.pinned, &bar.tray_keys[i]),
        })
        .collect()
}

/// Pins or unpins a tray icon from the grid (called with no borrow held).
fn toggle_tray_pin(key: &str) {
    let done = with_bar(|bar| {
        // A GUID icon whose program is unknown may be pinned under its full key: unpin that one.
        let existing = bar.tray_pins.pinned.iter().find(|p| p.eq_ignore_ascii_case(key) || (key.starts_with("|{") && p.to_lowercase().ends_with(&key.to_lowercase()))).cloned();
        bar.tray_pins.toggle(existing.as_deref().unwrap_or(key));
        if let Err(e) = bar.tray_pins.save(&bar.tray_pins_path) {
            eprintln!("bar: saving tray pins failed: {e}");
        }
        overflow_entries(bar)
    });
    if let Some(entries) = done {
        tray_overflow::update(entries);
    }
    BAR_HWND.with(|h| redraw(h.get()));
}

fn redraw(hwnd: HWND) {
    with_bar(|bar| render(hwnd, bar));
}

fn refresh_label() -> bool {
    let Some(f) = scene::focused() else { return false };
    let label = if f.is_desktop || f.name.is_empty() { f.name } else { app_label(&f.name, &f.title) };
    with_bar(|bar| std::mem::replace(&mut bar.label, label.clone()) != label).unwrap_or(false)
}

fn start_animation(hwnd: HWND) {
    let start = with_bar(|bar| !std::mem::replace(&mut bar.animating, true)).unwrap_or(false);
    if start {
        // SAFETY: a timer on our own window.
        unsafe { SetTimer(hwnd, ANIM_TIMER, ANIM_MS, None) };
    }
}

/// Reads the screen, applies the new look: strip size, then fade target.
fn check(hwnd: HWND) {
    let Some((height, hide)) = with_bar(|bar| (bar.height, bar.hide_when_maximized)) else { return };
    let scene = scene::read(height);
    let new = look(&scene, hide);
    let Some((reserve_change, shown_change, monitor)) = with_bar(|bar| {
        let px = if new.reserve { bar.height } else { 0 };
        let reserve_change = (bar.reserved != px).then_some(px);
        bar.reserved = px;
        let shown_change = bar.look.shown != new.shown;
        if new.shown {
            bar.fill = new.fill;
        }
        let fill_change = bar.look.fill != new.fill && new.shown;
        bar.look = new;
        (reserve_change, shown_change || fill_change, bar.monitor)
    }) else {
        return;
    };
    if let Some(px) = reserve_change {
        let top = appbar::set_thickness(hwnd, monitor, px);
        with_bar(|bar| bar.top = top);
    }
    if scene.fullscreen && shown_change {
        // Gone at once: a fading bar would sit on top of the fullscreen app for a second.
        with_bar(|bar| bar.opacity = Spring { value: 0.0, velocity: 0.0 });
    }
    if shown_change {
        start_animation(hwnd);
        redraw(hwnd);
    }
}

fn animate(hwnd: HWND) {
    let moving = with_bar(|bar| {
        let (target, seconds) = if bar.look.shown { (1.0, APPEAR_SECONDS) } else { (0.0, DISAPPEAR_SECONDS) };
        let dt = ANIM_MS as f32 / 1000.0;
        let mut moving = bar.opacity.step(target, seconds, DAMPING, dt);
        bar.opacity.value = bar.opacity.value.clamp(0.0, 1.0);
        // The item whose control panel is open stays lit, like a pressed menu title.
        let (hover, origin) = (bar.hover.clone(), bar.panel_origin.clone());
        for h in hover.iter().chain(origin.iter()) {
            bar.pills.entry(h.clone()).or_default();
        }
        bar.pills.retain(|k, p| {
            let lit = hover.as_ref() == Some(k) || origin.as_ref() == Some(k);
            let m = settle(p, if lit { 1.0 } else { 0.0 }, HOVER_SECONDS, dt);
            moving |= m;
            m || lit
        });
        if bar.title_old.is_some() || bar.title_in.value < 1.0 {
            if settle(&mut bar.title_in, 1.0, TITLE_SECONDS, dt) {
                moving = true;
            } else {
                bar.title_old = None;
            }
        }
        if let Some(at) = bar.lyric_since {
            if at.elapsed().as_secs_f32() < LYRIC_SECONDS {
                moving = true;
            } else {
                (bar.lyric_since, bar.lyric_old) = (None, None);
            }
        }
        if let Some((_, down, up)) = &bar.press {
            let (_, going) = press_amount(down.elapsed().as_secs_f32(), up.map(|u| u.elapsed().as_secs_f32()));
            if going {
                moving = true;
            } else {
                bar.press = None;
            }
        }
        render(hwnd, bar);
        bar.animating = moving;
        moving
    });
    if moving == Some(false) {
        // SAFETY: stops a timer on our own window; nothing animates while the bar is still.
        let _ = unsafe { KillTimer(hwnd, ANIM_TIMER) };
    }
}

fn tick_clock(hwnd: HWND) {
    let (text, next_ms) = clock::now();
    let clock_changed = with_bar(|bar| std::mem::replace(&mut bar.clock, text.clone()) != text).unwrap_or(false);
    // The mod also rechecks the app title once a second (titles change without a focus change).
    let label_changed = refresh_label();
    if clock_changed || label_changed {
        redraw(hwnd);
    }
    // SAFETY: re-arms our own clock timer to fire just after the next whole second.
    unsafe { SetTimer(hwnd, CLOCK_TIMER, next_ms, None) };
}

fn rescale(hwnd: HWND) {
    let (scale, height, monitor) = metrics();
    let reserved = with_bar(|bar| {
        (bar.scale, bar.height, bar.monitor) = (scale, height, monitor);
        if bar.reserved > 0 {
            bar.reserved = height;
        }
        bar.reserved
    });
    if let Some(px) = reserved {
        let top = appbar::set_thickness(hwnd, monitor, px);
        with_bar(|bar| bar.top = top);
    }
    redraw(hwnd);
}

fn reregister(hwnd: HWND) {
    appbar::register(hwnd, MSG_APPBAR);
    reapply(hwnd);
}

/// Asks Explorer for our strip again (it moves when other appbars come or go).
fn reapply(hwnd: HWND) {
    if let Some((px, monitor)) = with_bar(|bar| (bar.reserved, bar.monitor)) {
        let top = appbar::set_thickness(hwnd, monitor, px);
        with_bar(|bar| bar.top = top);
        redraw(hwnd);
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // A panic must not cross into Windows (that aborts): end the loop so the caller restores.
    std::panic::catch_unwind(|| handle(hwnd, msg, wparam, lparam)).unwrap_or_else(|_| {
        // SAFETY: ends this thread's message loop with the panic code.
        unsafe { PostQuitMessage(PANIC_EXIT_CODE) };
        LRESULT(0)
    })
}

fn handle(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let taskbar_created = TASKBAR_CREATED_MSG.with(Cell::get);
    match msg {
        _ if msg == taskbar_created && taskbar_created != 0 => {
            // Explorer restarted and forgot every appbar.
            reregister(hwnd);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == CHECK_TIMER => {
            check(hwnd);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == CLOCK_TIMER => {
            tick_clock(hwnd);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == ANIM_TIMER => {
            animate(hwnd);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == LYRIC_TIMER => {
            lyric_tick(hwnd);
            LRESULT(0)
        }
        MSG_FOREGROUND => {
            scene::forget_color();
            if refresh_label() {
                redraw(hwnd);
            }
            check(hwnd);
            LRESULT(0)
        }
        MSG_APPBAR => {
            if wparam.0 == ABN_POSCHANGED {
                reapply(hwnd);
            }
            LRESULT(0)
        }
        MSG_RESCALE => {
            rescale(hwnd);
            LRESULT(0)
        }
        MSG_TRAY => {
            if let Some(tray) = PENDING_TRAY.with(|p| p.borrow_mut().take()) {
                let entries = with_bar(|bar| {
                    let keep: Vec<String> = tray.iter().map(|t| format!("hicon:{}", t.hicon)).collect();
                    bar.icons.retain(|k| keep.iter().any(|h| h == k));
                    bar.tray_exes.retain(|w, _| tray.iter().any(|t| t.hwnd == *w));
                    bar.tray_keys = tray
                        .iter()
                        .map(|t| {
                            let exe = match t.hwnd {
                                0 => String::new(),
                                w => bar
                                    .tray_exes
                                    .entry(w)
                                    .or_insert_with(|| scene::process_path(scene::window_pid(HWND(w as usize as *mut _))).unwrap_or_default())
                                    .clone(),
                            };
                            tray_key(&exe, t.uid, t.guid)
                        })
                        .collect();
                    bar.tray = tray;
                    overflow_entries(bar)
                });
                if let Some(entries) = entries {
                    tray_overflow::update(entries);
                }
                redraw(hwnd);
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TASKBAR_TIMER => {
            if let Some(file) = with_bar(|bar| bar.taskbar_file.clone()).flatten() {
                if taskbar::is_any_visible() {
                    let _ = taskbar::hide(&file);
                }
            }
            LRESULT(0)
        }
        MSG_SYSTEM => {
            let changed = with_bar(|bar| {
                let snap = bar.system.as_ref().map(System::latest).unwrap_or_default();
                let new_song = snap.media.as_ref().filter(|m| bar.snap.media.as_ref().map(|o| &o.key) != Some(&m.key)).is_some();
                if new_song {
                    // The old title (if any) leaves upward while the new one rises in.
                    let s = bar.scale;
                    bar.title_old = bar.snap.media.clone().map(|o| media_text(&mut bar.canvas, &o, s));
                    bar.title_in = Spring { value: 0.0, velocity: 0.0 };
                }
                (std::mem::replace(&mut bar.snap, snap.clone()) != snap).then_some((snap, new_song))
            });
            if let Some(Some((snap, new_song))) = changed {
                if new_song {
                    start_animation(hwnd);
                }
                lyric_tick(hwnd);
                redraw(hwnd);
                media_panel::update(snap.clone());
                popover::update(snap);
            }
            LRESULT(0)
        }
        // Each panel clears only its own item: opening one closes the other, and that close
        // arrives after the new item is lit.
        MSG_PANEL_CLOSED | MSG_MEDIA_CLOSED => {
            let media = msg == MSG_MEDIA_CLOSED;
            let cleared = with_bar(|bar| {
                let mine = matches!(bar.panel_origin, Some(Hit::Media | Hit::Lyrics)) == media;
                mine && bar.panel_origin.take().is_some()
            });
            if cleared == Some(true) {
                start_animation(hwnd);
            }
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let moved = with_bar(|bar| {
                let hit = hit_at(bar, x);
                let changed = bar.hover != hit;
                bar.hover = hit;
                (changed, !std::mem::replace(&mut bar.tracking, true))
            });
            if let Some((changed, arm)) = moved {
                if arm {
                    let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                    // SAFETY: asks for WM_MOUSELEAVE on our own window; `t` is a local.
                    let _ = unsafe { TrackMouseEvent(&mut t) };
                }
                if changed {
                    start_animation(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            if with_bar(|bar| {
                bar.tracking = false;
                // Released off the bar: WM_LBUTTONUP goes elsewhere, so let the press spring back now.
                if let Some((_, _, up)) = &mut bar.press {
                    up.get_or_insert_with(Instant::now);
                }
                bar.hover.take().is_some() || bar.press.is_some()
            }) == Some(true)
            {
                start_animation(hwnd);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            if with_bar(|bar| {
                bar.press = hit_at(bar, x).map(|h| (h, Instant::now(), None));
                bar.press.is_some()
            }) == Some(true)
            {
                start_animation(hwnd);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP | WM_RBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let right = msg == WM_RBUTTONUP;
            enum Target {
                Logo,
                Chevron((i32, i32), f32, Vec<tray_overflow::Entry>),
                Panel(Hit, (f32, f32, f32, f32), f32, (f32, f32), f32, Snapshot),
                Media(Hit, (f32, f32, f32, f32), f32, (f32, f32), f32, Snapshot, bool),
                Clock,
                Tray(TrayIconData),
                Nothing,
            }
            let target = with_bar(|bar| {
                if let Some((_, _, up)) = &mut bar.press {
                    up.get_or_insert_with(Instant::now);
                }
                let found = bar.items.iter().find(|(a, b, _)| x >= *a && x < *b).cloned();
                match found {
                    Some((_, _, Hit::Logo)) => Target::Logo,
                    Some((_, end, Hit::Chevron)) => {
                        let anchor = (bar.monitor.left + end.round() as i32, bar.top + bar.height + (4.0 * bar.scale) as i32);
                        Target::Chevron(anchor, bar.scale, overflow_entries(bar))
                    }
                    Some((_, _, Hit::Tray(key))) => match (0..bar.tray.len()).find(|&i| bar.tray_keys[i] == key && shows(&bar.tray[i])) {
                        Some(i) => Target::Tray(bar.tray[i].clone()),
                        None => Target::Nothing,
                    },
                    Some((a, b, hit @ (Hit::Weather | Hit::Usage | Hit::Status))) => {
                        let screen = (bar.monitor.left as f32, bar.monitor.right as f32);
                        Target::Panel(hit, slot_of(bar, a, b), (bar.top + bar.height) as f32, screen, bar.scale, bar.snap.clone())
                    }
                    Some((_, _, Hit::Clock)) => Target::Clock,
                    Some((_, _, Hit::MediaToggle)) if !right => {
                        bar.system.as_ref().map(|s| s.send(system::Command::MediaToggle));
                        Target::Nothing
                    }
                    Some((a, b, hit @ (Hit::Media | Hit::Lyrics))) if !right => {
                        let screen = (bar.monitor.left as f32, bar.monitor.right as f32);
                        Target::Media(hit, slot_of(bar, a, b), (bar.top + bar.height) as f32, screen, bar.scale, bar.snap.clone(), bar.lyrics_enabled)
                    }
                    Some((_, _, Hit::Media | Hit::MediaToggle | Hit::Lyrics)) => Target::Nothing,
                    None => Target::Nothing,
                }
            });
            start_animation(hwnd);
            // Acted on with no borrow held: menus and the apps' answers can pump messages.
            match target {
                Some(Target::Logo) if right => power::open_start(),
                Some(Target::Logo) => power::show_menu(hwnd),
                Some(Target::Panel(hit, slot, bottom, screen, scale, snap)) => {
                    if popover::toggle(popover::PageId::Control, slot, bottom, screen, scale, snap, send_command, panel_closed) {
                        with_bar(|bar| bar.panel_origin = Some(hit));
                        start_animation(hwnd);
                    }
                }
                Some(Target::Media(hit, slot, bottom, screen, scale, snap, lyrics)) => {
                    let view = if hit == Hit::Lyrics { media_panel::View::Lyrics } else { media_panel::View::Player };
                    if media_panel::toggle(slot, bottom, screen, scale, snap, view, lyrics, send_command, media_closed) {
                        with_bar(|bar| bar.panel_origin = Some(hit));
                        start_animation(hwnd);
                    }
                }
                Some(Target::Clock) => power::open_notifications(),
                Some(Target::Chevron(anchor, scale, entries)) => tray_overflow::toggle(anchor, scale, entries, toggle_tray_pin),
                Some(Target::Tray(icon)) => tray_host::send_click(&icon, right),
                _ => {}
            }
            LRESULT(0)
        }
        WM_DPICHANGED | WM_DISPLAYCHANGE => {
            // These can arrive nested (inside present or an appbar call): rescale from the loop.
            // SAFETY: posts a plain message to our own window.
            let _ = unsafe { PostMessageW(hwnd, MSG_RESCALE, WPARAM(0), LPARAM(0)) };
            LRESULT(0)
        }
        WM_ENDSESSION if wparam.0 != 0 => {
            // The session is ending: stop reacting, give the strip back, then restore.
            // SAFETY: stops timers on our own window.
            unsafe {
                let _ = KillTimer(hwnd, CHECK_TIMER);
                let _ = KillTimer(hwnd, CLOCK_TIMER);
                let _ = KillTimer(hwnd, TASKBAR_TIMER);
            }
            TASKBAR_CREATED_MSG.with(|m| m.set(0));
            appbar::unregister(hwnd);
            call(&END_SESSION);
            LRESULT(0)
        }
        WM_CLOSE => {
            // SAFETY: destroys our own window on its own thread.
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            appbar::unregister(hwnd);
            // SAFETY: ends this thread's message loop.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        // SAFETY: default handling with the arguments we were given.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Creates the bar, the dock and the tray, and runs the message loop until it closes; returns the exit code.
/// With `taskbar_file`, the Windows taskbar is hidden (and kept hidden); the caller restores it.
/// `on_end_session` runs on logoff or shutdown.
pub fn run(taskbar_file: Option<PathBuf>, on_end_session: impl FnMut() + 'static) -> i32 {
    // SAFETY: process DPI setup before any window, then registering a message name.
    let taskbar_created_msg = unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        RegisterWindowMessageW(w!("TaskbarCreated"))
    };
    END_SESSION.with(|s| *s.borrow_mut() = Some(Box::new(on_end_session)));
    TASKBAR_CREATED_MSG.with(|m| m.set(taskbar_created_msg));
    let Ok(canvas) = Canvas::new() else { return 1 };
    // SAFETY: the shell objects the dock uses (shortcuts, icons, recent files) need COM on this thread.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };

    // SAFETY: class registration and window creation on this thread with static strings and a
    // wndproc that lives for the whole program.
    let hwnd = unsafe {
        let instance = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: w!("IslandDockBar"),
            hCursor: scene::arrow_cursor(),
            ..Default::default()
        };
        RegisterClassW(&class);
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("IslandDockBar"),
            w!("Island Dock"),
            WS_POPUP | WS_VISIBLE,
            OFFSCREEN,
            OFFSCREEN,
            1,
            1,
            HWND::default(),
            None,
            instance,
            None,
        ) else {
            return 1;
        };
        // We run elevated; Explorer's TaskbarCreated broadcast comes from medium integrity.
        let _ = ChangeWindowMessageFilterEx(hwnd, taskbar_created_msg, MSGFLT_ALLOW, None);
        let _ = ChangeWindowMessageFilterEx(hwnd, MSG_APPBAR, MSGFLT_ALLOW, None);
        hwnd
    };

    let (scale, height, monitor) = metrics();
    BAR_HWND.with(|h| h.set(hwnd));
    // Unit tests must not read or write the user's files.
    let state_dir = if cfg!(test) { std::env::temp_dir().join(format!("island-dock-test-{}", std::process::id())) } else { island_core::paths::data_dir() };
    let _ = std::fs::create_dir_all(&state_dir);
    let tray_pins_path = TrayPins::file(&state_dir);
    let tray_pins = TrayPins::load(&tray_pins_path).unwrap_or_else(|| {
        // First start: the same icons on the bar as the mod had.
        let pins = TrayPins { pinned: if cfg!(test) { Vec::new() } else { decode_mod_list(&tray_overflow::mod_pins()) } };
        let _ = pins.save(&tray_pins_path);
        pins
    });
    // shortcut: read once at start; edit settings.json and restart the island to apply.
    let settings = Settings::load(&Settings::file(&island_core::paths::data_dir()));
    // Unit tests skip the workers (no network, no radio prompts).
    let system = (!cfg!(test)).then(|| System::start(hwnd, MSG_SYSTEM, system::Config { weather: settings.weather, city: settings.city.clone(), lyrics: settings.lyrics }));
    BAR.with(|b| {
        *b.borrow_mut() = Some(Bar {
            canvas,
            scale,
            height,
            monitor,
            look: Look { shown: false, reserve: false, fill: Fill::Clear },
            fill: Fill::Clear,
            opacity: Spring { value: 0.0, velocity: 0.0 },
            reserved: 0,
            top: monitor.top,
            label: String::new(),
            clock: String::new(),
            animating: false,
            hide_when_maximized: settings.hide_when_maximized,
            tray: Vec::new(),
            tray_keys: Vec::new(),
            tray_exes: HashMap::new(),
            tray_pins,
            tray_pins_path,
            icons: Icons::default(),
            items: Vec::new(),
            hover: None,
            tracking: false,
            pills: HashMap::new(),
            press: None,
            snap: Snapshot::default(),
            system,
            show_usage: settings.usage,
            battery_percent: settings.battery_percent,
            panel_origin: None,
            taskbar_file: taskbar_file.clone(),
            cover: None,
            title_old: None,
            title_in: Spring { value: 1.0, velocity: 0.0 },
            lyric: None,
            lyric_old: None,
            lyric_since: None,
            lyrics_enabled: settings.lyrics,
        })
    });
    appbar::register(hwnd, MSG_APPBAR);
    let _ = scene::watch_foreground(hwnd, MSG_FOREGROUND);
    tick_clock(hwnd);
    check(hwnd);
    let dock = dock_window::create(&state_dir).ok();
    // Unit tests must not take over the user's tray (apps would re-add every icon).
    let tray = if cfg!(test) {
        None
    } else {
        tray_host::start(move |store| {
            PENDING_TRAY.with(|p| *p.borrow_mut() = Some(store.icons().to_vec()));
            // SAFETY: posts a plain message to our own bar; drawing happens there, not in the tray's callback.
            let _ = unsafe { PostMessageW(hwnd, MSG_TRAY, WPARAM(0), LPARAM(0)) };
        })
        .ok()
    };
    if let Some(file) = &taskbar_file {
        let _ = taskbar::hide(file);
        // SAFETY: a timer on our own window.
        unsafe { SetTimer(hwnd, TASKBAR_TIMER, TASKBAR_MS, None) };
    }

    // SAFETY: timers on our own window, then the standard message loop on its thread.
    let code = unsafe {
        SetTimer(hwnd, CHECK_TIMER, CHECK_MS, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if IsWindow(hwnd).as_bool() {
            appbar::unregister(hwnd);
            let _ = DestroyWindow(hwnd);
        }
        msg.wParam.0 as i32
    };
    if let Some(tray) = tray {
        tray.close();
    }
    if let Some(dock) = dock {
        dock_window::destroy(dock);
    }
    crate::tray_overflow::destroy();
    crate::window_preview::destroy();
    popover::destroy();
    media_panel::destroy();
    with_bar(|bar| bar.system.as_ref().map(System::stop));
    // Dropped here, not by the thread-local destructor at exit (that turns the exit code into garbage).
    BAR.with(|b| b.borrow_mut().take());
    END_SESSION.with(|s| s.borrow_mut().take());
    code
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, GetWindowThreadProcessId, PostMessageW, SendMessageTimeoutW, SendMessageW, SystemParametersInfoW,
        SMTO_ABORTIFHUNG, SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WM_NULL,
    };

    /// The bar the given thread created (tests run in parallel, each with its own bar).
    fn bar_of(thread: u32) -> HWND {
        let mut after = HWND::default();
        loop {
            // SAFETY: walks top-level windows by class; reads a window's thread id.
            unsafe {
                let hwnd = FindWindowExW(HWND::default(), after, w!("IslandDockBar"), PCWSTR::null()).unwrap_or_default();
                if hwnd.is_invalid() || GetWindowThreadProcessId(hwnd, None) == thread {
                    return hwnd;
                }
                after = hwnd;
            }
        }
    }

    /// From another thread, waits for this thread's bar, then sends it WM_ENDSESSION.
    fn end_session_soon() {
        // SAFETY: reads this thread's id.
        let thread = unsafe { GetCurrentThreadId() };
        std::thread::spawn(move || {
            for _ in 0..100 {
                let hwnd = bar_of(thread);
                if !hwnd.is_invalid() {
                    // SAFETY: a timed cross-thread send to a window that exists.
                    unsafe { SendMessageTimeoutW(hwnd, WM_ENDSESSION, WPARAM(1), LPARAM(0), SMTO_ABORTIFHUNG, 5000, None) };
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        });
    }

    #[test]
    fn message_sent_during_a_callback_does_not_abort() {
        end_session_soon();
        let code = run(None, || {
            // SAFETY: reads this thread's id.
            let own = bar_of(unsafe { GetCurrentThreadId() });
            // Like Explorer answering an appbar call: a message re-enters wndproc mid-callback.
            // SAFETY: synchronous send to, then a close posted to, our own window on this thread.
            unsafe {
                SendMessageW(own, WM_NULL, WPARAM(0), LPARAM(0));
                let _ = PostMessageW(own, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        });
        assert_eq!(code, 0);
    }

    fn work_area_top() -> i32 {
        let mut r = RECT::default();
        // SAFETY: SPI_GETWORKAREA writes a RECT into the local.
        let _ = unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut r as *mut RECT as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
        r.top
    }

    #[test]
    fn tests_never_reserve_a_strip_on_the_real_desktop() {
        let before = work_area_top();
        let during = std::sync::Arc::new(std::sync::atomic::AtomicI32::new(i32::MIN));
        let seen = during.clone();
        // SAFETY: reads this thread's id.
        let thread = unsafe { GetCurrentThreadId() };
        std::thread::spawn(move || {
            for _ in 0..100 {
                let hwnd = bar_of(thread);
                if !hwnd.is_invalid() {
                    std::thread::sleep(std::time::Duration::from_millis(500)); // let it settle its strip
                    seen.store(work_area_top(), std::sync::atomic::Ordering::SeqCst);
                    // SAFETY: a timed cross-thread close to a window that exists.
                    unsafe { SendMessageTimeoutW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 5000, None) };
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        });
        run(None, || {});
        assert_eq!(during.load(std::sync::atomic::Ordering::SeqCst), before);
    }

    #[test]
    fn panic_in_a_callback_ends_the_loop_with_the_panic_code() {
        end_session_soon();
        let code = run(None, || panic!("boom"));
        assert_eq!(code, PANIC_EXIT_CODE);
    }
}
