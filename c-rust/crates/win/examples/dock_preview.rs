//! Runs the dock alone (no bar, no taskbar changes) for a few seconds with pins from a temp dir.
//! Moves the cursor to the dock's edge to reveal it, then over an icon to magnify it.
//! Usage: dock_preview [seconds] [bottom|left|right] [glass] [still]
//! `still`: never moves the cursor; the dock is held open instead (for screenshots while someone works).
//! `watch`: never moves the cursor and holds nothing; prints the dock window's rect every second
//! (shows whether "Saat ada jendela" hides and shows it as windows cover the shelf and leave it).

use island_core::dock::Edge;
use island_core::settings::Settings;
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
    let edge = match std::env::args().nth(2).as_deref() {
        Some("left") => Edge::Left,
        Some("right") => Edge::Right,
        _ => Edge::Bottom,
    };
    island_win::glass::set_enabled(std::env::args().nth(3).as_deref() == Some("glass"));
    let settings = Settings { dock_edge: edge, ..Settings::default() };
    let dock = dock_window::create(&dir, &settings).expect("dock");
    match std::env::args().nth(4).as_deref() {
        Some("still") => {
            dock_window::hold_open(seconds * 1000);
            pump_for(seconds * 1000);
            dock_window::destroy(dock);
            return;
        }
        Some("watch") => {
            for i in 0..seconds {
                pump_for(1000);
                let mut r = windows::Win32::Foundation::RECT::default();
                // SAFETY: reads our own dock window's rect into a local.
                let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowRect(dock, &mut r) };
                let (shelf, by) = dock_window::coverage().unwrap_or_default();
                let by: Vec<String> = by.iter().map(|t| t.chars().take(24).collect()).collect();
                println!("t={}s dock {} at ({}, {}); shelf {shelf:?} covered by {by:?}", i + 1, if r.left == -32000 { "hidden" } else { "shown" }, r.left, r.top);
            }
            dock_window::destroy(dock);
            return;
        }
        _ => {}
    }
    let (reveal, over) = match edge {
        Edge::Bottom => ((w / 2, h - 1), (w / 2 - 60, h - 40)),
        Edge::Left => ((0, h / 2), (40, h / 2 - 60)),
        Edge::Right => ((w - 1, h / 2), (w - 40, h / 2 - 60)),
    };
    // SAFETY: moves the cursor (this is a manual preview).
    unsafe { let _ = SetCursorPos(reveal.0, reveal.1); }
    pump_for(1200);
    let mut r = windows::Win32::Foundation::RECT::default();
    // SAFETY: reads our own dock window's rect into a local.
    let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowRect(dock, &mut r) };
    println!("revealed: dock window at {r:?}");
    // SAFETY: finds our own backdrop window and reads its rect into a local.
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowRect, IsWindowVisible};
        if let Ok(b) = FindWindowW(windows::core::w!("KipShellBackdrop"), windows::core::PCWSTR::null()) {
            let mut br = windows::Win32::Foundation::RECT::default();
            let _ = GetWindowRect(b, &mut br);
            println!("backdrop at {br:?}, visible {:?}", IsWindowVisible(b));
        }
    }
    // Over the icons: the dock is centred, icons sit ~40 px from the edge at 100 %.
    // SAFETY: moves the cursor.
    unsafe { let _ = SetCursorPos(over.0, over.1); }
    pump_for(seconds * 1000 - 1200);
    dock_window::destroy(dock);
}
