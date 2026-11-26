//! The top bar: see-through when nothing is maximized, hidden over a maximized window
//! until the cursor reaches the top edge, never over a fullscreen app.
//! Its window class is what the watchdog pings to tell "alive" from "hung".
//!
//! Re-entrancy rule: no RefCell borrow is held while calling anything that can pump
//! messages (appbar calls are cross-process sends, menus and message boxes are modal).

use crate::canvas::{Canvas, Font, CLEAR_ALPHA};
use crate::{appbar, clock, dock_window, power, scene};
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
    MSGFLT_ALLOW, WM_APP, WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ENDSESSION, WM_LBUTTONUP,
    WM_MOUSEACTIVATE, WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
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

type Callback = RefCell<Option<Box<dyn FnMut()>>>;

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
    logo_end: f32,
    animating: bool,
    // shortcut: read once at start; edit settings.json and restart the island to apply.
    hide_when_maximized: bool,
}

thread_local! {
    static END_SESSION: Callback = const { RefCell::new(None) };
    static TASKBAR_CREATED_MSG: Cell<u32> = const { Cell::new(0) };
    static BAR: RefCell<Option<Bar>> = const { RefCell::new(None) };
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
    let mut x = PADDING * s;
    x += c.windows_logo(x, LOGO * s, fg, 0.95);
    bar.logo_end = x + SPACING * s;
    x += 10.0 * s;
    let clock_w = c.measure(&bar.clock, Font::Text);
    let clock_x = w - PADDING * s - clock_w;
    c.text(&bar.clock, Font::Text, clock_x, clock_w + 1.0, fg, 0.95);
    let limit = if bar.label.contains(" · ") { LABEL_MAX } else { LABEL_MAX_NAME_ONLY };
    let room = clock_x - PADDING * s - x;
    c.text(&bar.label, Font::Text, x, (limit * s).min(room), fg, 0.95);
    let (px, py) = if bar.opacity.value <= 0.0 { (OFFSCREEN, OFFSCREEN) } else { (bar.monitor.left, bar.top) };
    let _ = c.present(hwnd, px, py, bar.opacity.value);
}

fn redraw(hwnd: HWND) {
    with_bar(|bar| render(hwnd, bar));
}

fn refresh_label() -> bool {
    let f = scene::focused();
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
        let moving = bar.opacity.step(target, seconds, DAMPING, ANIM_MS as f32 / 1000.0);
        bar.opacity.value = bar.opacity.value.clamp(0.0, 1.0);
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
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONUP | WM_RBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            if with_bar(|bar| x < bar.logo_end) == Some(true) {
                if msg == WM_LBUTTONUP {
                    power::show_menu(hwnd);
                } else {
                    power::open_start();
                }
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

/// Creates the bar and runs the message loop until it closes; returns the exit code.
/// `on_end_session` runs on logoff or shutdown.
pub fn run(on_end_session: impl FnMut() + 'static) -> i32 {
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
            logo_end: 0.0,
            animating: false,
            hide_when_maximized: Settings::load(&Settings::file(&island_core::paths::data_dir())).hide_when_maximized,
        })
    });
    appbar::register(hwnd, MSG_APPBAR);
    let _ = scene::watch_foreground(hwnd, MSG_FOREGROUND);
    tick_clock(hwnd);
    check(hwnd);
    // Unit tests must not read or write the user's dock.json.
    let state_dir = if cfg!(test) { std::env::temp_dir().join(format!("island-dock-test-{}", std::process::id())) } else { island_core::paths::data_dir() };
    let _ = std::fs::create_dir_all(&state_dir);
    let dock = dock_window::create(&state_dir).ok();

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
    if let Some(dock) = dock {
        dock_window::destroy(dock);
    }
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
        let code = run(|| {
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
        run(|| {});
        assert_eq!(during.load(std::sync::atomic::Ordering::SeqCst), before);
    }

    #[test]
    fn panic_in_a_callback_ends_the_loop_with_the_panic_code() {
        end_session_soon();
        let code = run(|| panic!("boom"));
        assert_eq!(code, PANIC_EXIT_CODE);
    }
}
