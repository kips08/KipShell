//! Shows the canvas on a layered strip in the middle of the screen: clear, light and blue
//! fills in turn every 2 s, with text, the Windows logo glyph and an ellipsis. Quits after 8 s.
//! PREVIEW_ICON=<exe or shell path>: that app's icon where the logo is, as the bar draws the app in
//! front. PREVIEW_OFFSCREEN=1: the strip sits off-screen (capture it with PrintWindow).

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
    icons: island_win::icons::Icons,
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
        let icon = std::env::var("PREVIEW_ICON").ok().and_then(|p| app.icons.for_app(&app.canvas, &p, &[p.clone()], (16.0 * s).round() as u32).cloned());
        let c = &mut app.canvas;
        match icon {
            Some(icon) => {
                let px = (16.0 * s).round();
                let (x0, y0) = ((x + 6.5 * s - px / 2.0).round(), ((h as f32 - px) / 2.0).round());
                c.image(&icon, (x0, y0, x0 + px, y0 + px), 1.0);
                x += 13.0 * s + 10.0 * s;
            }
            None => x += c.windows_logo(x, 13.0 * s, fg, 0.95) + 10.0 * s,
        }
        x += c.text("Google Chrome · YouTube", Font::Text, x, 280.0 * s, fg, 0.95) + 12.0 * s;
        c.text("Judul yang sangat panjang sekali sampai harus dipotong", Font::Text, x, 140.0 * s, fg, 0.95);
        // PREVIEW_BANNER=<seconds>: the notification banner that far into its motion.
        if let Some(t) = std::env::var("PREVIEW_BANNER").ok().and_then(|t| t.parse().ok()) {
            island_win::bar_window::draw_banner(c, None, "Rapat tim dipindah ke jam 15.00", w as f32, h as f32, s, t);
        }
        // PREVIEW_BELL=1: the notifications item at the right end, as the bar draws it: 3 unread,
        // then 12 unread in Jangan Ganggu, then none.
        if std::env::var("PREVIEW_BELL").is_ok() {
            use island_core::symbols::Symbol;
            use island_win::bar_window::{draw_badge, BADGE_RED};
            let mut right = w as f32 - 12.0 * s;
            for (sym, n) in [(Symbol::Bell, 0), (Symbol::BellOff, 12), (Symbol::Bell, 3)] {
                let gw = c.symbol_width(sym, 15.0 * s);
                let x = right - 6.0 * s - gw;
                c.symbol(sym, (x, 0.0, x + gw, h as f32), 15.0 * s, fg, 0.95);
                draw_badge(c, n, right, h as f32, s, BADGE_RED);
                right -= gw + 16.0 * s + 16.0 * s;
            }
        }
        // SAFETY: reads screen metrics.
        let (sw, sh) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        let at = if std::env::var("PREVIEW_OFFSCREEN").is_ok() { (-4000, 0) } else { ((sw - w) / 2, sh / 2) };
        if let Err(e) = c.present(hwnd, at.0, at.1, 1.0) {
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
        // COM for the shell's icon reader, as the bar thread has it.
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        APP.with(|a| *a.borrow_mut() = Some(App { canvas: Canvas::new().expect("canvas"), icons: Default::default(), frame: 0, scale }));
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
