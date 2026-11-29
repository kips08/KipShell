//! Spike (throwaway): blur behind our layered windows.
//! A (left): the layered window itself gets a rounded region and the accent blur.
//! B (right): a plain backdrop window with the blur sits right under a layered content window.
//! After 3 s both content windows fade to 40 % for 3 s: does the blur fade with them?

use island_core::bar::Rgb;
use island_win::canvas::{Canvas, Font};
use std::ffi::c_void;
use windows::core::{s, w, PCWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::*;

#[repr(C)]
struct AccentPolicy {
    state: u32,
    flags: u32,
    gradient: u32,
    animation: u32,
}

#[repr(C)]
struct CompositionData {
    attribute: u32,
    data: *mut c_void,
    size: usize,
}

type SetComposition = unsafe extern "system" fn(HWND, *mut CompositionData) -> BOOL;

fn accent(hwnd: HWND, state: u32, tint: u32) {
    // SAFETY: looks up an exported user32 function and calls it with structs that outlive the call.
    unsafe {
        let Ok(user32) = LoadLibraryW(w!("user32.dll")) else { return };
        let Some(f) = GetProcAddress(user32, s!("SetWindowCompositionAttribute")) else { return };
        let f: SetComposition = std::mem::transmute(f);
        let mut policy = AccentPolicy { state, flags: 2, gradient: tint, animation: 0 };
        let mut data = CompositionData { attribute: 19, data: &mut policy as *mut _ as *mut c_void, size: std::mem::size_of::<AccentPolicy>() };
        println!("accent {state} on {:?}: {:?}", hwnd, f(hwnd, &mut data));
    }
}

extern "system" fn wndproc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: default handling with the arguments we were given.
    unsafe { DefWindowProcW(h, m, wp, lp) }
}

fn window(class: PCWSTR, ex: WINDOW_EX_STYLE, x: i32, y: i32, w: i32, h: i32) -> HWND {
    // SAFETY: plain window creation with a registered class.
    unsafe {
        let instance = GetModuleHandleW(PCWSTR::null()).unwrap();
        CreateWindowExW(ex | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, class, w!("spike"), WS_POPUP | WS_VISIBLE, x, y, w, h, HWND::default(), None, instance, None).unwrap()
    }
}

fn paint(canvas: &mut Canvas, hwnd: HWND, x: i32, y: i32, w: i32, h: i32, opacity: f32, label: &str) {
    canvas.begin(w, h, 1.25).unwrap();
    let r = (0.0, 0.0, w as f32, h as f32);
    canvas.rounded(r, 32.0, Rgb(28, 28, 32), 0.45, Some((Rgb(255, 255, 255), 0.15)));
    canvas.centered(label, Font::Text, r, Rgb(255, 255, 255), 1.0);
    canvas.present(hwnd, x, y, opacity).unwrap();
}

fn main() {
    // SAFETY: one-time DPI setup and class registration.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(PCWSTR::null()).unwrap();
        let class = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance.into(), lpszClassName: w!("GlassSpike"), ..Default::default() };
        RegisterClassW(&class);
    }
    let (w, h) = (420, 300);
    let (ax, bx, cx, y) = (120, 750, 1380, 300);
    // Bright stripes behind everything: blur smears them, a flat fill hides them.
    let stripes = window(w!("GlassSpike"), WS_EX_LAYERED, 0, 250, 1920, 400);
    let mut cs = Canvas::new().unwrap();
    cs.begin(1920, 400, 1.0).unwrap();
    for i in 0..48 {
        let rgb = [Rgb(255, 60, 60), Rgb(60, 200, 90), Rgb(60, 120, 255), Rgb(255, 220, 40)][i % 4];
        cs.fill((i as f32 * 40.0, 0.0, i as f32 * 40.0 + 20.0, 400.0), rgb, 1.0);
    }
    cs.present(stripes, 0, 250, 1.0).unwrap();
    // A: layered, rounded region, acrylic accent on itself.
    let a = window(w!("GlassSpike"), WS_EX_LAYERED, ax, y, w, h);
    // SAFETY: a region we hand to the window (it owns it from then on).
    unsafe { SetWindowRgn(a, CreateRoundRectRgn(0, 0, w + 1, h + 1, 64, 64), true) };
    accent(a, 4, 0x30201c1c);
    // B: plain window with Windows 11's acrylic system backdrop (documented), then content above it.
    let back = window(w!("GlassSpike"), WS_EX_NOACTIVATE | WS_EX_TRANSPARENT, bx, y, w, h);
    // SAFETY: DWM attributes on our own window with locals of the documented sizes.
    unsafe {
        use windows::Win32::Graphics::Dwm::{DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
        use windows::Win32::UI::Controls::MARGINS;
        let _ = DwmExtendFrameIntoClientArea(back, &MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 });
        let dark: u32 = 1;
        let _ = DwmSetWindowAttribute(back, DWMWINDOWATTRIBUTE(20), &dark as *const _ as *const c_void, 4);
        let corner: u32 = 2; // round
        let _ = DwmSetWindowAttribute(back, DWMWINDOWATTRIBUTE(33), &corner as *const _ as *const c_void, 4);
        let acrylic: u32 = 3;
        println!("backdrop: {:?}", DwmSetWindowAttribute(back, DWMWINDOWATTRIBUTE(38), &acrylic as *const _ as *const c_void, 4));
    }
    let b = window(w!("GlassSpike"), WS_EX_LAYERED, bx, y, w, h);
    // C: plain window, rounded region, acrylic accent; content above it.
    let back_c = window(w!("GlassSpike"), WS_EX_NOACTIVATE | WS_EX_TRANSPARENT, cx, y, w, h);
    // SAFETY: as above.
    unsafe { SetWindowRgn(back_c, CreateRoundRectRgn(0, 0, w + 1, h + 1, 64, 64), true) };
    accent(back_c, 4, 0x30201c1c);
    let c = window(w!("GlassSpike"), WS_EX_LAYERED, cx, y, w, h);
    let mut cc = Canvas::new().unwrap();
    let (mut ca, mut cb) = (Canvas::new().unwrap(), Canvas::new().unwrap());
    let start = std::time::Instant::now();
    let mut msg = MSG::default();
    while start.elapsed().as_secs_f32() < 7.0 {
        let o = if start.elapsed().as_secs_f32() < 3.0 { 1.0 } else { 0.4 };
        paint(&mut ca, a, ax, y, w, h, o, "A: blur on the layered window");
        paint(&mut cb, b, bx, y, w, h, o, "B: system backdrop under it");
        paint(&mut cc, c, cx, y, w, h, o, "C: accent window under it");
        // SAFETY: the standard message pump on this thread.
        unsafe {
            while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
}
