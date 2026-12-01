//! "Kaca blur" (settings `appearance.glass`): KipShell's own Liquid Glass.
//!
//! Windows' acrylic blurs with a large fixed radius, so it always looks frosted. Instead, just
//! before a popover, Settings or the dock shows, the screen is captured once at a quarter size
//! and lightly blurred; each panel draws its part of that picture as its background (the glass
//! stays still while the panel moves over it, like real glass), dims it a little for the text
//! and adds the specular edge. Windows already on screen are left out of the capture for that
//! one frame only (WDA_EXCLUDEFROMCAPTURE), so they stay in the user's screenshots.
//! Spike: examples/glass_spike.rs (acrylic) and the capture spike in this commit's history.
//!
//! The bar is always visible and can't be captured without itself, so it keeps acrylic
//! (SetWindowCompositionAttribute, undocumented but stable since Windows 10, looked up at run
//! time).

use crate::canvas::Canvas;
use island_core::bar::Rgb;
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::rc::Rc;
use windows::core::{s, w};
use windows::Win32::Foundation::{BOOL, HWND, RECT};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject, SetBrushOrgEx, SetStretchBltMode,
    StretchBlt, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, HALFTONE, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::WindowsAndMessaging::{IsWindowVisible, SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE};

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

/// Strength of the white sheen and cards on the panel drawn last: softer on bright glass.
pub fn white() -> f32 {
    island_core::glass::glass_white(TEXT_LUM.with(Cell::get))
}

/// Strength of the specular rim and refraction ring on the panel drawn last.
pub fn edge() -> f32 {
    island_core::glass::edge_strength(TEXT_LUM.with(Cell::get))
}

pub fn enabled() -> bool {
    ON.with(Cell::get)
}

pub fn set_enabled(on: bool) {
    ON.with(|c| c.set(on));
    if !on {
        SHOT.with(|s| s.borrow_mut().take());
    }
}

/// The bar's fill alpha: solid, or see-through over its acrylic.
pub fn fill_alpha() -> f32 {
    if enabled() && composition().is_some() { FILL_ALPHA } else { 1.0 }
}

/// Captures `screen` (px) for the glass, leaving out `ours` that are on screen for that frame.
/// Does nothing while glass is off.
pub fn capture(screen: RECT, ours: &[HWND]) {
    if !enabled() {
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

/// A panel's background at window position `at` (screen px): solid with a faint border, or
/// glass (the capture behind it, dimmed, with the specular edge). `bg` also names the panel
/// (popover, Settings, dock) for the per-capture luminance.
pub fn panel(canvas: &mut Canvas, shape: (f32, f32, f32, f32), radius: f32, bg: Rgb, at: (i32, i32)) {
    TEXT_LUM.with(|c| c.set(0.0));
    if !enabled() {
        canvas.rounded(shape, radius, bg, 1.0, Some((Rgb(255, 255, 255), 0.12)));
        return;
    }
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
        None => canvas.rounded(shape, radius, bg, NO_SHOT_ALPHA, None),
    }
    canvas.glass_edge(shape, radius, white(), edge());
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
