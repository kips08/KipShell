//! Stage 0 placeholder bar: a dark strip along the top of the main monitor.
//! Its window class is what the watchdog pings to tell "alive" from "hung".

use std::cell::RefCell;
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
const BAR_HEIGHT: i32 = 32;
// Explorer (and anything restyling it) may show the taskbar again seconds after
// announcing itself, so the bar keeps checking instead of acting once.
const KEEP_HIDDEN_TIMER: usize = 1;
const KEEP_HIDDEN_INTERVAL_MS: u32 = 1000;

struct Handlers {
    keep_taskbar_hidden: Box<dyn FnMut()>,
    on_end_session: Box<dyn FnMut()>,
    taskbar_created_msg: u32,
}

thread_local! {
    static HANDLERS: RefCell<Option<Handlers>> = const { RefCell::new(None) };
}

fn with_handlers(f: impl FnOnce(&mut Handlers)) {
    HANDLERS.with(|h| {
        if let Some(handlers) = h.borrow_mut().as_mut() {
            f(handlers);
        }
    });
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let taskbar_created = HANDLERS.with(|h| h.borrow().as_ref().map_or(0, |x| x.taskbar_created_msg));
    match msg {
        _ if msg == taskbar_created && taskbar_created != 0 => {
            with_handlers(|h| (h.keep_taskbar_hidden)());
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == KEEP_HIDDEN_TIMER => {
            with_handlers(|h| (h.keep_taskbar_hidden)());
            LRESULT(0)
        }
        WM_ENDSESSION if wparam.0 != 0 => {
            // The session is ending: stop hiding, or the next tick would undo the restore.
            // SAFETY: stops a timer on our own window.
            let _ = unsafe { KillTimer(hwnd, KEEP_HIDDEN_TIMER) };
            HANDLERS.with(|h| {
                if let Some(x) = h.borrow_mut().as_mut() {
                    x.taskbar_created_msg = 0;
                }
            });
            with_handlers(|h| (h.on_end_session)());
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
    HANDLERS.with(|h| {
        *h.borrow_mut() = Some(Handlers {
            keep_taskbar_hidden: Box::new(keep_taskbar_hidden),
            on_end_session: Box::new(on_end_session),
            taskbar_created_msg,
        })
    });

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
