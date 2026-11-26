//! Stage 0 placeholder bar: a dark strip along the top of the main monitor.
//! Its window class is what the watchdog pings to tell "alive" from "hung".

use std::cell::{Cell, RefCell};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect, SetBkMode, SetTextColor,
    DT_CENTER, DT_SINGLELINE, DT_VCENTER, PAINTSTRUCT, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW,
    GetSystemMetrics, KillTimer, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SetTimer,
    TranslateMessage, MSG, SM_CXSCREEN, WM_CLOSE, WM_DESTROY, WM_ENDSESSION, WM_PAINT, WM_TIMER,
    WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

pub const CLASS_NAME: &str = "IslandDockBar";
/// `run` returns this when a callback panicked (the taskbar must still be restored).
pub const PANIC_EXIT_CODE: i32 = 101;
const BAR_HEIGHT: i32 = 32;
// Explorer (and anything restyling it) may show the taskbar again seconds after
// announcing itself, so the bar keeps checking instead of acting once.
const KEEP_HIDDEN_TIMER: usize = 1;
const KEEP_HIDDEN_INTERVAL_MS: u32 = 1000;

type Callback = RefCell<Option<Box<dyn FnMut()>>>;

thread_local! {
    static KEEP_HIDDEN: Callback = const { RefCell::new(None) };
    static END_SESSION: Callback = const { RefCell::new(None) };
    static TASKBAR_CREATED_MSG: Cell<u32> = const { Cell::new(0) };
}

/// Runs a callback with no borrow held: a message re-entering wndproc while it runs
/// (any cross-process send can dispatch one) finds the slot empty and skips it.
fn call(slot: &'static std::thread::LocalKey<Callback>) {
    let Some(mut f) = slot.with(|s| s.borrow_mut().take()) else { return };
    f();
    slot.with(|s| *s.borrow_mut() = Some(f));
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
            call(&KEEP_HIDDEN);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == KEEP_HIDDEN_TIMER => {
            call(&KEEP_HIDDEN);
            LRESULT(0)
        }
        WM_ENDSESSION if wparam.0 != 0 => {
            // The session is ending: stop hiding, or the next tick would undo the restore.
            // SAFETY: stops a timer on our own window.
            let _ = unsafe { KillTimer(hwnd, KEEP_HIDDEN_TIMER) };
            TASKBAR_CREATED_MSG.with(|m| m.set(0));
            KEEP_HIDDEN.with(|s| s.borrow_mut().take());
            call(&END_SESSION);
            LRESULT(0)
        }
        WM_PAINT => {
            paint(hwnd);
            LRESULT(0)
        }
        WM_CLOSE => {
            // SAFETY: destroys our own window on its own thread.
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            // SAFETY: ends this thread's message loop.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        // SAFETY: default handling with the arguments we were given.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn paint(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    // SAFETY: BeginPaint/EndPaint pair on our window inside WM_PAINT; brush deleted after use.
    unsafe {
        let hdc = BeginPaint(hwnd, &mut ps);
        let mut rect = RECT::default();
        let _ = GetClientRect(hwnd, &mut rect);
        let brush = CreateSolidBrush(COLORREF(0x0020_2020));
        FillRect(hdc, &rect, brush);
        let _ = DeleteObject(brush);
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, COLORREF(0x00FF_FFFF));
        let mut text: Vec<u16> = "Island Dock".encode_utf16().collect();
        DrawTextW(hdc, &mut text, &mut rect, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        let _ = EndPaint(hwnd, &ps);
    }
}

/// Creates the bar and runs the message loop until it closes; returns the exit code.
/// `keep_taskbar_hidden` runs when Explorer (re)starts and every second after;
/// it should be cheap when nothing changed. `on_end_session` runs on logoff or shutdown.
pub fn run(keep_taskbar_hidden: impl FnMut() + 'static, on_end_session: impl FnMut() + 'static) -> i32 {
    // SAFETY: registers a window message by a static name.
    let taskbar_created_msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    KEEP_HIDDEN.with(|s| *s.borrow_mut() = Some(Box::new(keep_taskbar_hidden)));
    END_SESSION.with(|s| *s.borrow_mut() = Some(Box::new(on_end_session)));
    TASKBAR_CREATED_MSG.with(|m| m.set(taskbar_created_msg));

    // SAFETY: class registration, window creation and the message loop all run on this
    // thread with valid static strings and a wndproc that lives for the whole program.
    unsafe {
        let instance = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: w!("IslandDockBar"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let width = GetSystemMetrics(SM_CXSCREEN);
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("IslandDockBar"),
            w!("Island Dock"),
            WS_POPUP | WS_VISIBLE,
            0,
            0,
            width,
            BAR_HEIGHT,
            HWND::default(),
            None,
            instance,
            None,
        ) else {
            return 1;
        };
        SetTimer(hwnd, KEEP_HIDDEN_TIMER, KEEP_HIDDEN_INTERVAL_MS, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        msg.wParam.0 as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, GetWindowThreadProcessId, PostMessageW, SendMessageW, WM_NULL,
    };

    /// The bar this test thread created (tests run in parallel, each with its own bar).
    fn own_bar() -> HWND {
        let mut after = HWND::default();
        loop {
            // SAFETY: walks top-level windows by class; reads a window's thread id.
            unsafe {
                let hwnd = FindWindowExW(HWND::default(), after, w!("IslandDockBar"), PCWSTR::null()).unwrap_or_default();
                if hwnd.is_invalid() || GetWindowThreadProcessId(hwnd, None) == GetCurrentThreadId() {
                    return hwnd;
                }
                after = hwnd;
            }
        }
    }

    fn close_own_bar() {
        // SAFETY: posts WM_CLOSE to this thread's own bar.
        let _ = unsafe { PostMessageW(own_bar(), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }

    #[test]
    fn message_sent_during_a_callback_does_not_abort() {
        let calls = Rc::new(Cell::new(0));
        let seen = calls.clone();
        let code = run(
            move || {
                seen.set(seen.get() + 1);
                // Like Explorer answering ABM_SETSTATE: a message re-enters wndproc mid-callback.
                // SAFETY: synchronous send to our own window on this thread.
                unsafe { SendMessageW(own_bar(), WM_NULL, WPARAM(0), LPARAM(0)) };
                close_own_bar();
            },
            || {},
        );
        assert_eq!(code, 0);
        assert!(calls.get() >= 1);
    }

    #[test]
    fn panic_in_a_callback_ends_the_loop_with_the_panic_code() {
        let code = run(|| panic!("boom"), || {});
        assert_eq!(code, PANIC_EXIT_CODE);
    }
}
