//! Spike (throwaway): a live blur with OUR rounded corners. DWM's system backdrop and the accent
//! blur both ignore the window region on Windows 11 (they keep DWM's 8 DIP corners), so a panel
//! with 16 DIP corners showed a tighter blurred layer inside it. Here a never-activated,
//! no-redirection-bitmap window hosts a composition visual: a host backdrop brush (DWM's live
//! blur of what is behind) clipped by a rounded-rectangle geometry.
//! Usage: host_backdrop_spike [seconds]   (stripes on the left half, the glass over them)

use windows::core::w;
use windows::Foundation::Numerics::Vector2;
use windows::Win32::Foundation::{BOOL, COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_HOSTBACKDROPBRUSH};
use windows::Win32::Graphics::Gdi::{BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::{CreateDispatcherQueueController, DispatcherQueueOptions, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::Compositor;
use windows_core::Interface;

extern "system" fn stripes(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_PAINT {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let colors = [0x0000FF, 0x00FFFF, 0xFF0000, 0x00FF00, 0x000000, 0xFFFFFF];
            for i in 0..60 {
                let b = CreateSolidBrush(COLORREF(colors[i % 6]));
                FillRect(dc, &RECT { left: i as i32 * 12, top: 0, right: i as i32 * 12 + 12, bottom: 400 }, b);
                let _ = DeleteObject(b);
            }
            let _ = EndPaint(hwnd, &ps);
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

extern "system" fn plain(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

fn main() -> windows::core::Result<()> {
    let seconds: u64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(5);
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        let instance = GetModuleHandleW(None)?;
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(stripes), hInstance: instance.into(), lpszClassName: w!("SpikeStripes"), ..Default::default() });
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(plain), hInstance: instance.into(), lpszClassName: w!("SpikeGlass"), ..Default::default() });
        let bg = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, w!("SpikeStripes"), w!(""), WS_POPUP | WS_VISIBLE, 100, 100, 720, 400, None, None, instance, None)?;
        let glass = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP,
            w!("SpikeGlass"), w!(""), WS_POPUP, 160, 160, 360, 260, None, None, instance, None,
        )?;
        let on: BOOL = true.into();
        DwmSetWindowAttribute(glass, DWMWA_USE_HOSTBACKDROPBRUSH, &on as *const BOOL as *const _, 4)?;

        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        })?;
        let compositor = Compositor::new()?;
        let target = compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(glass, true)?;
        let visual = compositor.CreateSpriteVisual()?;
        visual.SetSize(Vector2 { X: 360.0, Y: 260.0 })?;
        visual.SetBrush(&compositor.CreateHostBackdropBrush()?)?;
        let geometry = compositor.CreateRoundedRectangleGeometry()?;
        geometry.SetSize(Vector2 { X: 360.0, Y: 260.0 })?;
        geometry.SetCornerRadius(Vector2 { X: 40.0, Y: 40.0 })?;
        visual.SetClip(&compositor.CreateGeometricClipWithGeometry(&geometry)?)?;
        target.SetRoot(&visual)?;
        let _ = ShowWindow(glass, SW_SHOWNOACTIVATE);
        let _ = SetForegroundWindow(bg);

        let end = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
        let mut msg = MSG::default();
        while std::time::Instant::now() < end {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let _ = DestroyWindow(glass);
        let _ = DestroyWindow(bg);
    }
    Ok(())
}
