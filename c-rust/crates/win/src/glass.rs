//! "Kaca blur" (settings `appearance.glass`): macOS Sequoia's frosted material.
//!
//! Live (the default): each panel window gets a `Backdrop` window right under it, DWM's live blur
//! of what is behind (a composition host backdrop) clipped to the panel's own rounded rect; the
//! panel draws a dark tint, its content and a hairline rim on top (`Canvas::present` moves and
//! fades the backdrop with the panel). The bar keeps the accent acrylic
//! (SetWindowCompositionAttribute, undocumented but stable since Windows 10, looked up at run time).
//!
//! Captured (Windows "Transparency effects" off, or no accent API): just before a panel shows,
//! the screen is captured once at a quarter size and lightly blurred; each panel draws its part
//! of that picture as its background, dimmed for the text. Windows already on screen are left
//! out of the capture for that one frame only (WDA_EXCLUDEFROMCAPTURE).
//!
//! Solid (glass off): a plain dark panel with the same rim.

use crate::canvas::Canvas;
use island_core::bar::Rgb;
use island_core::glass::GlassMaterial;
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::rc::Rc;
use windows::core::{s, w, PCWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Foundation::Numerics::Vector2;
use windows::System::DispatcherQueueController;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{CompositionRoundedRectangleGeometry, Compositor, SpriteVisual};
use windows::Win32::Graphics::Dwm::{DwmFlush, DwmSetWindowAttribute, DWMWA_USE_HOSTBACKDROPBRUSH};
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::{CreateDispatcherQueueController, DispatcherQueueOptions, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT};
use windows_core::Interface;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject, SetBrushOrgEx,
    SetStretchBltMode, StretchBlt, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, HALFTONE, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, IsWindowVisible, RegisterClassW, SetWindowDisplayAffinity, SetWindowPos,
    ShowWindow, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WM_NCACTIVATE, WNDCLASSW, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

/// Acrylic tint on the bar (AABBGGRR).
const TINT: u32 = 0x22141010;
const ACCENT_DISABLED: u32 = 0;
const ACCENT_ACRYLIC: u32 = 4;
const WCA_ACCENT_POLICY: u32 = 19;
/// How see-through the bar's own fill is over its acrylic.
pub const FILL_ALPHA: f32 = 0.34;
/// The capture is this many times smaller than the screen: the upscale is the blur's softness.
const DOWN: i32 = 4;
/// Box-blur passes over the small capture (each 3x3).
const BLUR_PASSES: usize = 2;
/// The dimming over the glass that keeps white text readable on bright backgrounds; how much
/// follows the backdrop's brightness (island_core::glass::glass_dim).
const DIM: Rgb = Rgb(18, 18, 22);
/// Vibrancy: the capture's colour is pushed this much away from grey, so the glass looks alive.
const SATURATION: f32 = 1.2;
/// Without a capture yet (glass just turned on with the window open): nearly solid.
const NO_SHOT_ALPHA: f32 = 0.9;

/// The screen behind our panels: `w` x `h` opaque BGRA at 1/DOWN size, from screen px `origin`.
pub struct Shot {
    pub px: Vec<u8>,
    pub w: u32,
    pub h: u32,
    pub origin: (i32, i32),
    /// Bumped per capture, so canvases know when to rebuild their bitmap of it.
    pub generation: u64,
}

impl Shot {
    /// Mean relative luminance (0..1, on gamma values, which errs toward dimming more) of the
    /// capture under `rect` (screen px: left, top, right, bottom), every 2nd pixel; 0 off the shot.
    pub fn mean_luminance(&self, rect: (i32, i32, i32, i32)) -> f32 {
        let col = |x: i32| ((x - self.origin.0) / DOWN).clamp(0, self.w as i32) as usize;
        let row = |y: i32| ((y - self.origin.1) / DOWN).clamp(0, self.h as i32) as usize;
        let (mut sum, mut n) = (0.0f32, 0u32);
        for y in (row(rect.1)..row(rect.3)).step_by(2) {
            for x in (col(rect.0)..col(rect.2)).step_by(2) {
                let i = (y * self.w as usize + x) * 4;
                let p = &self.px[i..i + 3];
                sum += 0.0722 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.2126 * p[2] as f32;
                n += 1;
            }
        }
        if n == 0 { 0.0 } else { sum / n as f32 / 255.0 }
    }
}

thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
    static SHOT: RefCell<Option<Rc<Shot>>> = const { RefCell::new(None) };
    static GENERATION: Cell<u64> = const { Cell::new(0) };
    /// Each panel's backdrop luminance (keyed by its colour) and the screen rect it was measured
    /// under: measured again only on a new capture or when the panel moves or resizes.
    static LUM: RefCell<(u64, Vec<(Rgb, Rect, f32)>)> = const { RefCell::new((0, Vec::new())) };
    /// The luminance under the panel drawn last, for its text (0 when not on glass).
    static TEXT_LUM: Cell<f32> = const { Cell::new(0.0) };
}

type Rect = (i32, i32, i32, i32);

/// Text alpha on the panel drawn last: secondary text is lifted on bright glass.
pub fn text_alpha(alpha: f32) -> f32 {
    island_core::glass::text_alpha(alpha, TEXT_LUM.with(Cell::get))
}

/// Text drawn next is not on glass (the desktop widgets): no lift from the last panel's backdrop.
pub fn no_glass() {
    TEXT_LUM.with(|c| c.set(0.0));
}

/// Strength of the white cards on the panel drawn last: softer on bright captured glass.
pub fn white() -> f32 {
    island_core::glass::glass_white(TEXT_LUM.with(Cell::get))
}

pub fn enabled() -> bool {
    ON.with(Cell::get)
}

pub fn set_enabled(on: bool) {
    ON.with(|c| c.set(on));
    // shortcut: "Transparency effects" is read when glass is set, not on WM_SETTINGCHANGE;
    // toggling it takes effect at the next settings change or restart.
    TRANSPARENCY.with(|t| t.set(transparency_effects()));
    if !on {
        SHOT.with(|s| s.borrow_mut().take());
    }
}

thread_local! {
    static TRANSPARENCY: Cell<bool> = const { Cell::new(true) };
}

/// What panels are drawn on now.
pub fn material() -> GlassMaterial {
    let live = composition().is_some() && !LIVE_FAILED.load(std::sync::atomic::Ordering::Relaxed);
    island_core::glass::material(enabled(), TRANSPARENCY.with(Cell::get), live)
}

/// Windows' Settings > Personalisation > Colours > "Transparency effects" (on when unreadable).
fn transparency_effects() -> bool {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let mut value = 1u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: reads one DWORD into a local of that size.
    let ok = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("EnableTransparency"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut c_void),
            Some(&mut size),
        )
    }
    .is_ok();
    !ok || value != 0
}

/// The bar's fill alpha: solid, or see-through over its acrylic.
pub fn fill_alpha() -> f32 {
    if enabled() && composition().is_some() { FILL_ALPHA } else { 1.0 }
}

/// Captures `screen` (px) for the glass, leaving out `ours` that are on screen for that frame.
/// Does nothing unless the material is the captured one.
pub fn capture(screen: RECT, ours: &[HWND]) {
    if material() != GlassMaterial::Captured {
        return;
    }
    // SAFETY: display affinity on our own windows, set back right after the capture.
    let hidden: Vec<HWND> = ours.iter().copied().filter(|&h| unsafe { IsWindowVisible(h) }.as_bool()).collect();
    for &h in &hidden {
        // SAFETY: as above.
        let _ = unsafe { SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE) };
    }
    if !hidden.is_empty() {
        // SAFETY: waits for the next composition, so the exclusion is on screen.
        let _ = unsafe { DwmFlush() };
    }
    let shot = grab(screen);
    for &h in &hidden {
        // SAFETY: as above.
        let _ = unsafe { SetWindowDisplayAffinity(h, WDA_NONE) };
    }
    if let Some(mut shot) = shot {
        shot.generation = GENERATION.with(|g| {
            g.set(g.get() + 1);
            g.get()
        });
        SHOT.with(|s| *s.borrow_mut() = Some(Rc::new(shot)));
    }
}

fn grab(screen: RECT) -> Option<Shot> {
    let (w, h) = (screen.right - screen.left, screen.bottom - screen.top);
    let (sw, sh) = ((w / DOWN).max(1), (h / DOWN).max(1));
    let mut px = vec![0u8; (sw * sh * 4) as usize];
    // SAFETY: GDI on our own memory DC and DIB; the bits are copied out before the DIB is deleted
    // and every object is released on the way out.
    unsafe {
        let source = GetDC(HWND::default());
        let mem = CreateCompatibleDC(source);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: sw, biHeight: -sh, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let dib = CreateDIBSection(mem, &info, DIB_RGB_COLORS, &mut bits, None, 0);
        let ok = match dib {
            Ok(dib) => {
                let old = SelectObject(mem, dib);
                SetStretchBltMode(mem, HALFTONE);
                let _ = SetBrushOrgEx(mem, 0, 0, None);
                let ok = StretchBlt(mem, 0, 0, sw, sh, source, screen.left, screen.top, w, h, SRCCOPY).as_bool() && !bits.is_null();
                if ok {
                    std::ptr::copy_nonoverlapping(bits as *const u8, px.as_mut_ptr(), px.len());
                }
                SelectObject(mem, old);
                let _ = DeleteObject(dib);
                ok
            }
            Err(_) => false,
        };
        let _ = DeleteDC(mem);
        ReleaseDC(HWND::default(), source);
        if !ok {
            return None;
        }
    }
    for _ in 0..BLUR_PASSES {
        px = box_blur(&px, sw as usize, sh as usize);
    }
    saturate(&mut px, SATURATION);
    px.chunks_mut(4).for_each(|p| p[3] = 255);
    Some(Shot { px, w: sw as u32, h: sh as u32, origin: (screen.left, screen.top), generation: 0 })
}

/// One 3x3 box blur over BGRA (alpha left as is).
fn box_blur(src: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = src.to_vec();
    for y in 0..h {
        for x in 0..w {
            let (mut acc, mut n) = ([0u32; 3], 0u32);
            for yy in y.saturating_sub(1)..(y + 2).min(h) {
                for xx in x.saturating_sub(1)..(x + 2).min(w) {
                    let i = (yy * w + xx) * 4;
                    acc.iter_mut().zip(&src[i..i + 3]).for_each(|(a, &c)| *a += c as u32);
                    n += 1;
                }
            }
            let i = (y * w + x) * 4;
            out[i..i + 3].iter_mut().zip(acc).for_each(|(o, a)| *o = (a / n) as u8);
        }
    }
    out
}

/// Pushes each BGRA pixel's colour `amount` times away from its grey (alpha left as is).
fn saturate(px: &mut [u8], amount: f32) {
    for p in px.chunks_mut(4) {
        let l = 0.0722 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.2126 * p[2] as f32;
        p[..3].iter_mut().for_each(|c| *c = (l + (*c as f32 - l) * amount).round().clamp(0.0, 255.0) as u8);
    }
}

/// A panel's background at window position `at` (screen px), in the current material, with the
/// Sequoia rim. `bg` names the panel (popover, Settings, dock) for the per-capture luminance.
pub fn panel(canvas: &mut Canvas, shape: (f32, f32, f32, f32), radius: f32, bg: Rgb, at: (i32, i32)) {
    use island_core::sequoia::{PANEL_TINT, PANEL_TINT_ALPHA, SOLID_PANEL};
    TEXT_LUM.with(|c| c.set(0.0));
    match material() {
        GlassMaterial::Solid => canvas.rounded(shape, radius, SOLID_PANEL, 1.0, None),
        GlassMaterial::Live => {
            canvas.live_backdrop(shape, radius);
            canvas.rounded(shape, radius, PANEL_TINT, PANEL_TINT_ALPHA, None);
        }
        GlassMaterial::Captured => captured(canvas, shape, radius, bg, at),
    }
    canvas.sequoia_rim(shape, radius);
}

fn captured(canvas: &mut Canvas, shape: (f32, f32, f32, f32), radius: f32, bg: Rgb, at: (i32, i32)) {
    match SHOT.with(|s| s.borrow().clone()) {
        Some(shot) => {
            canvas.backdrop(&shot, DOWN as f32, (shot.origin.0 - at.0) as f32, (shot.origin.1 - at.1) as f32, shape, radius);
            // Shapes are window px and `at` is the window's screen px.
            let rect = (at.0 + shape.0 as i32, at.1 + shape.1 as i32, at.0 + shape.2 as i32, at.1 + shape.3 as i32);
            // Kept while the panel stays put (its open scale is drawn inside the same rect), so the
            // dim holds still; a switch, a slide or a page that grows measures where it now is.
            let lum = LUM.with(|l| {
                let mut l = l.borrow_mut();
                if l.0 != shot.generation {
                    *l = (shot.generation, Vec::new());
                }
                l.1.retain(|e| e.0 != bg || e.1 == rect);
                match l.1.iter().find(|e| e.0 == bg) {
                    Some(e) => e.2,
                    None => {
                        let v = shot.mean_luminance(rect);
                        l.1.push((bg, rect, v));
                        v
                    }
                }
            });
            TEXT_LUM.with(|c| c.set(lum));
            canvas.rounded(shape, radius, DIM, island_core::glass::glass_dim(lum), None);
        }
        None => canvas.rounded(shape, radius, island_core::sequoia::SOLID_PANEL, NO_SHOT_ALPHA, None),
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

/// Turns acrylic behind `hwnd` (the bar) on or off.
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

extern "system" fn backdrop_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // Never activated; DWM is told it is, as for any backdrop.
    let wparam = if msg == WM_NCACTIVATE { WPARAM(1) } else { wparam };
    // SAFETY: default handling with the arguments we were given.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// The composition objects a thread's backdrops share: its dispatcher queue (kept alive for the
/// thread's life) and compositor. None once they could not be made.
struct Comp {
    _queue: DispatcherQueueController,
    compositor: Compositor,
}

thread_local! {
    static COMP: RefCell<Option<Option<Rc<Comp>>>> = const { RefCell::new(None) };
}

fn comp() -> Option<Rc<Comp>> {
    COMP.with(|c| {
        c.borrow_mut()
            .get_or_insert_with(|| {
                let options = DispatcherQueueOptions {
                    dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
                    threadType: DQTYPE_THREAD_CURRENT,
                    apartmentType: DQTAT_COM_NONE,
                };
                // SAFETY: a dispatcher queue for this thread (its message loop pumps it).
                let made = unsafe { CreateDispatcherQueueController(options) }
                    .and_then(|queue| Ok(Comp { _queue: queue, compositor: Compositor::new()? }));
                match made {
                    Ok(c) => Some(Rc::new(c)),
                    Err(e) => {
                        island_core::log::write(&format!("glass: no compositor: {e}"));
                        None
                    }
                }
            })
            .clone()
    })
}

/// Set once a backdrop window could not get its blur.
static LIVE_FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A live-blurred, rounded patch of screen right under a panel window: a window with no
/// redirection surface hosting one composition visual, DWM's host backdrop (the blurred screen
/// behind it) clipped to the panel's own rounded rect. DWM's system backdrop and the accent blur
/// both ignore the window region and keep their 8 DIP corners, which showed as a tighter blurred
/// layer inside a 16 DIP panel. Click-through, never activated; destroyed with its owner (the
/// panel's Canvas).
pub struct Backdrop {
    hwnd: HWND,
    _target: DesktopWindowTarget,
    visual: SpriteVisual,
    clip: CompositionRoundedRectangleGeometry,
    last: Option<((i32, i32, i32, i32), i32, f32)>,
}

impl Backdrop {
    /// None when the live blur is unavailable; from then on the material is the captured blur,
    /// so no window is made and dropped every frame.
    pub fn new() -> Option<Backdrop> {
        let b = Backdrop::create();
        if b.is_none() {
            LIVE_FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        b
    }

    fn create() -> Option<Backdrop> {
        let comp = comp()?;
        // SAFETY: class registration and window creation on this thread with static strings.
        let hwnd = unsafe {
            let instance = GetModuleHandleW(PCWSTR::null()).ok()?;
            let class = WNDCLASSW { lpfnWndProc: Some(backdrop_proc), hInstance: instance.into(), lpszClassName: w!("KipShellBackdrop"), ..Default::default() };
            RegisterClassW(&class);
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP,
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
        let made = (|| -> windows::core::Result<Backdrop> {
            let on: BOOL = true.into();
            // SAFETY: a DWM attribute on our own window, from a local of the documented size.
            unsafe { DwmSetWindowAttribute(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, &on as *const BOOL as *const c_void, 4)? };
            let c = &comp.compositor;
            // SAFETY: our own window, alive for as long as the target (both dropped together).
            let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, true)? };
            let visual = c.CreateSpriteVisual()?;
            visual.SetBrush(&c.CreateHostBackdropBrush()?)?;
            let clip = c.CreateRoundedRectangleGeometry()?;
            visual.SetClip(&c.CreateGeometricClipWithGeometry(&clip)?)?;
            target.SetRoot(&visual)?;
            Ok(Backdrop { hwnd, _target: target, visual, clip, last: None })
        })();
        match made {
            Ok(b) => Some(b),
            Err(e) => {
                island_core::log::write(&format!("glass: no live backdrop: {e}"));
                // SAFETY: our own window, created above.
                let _ = unsafe { DestroyWindow(hwnd) };
                None
            }
        }
    }

    /// Covers `rect` (screen px) with `radius` px corners right under `above`, at `opacity`.
    pub fn place(&mut self, rect: (i32, i32, i32, i32), radius: i32, opacity: f32, above: HWND) {
        let (w, h) = (rect.2 - rect.0, rect.3 - rect.1);
        if w <= 0 || h <= 0 {
            return self.hide();
        }
        if self.last.map(|(r, rad, _)| (r.2 - r.0, r.3 - r.1, rad)) != Some((w, h, radius)) {
            let size = Vector2 { X: w as f32, Y: h as f32 };
            let _ = self.visual.SetSize(size);
            let _ = self.clip.SetSize(size);
            let _ = self.clip.SetCornerRadius(Vector2 { X: radius as f32, Y: radius as f32 });
        }
        if self.last.map(|l| l.2) != Some(opacity) {
            let _ = self.visual.SetOpacity(opacity);
        }
        // SAFETY: position of our own window, re-stacked every time: the panel may have been raised above it since.
        let _ = unsafe { SetWindowPos(self.hwnd, above, rect.0, rect.1, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW) };
        self.last = Some((rect, radius, opacity));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_blur_averages_neighbours_and_keeps_alpha() {
        // 3x1: black, white, black.
        let src = [0, 0, 0, 255, 255, 255, 255, 255, 0, 0, 0, 255];
        let out = box_blur(&src, 3, 1);
        assert_eq!(&out[4..8], &[85, 85, 85, 255], "the middle averages all three");
        assert_eq!(&out[0..4], &[127, 127, 127, 255], "an edge averages the two it has");
    }

    #[test]
    fn saturate_pushes_colour_away_from_grey_and_leaves_grey_alone() {
        let mut px = [100, 100, 100, 255, 50, 100, 250, 255];
        saturate(&mut px, 1.2);
        assert_eq!(&px[0..4], &[100, 100, 100, 255]);
        // BGRA: red 250 rises (clamped), blue 50 falls.
        assert!(px[6] == 255 && px[4] < 50, "{px:?}");
    }

    #[test]
    fn mean_luminance_reads_only_the_pixels_under_the_rect() {
        // 4x2 at DOWN: left half white, right half black, origin (100, 0).
        let mut px = Vec::new();
        for _ in 0..2 {
            for x in 0..4 {
                let v = if x < 2 { 255 } else { 0 };
                px.extend([v, v, v, 255]);
            }
        }
        let shot = Shot { px, w: 4, h: 2, origin: (100, 0), generation: 1 };
        let d = DOWN;
        assert!((shot.mean_luminance((100, 0, 100 + 2 * d, 2 * d)) - 1.0).abs() < 1e-3);
        assert_eq!(shot.mean_luminance((100 + 2 * d, 0, 100 + 4 * d, 2 * d)), 0.0);
        assert_eq!(shot.mean_luminance((0, 0, 10, 10)), 0.0, "off the shot");
    }
}
