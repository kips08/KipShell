//! The dock: pinned and running apps along the bottom of the primary monitor, magnifying under
//! the cursor, bouncing while an app starts, hidden until the cursor touches the bottom edge.
//! Same rules as the bar: no borrow is held across anything that can pump messages.

use crate::{apps, power};
use crate::canvas::{Canvas, Font};
use crate::icons::Icons;
use crate::scene;
use island_core::bar::Rgb;
use island_core::dock::{self, bounce, follow, hit, label_box, layout, magnify, metrics, DockMetrics};
use island_core::motion::{ease_out_cubic, linear, Tween, HOVER_FADE};
use island_core::dock_model::{items, keep_order, on_click, ClickAction, Item, Pin, Pins, Window};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow, GetCursorPos,
    GetForegroundWindow, KillTimer, PostMessageW, PostQuitMessage, RegisterClassW, SetForegroundWindow, SetTimer,
    TrackPopupMenu, EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, EVENT_OBJECT_NAMECHANGE, HMENU,
    MA_NOACTIVATE, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, OBJID_WINDOW, TPM_BOTTOMALIGN, TPM_NONOTIFY,
    TPM_RETURNCMD, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP, WM_DISPLAYCHANGE, WM_DPICHANGED,
    WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEACTIVATE, WM_NULL, WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

pub const CLASS_NAME: &str = "IslandDockDock";
/// The Start button: always the first icon, not an app.
const START_ID: &str = "::start";
const START_BLUE: Rgb = Rgb(0, 120, 212);

// The user's dock settings (mod defaults), in DIP; durations already at animation speed 125%.
const ICON: f32 = 32.0;
const GAP: f32 = 8.0;
const BOTTOM_GAP: f32 = 2.0;
const CORNER: f32 = 22.0;
const MAX_SCALE: f32 = 1.7;
const RANGE: f32 = 150.0;
const BOUNCE_ROOM: f32 = 0.55;
const SHELF: Rgb = Rgb(30, 30, 36);
const SHELF_ALPHA: f32 = 0.5;
const BORDER_ALPHA: f32 = 0x21 as f32 / 255.0;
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
const LAUNCH_GROUPS: u32 = 4;
const LAUNCH_WAIT: Duration = Duration::from_secs(6);
const KEEP_OPEN_ON_LAUNCH: Duration = Duration::from_millis(1500);

const TICK_TIMER: usize = 1;
const FAST_MS: u32 = 15;
const SLOW_MS: u32 = 100;
/// Cursor this close (px) to the bottom: poll fast so the reveal feels instant.
const NEAR_BOTTOM_PX: i32 = 300;
const ITEMS_TIMER: usize = 2;
const ITEMS_MS: u32 = 2000;
const DEBOUNCE_TIMER: usize = 3;
const DEBOUNCE_MS: u32 = 200;
const MSG_WINDOWS_CHANGED: u32 = WM_APP + 20;
const MSG_RESCALE: u32 = WM_APP + 21;
const OFFSCREEN: i32 = -32000;

const CMD_WINDOW: usize = 1000;
const CMD_RECENT: usize = 2000;
const CMD_PIN: usize = 3000;
const CMD_CLOSE: usize = 3001;
const CMD_NEW: usize = 3002;

struct Bounce {
    start: Instant,
    groups: u32,
}

struct Dock {
    canvas: Canvas,
    icons: Icons,
    scale: f32,
    monitor: RECT,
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

fn with_dock<T>(f: impl FnOnce(&mut Dock) -> T) -> Option<T> {
    DOCK.with(|d| d.try_borrow_mut().ok()?.as_mut().map(f))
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

/// Window height in DIP: room for the shelf, a fully magnified, bouncing icon and the name label.
fn window_dip(m: &DockMetrics) -> f32 {
    (BOTTOM_GAP + m.pad_bottom + m.dot_room + ICON * (MAX_SCALE + BOUNCE_ROOM) + 4.0 + LABEL_H + LABEL_GAP).ceil()
}

/// Geometry of one frame, in DIP within the window.
struct Frame {
    rest: Vec<f32>,
    centers: Vec<f32>,
    shelf: (f32, f32, f32, f32),
    icon_bottom: f32,
}

fn frame(d: &Dock) -> Frame {
    let width = (d.monitor.right - d.monitor.left) as f32 / d.scale;
    let height = window_dip(&d.m);
    let n = d.items.len() as f32;
    let row = n * ICON + (n - 1.0).max(0.0) * GAP;
    let left = (width - row) / 2.0;
    let rest: Vec<f32> = (0..d.items.len()).map(|i| left + ICON / 2.0 + i as f32 * (ICON + GAP)).collect();
    let centers = layout(&rest, ICON, &d.scales);
    let extra: f32 = d.scales.iter().map(|s| ICON * (s - 1.0)).sum();
    let bottom = height - BOTTOM_GAP;
    let top = bottom - d.m.height;
    let shelf = (left - d.m.pad_side - extra / 2.0, top, left + row + d.m.pad_side + extra / 2.0, bottom);
    Frame { rest, centers, shelf, icon_bottom: top + d.m.pad_top + ICON }
}

fn item_name(item: &Item, windows: &[Window]) -> String {
    if let Some(pin) = &item.pin {
        return pin.name.clone();
    }
    let exe = item.windows.first().and_then(|h| windows.iter().find(|w| w.hwnd == *h)).map(|w| w.exe.as_str()).unwrap_or("");
    let file = exe.rsplit('\\').next().unwrap_or(exe);
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    if stem.is_empty() { item.app_id.clone() } else { stem.to_owned() }
}

fn exe_of(item: &Item, windows: &[Window]) -> Option<String> {
    item.windows.first().and_then(|h| windows.iter().find(|w| w.hwnd == *h)).map(|w| w.exe.clone())
}

fn render(hwnd: HWND, d: &mut Dock) {
    let s = d.scale;
    let width = d.monitor.right - d.monitor.left;
    let height = (window_dip(&d.m) * s).ceil() as i32;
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
    let px = |r: (f32, f32, f32, f32)| (r.0 * s, r.1 * s, r.2 * s, r.3 * s);
    d.canvas.rounded(px(f.shelf), d.m.radius * s, SHELF, SHELF_ALPHA, Some((Rgb(255, 255, 255), BORDER_ALPHA)));
    // SAFETY: reads the foreground window handle.
    let front = unsafe { GetForegroundWindow() }.0 as isize;
    let now = Instant::now();
    let icon_px = (ICON * MAX_SCALE * s).round() as u32;
    for (i, item) in d.items.iter().enumerate() {
        let size = ICON * d.scales[i];
        let lift = d.bounces.get(&item.app_id).and_then(|b| bounce((now - b.start).as_secs_f32(), b.groups)).unwrap_or(0.0);
        let bottom = f.icon_bottom - lift * ICON * BOUNCE_ROOM;
        let rect = (f.centers[i] - size / 2.0, bottom - size, f.centers[i] + size / 2.0, bottom);
        if item.app_id == START_ID {
            let logo = size * 0.62;
            let (x, y) = ((f.centers[i] - logo / 2.0) * s, (bottom - size / 2.0 - logo / 2.0) * s);
            d.canvas.windows_logo_at(x.round(), y.round(), (logo * s).round(), START_BLUE, 1.0);
            continue;
        }
        let exe = exe_of(item, &d.windows);
        let sources = apps::icon_sources(item, exe.as_deref());
        match d.icons.for_app(&d.canvas, &item.app_id, &sources, icon_px).cloned() {
            Some(bitmap) => d.canvas.image(&bitmap, px(rect), 1.0),
            None => {
                // A broken shortcut or an app without an icon: a grey tile with its first letter.
                d.canvas.rounded(px(rect), size * 0.22 * s, Rgb(110, 110, 120), 1.0, None);
                let letter: String = item_name(item, &d.windows).chars().take(1).collect::<String>().to_uppercase();
                d.canvas.centered(&letter, Font::Text, px(rect), Rgb(255, 255, 255), 0.95);
            }
        }
        if !item.windows.is_empty() {
            let alpha = if item.windows.contains(&front) { 0.95 } else { 0.5 };
            let center = (f.centers[i] * s, (f.icon_bottom + DOT_GAP + DOT / 2.0) * s);
            d.canvas.circle(center, DOT / 2.0 * s, Rgb(255, 255, 255), alpha);
        }
    }
    // The hovered icon's name, above it (follows the magnified icon).
    let alpha = d.label.value(now);
    if let (Some(i), true) = (d.label_item.filter(|&i| i < d.items.len()), alpha > 0.001) {
        let name = item_name(&d.items[i], &d.windows);
        let text_w = d.canvas.measure(&name, Font::Text) / s;
        let top = f.icon_bottom - ICON * d.scales[i];
        let r = label_box(f.centers[i], top, text_w, width as f32 / s, LABEL_PAD, LABEL_H, LABEL_GAP);
        d.canvas.rounded(px(r), 6.0 * s, SHELF, 0.85 * alpha, Some((Rgb(255, 255, 255), BORDER_ALPHA * alpha)));
        d.canvas.centered(&name, Font::Text, px(r), Rgb(255, 255, 255), 0.95 * alpha);
    }
    // Slide: fully shown sits at the bottom; hidden is one window-height lower.
    let y = d.monitor.bottom - height + ((1.0 - d.shown) * height as f32).round() as i32;
    if d.canvas.present(hwnd, d.monitor.left, y, 1.0).is_err() {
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

/// Cursor in window DIP, if over the shelf or its magnified icons.
fn over_dock(d: &Dock, f: &Frame, p: POINT) -> Option<(f32, f32)> {
    let height = window_dip(&d.m);
    let x = (p.x - d.monitor.left) as f32 / d.scale;
    let y = height - (d.monitor.bottom - p.y) as f32 / d.scale;
    let top = f.icon_bottom - ICON * MAX_SCALE;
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
        let x = (p.x - d.monitor.left) as f32 / d.scale;
        let at_edge = p.y >= d.monitor.bottom - (TRIGGER * d.scale).ceil() as i32 && p.y <= d.monitor.bottom;
        !d.want_shown && at_edge && x >= f.shelf.0 - TRIGGER_SIDE && x <= f.shelf.2 + TRIGGER_SIDE
    });
    let Some(wants_reveal) = fullscreen_check else { return };
    // Read outside the borrow: the fullscreen check walks other apps' windows.
    let reveal = wants_reveal && !scene::fullscreen_now();
    with_dock(|d| {
        let now = Instant::now();
        let dt = (now - d.last_tick).as_secs_f32().min(0.1);
        d.last_tick = now;
        let f = frame(d);
        let over = over_dock(d, &f, p);
        if reveal {
            d.want_shown = true;
        }
        if over.is_some() {
            d.left_at = None;
        } else if d.want_shown && d.left_at.is_none() {
            d.left_at = Some(now);
        }
        // Launch tracking: stop bouncing once the app has a window, keep the dock open a moment.
        if let Some((id, since)) = d.launching.clone() {
            let has_window = d.items.iter().any(|i| i.app_id == id && !i.windows.is_empty());
            if has_window || now - since > LAUNCH_WAIT {
                if let Some(b) = d.bounces.get_mut(&id) {
                    let done = ((now - b.start).as_secs_f32() / dock::BOUNCE_GROUP_SECONDS).ceil() as u32;
                    b.groups = done.clamp(1, b.groups);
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
        let targets = magnify(&f.rest, over.map(|o| o.0), MAX_SCALE, RANGE);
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
        let hovered = over.and_then(|o| hit(&f.centers, &d.scales, ICON, o.0)).filter(|_| !d.label_off && !d.menu_open);
        let before = d.label_item;
        if hovered.is_some() {
            d.label_item = hovered;
        }
        d.label.to(if hovered.is_some() { 1.0 } else { 0.0 }, HOVER_FADE, linear, now);
        if d.label_item != before || !d.label.done(now) {
            d.dirty = true;
        }
        d.bounces.retain(|_, b| bounce((now - b.start).as_secs_f32(), b.groups).is_some());
        if !d.bounces.is_empty() {
            d.dirty = true;
        }
        if d.dirty {
            d.dirty = false;
            render(hwnd, d);
        }
        let busy = d.slide.is_some() || !d.bounces.is_empty() || d.shown > 0.0;
        let near = d.monitor.bottom - p.y <= NEAR_BOTTOM_PX;
        set_interval(hwnd, d, if busy || near { FAST_MS } else { SLOW_MS });
    });
}

fn refresh_items(hwnd: HWND) {
    let windows = apps::windows();
    with_dock(|d| {
        let mut list = keep_order(&mut d.order, items(&d.pins, &windows));
        list.insert(0, Item { app_id: START_ID.into(), pin: None, windows: Vec::new() });
        if list != d.items || windows != d.windows {
            let keep: Vec<String> = list.iter().map(|i| i.app_id.clone()).collect();
            d.icons.retain(|k| keep.iter().any(|id| id == k));
            d.scales.resize(list.len(), 1.0);
            d.items = list;
            d.windows = windows;
            d.dirty = true;
            if d.shown > 0.0 {
                render(hwnd, d);
            }
        }
    });
}

fn save_pins(d: &Dock) {
    if let Err(e) = Pins::save(&d.pins_path, &d.pins) {
        eprintln!("dock: saving pins failed: {e}");
    }
}

fn click(hwnd: HWND, x_px: i32, button: u32) {
    let picked = with_dock(|d| {
        d.label_off = true;
        let f = frame(d);
        let x = x_px as f32 / d.scale;
        // The icon's top centre on screen: where the window list hangs from.
        hit(&f.centers, &d.scales, ICON, x).map(|i| {
            let height = window_dip(&d.m);
            let top = f.icon_bottom - ICON * d.scales[i];
            let at = POINT {
                x: d.monitor.left + (f.centers[i] * d.scale).round() as i32,
                y: d.monitor.bottom - ((height - top + 6.0) * d.scale).round() as i32,
            };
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
            d.bounces.insert(item.app_id.clone(), Bounce { start: Instant::now(), groups: LAUNCH_GROUPS });
            d.launching = Some((item.app_id.clone(), Instant::now()));
        } else {
            d.bounces.insert(item.app_id.clone(), Bounce { start: Instant::now(), groups: 1 });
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
        (titles, d.pins.iter().any(|p| p.app_id == item.app_id), item_name(item, &d.windows))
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
        CMD_CLOSE => item.windows.iter().for_each(|h| apps::close(*h)),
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
        WM_DPICHANGED | WM_DISPLAYCHANGE => {
            // SAFETY: posts a plain message to our own window (handled from the loop, not nested).
            let _ = unsafe { PostMessageW(hwnd, MSG_RESCALE, WPARAM(0), LPARAM(0)) };
        }
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONUP | WM_MBUTTONUP | WM_RBUTTONUP => click(hwnd, (lparam.0 & 0xFFFF) as i16 as i32, msg),
        // SAFETY: default handling with the arguments we were given.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}

/// Creates the dock on this thread (the bar's message loop drives it). `state_dir` holds dock.json.
pub fn create(state_dir: &std::path::Path) -> windows::core::Result<HWND> {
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
        let class = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance.into(), lpszClassName: w!("IslandDockDock"), hCursor: crate::scene::arrow_cursor(), ..Default::default() };
        RegisterClassW(&class);
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("IslandDockDock"),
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
        )?
    };
    let scale = primary_scale();
    DOCK.with(|d| {
        *d.borrow_mut() = Some(Dock {
            canvas,
            icons: Icons::default(),
            scale,
            monitor: scene::primary_rect(),
            m: metrics(ICON, CORNER),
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
    with_dock(|d| set_interval(hwnd, d, SLOW_MS));
    Ok(hwnd)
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
