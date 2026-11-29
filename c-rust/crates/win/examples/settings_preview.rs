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
    settings_window::open();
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
