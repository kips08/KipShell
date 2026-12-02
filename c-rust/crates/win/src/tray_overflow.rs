//! The tray icons' grid under the bar's arrow (like Windows' overflow): every icon, the pinned
//! ones marked. Click an icon for its app, right-click for its menu, click the corner dot to pin
//! or unpin it (pinned icons sit on the bar). Closes when it loses focus, except to a right-clicked
//! icon's menu: it stays while the menu is up and closes once something else takes over.

use crate::canvas::{Canvas, Font};
use crate::icons::Icons;
use crate::tray_host;
use island_core::bar::Rgb;
use island_core::tray_protocol::TrayIconData;
use std::cell::RefCell;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, FindWindowExW, GetForegroundWindow, GetGUIThreadInfo, GetWindowLongW, IsWindowVisible, KillTimer,
    PostQuitMessage, RegisterClassW, SetForegroundWindow, SetTimer, ShowWindow, GWL_EXSTYLE, SW_HIDE, SW_SHOWNA, WA_INACTIVE,
    WM_ACTIVATE, WM_LBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP, GUITHREADINFO, GUI_INMENUMODE, GUI_POPUPMENUMODE,
};

/// Not exported by the windows crate without the UI_Controls feature.
const WM_MOUSELEAVE: u32 = 0x02A3;
const COLUMNS: usize = 5;
const CELL: f32 = 40.0;
const ICON: f32 = 20.0;
const PAD: f32 = 8.0;
const FOOTER: f32 = 26.0;
const RADIUS: f32 = 10.0;
const DOT: f32 = 4.0;
const PANEL: Rgb = Rgb(32, 32, 38);
const ACCENT: Rgb = Rgb(76, 160, 255);
const HINT: &str = "Klik titik untuk pin ke bar";
/// After a right-click the grid stays up while the icon's menu is, polled this often; the menu
/// gets this long to appear before a missing one counts as closed.
const WATCH_TIMER: usize = 1;
const WATCH_MS: u32 = 100;
const GRACE_MS: u32 = 700;

/// The foreground window while the grid watches an icon's menu.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Front {
    Grid,
    /// The icon's app, through a hidden window (where focus falls after Esc on its menu).
    OwnerHidden,
    /// The icon's app, through a topmost or tool window: its own menu.
    OwnerPopup,
    Other,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Next {
    Wait,
    /// The menu closed without opening anything: the grid takes the focus back.
    Refocus,
    Hide,
    /// The grid has the focus again: watching ends.
    Back,
}

struct Watch {
    fg: Front,
    /// A Win32 menu (#32768) is on screen.
    menu_up: bool,
    /// Since the right-click.
    ms: u32,
    /// The foreground window is the one that was in front while the menu was up.
    menu_front: bool,
}

fn after_menu(w: Watch) -> Next {
    match w.fg {
        // Measured: 100 ms after the click the app had yet to take the focus.
        Front::Grid if w.ms < GRACE_MS => Next::Wait,
        Front::Grid => Next::Back,
        _ if w.menu_up => Next::Wait,
        Front::OwnerPopup => Next::Wait,
        _ if w.ms < GRACE_MS => Next::Wait,
        Front::OwnerHidden => Next::Refocus,
        Front::Other if w.menu_front => Next::Refocus,
        Front::Other => Next::Hide,
    }
}

/// One icon in the grid: its data, its key and whether it is pinned.
#[derive(Clone)]
pub struct Entry {
    pub icon: TrayIconData,
    pub key: String,
    pub pinned: bool,
}

struct Overflow {
    hwnd: HWND,
    canvas: Canvas,
    icons: Icons,
    entries: Vec<Entry>,
    scale: f32,
    /// Top-right corner the panel hangs from (screen px).
    anchor: (i32, i32),
    hover: Option<usize>,
    shown: bool,
    on_pin: fn(&str),
    /// Watching a right-clicked icon's menu: its app's process and when.
    menu: Option<(u32, std::time::Instant)>,
    /// The foreground window while that menu was up.
    menu_fg: HWND,
}

thread_local! {
    static OVERFLOW: RefCell<Option<Overflow>> = const { RefCell::new(None) };
}

fn with<T>(f: impl FnOnce(&mut Overflow) -> T) -> Option<T> {
    OVERFLOW.with(|o| o.try_borrow_mut().ok()?.as_mut().map(f))
}

fn size(n: usize, scale: f32) -> (i32, i32) {
    let cols = n.clamp(1, COLUMNS);
    let rows = n.div_ceil(COLUMNS).max(1);
    (((cols as f32 * CELL + 2.0 * PAD) * scale).ceil() as i32, ((rows as f32 * CELL + 2.0 * PAD + FOOTER) * scale).ceil() as i32)
}

/// Cell rect (DIP) of entry `i`.
fn cell(i: usize) -> (f32, f32, f32, f32) {
    let (col, row) = ((i % COLUMNS) as f32, (i / COLUMNS) as f32);
    let (x, y) = (PAD + col * CELL, PAD + row * CELL);
    (x, y, x + CELL, y + CELL)
}

/// The pin dot's spot in a cell (DIP), top-right corner.
fn dot_center(c: (f32, f32, f32, f32)) -> (f32, f32) {
    (c.2 - 8.0, c.1 + 8.0)
}

fn render(o: &mut Overflow) {
    let s = o.scale;
    let (w, h) = size(o.entries.len(), s);
    if o.canvas.begin(w, h, s).is_err() {
        return;
    }
    o.canvas.rounded((0.0, 0.0, w as f32, h as f32), RADIUS * s, PANEL, 1.0, Some((Rgb(255, 255, 255), 0.13)));
    for i in 0..o.entries.len() {
        let c = cell(i);
        if o.hover == Some(i) {
            o.canvas.rounded((c.0 * s + 2.0, c.1 * s + 2.0, c.2 * s - 2.0, c.3 * s - 2.0), 6.0 * s, Rgb(255, 255, 255), 0.10, None);
        }
        let (ix, iy) = (((c.0 + (CELL - ICON) / 2.0) * s).round(), ((c.1 + (CELL - ICON) / 2.0) * s).round());
        let px = (ICON * s).round();
        if let Some(bitmap) = o.icons.for_hicon(&o.canvas, o.entries[i].icon.hicon as isize).cloned() {
            o.canvas.image(&bitmap, (ix, iy, ix + px, iy + px), 1.0);
        }
        let d = dot_center(c);
        if o.entries[i].pinned {
            o.canvas.circle((d.0 * s, d.1 * s), DOT * s, ACCENT, 1.0);
        } else if o.hover == Some(i) {
            o.canvas.circle((d.0 * s, d.1 * s), DOT * s, Rgb(255, 255, 255), 0.45);
        }
    }
    let footer = match o.hover {
        Some(i) => o.entries[i].icon.tip.lines().next().unwrap_or("").to_owned(),
        None => HINT.to_owned(),
    };
    let top = h as f32 - FOOTER * s - PAD * s / 2.0;
    o.canvas.centered(&footer, Font::Text, (PAD * s, top, w as f32 - PAD * s, top + FOOTER * s), Rgb(255, 255, 255), 0.8);
    let (x, y) = (o.anchor.0 - w, o.anchor.1);
    let _ = o.canvas.present(o.hwnd, x, y, 1.0);
}

/// Which entry is under (x, y) in window px, and whether the point is on its pin dot.
fn hit(o: &Overflow, x: f32, y: f32) -> Option<(usize, bool)> {
    let (x, y) = (x / o.scale, y / o.scale);
    (0..o.entries.len()).find_map(|i| {
        let c = cell(i);
        if x < c.0 || x >= c.2 || y < c.1 || y >= c.3 {
            return None;
        }
        let d = dot_center(c);
        Some((i, (x - d.0).abs() <= DOT + 4.0 && (y - d.1).abs() <= DOT + 4.0))
    })
}

fn hide(o: &mut Overflow) {
    o.shown = false;
    o.hover = None;
    stop_watch(o);
    // SAFETY: hides our own window.
    let _ = unsafe { ShowWindow(o.hwnd, SW_HIDE) };
}

fn stop_watch(o: &mut Overflow) {
    if o.menu.take().is_some() {
        // SAFETY: stops our own window's timer.
        let _ = unsafe { KillTimer(o.hwnd, WATCH_TIMER) };
    }
}

/// A menu is up: the foreground thread is in menu mode, or a Win32 menu window shows.
fn menu_up() -> bool {
    let mut info = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    // SAFETY: reads the foreground thread's GUI state into a local.
    if unsafe { GetGUIThreadInfo(0, &mut info) }.is_ok() && (info.flags.0 & (GUI_INMENUMODE.0 | GUI_POPUPMENUMODE.0) != 0 || !info.hwndMenuOwner.is_invalid()) {
        return true;
    }
    menu_window()
}

/// Any Win32 menu window on screen (a hidden #32768 window always exists).
fn menu_window() -> bool {
    let mut after = HWND::default();
    // SAFETY: walks top-level windows of the menu class; handles are only read.
    unsafe {
        while let Ok(h) = FindWindowExW(HWND::default(), after, w!("#32768"), PCWSTR::null()) {
            if h.is_invalid() {
                break;
            }
            if IsWindowVisible(h).as_bool() {
                return true;
            }
            after = h;
        }
    }
    false
}

fn front(o: &Overflow, owner: u32) -> Front {
    // SAFETY: reads the foreground window's state.
    unsafe {
        let fg = GetForegroundWindow();
        if fg == o.hwnd {
            return Front::Grid;
        }
        // No foreground at all happens between the click and the menu: count it as the app's.
        if fg.is_invalid() || (crate::scene::window_pid(fg) == owner && !IsWindowVisible(fg).as_bool()) {
            return Front::OwnerHidden;
        }
        let ex = GetWindowLongW(fg, GWL_EXSTYLE) as u32;
        if crate::scene::window_pid(fg) == owner && ex & (WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0) != 0 {
            return Front::OwnerPopup;
        }
    }
    Front::Other
}

fn watch_tick(o: &mut Overflow) {
    let Some((owner, since)) = o.menu else { return };
    let ms = since.elapsed().as_millis().min(u32::MAX as u128) as u32;
    let (fg, menu_up) = (front(o, owner), menu_up());
    // SAFETY: reads the foreground window handle.
    let fg_hwnd = unsafe { GetForegroundWindow() };
    if menu_up {
        o.menu_fg = fg_hwnd;
    }
    let menu_front = !o.menu_fg.is_invalid() && o.menu_fg == fg_hwnd;
    let next = after_menu(Watch { fg, menu_up, ms, menu_front });
    #[cfg(not(test))]
    if next != Next::Wait {
        island_core::log::write(&format!("tray: menu watch {next:?} after {ms} ms (front {fg:?})"));
    }
    match next {
        Next::Wait => {}
        Next::Back => stop_watch(o),
        Next::Refocus => {
            stop_watch(o);
            // SAFETY: gives our own window the focus back, so a click elsewhere closes it again.
            let _ = unsafe { SetForegroundWindow(o.hwnd) };
        }
        Next::Hide => hide(o),
    }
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

fn handle(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        // The icon's menu takes the focus: the watch decides when the grid goes.
        WM_ACTIVATE if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE => {
            with(|o| {
                if o.menu.is_none() {
                    hide(o);
                }
            });
        }
        WM_TIMER if wparam.0 == WATCH_TIMER => {
            with(watch_tick);
        }
        WM_MOUSEMOVE => {
            let (x, y) = point(lparam);
            with(|o| {
                let hover = hit(o, x, y).map(|(i, _)| i);
                if hover != o.hover {
                    o.hover = hover;
                    render(o);
                }
            });
            let mut track = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            // SAFETY: asks for WM_MOUSELEAVE on our own window.
            let _ = unsafe { TrackMouseEvent(&mut track) };
        }
        WM_MOUSELEAVE => {
            with(|o| {
                o.hover = None;
                render(o);
            });
        }
        WM_LBUTTONUP | WM_RBUTTONUP => {
            let (x, y) = point(lparam);
            let picked = with(|o| hit(o, x, y).map(|(i, on_dot)| (o.entries[i].clone(), on_dot, o.on_pin)));
            match picked.flatten() {
                Some((entry, true, on_pin)) if msg == WM_LBUTTONUP => {
                    // No borrow held: the bar updates its pins and calls `update` back.
                    on_pin(&entry.key);
                }
                Some((entry, _, _)) if msg == WM_RBUTTONUP => {
                    // Like Windows' overflow: the grid stays while the icon's menu is up.
                    with(|o| {
                        let owner = crate::scene::window_pid(HWND(entry.icon.hwnd as usize as _));
                        o.menu = Some((owner, std::time::Instant::now()));
                        o.menu_fg = HWND::default();
                        o.hover = None;
                        render(o);
                        // SAFETY: a timer on our own window.
                        unsafe { SetTimer(o.hwnd, WATCH_TIMER, WATCH_MS, None) };
                    });
                    #[cfg(not(test))]
                    island_core::log::write(&format!("tray: right-click, icon version {}", entry.icon.version));
                    tray_host::send_click(&entry.icon, true);
                }
                Some((entry, _, _)) => {
                    with(hide);
                    tray_host::send_click(&entry.icon, false);
                }
                None => {}
            }
        }
        // SAFETY: default handling with the arguments we were given.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}

fn create(on_pin: fn(&str)) -> windows::core::Result<()> {
    let canvas = Canvas::new()?;
    // SAFETY: class registration and window creation on this thread with static strings.
    let hwnd = unsafe {
        let instance = GetModuleHandleW(PCWSTR::null())?;
        let class = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance.into(), lpszClassName: w!("KipShellTrayOverflow"), hCursor: crate::scene::arrow_cursor(), ..Default::default() };
        RegisterClassW(&class);
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("KipShellTrayOverflow"),
            w!("KipShell"),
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
    OVERFLOW.with(|o| {
        *o.borrow_mut() = Some(Overflow {
            hwnd,
            canvas,
            icons: Icons::default(),
            entries: Vec::new(),
            scale: 1.0,
            anchor: (0, 0),
            hover: None,
            shown: false,
            on_pin,
            menu: None,
            menu_fg: HWND::default(),
        })
    });
    Ok(())
}

pub fn is_open() -> bool {
    OVERFLOW.with(|o| o.try_borrow().map_or(true, |o| o.as_ref().is_some_and(|o| o.shown)))
}

/// Opens the grid hanging from `anchor` (its top-right corner, screen px), or closes it if open.
pub fn toggle(anchor: (i32, i32), scale: f32, entries: Vec<Entry>, on_pin: fn(&str)) {
    if OVERFLOW.with(|o| o.borrow().is_none()) && create(on_pin).is_err() {
        return;
    }
    let open = with(|o| {
        if o.shown {
            hide(o);
            return None;
        }
        (o.anchor, o.scale, o.entries, o.shown) = (anchor, scale, entries, true);
        render(o);
        Some(o.hwnd)
    });
    if let Some(Some(hwnd)) = open {
        // SAFETY: shows our own window and gives it focus, so a click elsewhere closes it.
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNA);
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

/// New icons or pins while the grid is open.
pub fn update(entries: Vec<Entry>) {
    with(|o| {
        if o.shown {
            o.entries = entries;
            o.hover = o.hover.filter(|&i| i < o.entries.len());
            render(o);
        }
    });
}

/// Closes the window and drops its canvas now, before exit: a thread-local destructor at
/// ExitProcess would release D2D/DWrite under the loader lock and can hang.
pub fn destroy() {
    if let Some(hwnd) = with(|o| o.hwnd) {
        // SAFETY: destroys our own window on its own thread; no borrow held.
        let _ = unsafe { DestroyWindow(hwnd) };
    }
    OVERFLOW.with(|o| o.borrow_mut().take());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(fg: Front, menu_up: bool, ms: u32) -> Next {
        after_menu(Watch { fg, menu_up, ms, menu_front: false })
    }

    #[test]
    fn the_grid_stays_while_an_icons_menu_is_up_and_closes_once_something_else_takes_over() {
        // The menu is up (Win32 or the app's own popup): the grid stays.
        assert_eq!(at(Front::Other, true, 300), Next::Wait);
        assert_eq!(at(Front::OwnerPopup, false, 5000), Next::Wait);
        // The menu is not up yet: wait a moment for it.
        assert_eq!(at(Front::OwnerHidden, false, 200), Next::Wait);
        // Esc: focus falls back to the app's hidden window, so the grid takes it back.
        assert_eq!(at(Front::OwnerHidden, false, GRACE_MS), Next::Refocus);
        // An item opened a window, or a click went elsewhere: the grid closes.
        assert_eq!(at(Front::Other, false, GRACE_MS), Next::Hide);
        // Right after the click the grid still has the focus: the app has yet to take it.
        assert_eq!(at(Front::Grid, false, 100), Next::Wait);
        // Back on the grid after that: watching ends, it stays open.
        assert_eq!(at(Front::Grid, false, GRACE_MS), Next::Back);
        // Esc on a menu whose app shows a visible window: the window in front while the menu was up is in front again.
        assert_eq!(after_menu(Watch { fg: Front::Other, menu_up: false, ms: GRACE_MS, menu_front: true }), Next::Refocus);
    }
}

/// The Windhawk mod's pinned tray icons, to start from the same bar.
pub fn mod_pins() -> String {
    let key = HSTRING::from(r"SOFTWARE\Windhawk\Engine\ModsWritable\local@mac-island-dock-fork\LocalStorage");
    let mut buf = vec![0u16; 8192];
    let mut bytes = (buf.len() * 2) as u32;
    // SAFETY: reads one REG_SZ value into a local buffer of `bytes` bytes.
    let ok = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, &key, w!("trayPinned"), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as _), Some(&mut bytes))
    };
    if ok.is_err() {
        return String::new();
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}
