//! The top bar: see-through when nothing is maximized, hidden over a maximized window
//! until the cursor reaches the top edge, never over a fullscreen app.
//! Its window class is what the watchdog pings to tell "alive" from "hung".
//!
//! Re-entrancy rule: no RefCell borrow is held while calling anything that can pump
//! messages (appbar calls are cross-process sends, menus and message boxes are modal).

use crate::canvas::{Canvas, Font, CLEAR_ALPHA};
use crate::icons::Icons;
use crate::system::{self, LyricsState, Media, Snapshot, System, WeatherState};
use crate::{appbar, clock, cover, dock_window, notes_window, popover, scene, search_window, taskbar, toast, tray_host, tray_overflow};
use island_core::bar_items::{items as bar_items, ItemId, PageKind};
use island_core::motion::{ease_out_cubic, linear, Tween, APPEAR, DISAPPEAR, HOVER_ALPHA, HOVER_FADE, PRESS_ALPHA, TEXT_CHANGE};
use island_core::status::{percent_text, volume_symbol, wifi_symbol};
use island_core::symbols::Symbol;
use island_core::tray_pins::{decode_mod_list, is_pinned, tray_key, TrayPins};
use island_core::lyrics::{current, until_next, Found};
use island_core::media::{bar_title, lyric_timer_ms, position_now};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, TrackMouseEvent, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_NOREPEAT, TME_LEAVE, TRACKMOUSEEVENT, VK_SPACE};
use island_core::tray_protocol::TrayIconData;
use std::path::PathBuf;
use island_core::bar::{app_label, look, text_color, Fill, Look, Rgb};
use island_core::settings::Settings;
use island_core::todo::{Edit, Link};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use std::cell::{Cell, RefCell};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowW, GetMessageW,
    IsWindow, KillTimer, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SendMessageTimeoutW, SetTimer, TranslateMessage, MSG,
    ASFW_ANY, SMTO_ABORTIFHUNG, WM_COPYDATA, WM_POWERBROADCAST, WM_SETTINGCHANGE, PBT_APMRESUMEAUTOMATIC,
    MSGFLT_ALLOW, WM_APP, WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ENDSESSION, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_HOTKEY, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE, MA_NOACTIVATE, ENDSESSION_CLOSEAPP,
};

/// The bar meters' stacked CPU/RAM caption and badge count: 7.5 px is all two rows fit in the 28 px strip.
const METER: Font = Font::Sized(crate::canvas::Face::Text, true, 75);

pub const CLASS_NAME: &str = "KipShellBar";
/// `run` returns this when a callback panicked (the taskbar must still be restored).
pub const PANIC_EXIT_CODE: i32 = 101;

const BAR_HEIGHT: f32 = 28.0;
const PADDING: f32 = 12.0;
const SPACING: f32 = 6.0;
const LOGO: f32 = 13.0;
/// The app in front's icon where the logo is: a little larger, as a full-colour icon reads smaller.
const APP_ICON: f32 = 16.0;
const LABEL_MAX: f32 = 280.0;
const LABEL_MAX_NAME_ONLY: f32 = 140.0;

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
/// Backstop for the show watch (`taskbar::watch`): another program can show the taskbar again.
const TASKBAR_MS: u32 = 1000;
const MSG_TRAY: u32 = WM_APP + 4;
const TRAY_SLOT: f32 = 26.0;
const TRAY_ICON: f32 = 16.0;
const NIS_HIDDEN: u32 = 0x1;
/// The workers' "snapshot changed" note.
const MSG_SYSTEM: u32 = WM_APP + 5;
/// Not in the windows crate's WindowsAndMessaging module.
const WM_MOUSELEAVE: u32 = 0x02A3;
/// The popover started closing.
const MSG_POPOVER_CLOSED: u32 = WM_APP + 6;
/// `RegisterHotKey` id of the quick search shortcut (Alt+Space or a fallback).
const HOTKEY_SEARCH: i32 = 1;
/// `WM_COPYDATA` tag of a `kipshell:` toast link forwarded by a second kipshell.exe ("KT").
const COPYDATA_LINK: usize = 0x4B54;
// macOS menu bar hover: a 22 px rounded rectangle (radius 5) under the item.
const PILL_HEIGHT: f32 = 22.0;
const PILL_RADIUS: f32 = 5.0;
/// Room between an item's content and its pill edge.
const PILL_PAD: f32 = 6.0;
/// Gap between neighbouring pills so two lit pills never merge.
const ITEM_GAP: f32 = 2.0;
/// Each CPU/RAM column.
const USAGE_SLOT: f32 = 34.0;
/// Between the battery glyph and its percent.
const STATUS_GAP: f32 = 5.0;
/// Fokus running (Segoe Fluent Icons stopwatch), for the Control Center page.
pub(crate) const FOCUS_GLYPH: &str = "\u{E916}";
/// The bar's symbols, DIP (macOS menu bar extras are about this size).
const SYMBOL: f32 = 15.0;
// The media item: 15 px cover with radius 4, title 60..150 px
// ("title · artist" when the title is under 90); no play/pause (it is in the player).
const COVER: f32 = 15.0;
const COVER_RADIUS: f32 = 4.0;
const COVER_INSET: f32 = 4.0;
const TITLE_GAP: f32 = 6.0;
const TITLE_MIN: f32 = 60.0;
const TITLE_MAX: f32 = 150.0;
const TITLE_SHORT: f32 = 90.0;
/// Song or lyric change: the old text rises 10 px and fades while the new one rises in (TEXT_CHANGE, ease-out).
const RISE: f32 = 10.0;
/// The next deadline on the bar: at most 220 px, the title giving way first.
const NEXT_MAX: f32 = 220.0;
/// Within 15 minutes of the deadline the item turns orange; past it, red.
const NEXT_SOON_SECS: i64 = 15 * 60;
const NEXT_SOON: Rgb = island_core::sequoia::ORANGE;
const NEXT_LATE: Rgb = island_core::sequoia::RED;
/// The lyric line on the bar: at most 360 px.
const LYRIC_MAX: f32 = 360.0;
const LYRIC_TIMER: usize = 5;
/// Fires when the notification banner is to fold (no frames while it just holds).
const BANNER_TIMER: usize = 6;
/// The banner's title is cut with an ellipsis past this many DIP.
const BANNER_TEXT_MAX: f32 = 300.0;
const BANNER_ICON: f32 = 16.0;
/// macOS's dark-mode system red, for the unread notifications badge.
pub const BADGE_RED: Rgb = island_core::sequoia::RED;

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
    Wifi,
    Volume,
    Battery,
    ControlCenter,
    /// The next deadline: opens the to-do window on it.
    Next,
    /// Opens the pinned notes under it.
    Notes,
    Todo,
    /// The bell: opens the notifications panel under it.
    Notifications,
    Clock,
    /// Cover and title: opens the player.
    Media,
    /// The current lyric line: opens the lyrics.
    Lyrics,
    /// The notification banner: opens the calendar and notifications panel.
    Banner,
}

struct Bar {
    canvas: Canvas,
    scale: f32,
    height: i32,
    monitor: RECT,
    look: Look,
    /// The fill last shown; kept while fading out so the bar doesn't turn clear mid-fade.
    fill: Fill,
    opacity: Tween,
    reserved: i32,
    /// Where Explorer put our strip (below any other top appbar).
    top: i32,
    label: String,
    /// The app in front's icon (key, sources), drawn in place of the logo; None: the logo.
    logo_icon: Option<(String, Vec<String>)>,
    clock: String,
    animating: bool,
    hide_when_maximized: bool,
    /// The blur is on behind the bar (glass mode over a solid fill).
    glass_on: bool,
    /// What the workers were started with (weather, city, lyrics): a change restarts them.
    config: (bool, Option<String>, bool),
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
    pills: HashMap<Hit, Tween>,
    /// The item held down (drawn pressed while the cursor stays on it).
    press: Option<Hit>,
    snap: Snapshot,
    system: Option<System>,
    /// The right-side items, left to right (`bar.items`).
    order: Vec<ItemId>,
    battery_percent: bool,
    /// The item whose control panel is open (kept lit).
    panel_origin: Option<Hit>,
    /// Where the taskbar state is saved while we keep it hidden (None: leave the taskbar alone).
    taskbar_file: Option<PathBuf>,
    /// The decoded cover for the snapshot's bytes (the same Arc means the same cover).
    cover: Option<(Arc<Vec<u8>>, Option<ID2D1Bitmap>)>,
    /// The previous song's title and its width while the new one rises in (`title_in` 0 -> 1).
    title_old: Option<(String, f32)>,
    title_in: Tween,
    /// The lyric line shown: song key, line index, text.
    lyric: Option<(String, usize, String)>,
    /// The line leaving and when the change began.
    lyric_old: Option<String>,
    lyric_since: Option<Instant>,
    /// The next deadline last drawn: task id, title, " · due", colour.
    next: Option<NextUp>,
    /// The notification banner showing: when it began, the app's AUMID and the notice's title.
    banner: Option<(Instant, String, String)>,
    idle: island_core::idle::IdleTrim,
}

type NextUp = (String, String, String, Rgb);

thread_local! {
    static END_SESSION: Callback = const { RefCell::new(None) };
    static TASKBAR_CREATED_MSG: Cell<u32> = const { Cell::new(0) };
    static BAR: RefCell<Option<Bar>> = const { RefCell::new(None) };
    /// Tray icons handed over by the tray host, picked up on MSG_TRAY.
    static PENDING_TRAY: RefCell<Option<Vec<TrayIconData>>> = const { RefCell::new(None) };
    static BAR_HWND: Cell<HWND> = Cell::new(HWND(std::ptr::null_mut()));
}

#[cfg(test)]
thread_local! {
    /// Tests hand `run` a System here; it starts none of its own under test.
    static TEST_SYSTEM: RefCell<Option<System>> = const { RefCell::new(None) };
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
pub(crate) fn metrics() -> (f32, i32, RECT) {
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
    // Glass blurs behind a solid bar only; a clear bar shows the wallpaper as it is.
    let glass = crate::glass::enabled() && matches!(bar.fill, Fill::Solid(_));
    if glass != bar.glass_on {
        bar.glass_on = glass;
        crate::glass::apply(hwnd, glass);
    }
    match bar.fill {
        Fill::Clear => c.fill((0.0, 0.0, w, h), Rgb(0, 0, 0), CLEAR_ALPHA),
        Fill::Solid(rgb) => {
            c.fill((0.0, 0.0, w, h), rgb, crate::glass::fill_alpha());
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
    // The app in front's own icon, like the app menu's name beside it; the logo when it has none.
    let px = (APP_ICON * s).round();
    let icon = bar.logo_icon.as_ref().and_then(|(key, sources)| bar.icons.for_app(&bar.canvas, key, sources, px as u32).cloned());
    match icon {
        Some(icon) => {
            let (cx, cy) = (logo_x + LOGO * s / 2.0, h / 2.0);
            let (x0, y0) = ((cx - px / 2.0).round(), (cy - px / 2.0).round());
            bar.canvas.image(&icon, (x0, y0, x0 + px, y0 + px), 1.0);
        }
        None => {
            bar.canvas.windows_logo(logo_x, LOGO * s, fg, 0.95);
        }
    }
    end_item(bar, (0.0, logo.1), Hit::Logo);
    let x = logo_x + LOGO * s + 10.0 * s;

    // Right side, right to left, in `bar.items` order; an item with nothing to show takes no room.
    let mut right = w - PADDING * s + pad;
    for id in bar.order.clone().into_iter().rev() {
        right = draw_item(bar, id, right, fg);
    }
    let left_end = right + ITEM_GAP * s;
    let c = &mut bar.canvas;
    let limit = if bar.label.contains(" · ") { LABEL_MAX } else { LABEL_MAX_NAME_ONLY };
    let room = left_end - 2.0 * SPACING * s - x;
    c.text(&bar.label, Font::Text, x, (limit * s).min(room), fg, 0.95);
    banner_item(bar, w);
    let c = &mut bar.canvas;
    let opacity = bar.opacity.value(Instant::now());
    let (px, py) = if opacity <= 0.0 { (OFFSCREEN, OFFSCREEN) } else { (bar.monitor.left, bar.top) };
    if c.present(hwnd, px, py, opacity).is_err() {
        // A lost render target invalidates every icon made from it.
        bar.icons.clear();
    }
}

/// The clock's or the bell's panel is open: both list the notifications.
fn notices_open() -> bool {
    matches!(popover::open_page(), Some(popover::PageId::Calendar | popover::PageId::Notifications))
}

/// The notification banner over the bar's centre (`bar.banner`), hit first.
fn banner_item(bar: &mut Bar, w: f32) {
    let Some((since, aumid, title)) = bar.banner.clone() else { return };
    // The panel opened over it lists the notice already (and a click here would close it).
    if notices_open() {
        bar.banner = None;
        return;
    }
    let px = (BANNER_ICON * bar.scale).round() as u32;
    let icon = if aumid.is_empty() { None } else { bar.icons.for_app(&bar.canvas, &aumid, &[format!("shell:AppsFolder\\{aumid}")], px).cloned() };
    let (h, s, t) = (bar.height as f32, bar.scale, since.elapsed().as_secs_f32());
    if let Some((a, b)) = draw_banner(&mut bar.canvas, icon.as_ref(), &title, w, h, s, t) {
        bar.items.insert(0, (a, b, Hit::Banner));
    }
}

/// The banner `t` s in on a bar `w` x `h` px: a dark pill centred on it that springs open with
/// the app's `icon` (a bell without one) and `title`, then folds away (island_core::banner).
/// Returns the pill's x from and to; None once it is gone. Public for examples/canvas_preview.
pub fn draw_banner(c: &mut Canvas, icon: Option<&ID2D1Bitmap>, title: &str, w: f32, h: f32, s: f32, t: f32) -> Option<(f32, f32)> {
    use island_core::motion::moving;
    let (k, alpha) = island_core::banner::phase(t)?;
    // Reduced motion: full width at once, only the fades.
    let (k, pill) = (moving(k, 1.0), moving((k * 3.0).min(1.0), alpha));
    let (ph, size, pad, gap) = (PILL_HEIGHT * s, BANNER_ICON * s, 8.0 * s, 6.0 * s);
    let tw = c.measure(title, Font::Text).min(BANNER_TEXT_MAX * s);
    let full = pad + size + gap + tw + 1.5 * pad;
    let width = ph + (full - ph) * k;
    let top = ((h - ph) / 2.0).round();
    let r = (w / 2.0 - width / 2.0, top, w / 2.0 + width / 2.0, top + ph);
    let white = Rgb(255, 255, 255);
    c.rounded(r, ph / 2.0, Rgb(0, 0, 0), 0.92 * pill, None);
    c.clip(r);
    let (ix, iy) = ((r.0 + pad).round(), (top + (ph - size) / 2.0).round());
    match icon {
        Some(b) => c.image(b, (ix, iy, ix + size, iy + size), alpha),
        None => c.symbol(Symbol::Bell, (ix, iy, ix + size, iy + size), SYMBOL, white, 0.9 * alpha),
    }
    c.text(title, Font::Text, ix + size + gap, tw, white, 0.95 * alpha);
    c.unclip();
    Some((r.0, r.2))
}

/// Draws one right-side item ending at `right`; returns the next item's right edge.
fn draw_item(bar: &mut Bar, id: ItemId, right: f32, fg: Rgb) -> f32 {
    match id {
        ItemId::Clock => {
            let t = bar.clock.clone();
            glyph_item(bar, Hit::Clock, &[Part::Text(t)], right, fg)
        }
        ItemId::ControlCenter => {
            // A running Fokus shows its countdown in the Control Center item, where it is started.
            let mut parts = Vec::new();
            if let Some((_, left)) = crate::focus::state() {
                parts.push(Part::Sym(Symbol::Stopwatch));
                parts.push(Part::Text(island_core::focus::countdown(left)));
            }
            parts.push(Part::Sym(Symbol::ControlCenter));
            glyph_item(bar, Hit::ControlCenter, &parts, right, fg)
        }
        ItemId::Next => next_item(bar, right),
        ItemId::Notes => glyph_item(bar, Hit::Notes, &[Part::Sym(Symbol::Note)], right, fg),
        ItemId::Todo => {
            let next = glyph_item(bar, Hit::Todo, &[Part::Sym(Symbol::Checklist)], right, fg);
            todo_badge(bar, right);
            next
        }
        // Windows' list, the panel's list: shown in Jangan Ganggu too (crossed out), hidden when unreadable.
        ItemId::Notifications => match bar.snap.notices.as_ref().map(Vec::len) {
            Some(n) => {
                let g = if bar.snap.dnd == Some(true) { Symbol::BellOff } else { Symbol::Bell };
                let next = glyph_item(bar, Hit::Notifications, &[Part::Sym(g)], right, fg);
                draw_badge(&mut bar.canvas, n, right, bar.height as f32, bar.scale, BADGE_RED);
                next
            }
            None => right,
        },
        ItemId::Wifi => match &bar.snap.wifi {
            Some(w) => {
                let g = wifi_symbol(w.connected, w.signal);
                glyph_item(bar, Hit::Wifi, &[Part::Sym(g)], right, fg)
            }
            None => right,
        },
        ItemId::Volume => match bar.snap.volume {
            Some((level, muted)) => glyph_item(bar, Hit::Volume, &[Part::Sym(volume_symbol(level, muted))], right, fg),
            None => right,
        },
        ItemId::Battery => match bar.snap.battery {
            Some((percent, charging)) => {
                let mut parts = vec![Part::Battery(percent, charging)];
                if bar.battery_percent {
                    parts.push(Part::Text(format!("{percent}%")));
                }
                glyph_item(bar, Hit::Battery, &parts, right, fg)
            }
            None => right,
        },
        ItemId::Usage => usage_item(bar, right, fg),
        ItemId::Weather => weather_item(bar, right, fg),
        ItemId::Media => match bar.snap.media.clone() {
            Some(m) => media_item(bar, &m, right, fg),
            None => right,
        },
        ItemId::Lyrics => lyric_item(bar, right, fg),
        ItemId::Tray => tray_item(bar, right, fg),
    }
}

/// One piece of a bar item.
enum Part {
    Text(String),
    Sym(Symbol),
    /// The drawn battery: percent, charging.
    Battery(u8, bool),
}

/// The drawn battery's width, DIP (as wide as Segoe's battery glyph was).
const BATTERY_WIDTH: f32 = 24.0;

/// Symbols or text in one pill, left to right.
fn glyph_item(bar: &mut Bar, hit: Hit, parts: &[Part], right: f32, fg: Rgb) -> f32 {
    let (s, pad, h) = (bar.scale, PILL_PAD * bar.scale, bar.height as f32);
    let widths: Vec<f32> = parts
        .iter()
        .map(|p| match p {
            Part::Text(t) => bar.canvas.measure(t, Font::Text),
            Part::Sym(sym) => bar.canvas.symbol_width(*sym, SYMBOL),
            Part::Battery(..) => BATTERY_WIDTH * s,
        })
        .collect();
    let content = widths.iter().sum::<f32>() + STATUS_GAP * s * parts.len().saturating_sub(1) as f32;
    let r = (right - content - 2.0 * pad, right);
    begin_item(bar, &hit, r, fg);
    let mut x = r.0 + pad;
    for (p, wd) in parts.iter().zip(&widths) {
        match p {
            Part::Text(t) => _ = bar.canvas.text(t, Font::Text, x, wd + 1.0, fg, 0.95),
            Part::Sym(sym) => bar.canvas.symbol(*sym, (x, 0.0, x + wd, h), SYMBOL, fg, 0.95),
            Part::Battery(percent, charging) => bar.canvas.battery((x, 0.0, x + wd, h), *percent, *charging, fg, 0.95),
        }
        x += wd + STATUS_GAP * s;
    }
    end_item(bar, r, hit);
    r.0 - ITEM_GAP * s
}

/// Overdue + today's undone to-dos in a small accent circle on the glyph's top-right corner.
fn todo_badge(bar: &mut Bar, right: f32) {
    let Some(board) = bar.snap.board.as_ref() else { return };
    let now = unix_now();
    let n = island_core::todo::badge(board, now, crate::clock::local_offset());
    draw_badge(&mut bar.canvas, n, right, bar.height as f32, bar.scale, popover::ui::ACCENT);
}

/// `n` in a small `rgb` pill on the top-right corner of the item ending at `right` ("9+" past 9,
/// nothing for 0), on a bar `h` px tall. Public for examples/canvas_preview.
pub fn draw_badge(c: &mut Canvas, n: usize, right: f32, h: f32, s: f32, rgb: Rgb) {
    let Some(text) = island_core::bar_items::badge_text(n) else { return };
    let (cx, cy, r) = (right - PILL_PAD * s, h / 2.0 - 5.0 * s, 6.0 * s);
    let w = (c.measure(&text, METER) / 2.0 + 2.5 * s).max(r);
    c.rounded((cx - w, cy - r, cx + w, cy + r), r, rgb, 1.0, None);
    c.centered(&text, METER, (cx - w, cy - r, cx + w, cy + r), Rgb(255, 255, 255), 1.0);
}

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// What the next-deadline item shows now (None: nothing due within the horizon).
fn next_up(snap: &Snapshot, fg: Rgb) -> Option<NextUp> {
    use island_core::todo;
    let now = unix_now();
    let t = todo::next_up(snap.board.as_ref()?, now, todo::NEXT_HORIZON_SECS)?;
    let due = t.due?;
    let colour = match due - now {
        d if d < 0 => NEXT_LATE,
        d if d <= NEXT_SOON_SECS => NEXT_SOON,
        _ => fg,
    };
    Some((t.id.clone(), t.title.clone(), format!(" · {}", todo::short_due(due, now, clock::local_offset())), colour))
}

/// "<title> · <deadline>", the title cut with an ellipsis to keep the item within NEXT_MAX.
fn next_item(bar: &mut Bar, right: f32) -> f32 {
    let fg = text_color(bar.fill);
    bar.next = next_up(&bar.snap, fg);
    let Some((_, title, when, colour)) = bar.next.clone() else { return right };
    let (s, pad) = (bar.scale, PILL_PAD * bar.scale);
    let ww = bar.canvas.measure(&when, Font::Text);
    let room = (NEXT_MAX * s - ww).max(0.0);
    let tw = bar.canvas.measure_cut(&title, Font::Text, room);
    let r = (right - tw - ww - 2.0 * pad, right);
    begin_item(bar, &Hit::Next, r, fg);
    bar.canvas.text(&title, Font::Text, r.0 + pad, room, colour, 0.95);
    bar.canvas.text(&when, Font::Text, r.0 + pad + tw, ww + 1.0, colour, 0.95);
    end_item(bar, r, Hit::Next);
    r.0 - ITEM_GAP * s
}

fn usage_item(bar: &mut Bar, right: f32, fg: Rgb) -> f32 {
    let (Some(cpu), Some(ram)) = (bar.snap.cpu, bar.snap.ram) else { return right };
    let (s, pad) = (bar.scale, PILL_PAD * bar.scale);
    let col = USAGE_SLOT * s;
    let r = (right - 2.0 * col - 2.0 * pad, right);
    begin_item(bar, &Hit::Usage, r, fg);
    for (n, (caption, v)) in [("CPU", cpu), ("RAM", ram)].into_iter().enumerate() {
        let x0 = r.0 + pad + n as f32 * col;
        bar.canvas.centered(caption, METER, (x0, 3.0 * s, x0 + col, 11.0 * s), fg, 0.7);
        bar.canvas.centered(&percent_text(v), Font::Value, (x0, 10.0 * s, x0 + col, 25.0 * s), fg, 0.95);
    }
    end_item(bar, r, Hit::Usage);
    r.0 - ITEM_GAP * s
}

fn weather_item(bar: &mut Bar, right: f32, fg: Rgb) -> f32 {
    let WeatherState::Ready(wx) = &bar.snap.weather else { return right };
    let (s, pad) = (bar.scale, PILL_PAD * bar.scale);
    let temp = island_core::weather::degrees(wx.temp_c);
    // An SF weather symbol, monochrome like the macOS menu bar; the colour emoji without SF Pro.
    let sym = island_core::weather::symbol(wx.code, wx.is_day);
    let sf = matches!(island_core::symbols::pick(sym, crate::fonts::has_sf), island_core::symbols::Glyph::Sf(_));
    let icon = island_core::weather::emoji(wx.code, wx.is_day);
    let iw = if sf { bar.canvas.symbol_width(sym, SYMBOL) } else { bar.canvas.measure(icon, Font::Emoji) };
    let tw = bar.canvas.measure(&temp, Font::Text);
    let r = (right - iw - 3.0 * s - tw - 2.0 * pad, right);
    begin_item(bar, &Hit::Weather, r, fg);
    if sf {
        let x = r.0 + pad;
        bar.canvas.symbol(sym, (x, 0.0, x + iw, bar.height as f32), SYMBOL, fg, 0.95);
    } else {
        bar.canvas.text(icon, Font::Emoji, r.0 + pad, iw + 1.0, fg, 1.0);
    }
    bar.canvas.text(&temp, Font::Text, r.0 + pad + iw + 3.0 * s, tw + 1.0, fg, 0.95);
    end_item(bar, r, Hit::Weather);
    r.0 - ITEM_GAP * s
}

/// Pinned tray icons in the order the apps added them, and the chevron before them that opens the rest.
fn tray_item(bar: &mut Bar, right: f32, fg: Rgb) -> f32 {
    let shown: Vec<usize> = (0..bar.tray.len()).filter(|&i| shows(&bar.tray[i])).collect();
    if shown.is_empty() {
        return right;
    }
    let (s, h, pad) = (bar.scale, bar.height as f32, PILL_PAD * bar.scale);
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
    let cw = bar.canvas.symbol_width(Symbol::ChevronDown, 12.0);
    let r = (icons_x - ITEM_GAP * s - cw - 2.0 * pad, icons_x - ITEM_GAP * s);
    begin_item(bar, &Hit::Chevron, r, fg);
    bar.canvas.symbol(Symbol::ChevronDown, (r.0 + pad, 0.0, r.0 + pad + cw, h), 12.0, fg, 0.85);
    end_item(bar, r, Hit::Chevron);
    r.0 - ITEM_GAP * s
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

/// Cover and title (the controls are in the player it opens); returns the new right edge.
fn media_item(bar: &mut Bar, m: &Media, right: f32, fg: Rgb) -> f32 {
    let (s, h, pad) = (bar.scale, bar.height as f32, PILL_PAD * bar.scale);
    let (text, tw) = media_text(&mut bar.canvas, m, s);
    let p = bar.title_in.value(Instant::now()).clamp(0.0, 1.0);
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
        bar.canvas.text_at(o, Font::Title, tx, -island_core::motion::moving(RISE, 0.0) * s * p, *ow, fg, 0.92 * (1.0 - p));
    }
    bar.canvas.text_at(&text, Font::Title, tx, island_core::motion::moving(RISE, 0.0) * s * (1.0 - p), tw, fg, 0.92 * p);
    bar.canvas.unclip();
    end_item(bar, r, Hit::Media);
    r.0 - ITEM_GAP * s
}

/// The current lyric line (and the one leaving), centred; returns the new right edge.
fn lyric_item(bar: &mut Bar, right: f32, fg: Rgb) -> f32 {
    let (s, h, pad) = (bar.scale, bar.height as f32, PILL_PAD * bar.scale);
    let t = ease_out_cubic(bar.lyric_since.map_or(1.0, |at| at.elapsed().as_secs_f32() / TEXT_CHANGE));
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
        let dy = -island_core::motion::moving(RISE, 0.0) * s * t;
        bar.canvas.centered(o, Font::Text, (x0, dy, x1, h + dy), fg, 0.95 * (1.0 - t));
    }
    if let Some(n) = &new {
        let dy = island_core::motion::moving(RISE, 0.0) * s * (1.0 - t);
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

/// Draws `hit`'s hover box over `r` (x from, x to): fading in on hover, darker while pressed.
fn begin_item(bar: &mut Bar, hit: &Hit, r: (f32, f32), fg: Rgb) {
    let (s, h) = (bar.scale, bar.height as f32);
    let pressed = bar.press.as_ref() == Some(hit) && bar.hover.as_ref() == Some(hit);
    let lit = bar.pills.get(hit).map_or(0.0, |p| p.value(Instant::now()));
    let alpha = if pressed { PRESS_ALPHA } else { HOVER_ALPHA * lit };
    if alpha > 0.001 {
        let ph = PILL_HEIGHT * s;
        let top = ((h - ph) / 2.0).round();
        bar.canvas.rounded((r.0, top, r.1, top + ph), PILL_RADIUS * s, fg, alpha, None);
    }
}

/// Records where an item can be hovered and clicked.
fn end_item(bar: &mut Bar, r: (f32, f32), hit: Hit) {
    bar.items.push((r.0, r.1, hit));
}

/// The popover page a bar item opens; None for items that act on click, or media when nothing plays.
fn page_of(hit: &Hit, snap: &Snapshot) -> Option<popover::PageId> {
    use popover::{MediaView, PageId};
    let item = match hit {
        Hit::Wifi => ItemId::Wifi,
        Hit::Volume => ItemId::Volume,
        Hit::Battery => ItemId::Battery,
        Hit::Usage => ItemId::Usage,
        Hit::Weather => ItemId::Weather,
        Hit::ControlCenter => ItemId::ControlCenter,
        Hit::Notes => ItemId::Notes,
        Hit::Todo => ItemId::Todo,
        Hit::Notifications => ItemId::Notifications,
        Hit::Media => ItemId::Media,
        Hit::Lyrics => ItemId::Lyrics,
        Hit::Clock => ItemId::Clock,
        _ => return None,
    };
    let media = snap.media.is_some();
    Some(match item.page()? {
        PageKind::Wifi => PageId::Wifi,
        PageKind::Sound => PageId::Sound,
        PageKind::Battery => PageId::Battery,
        PageKind::Usage => PageId::Usage,
        PageKind::Weather => PageId::Weather,
        PageKind::Control => PageId::Control,
        PageKind::Calendar => PageId::Calendar,
        PageKind::Notifications => PageId::Notifications,
        PageKind::Notes => PageId::Notes,
        PageKind::Todo => PageId::Todo,
        PageKind::Player if media => PageId::Media(MediaView::Player),
        PageKind::Lyrics if media => PageId::Media(MediaView::Lyrics),
        PageKind::Player | PageKind::Lyrics => return None,
    })
}

/// The control panel's way to the workers (called from its window, no bar borrow held).
pub(crate) fn send_command(cmd: system::Command) {
    with_bar(|bar| bar.system.as_ref().map(|s| s.send(cmd)));
}

/// A toast link from a second kipshell.exe (protocol launch): checked again here, it crossed a process boundary.
fn follow_link(lparam: LPARAM) {
    // SAFETY: during WM_COPYDATA, lparam points at a COPYDATASTRUCT whose lpData holds cbData
    // bytes, valid until we return; we copy them out before that.
    let text = unsafe {
        let Some(cds) = (lparam.0 as *const COPYDATASTRUCT).as_ref() else { return };
        if cds.dwData != COPYDATA_LINK || cds.lpData.is_null() || cds.cbData > 512 {
            return;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(cds.lpData as *const u16, cds.cbData as usize / 2))
    };
    match island_core::todo::parse_link(&text) {
        Some(Link::Done(id)) => send_command(system::Command::Todo(Edit::SetDone { id, done: true })),
        Some(Link::Snooze(id)) => send_command(system::Command::Todo(system::snooze(id))),
        Some(Link::Open(id)) => notes_window::open(Some(id)),
        None => {}
    }
}

/// From a second kipshell.exe: hands `link` to the running bar, if there is one.
pub fn forward_link(link: &str) {
    let wide: Vec<u16> = link.encode_utf16().collect();
    let cds = COPYDATASTRUCT { dwData: COPYDATA_LINK, cbData: (wide.len() * 2) as u32, lpData: wide.as_ptr() as *mut _ };
    // SAFETY: finds the bar by its class, then sends it a COPYDATASTRUCT pointing at a local
    // buffer that outlives the (synchronous) send. The toast click gave this process the right to
    // take the foreground; it is passed on so the bar can bring the Notes window to the front.
    unsafe {
        let Ok(bar) = FindWindowW(w!("KipShellBar"), PCWSTR::null()) else { return };
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        SendMessageTimeoutW(bar, WM_COPYDATA, WPARAM(0), LPARAM(&cds as *const _ as isize), SMTO_ABORTIFHUNG, 5000, None);
    }
}

fn popover_closed() {
    // SAFETY: posts a plain message to our own bar.
    BAR_HWND.with(|h| unsafe { PostMessageW(h.get(), MSG_POPOVER_CLOSED, WPARAM(0), LPARAM(0)) }).ok();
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
            island_core::log::write(&format!("bar: saving tray pins failed: {e}"));
        }
        overflow_entries(bar)
    });
    if let Some(entries) = done {
        tray_overflow::update(entries);
    }
    BAR_HWND.with(|h| redraw(h.get()));
}

/// The Settings window saved `s`: apply it now, no restart (called with no borrow held).
pub(crate) fn apply_settings(s: &Settings) {
    let hwnd = BAR_HWND.with(Cell::get);
    crate::glass::set_enabled(s.glass);
    popover::set_lyrics_enabled(s.lyrics);
    crate::store::set_prefs(s);
    // The weather worker also runs when only the widget wants it.
    let config = (s.weather || s.widget_weather, s.city.clone(), s.lyrics);
    let restart = with_bar(|bar| {
        bar.hide_when_maximized = s.hide_when_maximized;
        bar.order = bar_items(s.items.as_deref(), s.weather, s.usage);
        bar.battery_percent = s.battery_percent;
        std::mem::replace(&mut bar.config, config.clone()) != config
    });
    if restart == Some(true) && !cfg!(test) {
        // The new workers start from the old values, so open pages keep showing them.
        let seed = with_bar(|bar| bar.system.as_ref().map(System::latest)).flatten().unwrap_or_default();
        let fresh = System::start(hwnd, MSG_SYSTEM, system::Config { weather: config.0, city: s.city.clone(), lyrics: s.lyrics }, seed);
        if let Some(Some(old)) = with_bar(|bar| bar.system.replace(fresh)) {
            old.stop();
        }
    }
    dock_window::apply_settings(s);
    crate::widgets::apply_settings(s);
    check(hwnd);
    redraw(hwnd);
}

fn redraw(hwnd: HWND) {
    with_bar(|bar| render(hwnd, bar));
}

fn refresh_label() -> bool {
    let Some(f) = scene::focused() else { return false };
    let label = if f.is_desktop || f.name.is_empty() { f.name } else { app_label(&f.name, &f.title) };
    with_bar(|bar| {
        let icon_changed = std::mem::replace(&mut bar.logo_icon, f.icon.clone()) != f.icon;
        (std::mem::replace(&mut bar.label, label.clone()) != label) | icon_changed
    })
    .unwrap_or(false)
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
        with_bar(|bar| bar.opacity = Tween::rest(0.0));
    }
    if shown_change {
        start_animation(hwnd);
        redraw(hwnd);
    }
    trim_when_idle();
}

/// Gives the pages back to Windows once per quiet stretch with nothing open (they fault back in softly when used).
fn trim_when_idle() {
    let busy = popover::is_shown()
        || search_window::is_open()
        || notes_window::is_open()
        || crate::settings_window::is_open()
        || crate::tray_overflow::is_open()
        || crate::window_preview::is_open()
        || dock_window::is_busy()
        || crate::widgets::is_busy();
    // A bar fade (hover, lyric line) only postpones the trim: lyric lines change too often to restart the wait.
    if with_bar(|bar| !bar.animating && bar.idle.poll(busy, Instant::now())) == Some(true) {
        // SAFETY: trims our own process's working set; the pseudo-handle needs no closing.
        let _ = unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
    }
}

fn animate(hwnd: HWND) {
    let moving = with_bar(|bar| {
        let now = Instant::now();
        let shown = bar.look.shown;
        bar.opacity.to(if shown { 1.0 } else { 0.0 }, if shown { APPEAR } else { DISAPPEAR }, ease_out_cubic, now);
        let mut moving = !bar.opacity.done(now);
        // The item whose popover is open stays lit, like a pressed menu title.
        let (hover, origin) = (bar.hover.clone(), bar.panel_origin.clone());
        for h in hover.iter().chain(origin.iter()) {
            bar.pills.entry(h.clone()).or_insert_with(|| Tween::rest(0.0));
        }
        bar.pills.retain(|k, p| {
            let lit = hover.as_ref() == Some(k) || origin.as_ref() == Some(k);
            p.to(if lit { 1.0 } else { 0.0 }, HOVER_FADE, linear, now);
            let going = !p.done(now);
            moving |= going;
            going || lit
        });
        if bar.title_old.is_some() {
            if bar.title_in.done(now) {
                bar.title_old = None;
            } else {
                moving = true;
            }
        }
        if let Some((since, ..)) = &bar.banner {
            use island_core::banner::{phase, GROW, HOLD};
            let t = since.elapsed().as_secs_f32();
            match phase(t) {
                None => bar.banner = None,
                // Frames only while it springs open or folds; BANNER_TIMER wakes the fold.
                Some(_) => moving |= t < GROW || t >= HOLD - 0.1,
            }
        }
        if let Some(at) = bar.lyric_since {
            if at.elapsed().as_secs_f32() < TEXT_CHANGE {
                moving = true;
            } else {
                (bar.lyric_since, bar.lyric_old) = (None, None);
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
    // The app title is rechecked once a second (titles change without a focus change).
    let label_changed = refresh_label();
    // Redrawing recomputes the next deadline; only do it when its text or colour moved on.
    let next_changed = with_bar(|bar| bar.order.contains(&ItemId::Next) && next_up(&bar.snap, text_color(bar.fill)) != bar.next).unwrap_or(false);
    let dnd = with_bar(|bar| bar.snap.dnd).flatten();
    let focus = crate::focus::tick(dnd, send_command);
    if clock_changed || label_changed || next_changed || focus {
        redraw(hwnd);
    }
    // SAFETY: re-arms our own clock timer to fire just after the next whole second.
    unsafe { SetTimer(hwnd, CLOCK_TIMER, next_ms, None) };
}

fn rescale(hwnd: HWND) {
    // The popover was placed for the old scale and bar.
    popover::close();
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
            // Explorer restarted and forgot every appbar, and shows its new taskbar.
            reregister(hwnd);
            if let Some(file) = with_bar(|bar| bar.taskbar_file.clone()).flatten() {
                let _ = taskbar::hide(&file);
            }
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
        WM_TIMER if wparam.0 == BANNER_TIMER => {
            // SAFETY: a one-shot: stops our own timer, then the fold animates.
            let _ = unsafe { KillTimer(hwnd, BANNER_TIMER) };
            start_animation(hwnd);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == LYRIC_TIMER => {
            lyric_tick(hwnd);
            LRESULT(0)
        }
        MSG_FOREGROUND => {
            scene::forget_color();
            crate::widgets::foreground();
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
                    let logo = bar.logo_icon.as_ref().map(|(k, _)| k.clone());
                    bar.icons.retain(|k| keep.iter().any(|h| h == k) || logo.as_deref() == Some(k));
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
            // The open notifications panel lists a new notice already: no banner over it.
            let panel = notices_open();
            let mut banner = false;
            let changed = with_bar(|bar| {
                let snap = bar.system.as_ref().map(System::latest).unwrap_or_default();
                let ids = |s: &Snapshot| s.notices.as_ref().map(|l| l.iter().map(|n| (n.id, n.time)).collect::<Vec<_>>());
                let quiet = panel || snap.dnd == Some(true);
                if let Some(id) = island_core::banner::fresh(ids(&bar.snap).as_deref(), &ids(&snap).unwrap_or_default(), unix_now(), quiet) {
                    if let Some(n) = snap.notices.iter().flatten().find(|n| n.id == id) {
                        bar.banner = Some((Instant::now(), n.aumid.clone(), n.title.clone()));
                        banner = true;
                    }
                }
                let new_song = snap.media.as_ref().filter(|m| bar.snap.media.as_ref().map(|o| &o.key) != Some(&m.key)).is_some();
                if new_song {
                    // The old title (if any) leaves upward while the new one rises in.
                    let s = bar.scale;
                    bar.title_old = bar.snap.media.clone().map(|o| media_text(&mut bar.canvas, &o, s));
                    bar.title_in = Tween::rest(0.0);
                    bar.title_in.to(1.0, TEXT_CHANGE, ease_out_cubic, Instant::now());
                }
                (std::mem::replace(&mut bar.snap, snap.clone()) != snap).then_some((snap, new_song))
            });
            if banner {
                let hold = (island_core::banner::HOLD * 1000.0) as u32 + 20;
                // SAFETY: a one-shot timer on our own window (re-armed by a newer notice).
                unsafe { SetTimer(hwnd, BANNER_TIMER, hold, None) };
                start_animation(hwnd);
            }
            if let Some(Some((snap, new_song))) = changed {
                if new_song {
                    start_animation(hwnd);
                }
                lyric_tick(hwnd);
                redraw(hwnd);
                notes_window::store_error(snap.store_error);
                if let Some(board) = &snap.board {
                    notes_window::snapshot(board);
                }
                crate::widgets::update(&snap);
                popover::update(snap);
                // The open popover's item is gone (media stopped, Wi-Fi radio removed): close it.
                let gone = with_bar(|bar| bar.panel_origin.as_ref().is_some_and(|o| *o != Hit::Banner && !bar.items.iter().any(|(_, _, h)| h == o)));
                if gone == Some(true) {
                    popover::close();
                }
            }
            LRESULT(0)
        }
        MSG_POPOVER_CLOSED => {
            // Opened again before this note arrived: the new item stays lit.
            if popover::open_page().is_none() && with_bar(|bar| bar.panel_origin.take().is_some()) == Some(true) {
                start_animation(hwnd);
            }
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let moved = with_bar(|bar| {
                let hit = hit_at(bar, x);
                // Only lights the item: an open popover moves to another item on a click, not a hover.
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
                // Released off the bar: WM_LBUTTONUP goes elsewhere.
                let pressed = bar.press.take().is_some();
                bar.hover.take().is_some() || pressed
            }) == Some(true)
            {
                start_animation(hwnd);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            if with_bar(|bar| {
                bar.press = hit_at(bar, x);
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
                Chevron((i32, i32), f32, Vec<tray_overflow::Entry>),
                Page(Hit, popover::PageId, (f32, f32, f32, f32), f32, (f32, f32), f32, Snapshot),
                Tray(TrayIconData),
                Next(String),
                Nothing,
            }
            let target = with_bar(|bar| {
                bar.press = None;
                let found = bar.items.iter().find(|(a, b, _)| x >= *a && x < *b).cloned();
                match found {
                    // Either button: the KipShell menu (Start is in the dock).
                    Some((a, b, Hit::Logo)) => {
                        let screen = (bar.monitor.left as f32, bar.monitor.right as f32);
                        Target::Page(Hit::Logo, popover::PageId::Menu, slot_of(bar, a, b), (bar.top + bar.height) as f32, screen, bar.scale, bar.snap.clone())
                    }
                    Some((_, end, Hit::Chevron)) => {
                        let anchor = (bar.monitor.left + end.round() as i32, bar.top + bar.height + (4.0 * bar.scale) as i32);
                        Target::Chevron(anchor, bar.scale, overflow_entries(bar))
                    }
                    Some((_, _, Hit::Tray(key))) => match (0..bar.tray.len()).find(|&i| bar.tray_keys[i] == key && shows(&bar.tray[i])) {
                        Some(i) => Target::Tray(bar.tray[i].clone()),
                        None => Target::Nothing,
                    },
                    Some((_, _, Hit::Next)) => match &bar.next {
                        Some((id, ..)) => Target::Next(id.clone()),
                        None => Target::Nothing,
                    },
                    Some((a, b, Hit::Banner)) => {
                        bar.banner = None;
                        // The bell's panel under the bell; without one, the clock's panel (or here).
                        let on_bar = |h: Hit| bar.items.iter().find(|i| i.2 == h).map(|i| (h, i.0, i.1));
                        let (hit, a, b, page) = match on_bar(Hit::Notifications) {
                            Some((h, a, b)) => (h, a, b, popover::PageId::Notifications),
                            None => {
                                let (h, a, b) = on_bar(Hit::Clock).unwrap_or((Hit::Banner, a, b));
                                (h, a, b, popover::PageId::Calendar)
                            }
                        };
                        let screen = (bar.monitor.left as f32, bar.monitor.right as f32);
                        Target::Page(hit, page, slot_of(bar, a, b), (bar.top + bar.height) as f32, screen, bar.scale, bar.snap.clone())
                    }
                    // The media items open on a left click only (a right click there is the app's).
                    Some((_, _, Hit::Media | Hit::Lyrics)) if right => Target::Nothing,
                    Some((a, b, hit)) => match page_of(&hit, &bar.snap) {
                        Some(page) => {
                            let screen = (bar.monitor.left as f32, bar.monitor.right as f32);
                            Target::Page(hit, page, slot_of(bar, a, b), (bar.top + bar.height) as f32, screen, bar.scale, bar.snap.clone())
                        }
                        None => Target::Nothing,
                    },
                    None => Target::Nothing,
                }
            });
            start_animation(hwnd);
            // Any click but on an item with a page closes the popover: empty bar and app name too
            // (the bar never takes focus, so the popover's own close on losing it misses these).
            if !matches!(target, Some(Target::Page(..))) {
                popover::close();
            }
            // Acted on with no borrow held: menus and the apps' answers can pump messages.
            match target {
                Some(Target::Page(hit, page, slot, bottom, screen, scale, snap)) => {
                    if popover::toggle(page, slot, bottom, screen, scale, snap, send_command, popover_closed) {
                        with_bar(|bar| bar.panel_origin = Some(hit));
                        start_animation(hwnd);
                    }
                }
                Some(Target::Chevron(anchor, scale, entries)) => tray_overflow::toggle(anchor, scale, entries, toggle_tray_pin),
                Some(Target::Tray(icon)) => tray_host::send_click(&icon, right),
                Some(Target::Next(id)) => notes_window::open(Some(id)),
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
        // Restart Manager (installers, updates holding a file we loaded) sends WM_ENDSESSION with
        // ENDSESSION_CLOSEAPP while the session goes on: tearing down then gave the taskbar back
        // under a live, still-answering bar that no watchdog restarts. A shell stays.
        WM_ENDSESSION if wparam.0 != 0 && (lparam.0 as u32 & ENDSESSION_CLOSEAPP) != 0 && !crate::ping::session_ending() => {
            // A forced Restart Manager may still end the process: typed note text is kept first.
            notes_window::save_now();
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
            // Windows may end the process once this returns: run()'s teardown never comes, so
            // save typed text, close the store's channel and let it apply what is queued.
            notes_window::save_now();
            if let Some(system) = with_bar(|bar| bar.system.take()).flatten() {
                system.stop();
            }
            system::wait_for_store(std::time::Duration::from_secs(2));
            call(&END_SESSION);
            LRESULT(0)
        }
        WM_HOTKEY if wparam.0 == HOTKEY_SEARCH as usize => {
            let snap = with_bar(|bar| bar.snap.clone()).unwrap_or_default();
            search_window::toggle(snap);
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            read_motion();
            // SAFETY: default handling for the broadcast.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_POWERBROADCAST if wparam.0 == PBT_APMRESUMEAUTOMATIC as usize => {
            send_command(system::Command::Resumed);
            // A timer due during sleep may fire late: the calendar's "today" catches up now.
            crate::widgets::rescale();
            LRESULT(1)
        }
        WM_COPYDATA => {
            follow_link(lparam);
            LRESULT(1)
        }
        WM_CLOSE => {
            // SAFETY: destroys our own window on its own thread.
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            appbar::unregister(hwnd);
            // SAFETY: drops our own hotkey (fails harmlessly when it was never registered).
            let _ = unsafe { UnregisterHotKey(hwnd, HOTKEY_SEARCH) };
            // SAFETY: ends this thread's message loop.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        // SAFETY: default handling with the arguments we were given.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Windows' "Animation effects" (SPI_GETCLIENTAREAANIMATION) off: reduced motion everywhere.
fn read_motion() {
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};
    let mut on = windows::Win32::Foundation::BOOL(1);
    // SAFETY: reads one BOOL into a local.
    let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    island_core::motion::set_reduced(ok.is_ok() && !on.as_bool());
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
            lpszClassName: w!("KipShellBar"),
            hCursor: scene::arrow_cursor(),
            ..Default::default()
        };
        RegisterClassW(&class);
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("KipShellBar"),
            w!("KipShell"),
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
        // Toast links come from a kipshell.exe that Windows starts without elevation.
        let _ = ChangeWindowMessageFilterEx(hwnd, WM_COPYDATA, MSGFLT_ALLOW, None);
        hwnd
    };

    let (scale, height, monitor) = metrics();
    BAR_HWND.with(|h| h.set(hwnd));
    // Unit tests must not read or write the user's files.
    let state_dir = if cfg!(test) { std::env::temp_dir().join(format!("kipshell-test-{}", std::process::id())) } else { island_core::paths::data_dir() };
    let _ = std::fs::create_dir_all(&state_dir);
    let tray_pins_path = TrayPins::file(&state_dir);
    let tray_pins = TrayPins::load(&tray_pins_path).unwrap_or_else(|| {
        // First start: carry over icons pinned before.
        let pins = TrayPins { pinned: if cfg!(test) { Vec::new() } else { decode_mod_list(&tray_overflow::mod_pins()) } };
        let _ = pins.save(&tray_pins_path);
        pins
    });
    let settings_path = Settings::file(&island_core::paths::data_dir());
    let mut settings = Settings::load(&settings_path);
    // Both run, so a file gets both upgrades in one save.
    let upgraded = settings.upgrade_items() | settings.upgrade_glass();
    if upgraded && !cfg!(test) {
        let _ = settings.save(&settings_path);
    }
    crate::glass::set_enabled(settings.glass);
    popover::set_lyrics_enabled(settings.lyrics);
    crate::store::set_prefs(&settings);
    read_motion();
    // Unit tests skip the workers (no network, no radio prompts) and leave the shortcut and registry alone.
    if !cfg!(test) {
        toast::install();
    }
    #[cfg(test)]
    let system = TEST_SYSTEM.with(|s| s.borrow_mut().take());
    #[cfg(not(test))]
    let system = Some(System::start(hwnd, MSG_SYSTEM, system::Config { weather: settings.weather || settings.widget_weather, city: settings.city.clone(), lyrics: settings.lyrics }, Snapshot::default()));
    BAR.with(|b| {
        *b.borrow_mut() = Some(Bar {
            canvas,
            scale,
            height,
            monitor,
            look: Look { shown: false, reserve: false, fill: Fill::Clear },
            fill: Fill::Clear,
            opacity: Tween::rest(0.0),
            reserved: 0,
            top: monitor.top,
            label: String::new(),
            logo_icon: None,
            clock: String::new(),
            animating: false,
            hide_when_maximized: settings.hide_when_maximized,
            glass_on: false,
            config: (settings.weather || settings.widget_weather, settings.city.clone(), settings.lyrics),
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
            order: bar_items(settings.items.as_deref(), settings.weather, settings.usage),
            battery_percent: settings.battery_percent,
            panel_origin: None,
            taskbar_file: taskbar_file.clone(),
            cover: None,
            title_old: None,
            title_in: Tween::rest(1.0),
            lyric: None,
            lyric_old: None,
            lyric_since: None,
            next: None,
            banner: None,
            idle: island_core::idle::IdleTrim::new(Instant::now()),
        })
    });
    appbar::register(hwnd, MSG_APPBAR);
    // shortcut: a fixed list of fallbacks, make configurable when settings asks. Unit tests leave
    // the user's shortcuts alone.
    if !cfg!(test) {
        let chosen = island_core::search::first_hotkey(|mods| {
            // SAFETY: a hotkey on our own window.
            unsafe { RegisterHotKey(hwnd, HOTKEY_SEARCH, HOT_KEY_MODIFIERS(mods) | MOD_NOREPEAT, VK_SPACE.0 as u32) }.is_ok()
        });
        if let Some(label) = chosen {
            search_window::set_hotkey(label);
        }
        const NOTICED: &str = "search.hotkeyNoticed";
        let noticed = island_core::settings::read_key::<String>(&settings_path, NOTICED);
        if let Some((title, body)) = island_core::search::hotkey_notice(chosen, noticed.as_deref()) {
            let _ = toast::notice(&title, body);
        }
        if let Some(now) = island_core::search::hotkey_noticed(chosen, noticed.as_deref()) {
            let _ = island_core::settings::write_key(&settings_path, NOTICED, &now);
        }
        // KipShell quit while Fokus held Do Not Disturb on for the owner: give it back.
        if island_core::settings::read_key::<bool>(&settings_path, island_core::focus::DND_OWED) == Some(true) {
            send_command(system::Command::FocusPhase { dnd: Some(false), toast: None });
        }
    }
    let _ = scene::watch_foreground(hwnd, MSG_FOREGROUND);
    tick_clock(hwnd);
    check(hwnd);
    let dock = dock_window::create(&state_dir, &settings).ok();
    // Unit tests put no widgets on the user's desktop.
    if !cfg!(test) {
        crate::widgets::start(&state_dir, &settings, &Snapshot::default());
    }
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
    let watch = taskbar_file.as_ref().map(|file| {
        let _ = taskbar::hide(file);
        // SAFETY: a timer on our own window.
        unsafe { SetTimer(hwnd, TASKBAR_TIMER, TASKBAR_MS, None) };
        taskbar::watch()
    });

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
    if let Some(hook) = watch {
        taskbar::unwatch(hook);
    }
    if let Some(tray) = tray {
        tray.close();
    }
    if let Some(dock) = dock {
        dock_window::destroy(dock);
    }
    crate::widgets::destroy_all();
    crate::tray_overflow::destroy();
    crate::window_preview::destroy();
    crate::settings_window::destroy();
    search_window::destroy();
    // Saves what was typed in the last 0.5 s while the store worker still runs.
    notes_window::destroy();
    popover::destroy();
    with_bar(|bar| bar.system.as_ref().map(System::stop));
    // Dropped here, not by the thread-local destructor at exit (that turns the exit code into garbage).
    BAR.with(|b| b.borrow_mut().take());
    // The workers' channels are gone with the bar: the store applies what is queued, then ends.
    system::wait_for_store(std::time::Duration::from_secs(2));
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
                let hwnd = FindWindowExW(HWND::default(), after, w!("KipShellBar"), PCWSTR::null()).unwrap_or_default();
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
    fn ending_the_session_lets_the_store_apply_queued_edits_and_finish() {
        use island_core::todo::Kind;
        let dir = std::env::temp_dir().join(format!("kipshell-test-endsession-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let group = {
            let (s, _) = crate::store::Store::open(&dir, 0).unwrap();
            s.load().unwrap().groups.iter().find(|g| g.builtin && g.kind == Kind::Task).unwrap().id.clone()
        };
        let id = "{00000000-0000-0000-0000-0000000000B1}".to_owned();
        let sys = System::store_only(dir.clone());
        sys.send(system::Command::Todo(Edit::AddTask { id: id.clone(), group, title: "Beli susu".into(), due: None, parent: None, priority: Default::default() }));
        TEST_SYSTEM.with(|s| *s.borrow_mut() = Some(sys));
        let waited = std::rc::Rc::new(Cell::new(std::time::Duration::MAX));
        let seen = waited.clone();
        end_session_soon();
        let code = run(None, move || {
            // Windows may end the process right after WM_ENDSESSION: the store must be done by now.
            let t = Instant::now();
            system::wait_for_store(std::time::Duration::from_secs(2));
            seen.set(t.elapsed());
            // SAFETY: reads this thread's id; posts a close to our own window.
            let _ = unsafe { PostMessageW(bar_of(GetCurrentThreadId()), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        });
        assert_eq!(code, 0);
        assert!(waited.get() < std::time::Duration::from_millis(500), "store still running at end of session: {:?}", waited.get());
        let (s, _) = crate::store::Store::open(&dir, 0).unwrap();
        assert!(s.load().unwrap().tasks.iter().any(|t| t.id == id));
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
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
