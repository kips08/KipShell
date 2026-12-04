//! Reads what the bar needs to know about the screen: a maximized window and its color,
//! a fullscreen app, the cursor at the top edge, and the app in front.
//! Nothing here sends messages to other windows, so a hung app can't stall the bar.

use island_core::bar::{is_fullscreen_window, is_shell_overlay, shell_app, Rgb, Scene, ShellApp};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{
    GetDC, GetMonitorInfoW, GetPixel, MonitorFromPoint, MonitorFromWindow, ReleaseDC, HMONITOR, MONITORINFO,
    MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, LoadCursorW, HCURSOR, IDC_ARROW, GetClassNameW, GetCursorPos, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId,
    InternalGetWindowText, IsIconic, IsWindowVisible, IsZoomed, PostMessageW, EVENT_SYSTEM_FOREGROUND,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
};

/// Shell windows that are never "the app": desktop, taskbars.
const SHELL_CLASSES: [&str; 4] = ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"];

fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 64];
    // SAFETY: reads the class name into a local buffer.
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn is_shell(hwnd: HWND) -> bool {
    SHELL_CLASSES.contains(&class_name(hwnd).as_str())
}

/// The standard arrow, for our window classes: with no class cursor Windows never sets one over
/// our windows and the last shape (often the busy cursor) stays.
pub(crate) fn arrow_cursor() -> HCURSOR {
    // SAFETY: loads a shared system cursor; nothing to free.
    unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default()
}

pub(crate) fn window_pid(hwnd: HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: reads the owning process id into a local.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

fn primary_monitor() -> (HMONITOR, RECT) {
    // SAFETY: MONITOR_DEFAULTTOPRIMARY always yields a monitor; info is read into a local.
    unsafe {
        let monitor = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(monitor, &mut info);
        (monitor, info.rcMonitor)
    }
}

/// The primary monitor's rectangle in physical pixels.
pub fn primary_rect() -> RECT {
    primary_monitor().1
}

pub(crate) fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    // SAFETY: reads a u32 attribute into a local of the matching size.
    unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4) }.is_ok() && cloaked != 0
}

struct Search {
    monitor: HMONITOR,
    own_pid: u32,
    found: Option<HWND>,
}

extern "system" fn find_maximized(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: lparam is the &mut Search passed by `maximized_window`, alive for the whole EnumWindows call.
    let search = unsafe { &mut *(lparam.0 as *mut Search) };
    // SAFETY: read-only queries on a window handle EnumWindows just gave us.
    let candidate = unsafe {
        IsWindowVisible(hwnd).as_bool()
            && IsZoomed(hwnd).as_bool()
            && !IsIconic(hwnd).as_bool()
            && MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL) == search.monitor
    };
    if candidate && !is_cloaked(hwnd) && window_pid(hwnd) != search.own_pid && !is_shell(hwnd) {
        search.found = Some(hwnd);
        return false.into(); // first in z-order wins
    }
    true.into()
}

fn maximized_window(monitor: HMONITOR) -> Option<HWND> {
    // SAFETY: reads our own process id.
    let own_pid = unsafe { GetCurrentProcessId() };
    let mut search = Search { monitor, own_pid, found: None };
    // SAFETY: the callback only reads windows and writes into `search`, which outlives the call.
    let _ = unsafe { EnumWindows(Some(find_maximized), LPARAM(&mut search as *mut Search as isize)) };
    search.found
}

fn rgb(colorref: u32) -> Rgb {
    Rgb(colorref as u8, (colorref >> 8) as u8, (colorref >> 16) as u8)
}

/// The window's caption color, else the screen pixel just under the bar (mod L109821-70).
fn window_color(hwnd: HWND, monitor: RECT, bar_height: i32) -> Option<Rgb> {
    let mut caption = 0u32;
    // SAFETY: reads a COLORREF attribute into a local u32.
    let ok = unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, &mut caption as *mut u32 as *mut _, 4) }.is_ok();
    if ok && caption < 0xFFFF_FFFE {
        return Some(rgb(caption));
    }
    let width = monitor.right - monitor.left;
    let (x, y) = (monitor.left + (width / 3).max(60), monitor.top + bar_height + 4);
    // SAFETY: reads one pixel from the screen DC, released right after.
    let pixel = unsafe {
        let dc = GetDC(HWND::default());
        let p = GetPixel(dc, x, y);
        ReleaseDC(HWND::default(), dc);
        p
    };
    (pixel.0 != 0xFFFF_FFFF).then(|| rgb(pixel.0))
}

thread_local! {
    /// The last maximized window and its color: reading a screen pixel every 120 ms is slow,
    /// and a tooltip passing over the sample point would flip the bar's color.
    static COLOR: Cell<Option<(isize, Option<Rgb>)>> = const { Cell::new(None) };
}

fn cached_color(hwnd: HWND, monitor: RECT, bar_height: i32) -> Option<Rgb> {
    if let Some((cached, color)) = COLOR.with(Cell::get) {
        if cached == hwnd.0 as isize {
            return color;
        }
    }
    let color = window_color(hwnd, monitor, bar_height);
    COLOR.with(|c| c.set(Some((hwnd.0 as isize, color))));
    color
}

/// Reads the maximized window's color again on the next `read` (call when the app in front changes).
pub fn forget_color() {
    COLOR.with(|c| c.set(None));
}

fn fullscreen(monitor: RECT) -> bool {
    // SAFETY: plain query with no arguments.
    let busy = unsafe { SHQueryUserNotificationState() }.is_ok_and(|s| island_core::bar::notification_state_is_fullscreen(s.0));
    if busy {
        return true;
    }
    // SAFETY: read-only queries on the foreground window.
    unsafe {
        let front = GetForegroundWindow();
        if front.is_invalid() || is_shell(front) || window_pid(front) == GetCurrentProcessId() {
            return false;
        }
        // A foreground window nobody sees (cloaked like LockApp after unlock, hidden, minimized)
        // is no fullscreen app; counting it kept the dock and bar hidden until focus moved.
        if !IsWindowVisible(front).as_bool() || IsIconic(front).as_bool() || is_cloaked(front) {
            return false;
        }
        let mut rect = RECT::default();
        let side = |r: RECT| [r.left, r.top, r.right, r.bottom];
        if !(GetWindowRect(front, &mut rect).is_ok() && is_fullscreen_window(side(rect), side(monitor), IsZoomed(front).as_bool())) {
            return false;
        }
        // Task View, Alt+Tab, Start and snipping cover the monitor too, for a moment.
        let exe = process_path(window_pid(front)).unwrap_or_default();
        !is_shell_overlay(exe.rsplit('\\').next().unwrap_or(&exe))
    }
}

/// A fullscreen app (video, game, presentation) is in front on the primary monitor.
pub fn fullscreen_now() -> bool {
    fullscreen(primary_monitor().1)
}

/// What is on the primary monitor now. `bar_height` is the bar's height in physical pixels.
pub fn read(bar_height: i32) -> Scene {
    let (monitor, rect) = primary_monitor();
    let mut cursor = POINT::default();
    // SAFETY: reads the cursor position into a local.
    let _ = unsafe { GetCursorPos(&mut cursor) };
    let cursor_at_top =
        cursor.y <= rect.top + bar_height && cursor.x >= rect.left && cursor.x < rect.right;
    Scene {
        maximized: maximized_window(monitor).map(|hwnd| cached_color(hwnd, rect, bar_height)),
        fullscreen: fullscreen(rect),
        cursor_at_top,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Focused {
    pub name: String,
    pub title: String,
    pub is_desktop: bool,
    /// The app's icon: its cache key (AUMID or exe) and where to read it, best first.
    pub icon: Option<(String, Vec<String>)>,
}

pub(crate) fn process_path(pid: u32) -> Option<String> {
    // SAFETY: opens the process for a name query only and closes the handle.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let result = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(process);
        result.ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

/// The exe's FileDescription ("Google Chrome"), the name Explorer shows for it.
fn file_description(path: &str) -> Option<String> {
    let wide: Vec<u16> = path.encode_utf16().chain([0]).collect();
    // SAFETY: the version block is read into an owned buffer; VerQueryValueW returns
    // pointers into that buffer, which are read before it is dropped.
    unsafe {
        let size = GetFileVersionInfoSizeW(PCWSTR(wide.as_ptr()), None);
        if size == 0 {
            return None;
        }
        let mut block = vec![0u8; size as usize];
        GetFileVersionInfoW(PCWSTR(wide.as_ptr()), 0, size, block.as_mut_ptr().cast()).ok()?;
        let mut ptr = std::ptr::null_mut();
        let mut len = 0u32;
        if !VerQueryValueW(block.as_ptr().cast(), w!("\\VarFileInfo\\Translation"), &mut ptr, &mut len).as_bool() || len < 4 {
            return None;
        }
        let lang = *(ptr as *const u16);
        let codepage = *(ptr as *const u16).add(1);
        let key: Vec<u16> = format!("\\StringFileInfo\\{lang:04x}{codepage:04x}\\FileDescription")
            .encode_utf16()
            .chain([0])
            .collect();
        if !VerQueryValueW(block.as_ptr().cast(), PCWSTR(key.as_ptr()), &mut ptr, &mut len).as_bool() || len == 0 {
            return None;
        }
        let text = std::slice::from_raw_parts(ptr as *const u16, len as usize);
        let name = String::from_utf16_lossy(text).trim_end_matches('\0').trim().to_string();
        (!name.is_empty()).then_some(name)
    }
}

thread_local! {
    // shortcut: never pruned; one entry per exe seen, fine for a session's worth of apps.
    static NAMES: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
}

fn app_name(path: &str) -> String {
    if let Some(name) = NAMES.with(|n| n.borrow().get(path).cloned()) {
        return name;
    }
    let stem = path.rsplit('\\').next().unwrap_or(path).trim_end_matches(".exe").trim_end_matches(".EXE");
    let name = file_description(path).unwrap_or_else(|| stem.to_string());
    NAMES.with(|n| n.borrow_mut().insert(path.to_string(), name.clone()));
    name
}

pub(crate) fn window_text(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: InternalGetWindowText reads the cached title without messaging the window.
    let n = unsafe { InternalGetWindowText(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// The app in front: its display name and window title. None when it is one of ours
/// (the tray grid, a dock menu) or a passing shell surface: the bar keeps showing the app the user was in.
pub fn focused() -> Option<Focused> {
    // SAFETY: plain queries.
    let (front, own) = unsafe { (GetForegroundWindow(), GetCurrentProcessId()) };
    if front.is_invalid() {
        return Some(Focused::default());
    }
    if window_pid(front) == own {
        return None;
    }
    let path = process_path(window_pid(front));
    let exe = path.as_deref().map_or("", |p| p.rsplit('\\').next().unwrap_or(p));
    match shell_app(exe, &class_name(front)) {
        Some(ShellApp::Desktop) => return Some(Focused { name: "Desktop".into(), is_desktop: true, ..Focused::default() }),
        Some(ShellApp::Start) => return Some(Focused { name: "Start".into(), ..Focused::default() }),
        Some(ShellApp::Keep) => return None,
        None => {}
    }
    let title = window_text(front);
    let Some(path) = path else {
        return Some(Focused { name: title, ..Focused::default() });
    };
    let icon = app_icon(front, &path);
    if path.to_ascii_lowercase().ends_with("\\applicationframehost.exe") {
        // Store apps run inside this host; their title is the app's name.
        return Some(Focused { name: title, title: String::new(), is_desktop: false, icon });
    }
    Some(Focused { name: app_name(&path), title, is_desktop: false, icon })
}

thread_local! {
    /// The last front window's icon source: the AUMID is read once per window, not every second.
    static ICON: RefCell<Option<(isize, Option<(String, Vec<String>)>)>> = const { RefCell::new(None) };
}

/// The dock's key for the app (AUMID, else the exe in lower case) and its icon sources.
/// None for a Store app whose AUMID can't be read (the frame host's own icon is generic).
fn app_icon(front: HWND, path: &str) -> Option<(String, Vec<String>)> {
    if let Some((hwnd, icon)) = ICON.with(|c| c.borrow().clone()) {
        if hwnd == front.0 as isize {
            return icon;
        }
    }
    let icon = match crate::apps::app_id(front, window_pid(front)) {
        Some(aumid) => Some((aumid.clone(), vec![crate::apps::apps_folder(&aumid), path.to_string()])),
        None if path.to_ascii_lowercase().ends_with("\\applicationframehost.exe") => None,
        None => Some((path.to_lowercase(), vec![path.to_string()])),
    };
    ICON.with(|c| *c.borrow_mut() = Some((front.0 as isize, icon.clone())));
    icon
}

static NOTIFY_HWND: AtomicIsize = AtomicIsize::new(0);
static NOTIFY_MSG: AtomicU32 = AtomicU32::new(0);

extern "system" fn on_foreground(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    let hwnd = HWND(NOTIFY_HWND.load(Ordering::Relaxed) as *mut _);
    // SAFETY: posts a plain message to the window that asked to be told.
    let _ = unsafe { PostMessageW(hwnd, NOTIFY_MSG.load(Ordering::Relaxed), WPARAM(0), LPARAM(0)) };
}

/// Posts `msg` to `notify` whenever another app comes to the front. Needs a message loop on this thread.
pub fn watch_foreground(notify: HWND, msg: u32) -> windows::core::Result<()> {
    NOTIFY_HWND.store(notify.0 as isize, Ordering::Relaxed);
    NOTIFY_MSG.store(msg, Ordering::Relaxed);
    // SAFETY: out-of-context hook with a static callback; it lives until the thread ends.
    let hook = unsafe {
        SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(on_foreground),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        )
    };
    if hook.is_invalid() {
        return Err(windows::core::Error::from_win32());
    }
    Ok(())
}
