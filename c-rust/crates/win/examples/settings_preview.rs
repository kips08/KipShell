//! Opens only the Settings window, with %APPDATA% pointed at a temp folder so the real
//! settings.json is never touched. Close it (red button or Esc) and the example exits.

use island_win::settings_window;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, FindWindowW, GetMessageW, PostQuitMessage, SetTimer, TranslateMessage, MSG};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::HWND;

fn main() {
    let dir = std::env::temp_dir().join("kipshell-settings-preview");
    let _ = std::fs::create_dir_all(&dir);
    std::env::set_var("APPDATA", &dir);
    println!("settings file: {}", dir.join("KipShell").join("settings.json").display());
    // SAFETY: one-time process DPI setup.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    // PREVIEW_HOTKEY: the quick-search shortcut that "registered" (the Pintasan page shows it).
    island_win::search_window::set_hotkey(match std::env::var("PREVIEW_HOTKEY").as_deref() {
        Ok("ctrl") => "Ctrl+Alt+Spasi",
        Ok("none") => "",
        _ => "Alt+Spasi",
    });
    settings_window::open();
    // PREVIEW_SECTION=<sidebar index>: clicks that section (messages to our own window only).
    if let Some(i) = std::env::var("PREVIEW_SECTION").ok().and_then(|v| v.parse::<usize>().ok()) {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::HiDpi::GetDpiForWindow;
        use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_LBUTTONDOWN, WM_LBUTTONUP};
        // SAFETY: reads our own window's DPI and posts it a click.
        unsafe {
            if let Ok(h) = FindWindowW(w!("KipShellSettings"), PCWSTR::null()) {
                let scale = GetDpiForWindow(h) as f32 / 96.0;
                let (side, top, _) = island_win::canvas::shadow_margin(scale);
                let r = island_core::settings_form::side_rect(i);
                let (x, y) = ((side + (r.0 + r.2) / 2.0 * scale) as isize, (top + (r.1 + r.3) / 2.0 * scale) as isize);
                let at = LPARAM(x | (y << 16));
                let _ = PostMessageW(h, WM_LBUTTONDOWN, WPARAM(1), at);
                let _ = PostMessageW(h, WM_LBUTTONUP, WPARAM(0), at);
            }
        }
    }
    // SAFETY: a thread timer and the standard message loop; quits once the window is gone.
    unsafe {
        SetTimer(HWND::default(), 1, 250, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            if msg.hwnd.is_invalid() && FindWindowW(w!("KipShellSettings"), PCWSTR::null()).map_or(true, |h| h.is_invalid()) {
                PostQuitMessage(0);
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
