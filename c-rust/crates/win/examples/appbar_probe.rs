//! Registers a 28 px appbar on a hidden window, prints the work area and waits.
//! Kill it and check the work area: Explorer frees the strip by itself.

use island_win::{appbar, scene};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW, SystemParametersInfoW, MSG,
    SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WM_APP, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};

fn work_area() -> RECT {
    let mut r = RECT::default();
    // SAFETY: SPI_GETWORKAREA writes a RECT into the local.
    let _ = unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut r as *mut RECT as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    r
}

extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: default handling with the arguments we were given.
    unsafe { DefWindowProcW(h, m, w, l) }
}

fn main() {
    // SAFETY: one-time process DPI setup.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    {
        {
            // SAFETY: a hidden tool window on this thread with a default wndproc, then its message loop.
            unsafe {
                let instance = GetModuleHandleW(None).expect("module");
                let class = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance.into(), lpszClassName: w!("IslandDockBar"), ..Default::default() };
                RegisterClassW(&class);
                let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, w!("IslandDockBar"), w!(""), WS_POPUP, 0, 0, 0, 0, HWND::default(), None, instance, None).expect("window");
                println!("registered {}", appbar::register(hwnd, WM_APP + 1));
                appbar::set_thickness(hwnd, scene::primary_rect(), 28);
                println!("holding; work area {:?}", work_area());
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                    DispatchMessageW(&msg);
                }
            }
        }
    }
}
