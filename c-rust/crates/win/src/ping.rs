//! Asks a window whether its thread still answers, and shows a plain message box.

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetSystemMetrics, MessageBoxW, SendMessageTimeoutW, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, SMTO_ABORTIFHUNG,
    SM_SHUTTINGDOWN, WM_NULL,
};

/// False when no window of `class` exists or its thread doesn't answer within `timeout_ms`.
pub fn window_responds(class: &str, timeout_ms: u32) -> bool {
    // SAFETY: FindWindowW reads an owned wide string; a null window name matches any title.
    let Ok(hwnd) = (unsafe { FindWindowW(&HSTRING::from(class), PCWSTR::null()) }) else {
        return false;
    };
    if hwnd.is_invalid() {
        return false;
    }
    let mut result = 0usize;
    // SAFETY: WM_NULL carries no data; SMTO_ABORTIFHUNG returns early for a hung window.
    let answered = unsafe {
        SendMessageTimeoutW(hwnd, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, timeout_ms, Some(&mut result))
    };
    answered.0 != 0
}

pub fn message_box(title: &str, text: &str) {
    // SAFETY: owned wide strings live for the duration of the call; no owner window.
    unsafe {
        MessageBoxW(
            HWND::default(),
            &HSTRING::from(text),
            &HSTRING::from(title),
            MB_OK | MB_ICONWARNING | MB_SETFOREGROUND,
        )
    };
}

/// True while Windows is logging off or shutting down.
pub fn session_ending() -> bool {
    // SAFETY: reads a system flag.
    unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
}
