//! Runs the dock alone (no bar, no taskbar changes) for a few seconds with pins from a temp dir.
//! Moves the cursor to the bottom edge to reveal it, then over the second icon to magnify it.
//! Usage: dock_preview [seconds]

use island_win::dock_window;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetSystemMetrics, PeekMessageW, SetCursorPos, TranslateMessage, MSG, PM_REMOVE, SM_CXSCREEN,
    SM_CYSCREEN,
};

fn pump_for(ms: u64) {
    let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    let mut msg = MSG::default();
    while std::time::Instant::now() < end {
        // SAFETY: the standard message pump on this thread.
        unsafe {
            while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn main() {
    let seconds: u64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(5);
    // SAFETY: one-time COM and DPI setup for this thread; reads screen size.
    let (w, h) = unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN))
    };
    let dir = std::env::temp_dir().join("island-dock-preview");
    let _ = std::fs::create_dir_all(&dir);
    let dock = dock_window::create(&dir).expect("dock");
    // SAFETY: moves the cursor (this is a manual preview).
    unsafe { let _ = SetCursorPos(w / 2, h - 1); }
    pump_for(1200);
    println!("revealed");
    // Over the icons: the dock is centred, icons sit ~40 px above the bottom at 100 %.
    // SAFETY: moves the cursor.
    unsafe { let _ = SetCursorPos(w / 2 - 60, h - 40); }
    pump_for(seconds * 1000 - 1200);
    dock_window::destroy(dock);
}
