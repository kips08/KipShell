//! The dock: pinned and running apps along the bottom (or left, or right) edge of the primary
//! monitor, magnifying under the cursor, bouncing while an app starts, the Recycle Bin last after a
//! separator. Hidden until the cursor touches that edge, or (`dock.hide` = windows) shown until a
//! window covers it. Laid out in `dock`'s local frame (x along the edge, y toward it) and turned
//! into window coordinates only to draw and hit-test.
//! Same rules as the bar: no borrow is held across anything that can pump messages.

use crate::{apps, power};
use crate::canvas::{Canvas, Font};
use crate::icons::Icons;
use crate::scene;
use island_core::bar::Rgb;
use island_core::sequoia::{dock_radius, RADIUS_TOOLTIP, RIM_INNER, SOLID_PANEL};
use island_core::symbols::Symbol;
use island_core::dock::{
    self, bounce, follow, hit, label_box, layout, magnify, metrics, overlaps, rect_to_window, rest_centers, side_label_box, to_local, to_window,
    DockMetrics, Edge,
};
use island_core::settings::{DockHide, Settings};
use island_core::motion::{moving, ease_out_cubic, linear, Tween, HOVER_FADE};
use island_core::dock_model::{fallback_name, items, keep_order, on_click, ClickAction, Item, Pin, Pins, Window};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, AtomicU8, Ordering};
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{SHEmptyRecycleBinW, SHQueryRecycleBinW, SHQUERYRBINFO};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow, GetCursorPos,
    GetForegroundWindow, GetWindowRect, IsIconic, IsWindowVisible, KillTimer, PostMessageW, PostQuitMessage, RegisterClassW,
    SetForegroundWindow, SetTimer,
    SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    TrackPopupMenu, EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, EVENT_OBJECT_NAMECHANGE, HMENU,
    MA_NOACTIVATE, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, OBJID_WINDOW, TPM_BOTTOMALIGN, TPM_NONOTIFY,
    TPM_RETURNCMD, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP, WM_DISPLAYCHANGE, WM_DPICHANGED,
    WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEACTIVATE, WM_NULL, WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

pub const CLASS_NAME: &str = "KipShellDock";
/// The Start button: always the first icon, not an app.
const START_ID: &str = "::start";
const START_TILE: Rgb = Rgb(58, 58, 64);
/// The Recycle Bin: always the last icon, after the separator.
const TRASH_ID: &str = "::trash";
const TRASH_NAME: &str = "Tong Sampah";
/// The separator line between the apps and the Recycle Bin (DIP wide, white alpha).
const SEP_LINE: f32 = 1.0;
const SEP_ALPHA: f32 = 0.25;
/// How often the watcher thread asks whether the Recycle Bin has items.
const TRASH_POLL: Duration = Duration::from_secs(3);
/// TRASH: not read yet, empty, has items.
const TRASH_UNKNOWN: u8 = 0;
const TRASH_EMPTY: u8 = 1;
const TRASH_FULL: u8 = 2;

// Dock values for a 32 DIP icon; gap and magnification range grow with the
// icon size. Durations already at animation speed 125%.
const BASE_ICON: f32 = 32.0;
const GAP: f32 = 8.0;
const BOTTOM_GAP: f32 = 2.0;
const RANGE: f32 = 150.0;
const BOUNCE_ROOM: f32 = 0.55;
/// Names the shelf for the glass luminance cache.
const SHELF: Rgb = Rgb(30, 30, 36);
const DOT: f32 = 4.0;
const DOT_GAP: f32 = 3.0;
const TRIGGER: f32 = 2.0;
const TRIGGER_SIDE: f32 = 34.0;
const SHOW_MS: f32 = 250.0;
const HIDE_DELAY: Duration = Duration::from_millis(400);
const HIDE_MS: f32 = 200.0;
// The hover name label above the icons (DIP).
const LABEL_H: f32 = 22.0;
const LABEL_GAP: f32 = 6.0;
const LABEL_PAD: f32 = 10.0;
/// A side dock's labels sit beside the icons: room for them inside the window, and their widest.
const SIDE_LABEL_ROOM: f32 = 250.0;
const SIDE_LABEL_MAX: f32 = 220.0;
const LAUNCH_CYCLES: u32 = 4;
const LAUNCH_WAIT: Duration = Duration::from_secs(6);
const KEEP_OPEN_ON_LAUNCH: Duration = Duration::from_millis(1500);

const TICK_TIMER: usize = 1;
const FAST_MS: u32 = 15;
const SLOW_MS: u32 = 100;
/// Cursor this close (px) to the dock's edge: poll fast so the reveal feels instant.
const NEAR_EDGE_PX: i32 = 300;
const ITEMS_TIMER: usize = 2;
const ITEMS_MS: u32 = 2000;
const DEBOUNCE_TIMER: usize = 3;
const DEBOUNCE_MS: u32 = 200;
const MSG_WINDOWS_CHANGED: u32 = WM_APP + 20;
const MSG_RESCALE: u32 = WM_APP + 21;
const MSG_TRASH: u32 = WM_APP + 22;
const OFFSCREEN: i32 = -32000;

const CMD_WINDOW: usize = 1000;
const CMD_RECENT: usize = 2000;
const CMD_PIN: usize = 3000;
const CMD_CLOSE: usize = 3001;
const CMD_NEW: usize = 3002;
const CMD_TRASH_OPEN: usize = 4000;
const CMD_TRASH_EMPTY: usize = 4001;
const RECYCLE_BIN: &str = "shell:RecycleBinFolder";

struct Bounce {
    start: Instant,
    cycles: u32,
}

struct Dock {
    canvas: Canvas,
    icons: Icons,
    /// Shell display names of unpinned apps by app id (resolved once in `refresh_items`).
    names: HashMap<String, String>,
    scale: f32,
    monitor: RECT,
    edge: Edge,
    /// Hidden until the cursor touches the edge, or shown until a window covers the shelf.
    hide: DockHide,
    /// Icon size at rest (DIP) and the largest magnification.
    icon: f32,
    max_scale: f32,
    m: DockMetrics,
    pins_path: PathBuf,
    pins: Vec<Pin>,
    windows: Vec<Window>,
    items: Vec<Item>,
    /// Unpinned apps in the order they first appeared (see `keep_order`).
    order: Vec<String>,
    scales: Vec<f32>,
    /// 0 hidden … 1 shown, and the slide in progress: (from, to, started).
    shown: f32,
    slide: Option<(f32, f32, Instant)>,
    want_shown: bool,
    left_at: Option<Instant>,
    bounces: HashMap<String, Bounce>,
    launching: Option<(String, Instant)>,
    keep_until: Option<Instant>,
    menu_open: bool,
    /// The hovered icon's name label: which icon, and its fade.
    label_item: Option<usize>,
    label: Tween,
    /// Clicked or menu opened: no label until the cursor leaves the dock.
    label_off: bool,
    last_tick: Instant,
    interval: u32,
    /// Something changed since the last frame.
    dirty: bool,
}

thread_local! {
    static DOCK: RefCell<Option<Dock>> = const { RefCell::new(None) };
    static HOOKS: RefCell<Vec<HWINEVENTHOOK>> = const { RefCell::new(Vec::new()) };
}
static NOTIFY: AtomicIsize = AtomicIsize::new(0);
/// Whether the Recycle Bin has items, kept by the watcher thread (the query can take 600 ms cold).
static TRASH: AtomicU8 = AtomicU8::new(TRASH_UNKNOWN);

/// None when Windows can't tell.
fn trash_has_items() -> Option<bool> {
    let mut q = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    // SAFETY: fills a local struct whose size we pass in; a null root means every drive.
    unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut q) }.ok()?;
    Some(q.i64NumItems > 0)
}

fn set_trash(full: Option<bool>) {
    let state = match full {
        Some(true) => TRASH_FULL,
        Some(false) => TRASH_EMPTY,
        None => TRASH_UNKNOWN,
    };
    if TRASH.swap(state, Ordering::Relaxed) != state {
        let notify = HWND(NOTIFY.load(Ordering::Relaxed) as *mut _);
        // SAFETY: posts a plain message to our own dock window (a stale handle just fails).
        let _ = unsafe { PostMessageW(notify, MSG_TRASH, WPARAM(0), LPARAM(0)) };
    }
}

/// Polls the Recycle Bin off the UI thread for the life of the process.
fn watch_trash() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let spawned = std::thread::Builder::new().name("trash".into()).spawn(|| {
            // SAFETY: COM for this thread only; the shell query may need it.
            let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
            loop {
                set_trash(trash_has_items());
                std::thread::sleep(TRASH_POLL);
            }
        });
        if let Err(e) = spawned {
            island_core::log::write(&format!("dock: Recycle Bin watcher failed to start: {e}"));
        }
    });
}

/// A window's visible frame on screen (px), or None when it is minimized or gone.
fn window_frame(hwnd: isize) -> Option<(f32, f32, f32, f32)> {
    let h = HWND(hwnd as _);
    let mut r = RECT::default();
    // SAFETY: read-only queries on a window handle; a stale one just fails. The rect is a local of the right size.
    unsafe {
        if IsIconic(h).as_bool() || !IsWindowVisible(h).as_bool() || scene::is_cloaked(h) {
            return None;
        }
        // The extended frame leaves out the invisible resize border (several px on each side).
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut RECT as *mut _, std::mem::size_of::<RECT>() as u32).is_err() {
            GetWindowRect(h, &mut r).ok()?;
        }
    }
    Some((r.left as f32, r.top as f32, r.right as f32, r.bottom as f32))
}

/// The shelf on screen (px), as it sits fully shown.
fn shelf_on_screen(d: &Dock, f: &Frame) -> (f32, f32, f32, f32) {
    let (_, origin) = placement(d, 1.0);
    let w = rect_to_window(d.edge, depth(d), f.shelf);
    let (ox, oy, s) = (origin.0 as f32, origin.1 as f32, d.scale);
    (ox + w.0 * s, oy + w.1 * s, ox + w.2 * s, oy + w.3 * s)
}

/// A listed window covers the shelf.
fn covered(d: &Dock, f: &Frame) -> bool {
    let shelf = shelf_on_screen(d, f);
    d.windows.iter().any(|w| window_frame(w.hwnd).is_some_and(|r| overlaps(shelf, r)))
}

/// The shelf on screen and the titles of the windows covering it (previews and probes).
#[doc(hidden)]
pub fn coverage() -> Option<((f32, f32, f32, f32), Vec<String>)> {
    with_dock(|d| {
        let shelf = shelf_on_screen(d, &frame(d));
        let by = d.windows.iter().filter(|w| window_frame(w.hwnd).is_some_and(|r| overlaps(shelf, r))).map(|w| w.title.clone()).collect();
        (shelf, by)
    })
}

fn with_dock<T>(f: impl FnOnce(&mut Dock) -> T) -> Option<T> {
    DOCK.with(|d| d.try_borrow_mut().ok()?.as_mut().map(f))
}

/// Animating or under the cursor (a borrowed slot counts as busy).
pub fn is_busy() -> bool {
    DOCK.with(|d| d.try_borrow().map_or(true, |d| d.as_ref().is_some_and(|d| d.interval == FAST_MS)))
}

fn primary_scale() -> f32 {
    let (mut dpi, mut unused) = (96u32, 0u32);
    // SAFETY: reads the effective DPI of the primary monitor into locals.
    unsafe {
        let primary = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let _ = GetDpiForMonitor(primary, MDT_EFFECTIVE_DPI, &mut dpi, &mut unused);
    }
    dpi.max(96) as f32 / 96.0
}

/// Window depth in DIP (away from the edge): room for the shelf, a fully magnified, bouncing
/// icon and the name label (above it, or beside it on a side dock).
fn depth(d: &Dock) -> f32 {
    let label = if d.edge.side() { SIDE_LABEL_ROOM } else { LABEL_H + LABEL_GAP };
    (BOTTOM_GAP + d.m.pad_bottom + d.m.dot_room + d.icon * (d.max_scale + BOUNCE_ROOM) + 4.0 + label).ceil()
}

/// The monitor's length along the dock's edge, DIP.
fn length(d: &Dock) -> f32 {
    let r = d.monitor;
    (if d.edge.side() { r.bottom - r.top } else { r.right - r.left }) as f32 / d.scale
}

fn gap(d: &Dock) -> f32 {
    GAP * d.icon / BASE_ICON
}

/// Cursor (screen px) -> distance from the dock's screen edge (px) and position along it (DIP).
fn edge_point(d: &Dock, p: POINT) -> (i32, f32) {
    let r = d.monitor;
    let (gap, along) = match d.edge {
        Edge::Bottom => (r.bottom - p.y, p.x - r.left),
        Edge::Left => (p.x - r.left, p.y - r.top),
        Edge::Right => (r.right - p.x, p.y - r.top),
    };
    (gap, along as f32 / d.scale)
}

/// The window's size in px and its top-left on screen with `shown` 0..1 of it slid out.
fn placement(d: &Dock, shown: f32) -> ((i32, i32), (i32, i32)) {
    let (len, dep) = ((length(d) * d.scale).round() as i32, (depth(d) * d.scale).ceil() as i32);
    let hidden = ((1.0 - shown) * dep as f32).round() as i32;
    let r = d.monitor;
    match d.edge {
        Edge::Bottom => ((len, dep), (r.left, r.bottom - dep + hidden)),
        Edge::Left => ((dep, len), (r.left - hidden, r.top)),
        Edge::Right => ((dep, len), (r.right - dep + hidden, r.top)),
    }
}

/// Geometry of one frame, in DIP within the window.
struct Frame {
    rest: Vec<f32>,
    centers: Vec<f32>,
    shelf: (f32, f32, f32, f32),
    icon_bottom: f32,
    /// The Recycle Bin's index: the separator sits just before it.
    sep: Option<usize>,
}

fn frame(d: &Dock) -> Frame {
    let (icon, gap) = (d.icon, gap(d));
    let sep = d.items.iter().position(|i| i.app_id == TRASH_ID).filter(|&i| i > 0);
    // The separator takes one more gap: the line sits in the middle of a double gap.
    let (rest, left, row) = rest_centers(d.items.len(), icon, gap, length(d), sep, gap);
    let centers = layout(&rest, icon, &d.scales);
    let extra: f32 = d.scales.iter().map(|s| icon * (s - 1.0)).sum();
    let bottom = depth(d) - BOTTOM_GAP;
    let top = bottom - d.m.height;
    let shelf = (left - d.m.pad_side - extra / 2.0, top, left + row + d.m.pad_side + extra / 2.0, bottom);
    Frame { rest, centers, shelf, icon_bottom: top + d.m.pad_top + icon, sep }
}

fn item_name(d: &Dock, item: &Item) -> String {
    if item.app_id == START_ID {
        return "Start".into();
    }
    if item.app_id == TRASH_ID {
        return TRASH_NAME.into();
    }
    if let Some(pin) = &item.pin {
        return pin.name.clone();
    }
    d.names.get(&item.app_id).cloned().unwrap_or_else(|| fallback_name(&item.app_id, &exe_of(item, &d.windows).unwrap_or_default()))
}

fn exe_of(item: &Item, windows: &[Window]) -> Option<String> {
    item.windows.first().and_then(|h| windows.iter().find(|w| w.hwnd == *h)).map(|w| w.exe.clone())
}

fn render(hwnd: HWND, d: &mut Dock) {
    let s = d.scale;
    let ((width, height), _) = placement(d, 1.0);
    let (edge, dep, icon_dip) = (d.edge, depth(d), d.icon);
    if d.shown <= 0.0 && d.slide.is_none() {
        // Parked off-screen: nothing to draw, nothing to hit.
        if d.canvas.begin(1, 1, s).is_ok() {
            let _ = d.canvas.present(hwnd, OFFSCREEN, OFFSCREEN, 0.0);
        }
        return;
    }
    let f = frame(d);
    if d.canvas.begin(width, height, s).is_err() {
        return;
    }
    // Local DIP rect -> window px.
    let px = |r: (f32, f32, f32, f32)| {
        let w = rect_to_window(edge, dep, r);
        (w.0 * s, w.1 * s, w.2 * s, w.3 * s)
    };
    // Slide: fully shown sits on the edge; hidden is one window-depth past it.
    // Reduced motion: the dock fades in place instead of sliding.
    let reduced = moving(0.0, 1.0) > 0.0;
    let (_, (x, y)) = placement(d, if reduced { 1.0 } else { d.shown });
    // The Sequoia shelf: soft shadow, then the frosted material (solid when glass is off).
    d.canvas.shadow(px(f.shelf), d.m.radius * s, 0.6);
    crate::glass::panel(&mut d.canvas, px(f.shelf), d.m.radius * s, SHELF, (x, y));
    // SAFETY: reads the foreground window handle.
    let front = unsafe { GetForegroundWindow() }.0 as isize;
    let now = Instant::now();
    let icon_px = (icon_dip * d.max_scale * s).round() as u32;
    for (i, item) in d.items.iter().enumerate() {
        let size = icon_dip * d.scales[i];
        let lift = d.bounces.get(&item.app_id).and_then(|b| bounce((now - b.start).as_secs_f32(), b.cycles)).map_or(0.0, |l| moving(l, 0.0));
        let bottom = f.icon_bottom - lift * icon_dip * BOUNCE_ROOM;
        let rect = (f.centers[i] - size / 2.0, bottom - size, f.centers[i] + size / 2.0, bottom);
        // Start and the Recycle Bin: monochrome tiles, like the macOS Apps icon.
        let tile_symbol = match item.app_id.as_str() {
            START_ID => Some(Symbol::Apps),
            TRASH_ID if TRASH.load(Ordering::Relaxed) == TRASH_FULL => Some(Symbol::TrashFull),
            TRASH_ID => Some(Symbol::Trash),
            _ => None,
        };
        if let Some(sym) = tile_symbol {
            let tile = px((rect.0 + size * 0.06, rect.1 + size * 0.06, rect.2 - size * 0.06, rect.3 - size * 0.06));
            d.canvas.rounded(tile, size * 0.88 * 0.225 * s, START_TILE, 1.0, Some((Rgb(255, 255, 255), 0.18)));
            d.canvas.symbol(sym, tile, size * 0.48, Rgb(255, 255, 255), 0.92);
            continue;
        }
        let exe = exe_of(item, &d.windows);
        let sources = apps::icon_sources(item, exe.as_deref());
        match d.icons.for_app(&d.canvas, &item.app_id, &sources, icon_px).cloned() {
            Some(bitmap) => d.canvas.image(&bitmap, px(rect), 1.0),
            None => {
                // A broken shortcut or an app without an icon: a grey tile with its first letter.
                d.canvas.rounded(px(rect), size * 0.22 * s, Rgb(110, 110, 120), 1.0, None);
                let letter: String = item_name(d, item).chars().take(1).collect::<String>().to_uppercase();
                d.canvas.centered(&letter, Font::Text, px(rect), Rgb(255, 255, 255), 0.95);
            }
        }
        if !item.windows.is_empty() {
            let alpha = if item.windows.contains(&front) { 0.95 } else { 0.5 };
            let c = to_window(edge, dep, (f.centers[i], f.icon_bottom + DOT_GAP + DOT / 2.0));
            d.canvas.circle((c.0 * s, c.1 * s), DOT / 2.0 * s, Rgb(255, 255, 255), alpha);
        }
    }
    // The separator: a hairline halfway between the last app and the Recycle Bin, as tall as a resting icon.
    if let Some(t) = f.sep {
        let prev_right = f.centers[t - 1] + icon_dip * d.scales[t - 1] / 2.0;
        let trash_left = f.centers[t] - icon_dip * d.scales[t] / 2.0;
        let mid = (prev_right + trash_left) / 2.0;
        let line = (mid - SEP_LINE / 2.0, f.icon_bottom - icon_dip, mid + SEP_LINE / 2.0, f.icon_bottom);
        d.canvas.fill(px(line), Rgb(255, 255, 255), SEP_ALPHA);
    }
    // The hovered icon's name, above it (follows the magnified icon).
    let alpha = d.label.value(now);
    if let (Some(i), true) = (d.label_item.filter(|&i| i < d.items.len()), alpha > 0.001) {
        let name = item_name(d, &d.items[i]);
        let text_w = d.canvas.measure(&name, Font::Text) / s;
        let size = icon_dip * d.scales[i];
        let top = f.icon_bottom - size;
        // Window DIP: above the icon on the bottom dock, beside it on a side dock.
        let r = if edge.side() {
            let icon_rect = rect_to_window(edge, dep, (f.centers[i] - size / 2.0, top, f.centers[i] + size / 2.0, f.icon_bottom));
            side_label_box(edge, icon_rect, text_w.min(SIDE_LABEL_MAX), height as f32 / s, LABEL_PAD, LABEL_H, LABEL_GAP)
        } else {
            label_box(f.centers[i], top, text_w, width as f32 / s, LABEL_PAD, LABEL_H, LABEL_GAP)
        };
        let r = (r.0 * s, r.1 * s, r.2 * s, r.3 * s);
        d.canvas.rounded(r, RADIUS_TOOLTIP * s, SOLID_PANEL, 0.9 * alpha, Some((Rgb(255, 255, 255), RIM_INNER * alpha)));
        d.canvas.centered(&name, Font::Text, r, Rgb(255, 255, 255), 0.95 * alpha);
    }
    if d.canvas.present(hwnd, x, y, if reduced { d.shown } else { 1.0 }).is_err() {
        // A lost render target invalidates every bitmap made from it.
        d.icons.clear();
    }
}

fn cursor() -> POINT {
    let mut p = POINT::default();
    // SAFETY: writes the cursor position into a local.
    let _ = unsafe { GetCursorPos(&mut p) };
    p
}

/// Cursor in local DIP, if over the shelf or its magnified icons.
fn over_dock(d: &Dock, f: &Frame, p: POINT) -> Option<(f32, f32)> {
    let height = depth(d);
    let (gap, x) = edge_point(d, p);
    let y = height - gap as f32 / d.scale;
    let top = f.icon_bottom - d.icon * d.max_scale;
    let inside = x >= f.shelf.0 - TRIGGER && x <= f.shelf.2 + TRIGGER && y >= top - TRIGGER && y <= height + TRIGGER;
    (d.shown > 0.0 && inside).then_some((x, y))
}

fn set_interval(hwnd: HWND, d: &mut Dock, ms: u32) {
    if d.interval != ms {
        d.interval = ms;
        // SAFETY: re-arms a timer on our own window.
        unsafe { SetTimer(hwnd, TICK_TIMER, ms, None) };
    }
}

fn tick(hwnd: HWND) {
    let p = cursor();
    let fullscreen_check = with_dock(|d| {
        let f = frame(d);
        let (gap, x) = edge_point(d, p);
        let at_edge = (0..=(TRIGGER * d.scale).ceil() as i32).contains(&gap);
        let by_cursor = !d.want_shown && at_edge && x >= f.shelf.0 - TRIGGER_SIDE && x <= f.shelf.2 + TRIGGER_SIDE;
        // "Saat ada jendela": shown for as long as no window covers the shelf.
        let stay = d.hide == DockHide::Windows && !covered(d, &f);
        (by_cursor || (stay && !d.want_shown), stay)
    });
    let Some((wants_reveal, stay)) = fullscreen_check else { return };
    // Read outside the borrow: the fullscreen check walks other apps' windows.
    let fullscreen = (wants_reveal || stay) && scene::fullscreen_now();
    // A fullscreen app hides a shown dock in "Saat ada jendela" too, even one not in the window list.
    let (reveal, stay) = (wants_reveal && !fullscreen, stay && !fullscreen);
    if reveal {
        // The glass behind the shelf, while the dock is still parked off-screen.
        crate::glass::capture(crate::bar_window::metrics().2, &[hwnd]);
        // Topmost was set once at creation; another topmost window (Explorer's taskbar while it
        // flashes back, an overlay) can sit above it since. Back on top for each reveal.
        // SAFETY: z-order change of our own window, no move, size or activation.
        let _ = unsafe { SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    }
    with_dock(|d| {
        let now = Instant::now();
        let dt = (now - d.last_tick).as_secs_f32().min(0.1);
        d.last_tick = now;
        let f = frame(d);
        let over = over_dock(d, &f, p);
        if reveal {
            d.want_shown = true;
        }
        if over.is_some() || (stay && d.want_shown) {
            d.left_at = None;
        } else if d.want_shown && d.left_at.is_none() {
            d.left_at = Some(now);
        }
        // Launch tracking: stop bouncing once the app has a window, keep the dock open a moment.
        if let Some((id, since)) = d.launching.clone() {
            let has_window = d.items.iter().any(|i| i.app_id == id && !i.windows.is_empty());
            if has_window || now - since > LAUNCH_WAIT {
                if let Some(b) = d.bounces.get_mut(&id) {
                    let done = ((now - b.start).as_secs_f32() / dock::BOUNCE_CYCLE_SECONDS).ceil() as u32;
                    b.cycles = done.clamp(1, b.cycles);
                }
                d.launching = None;
                d.keep_until = Some(now + KEEP_OPEN_ON_LAUNCH);
            }
        }
        let kept = d.menu_open || d.launching.is_some() || d.keep_until.is_some_and(|t| now < t);
        if d.want_shown && !kept && d.left_at.is_some_and(|t| now - t >= HIDE_DELAY) {
            d.want_shown = false;
            d.left_at = None;
        }
        // Slide toward the wanted state.
        let target = if d.want_shown { 1.0 } else { 0.0 };
        if d.slide.is_none_or(|(_, to, _)| to != target) && d.shown != target {
            d.slide = Some((d.shown, target, now));
        }
        if let Some((from, to, start)) = d.slide {
            let ms = (now - start).as_secs_f32() * 1000.0;
            let u = ms / if to > from { SHOW_MS } else { HIDE_MS };
            let eased = ease_out_cubic(u);
            d.shown = from + (to - from) * eased;
            if u >= 1.0 {
                d.shown = to;
                d.slide = None;
            }
            d.dirty = true;
        }
        // Magnification follows the cursor while it is over the dock.
        let targets = magnify(&f.rest, over.map(|o| o.0), d.max_scale, RANGE * d.icon / BASE_ICON);
        for (s, t) in d.scales.iter_mut().zip(targets) {
            let next = follow(*s, t, dt);
            if next != *s {
                *s = next;
                d.dirty = true;
            }
        }
        // Name label: fades in on the hovered icon, swaps at once between icons, fades out when
        // the cursor leaves, after a click and while the menu is open.
        if over.is_none() {
            d.label_off = false;
        }
        let hovered = over.and_then(|o| hit(&f.centers, &d.scales, d.icon, o.0)).filter(|_| !d.label_off && !d.menu_open);
        let before = d.label_item;
        if hovered.is_some() {
            d.label_item = hovered;
        }
        d.label.to(if hovered.is_some() { 1.0 } else { 0.0 }, HOVER_FADE, linear, now);
        if d.label_item != before || !d.label.done(now) {
            d.dirty = true;
        }
        d.bounces.retain(|_, b| bounce((now - b.start).as_secs_f32(), b.cycles).is_some());
        if !d.bounces.is_empty() {
            d.dirty = true;
        }
        if d.dirty {
            d.dirty = false;
            render(hwnd, d);
        }
        // A dock that just sits shown (no motion, cursor away) ticks slowly: it may stay up for hours.
        let animating = d.slide.is_some() || !d.bounces.is_empty() || d.scales.iter().any(|v| *v != 1.0) || !d.label.done(now);
        let busy = animating || over.is_some() || d.left_at.is_some();
        let near = (0..=NEAR_EDGE_PX).contains(&edge_point(d, p).0);
        set_interval(hwnd, d, if busy || near { FAST_MS } else { SLOW_MS });
    });
}

fn refresh_items(hwnd: HWND) {
    let windows = apps::windows();
    let missing = with_dock(|d| {
        let mut list = keep_order(&mut d.order, items(&d.pins, &windows));
        list.insert(0, Item { app_id: START_ID.into(), pin: None, windows: Vec::new() });
        list.push(Item { app_id: TRASH_ID.into(), pin: None, windows: Vec::new() });
        if list != d.items || windows != d.windows {
            let keep: Vec<String> = list.iter().map(|i| i.app_id.clone()).collect();
            d.icons.retain(|k| keep.iter().any(|id| id == k));
            d.names.retain(|k, _| keep.iter().any(|id| id == k));
            d.scales.resize(list.len(), 1.0);
            d.items = list;
            d.windows = windows;
            d.dirty = true;
            if d.shown > 0.0 {
                render(hwnd, d);
            }
        }
        let missing: Vec<(String, String)> = d
            .items
            .iter()
            .filter(|i| i.pin.is_none() && i.app_id != START_ID && i.app_id != TRASH_ID && !d.names.contains_key(&i.app_id))
            .map(|i| (i.app_id.clone(), exe_of(i, &d.windows).unwrap_or_default()))
            .collect();
        missing
    });
    // Shell lookups outside the borrow; an app the shell cannot name keeps its fallback name.
    let Some(missing) = missing else { return };
    for (app_id, exe) in missing {
        let name = apps::display_name(&app_id, &exe).unwrap_or_else(|| fallback_name(&app_id, &exe));
        with_dock(|d| {
            d.names.insert(app_id, name);
            d.dirty = true;
        });
    }
}

fn save_pins(d: &Dock) {
    if let Err(e) = Pins::save(&d.pins_path, &d.pins) {
        island_core::log::write(&format!("dock: saving pins failed: {e}"));
    }
}

fn click(hwnd: HWND, at_px: (i32, i32), button: u32) {
    let picked = with_dock(|d| {
        d.label_off = true;
        let f = frame(d);
        let dep = depth(d);
        let (x, _) = to_local(d.edge, dep, (at_px.0 as f32 / d.scale, at_px.1 as f32 / d.scale));
        // The icon's top centre on screen: where the window list hangs from.
        // shortcut: the list always opens above that point, also on a side dock; give it a side anchor if it matters.
        hit(&f.centers, &d.scales, d.icon, x).map(|i| {
            let top = f.icon_bottom - d.icon * d.scales[i];
            let w = to_window(d.edge, dep, (f.centers[i], top - 6.0));
            let (_, origin) = placement(d, 1.0);
            let at = POINT { x: origin.0 + (w.0 * d.scale).round() as i32, y: origin.1 + (w.1 * d.scale).round() as i32 };
            (d.items[i].clone(), at)
        })
    });
    let Some(Some((item, at))) = picked else { return };
    if item.app_id == START_ID {
        match button {
            WM_LBUTTONUP => power::open_start(),
            WM_RBUTTONUP => power::open_quick_link(),
            _ => {}
        }
        return;
    }
    if item.app_id == TRASH_ID {
        match button {
            WM_LBUTTONUP => apps::open_path(RECYCLE_BIN),
            WM_RBUTTONUP => trash_menu(hwnd),
            _ => {}
        }
        return;
    }
    match button {
        WM_LBUTTONUP => {
            // SAFETY: reads the foreground window handle.
            let front = unsafe { GetForegroundWindow() }.0 as isize;
            if item.windows.len() > 1 {
                // Several windows: let the user pick one, as the taskbar does.
                pick_window(&item, at, front);
                return;
            }
            match on_click(&item, front, None) {
                ClickAction::Launch => start_launch(&item),
                ClickAction::Focus(h) => apps::focus(h),
                ClickAction::Minimize(h) => apps::minimize(h),
            }
        }
        WM_MBUTTONUP => start_launch(&item),
        _ => show_menu(hwnd, &item),
    }
}

/// Live previews of the app's windows above its icon; the dock stays up while they show.
fn pick_window(item: &Item, at: POINT, front: isize) {
    let Some((windows, scale)) = with_dock(|d| {
        d.menu_open = true;
        let titles = item.windows
            .iter()
            .map(|h| (*h, d.windows.iter().find(|w| w.hwnd == *h).map(|w| w.title.clone()).unwrap_or_default()))
            .collect::<Vec<_>>();
        (titles, d.scale)
    }) else {
        return;
    };
    crate::window_preview::show(at, scale, windows, front, || {
        with_dock(|d| {
            d.menu_open = false;
            d.left_at = None;
        });
    });
}

fn start_launch(item: &Item) {
    apps::launch(item);
    with_dock(|d| {
        if item.windows.is_empty() {
            d.bounces.insert(item.app_id.clone(), Bounce { start: Instant::now(), cycles: LAUNCH_CYCLES });
            d.launching = Some((item.app_id.clone(), Instant::now()));
        } else {
            d.bounces.insert(item.app_id.clone(), Bounce { start: Instant::now(), cycles: 1 });
        }
    });
}

fn append(menu: HMENU, id: usize, label: &str, enabled: bool) {
    let flags = if enabled { MF_STRING } else { MF_STRING | MF_GRAYED };
    // SAFETY: appends an owned string to a menu we own.
    let _ = unsafe { AppendMenuW(menu, flags, id, &HSTRING::from(label)) };
}

/// The right-click menu: the app's windows, recent files, new window, pin, close. Modal: no borrow held.
fn show_menu(hwnd: HWND, item: &Item) {
    let Some((titles, pinned, name)) = with_dock(|d| {
        let titles: Vec<String> = item
            .windows
            .iter()
            .map(|h| d.windows.iter().find(|w| w.hwnd == *h).map(|w| w.title.clone()).unwrap_or_default())
            .collect();
        d.menu_open = true;
        (titles, d.pins.iter().any(|p| p.app_id == item.app_id), item_name(d, item))
    }) else {
        return;
    };
    let recent = apps::recent_documents(&item.app_id, 10);
    let p = cursor();
    // SAFETY: menus we create, show modally on our own window, and destroy.
    let cmd = unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        append(menu, 0, &name, false);
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        for (i, title) in titles.iter().enumerate() {
            let short: String = title.chars().take(60).collect();
            append(menu, CMD_WINDOW + i, &short, true);
        }
        if !recent.is_empty() {
            if let Ok(sub) = CreatePopupMenu() {
                for (i, (doc, _)) in recent.iter().enumerate() {
                    append(sub, CMD_RECENT + i, doc, true);
                }
                let _ = AppendMenuW(menu, MF_POPUP, sub.0 as usize, w!("Terbaru"));
            }
        }
        if !titles.is_empty() || !recent.is_empty() {
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        }
        append(menu, CMD_NEW, "Buka jendela baru", true);
        append(menu, CMD_PIN, if pinned { "Lepas dari dock" } else { "Pin ke dock" }, true);
        if !titles.is_empty() {
            append(menu, CMD_CLOSE, if titles.len() > 1 { "Tutup semua jendela" } else { "Tutup jendela" }, true);
        }
        // Without this the menu stays open when the user clicks elsewhere (TrackPopupMenu quirk).
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_BOTTOMALIGN, p.x, p.y, 0, hwnd, None).0 as usize;
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu); // also destroys the submenu
        cmd
    };
    with_dock(|d| {
        d.menu_open = false;
        d.left_at = None;
    });
    match cmd {
        0 => {}
        CMD_NEW => start_launch(item),
        CMD_CLOSE => item.windows.iter().for_each(|h| {
            apps::close(*h);
        }),
        CMD_PIN => {
            with_dock(|d| {
                if pinned {
                    d.pins.retain(|p| p.app_id != item.app_id);
                } else {
                    let exe = exe_of(item, &d.windows).unwrap_or_default();
                    let pin = Pin { app_id: item.app_id.clone(), path: apps::launch_target(item), name: name.clone(), target: exe };
                    d.pins.push(pin);
                }
                save_pins(d);
            });
            refresh_items(hwnd);
        }
        c if (CMD_RECENT..CMD_RECENT + recent.len()).contains(&c) => apps::open_path(&recent[c - CMD_RECENT].1),
        c if (CMD_WINDOW..CMD_WINDOW + item.windows.len()).contains(&c) => apps::focus(item.windows[c - CMD_WINDOW]),
        _ => {}
    }
}

/// The Recycle Bin's right-click menu: open, or empty it (Windows asks to confirm). Modal: no borrow held.
fn trash_menu(hwnd: HWND) {
    if with_dock(|d| d.menu_open = true).is_none() {
        return;
    }
    let full = TRASH.load(Ordering::Relaxed) == TRASH_FULL;
    let p = cursor();
    // SAFETY: a menu we create, show modally on our own window, and destroy.
    let cmd = unsafe {
        match CreatePopupMenu() {
            Ok(menu) => {
                append(menu, 0, TRASH_NAME, false);
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                append(menu, CMD_TRASH_OPEN, "Buka", true);
                append(menu, CMD_TRASH_EMPTY, "Kosongkan Tong Sampah…", full);
                // Without this the menu stays open when the user clicks elsewhere (TrackPopupMenu quirk).
                let _ = SetForegroundWindow(hwnd);
                let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_BOTTOMALIGN, p.x, p.y, 0, hwnd, None).0 as usize;
                let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
                let _ = DestroyMenu(menu);
                cmd
            }
            Err(_) => 0,
        }
    };
    match cmd {
        CMD_TRASH_OPEN => apps::open_path(RECYCLE_BIN),
        CMD_TRASH_EMPTY => {
            // Windows' own confirmation and progress, on a thread of its own: deleting a big bin
            // must not freeze the bar and dock, which share this thread.
            let spawned = std::thread::Builder::new().name("empty-trash".into()).spawn(|| {
                // SAFETY: a null root empties every drive's bin; unowned dialogs, nothing borrowed.
                if unsafe { SHEmptyRecycleBinW(HWND::default(), PCWSTR::null(), 0) }.is_ok() {
                    set_trash(Some(false));
                }
            });
            if let Err(e) = spawned {
                island_core::log::write(&format!("dock: emptying the Recycle Bin failed to start: {e}"));
            }
        }
        _ => {}
    }
    with_dock(|d| {
        d.menu_open = false;
        d.left_at = None;
    });
}

fn rescale(hwnd: HWND) {
    let scale = primary_scale();
    let monitor = scene::primary_rect();
    with_dock(|d| {
        if d.scale != scale {
            d.icons.clear();
        }
        (d.scale, d.monitor) = (scale, monitor);
        d.dirty = true;
        render(hwnd, d);
    });
}

extern "system" fn on_window_event(_: HWINEVENTHOOK, _: u32, hwnd: HWND, object: i32, child: i32, _: u32, _: u32) {
    if object != OBJID_WINDOW.0 || child != 0 || hwnd.is_invalid() {
        return;
    }
    let notify = HWND(NOTIFY.load(Ordering::Relaxed) as *mut _);
    // SAFETY: posts a plain message to our own dock window.
    let _ = unsafe { PostMessageW(notify, MSG_WINDOWS_CHANGED, WPARAM(0), LPARAM(0)) };
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    std::panic::catch_unwind(|| handle(hwnd, msg, wparam, lparam)).unwrap_or_else(|_| {
        // SAFETY: ends this thread's message loop with the panic code (the taskbar gets restored).
        unsafe { PostQuitMessage(crate::bar_window::PANIC_EXIT_CODE) };
        LRESULT(0)
    })
}

fn handle(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER if wparam.0 == TICK_TIMER => tick(hwnd),
        WM_TIMER if wparam.0 == ITEMS_TIMER => refresh_items(hwnd),
        WM_TIMER if wparam.0 == DEBOUNCE_TIMER => {
            // SAFETY: the debounce timer is one-shot.
            let _ = unsafe { KillTimer(hwnd, DEBOUNCE_TIMER) };
            refresh_items(hwnd);
        }
        MSG_WINDOWS_CHANGED => {
            // Windows open, close and retitle in bursts: refresh once things settle.
            // SAFETY: (re)arms a timer on our own window.
            unsafe { SetTimer(hwnd, DEBOUNCE_TIMER, DEBOUNCE_MS, None) };
        }
        MSG_RESCALE => rescale(hwnd),
        MSG_TRASH => {
            with_dock(|d| {
                d.dirty = true;
                if d.shown > 0.0 {
                    render(hwnd, d);
                }
            });
        }
        WM_DPICHANGED | WM_DISPLAYCHANGE => {
            // SAFETY: posts a plain message to our own window (handled from the loop, not nested).
            let _ = unsafe { PostMessageW(hwnd, MSG_RESCALE, WPARAM(0), LPARAM(0)) };
        }
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONUP | WM_MBUTTONUP | WM_RBUTTONUP => {
            click(hwnd, ((lparam.0 & 0xFFFF) as i16 as i32, ((lparam.0 >> 16) & 0xFFFF) as i16 as i32), msg)
        }
        // SAFETY: default handling with the arguments we were given.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}

/// Creates the dock on this thread (the bar's message loop drives it). `state_dir` holds dock.json.
pub fn create(state_dir: &std::path::Path, settings: &Settings) -> windows::core::Result<HWND> {
    let canvas = Canvas::new()?;
    let pins_path = Pins::file(state_dir);
    let pins = Pins::load(&pins_path).unwrap_or_else(|| {
        // First start: take over the taskbar's pins.
        let pins = apps::import_taskbar_pins();
        let _ = Pins::save(&pins_path, &pins);
        pins
    });
    // SAFETY: class registration and window creation on this thread with static strings and a
    // wndproc that lives for the whole program.
    let hwnd = unsafe {
        let instance = GetModuleHandleW(PCWSTR::null())?;
        let class = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance.into(), lpszClassName: w!("KipShellDock"), hCursor: crate::scene::arrow_cursor(), ..Default::default() };
        RegisterClassW(&class);
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("KipShellDock"),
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
        )?
    };
    let scale = primary_scale();
    let (icon, max_scale) = settings.dock_sizes();
    DOCK.with(|d| {
        *d.borrow_mut() = Some(Dock {
            canvas,
            icons: Icons::default(),
            names: HashMap::new(),
            scale,
            monitor: scene::primary_rect(),
            edge: settings.dock_edge,
            hide: settings.dock_hide,
            icon,
            max_scale,
            m: metrics(icon, dock_radius(icon)),
            pins_path,
            pins,
            windows: Vec::new(),
            items: Vec::new(),
            order: Vec::new(),
            scales: Vec::new(),
            shown: 0.0,
            slide: None,
            want_shown: false,
            left_at: None,
            bounces: HashMap::new(),
            launching: None,
            keep_until: None,
            menu_open: false,
            label_item: None,
            label: Tween::rest(0.0),
            label_off: false,
            last_tick: Instant::now(),
            interval: 0,
            dirty: true,
        })
    });
    NOTIFY.store(hwnd.0 as isize, Ordering::Relaxed);
    // SAFETY: an out-of-context hook with a static callback, and timers on our own window.
    unsafe {
        // DESTROY, SHOW and HIDE are consecutive event ids: one range.
        let hook = SetWinEventHook(
            EVENT_OBJECT_DESTROY,
            EVENT_OBJECT_HIDE,
            None,
            Some(on_window_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        let names = SetWinEventHook(
            EVENT_OBJECT_NAMECHANGE,
            EVENT_OBJECT_NAMECHANGE,
            None,
            Some(on_window_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        HOOKS.with(|h| *h.borrow_mut() = vec![hook, names]);
        SetTimer(hwnd, ITEMS_TIMER, ITEMS_MS, None);
    }
    refresh_items(hwnd);
    watch_trash();
    with_dock(|d| set_interval(hwnd, d, SLOW_MS));
    Ok(hwnd)
}

/// New dock settings from the Settings window: re-laid out at once, parked until the next reveal.
pub fn apply_settings(s: &Settings) {
    let (icon, max_scale) = s.dock_sizes();
    let hwnd = HWND(NOTIFY.load(Ordering::Relaxed) as *mut _);
    with_dock(|d| {
        // A new hide mode takes effect on the next tick (it shows or hides the dock as needed).
        d.hide = s.dock_hide;
        if (d.edge, d.icon, d.max_scale) == (s.dock_edge, icon, max_scale) {
            // Glass may have changed: the next frame draws the shelf the new way.
            d.dirty = true;
            render(hwnd, d);
            return;
        }
        (d.edge, d.icon, d.max_scale) = (s.dock_edge, icon, max_scale);
        d.m = metrics(icon, dock_radius(icon));
        d.icons.clear();
        d.scales.iter_mut().for_each(|v| *v = 1.0);
        (d.shown, d.slide, d.want_shown, d.left_at, d.label_item) = (0.0, None, false, None, None);
        render(hwnd, d);
    });
}

/// Keeps the dock shown for `for_ms` whatever the cursor and windows do (previews, without moving the cursor).
#[doc(hidden)]
pub fn hold_open(for_ms: u64) {
    with_dock(|d| {
        d.want_shown = true;
        d.keep_until = Some(Instant::now() + Duration::from_millis(for_ms));
    });
}

/// Closes the dock (before the process exits).
pub fn destroy(hwnd: HWND) {
    for hook in HOOKS.with(|h| std::mem::take(&mut *h.borrow_mut())) {
        // SAFETY: removes a hook we installed.
        let _ = unsafe { UnhookWinEvent(hook) };
    }
    // SAFETY: destroys our own window on its own thread.
    let _ = unsafe { DestroyWindow(hwnd) };
    DOCK.with(|d| d.borrow_mut().take());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads this machine's Recycle Bin the way the watcher thread does (prints, asserts nothing about its content).
    #[test]
    #[ignore = "reads the real Recycle Bin"]
    fn trash_probe() {
        // SAFETY: COM for this test thread, as the watcher sets it up.
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
        let t = Instant::now();
        let mut q = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
        // SAFETY: as in trash_has_items.
        let r = unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut q) };
        println!("TRASHPROBE size_of={} result={r:?} items={} in {:?} -> {:?}", std::mem::size_of::<SHQUERYRBINFO>(), q.i64NumItems, t.elapsed(), trash_has_items());
    }
}
