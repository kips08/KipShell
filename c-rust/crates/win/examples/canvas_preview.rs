//! Shows the canvas on a layered strip in the middle of the screen: clear, light and blue
//! fills in turn every 2 s, with text, the Windows logo glyph and an ellipsis. Quits after 8 s.

use island_core::bar::{text_color, Fill, Rgb};
use island_win::canvas::{Canvas, Font, CLEAR_ALPHA};
use std::cell::RefCell;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForSystem, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, GetSystemMetrics, PostQuitMessage, RegisterClassW,
    SetTimer, MSG, SM_CXSCREEN, SM_CYSCREEN, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP, WS_VISIBLE,
};

const FILLS: [Fill; 3] = [Fill::Clear, Fill::Solid(Rgb(240, 240, 240)), Fill::Solid(Rgb(32, 96, 200))];

struct App {
    canvas: Canvas,
    frame: usize,
    scale: f32,
}

thread_local! { static APP: RefCell<Option<App>> = const { RefCell::new(None) }; }

fn draw(hwnd: HWND) {
    APP.with(|a| {
        let mut a = a.borrow_mut();
        let Some(app) = a.as_mut() else { return };
        if app.frame >= FILLS.len() {
            // SAFETY: ends this thread's message loop.
            unsafe { PostQuitMessage(0) };
            return;
        }
        let fill = FILLS[app.frame];
        let s = app.scale;
        let (w, h) = ((600.0 * s) as i32, (28.0 * s).round() as i32);
        let c = &mut app.canvas;
        if c.begin(w, h, s).is_err() {
            return;
        }
        match fill {
            Fill::Clear => c.fill((0.0, 0.0, w as f32, h as f32), Rgb(0, 0, 0), CLEAR_ALPHA),
            Fill::Solid(rgb) => c.fill((0.0, 0.0, w as f32, h as f32), rgb, 1.0),
        }
        c.text_shadow = fill == Fill::Clear;
        let fg = text_color(fill);
        let mut x = 12.0 * s;
        x += c.windows_logo(x, 13.0 * s, fg, 0.95) + 10.0 * s;
        x += c.text("Google Chrome · YouTube", Font::Text, x, 280.0 * s, fg, 0.95) + 12.0 * s;
        c.text("Judul yang sangat panjang sekali sampai harus dipotong", Font::Text, x, 140.0 * s, fg, 0.95);
        // PREVIEW_BANNER=<seconds>: the notification banner that far into its motion.
        if let Some(t) = std::env::var("PREVIEW_BANNER").ok().and_then(|t| t.parse().ok()) {
            island_win::bar_window::draw_banner(c, None, "Rapat tim dipindah ke jam 15.00", w as f32, h as f32, s, t);
        }
        // SAFETY: reads screen metrics.
        let (sw, sh) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        if let Err(e) = c.present(hwnd, (sw - w) / 2, sh / 2, 1.0) {
            eprintln!("present failed: {e}");
        }
        app.frame += 1;
    });
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_TIMER {
        draw(hwnd);
        return LRESULT(0);
    }
    // SAFETY: default handling with the arguments we were given.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn main() {
    // SAFETY: one-time process setup, window creation and the message loop, all on this thread.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let scale = GetDpiForSystem() as f32 / 96.0;
        APP.with(|a| *a.borrow_mut() = Some(App { canvas: Canvas::new().expect("canvas"), frame: 0, scale }));
        let instance = GetModuleHandleW(PCWSTR::null()).expect("module");
        let class = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance.into(), lpszClassName: w!("CanvasPreview"), ..Default::default() };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("CanvasPreview"),
            w!("Canvas preview"),
            WS_POPUP | WS_VISIBLE,
            0, 0, 0, 0,
            HWND::default(),
            None,
            instance,
            None,
        )
        .expect("window");
        draw(hwnd);
        SetTimer(hwnd, 1, 2000, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
        eprintln!("loop ended, wParam {}", msg.wParam.0);
    }
    APP.with(|a| a.borrow_mut().take());
    eprintln!("canvas dropped");
}
