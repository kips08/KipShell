//! Prints the dock's windows, the imported taskbar pins, the items and recent documents,
//! then shows every item's icon (and a fallback tile) on a dark strip mid-screen for 6 s.

use island_core::bar::Rgb;
use island_core::dock_model::items;
use island_win::apps;
use island_win::canvas::{Canvas, Font};
use island_win::icons::Icons;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForSystem, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetSystemMetrics, RegisterClassW, SM_CXSCREEN, SM_CYSCREEN, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: default handling with the arguments we were given.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn main() {
    // SAFETY: one-time COM and DPI setup for this thread.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let wins = apps::windows();
    println!("== windows ({})", wins.len());
    for w in &wins {
        println!("  {:>10} {:<45} {:<40} {}", w.hwnd, w.app_id, w.exe.rsplit('\\').next().unwrap_or(""), w.title);
    }
    let pins = apps::import_taskbar_pins();
    println!("== pins ({})", pins.len());
    for p in &pins {
        println!("  {:<45} {:<20} {}", p.app_id, p.name, p.path);
        for (name, path) in apps::recent_documents(&p.app_id, 5) {
            println!("      recent: {name}  <{path}>");
        }
    }
    let list = items(&pins, &wins);
    println!("== items ({})", list.len());
    for it in &list {
        println!("  {:<45} pinned={} windows={}", it.app_id, it.pin.is_some(), it.windows.len());
    }

    // SAFETY: reads the system DPI and screen size.
    let (scale, sw, sh) = unsafe { (GetDpiForSystem() as f32 / 96.0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    let icon = (32.0 * scale).round();
    let step = icon + 8.0 * scale;
    let (width, height) = (((list.len() + 1) as f32 * step + 16.0 * scale) as i32, (icon + 16.0 * scale) as i32);
    let mut canvas = Canvas::new().expect("canvas");
    let mut icons = Icons::default();
    canvas.begin(width, height, scale).expect("begin");
    canvas.rounded((0.0, 0.0, width as f32, height as f32), 14.0 * scale, Rgb(30, 30, 36), 0.85, Some((Rgb(255, 255, 255), 0.13)));
    let top = 8.0 * scale;
    for (i, it) in list.iter().enumerate() {
        let x = 8.0 * scale + i as f32 * step;
        let exe = it.windows.first().and_then(|h| wins.iter().find(|w| w.hwnd == *h)).map(|w| w.exe.as_str());
        let sources = apps::icon_sources(it, exe);
        match icons.for_app(&canvas, &it.app_id, &sources, icon as u32).cloned() {
            Some(bitmap) => canvas.image(&bitmap, (x, top, x + icon, top + icon), 1.0),
            None => println!("  no icon for {} from {sources:?}", it.app_id),
        }
    }
    let x = 8.0 * scale + list.len() as f32 * step;
    canvas.rounded((x, top, x + icon, top + icon), 8.0 * scale, Rgb(110, 110, 120), 1.0, None);
    canvas.centered("W", Font::Text, (x, top, x + icon, top + icon), Rgb(255, 255, 255), 0.95);
    canvas.circle((x + icon / 2.0, top + icon + 4.0 * scale), 2.0 * scale, Rgb(255, 255, 255), 0.95);

    // SAFETY: creates a layered popup on this thread and presents the frame to it.
    unsafe {
        let instance = GetModuleHandleW(PCWSTR::null()).expect("module");
        let class = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance.into(), lpszClassName: w!("AppsProbe"), ..Default::default() };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("AppsProbe"),
            w!(""),
            WS_POPUP | WS_VISIBLE,
            0,
            0,
            1,
            1,
            None,
            None,
            instance,
            None,
        )
        .expect("window");
        println!("== strip at y={} h={height}", sh / 2);
        canvas.present(hwnd, (sw - width) / 2, sh / 2, 1.0).expect("present");
    }
    std::thread::sleep(std::time::Duration::from_secs(6));
}
