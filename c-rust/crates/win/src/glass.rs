//! "Kaca blur": acrylic blur behind our windows (settings `appearance.glass`).
//!
//! Spike result (examples/glass_spike.rs): the accent policy works on our layered windows, is
//! clipped by a window region (so rounded shapes blur only inside), and fades with the window's
//! layered opacity. The dock's window is much larger than its shelf, so it gets a separate
//! `Backdrop` window under it instead.
//! SetWindowCompositionAttribute is undocumented but stable since Windows 10; looked up at run
//! time, and a missing export just leaves the windows solid.

use island_core::bar::Rgb;
use std::cell::Cell;
use std::ffi::c_void;
use windows::core::{s, w, PCWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, CreateRectRgn, SetWindowRgn, HRGN};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SetWindowPos, ShowWindow, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    SW_HIDE, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

/// Tint on the blur (AABBGGRR): a breath of dark, so the glass stays clear (Tahoe).
const TINT: u32 = 0x22141010;
const ACCENT_DISABLED: u32 = 0;
const ACCENT_ACRYLIC: u32 = 4;
const WCA_ACCENT_POLICY: u32 = 19;
/// How see-through the panels' own fill is over the blur.
pub const FILL_ALPHA: f32 = 0.34;

thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
}

pub fn enabled() -> bool {
    ON.with(Cell::get)
}

/// On only where Windows has the blur: otherwise the panels stay solid instead of see-through.
pub fn set_enabled(on: bool) {
    ON.with(|c| c.set(on && composition().is_some()));
}

/// The panels' fill alpha: solid, or see-through over the blur.
pub fn fill_alpha() -> f32 {
    if enabled() { FILL_ALPHA } else { 1.0 }
}

/// A panel's background: solid with a faint border, or thin glass with its specular edge.
pub fn panel(canvas: &mut crate::canvas::Canvas, shape: (f32, f32, f32, f32), radius: f32, bg: Rgb) {
    if enabled() {
        canvas.rounded(shape, radius, bg, FILL_ALPHA, None);
        canvas.glass_edge(shape, radius, 1.0);
    } else {
        canvas.rounded(shape, radius, bg, 1.0, Some((Rgb(255, 255, 255), 0.12)));
    }
}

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

fn composition() -> Option<SetComposition> {
    // SAFETY: looks up an export of the already loaded user32; the transmute matches the
    // function's documented-by-use signature.
    unsafe {
        let user32 = GetModuleHandleW(w!("user32.dll")).ok()?;
        let f = GetProcAddress(user32, s!("SetWindowCompositionAttribute"))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, SetComposition>(f))
    }
}

/// Turns the blur behind `hwnd` on or off.
pub fn apply(hwnd: HWND, on: bool) {
    let Some(f) = composition() else { return };
    // SAFETY: calls the export with locals that outlive the call.
    unsafe {
        let state = if on { ACCENT_ACRYLIC } else { ACCENT_DISABLED };
        let mut policy = AccentPolicy { state, flags: 2, gradient: TINT, animation: 0 };
        let mut data = CompositionData { attribute: WCA_ACCENT_POLICY, data: &mut policy as *mut _ as *mut c_void, size: std::mem::size_of::<AccentPolicy>() };
        let _ = f(hwnd, &mut data);
    }
}

/// Clips `hwnd` (and its blur) to a rounded rect in window px; None removes the clip.
pub fn clip(hwnd: HWND, rect: Option<(i32, i32, i32, i32)>, radius: i32) {
    // SAFETY: a region handed to the window, which owns it from then on (or none).
    unsafe {
        let region = match rect {
            Some((l, t, r, b)) if radius > 0 => CreateRoundRectRgn(l, t, r + 1, b + 1, 2 * radius, 2 * radius),
            Some((l, t, r, b)) => CreateRectRgn(l, t, r, b),
            None => HRGN::default(),
        };
        SetWindowRgn(hwnd, region, true);
    }
}

extern "system" fn backdrop_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: default handling with the arguments we were given (nothing here can panic).
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// A blurred, rounded patch of screen under another window (the dock's shelf).
pub struct Backdrop {
    hwnd: HWND,
    last: Option<((i32, i32, i32, i32), i32)>,
}

impl Backdrop {
    pub fn new() -> Option<Backdrop> {
        // SAFETY: class registration and window creation on this thread with static strings.
        let hwnd = unsafe {
            let instance = GetModuleHandleW(PCWSTR::null()).ok()?;
            let class = WNDCLASSW { lpfnWndProc: Some(backdrop_proc), hInstance: instance.into(), lpszClassName: w!("KipShellBackdrop"), ..Default::default() };
            RegisterClassW(&class);
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                w!("KipShellBackdrop"),
                w!("KipShell"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                HWND::default(),
                None,
                instance,
                None,
            )
            .ok()?
        };
        apply(hwnd, true);
        Some(Backdrop { hwnd, last: None })
    }

    /// Covers `rect` (screen px, left/top/right/bottom) with rounded corners, right under `above`.
    pub fn place(&mut self, rect: (i32, i32, i32, i32), radius: i32, above: HWND) {
        let (w, h) = (rect.2 - rect.0, rect.3 - rect.1);
        if self.last.map(|(r, rad)| (r.2 - r.0, r.3 - r.1, rad)) != Some((w, h, radius)) {
            clip(self.hwnd, Some((0, 0, w, h)), radius);
        }
        if self.last != Some((rect, radius)) {
            // SAFETY: moves our own window right below `above` without activating it.
            let _ = unsafe { SetWindowPos(self.hwnd, above, rect.0, rect.1, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW) };
            self.last = Some((rect, radius));
        }
    }

    pub fn hide(&mut self) {
        if self.last.take().is_some() {
            // SAFETY: hides our own window.
            let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
        }
    }
}

impl Drop for Backdrop {
    fn drop(&mut self) {
        // SAFETY: destroys our own window on its thread.
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}
