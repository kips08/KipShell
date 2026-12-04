//! Drawing helpers shared by the popover pages, and the hover fades on their parts.

use crate::canvas::{Canvas, Font};
use island_core::bar::Rgb;
use island_core::control_layout::{Rect, PAD};
use island_core::motion::{linear, Tween, HOVER_ALPHA, HOVER_FADE, PRESS_ALPHA};
use std::collections::HashMap;
use std::hash::Hash;
use std::time::Instant;

pub const WHITE: Rgb = Rgb(255, 255, 255);
pub const ACCENT: Rgb = island_core::sequoia::BLUE;
pub const GRAPH: Rgb = Rgb(89, 158, 255);
pub const INK: Rgb = Rgb(40, 40, 46);
pub const CARD_RADIUS: f32 = 14.0;
/// The hover box inside pages: the bar's macOS-style rounded rectangle.
pub const HOVER_RADIUS: f32 = 5.0;
const HISTORY: f32 = 60.0;
pub const CHEVRON_RIGHT: &str = "\u{E76C}";
pub const CHEVRON_LEFT: &str = "\u{E76B}";
pub const CHECK: &str = "\u{E73E}";

/// A page's drawing context: the canvas, its scale, where the page's (0, 0) is in the window,
/// and how visible the page is (crossfades).
pub struct Ui<'a> {
    pub canvas: &'a mut Canvas,
    pub scale: f32,
    pub origin: (f32, f32),
    pub alpha: f32,
    pub now: Instant,
}

impl Ui<'_> {
    /// Page DIP rect -> window px.
    pub fn at(&self, r: Rect) -> Rect {
        let s = self.scale;
        (self.origin.0 + r.0 * s, self.origin.1 + r.1 * s, self.origin.0 + r.2 * s, self.origin.1 + r.3 * s)
    }

    pub fn point(&self, x: f32, y: f32) -> (f32, f32) {
        (self.origin.0 + x * self.scale, self.origin.1 + y * self.scale)
    }

    pub fn card(&mut self, r: Rect, hover: f32) {
        self.module(r, CARD_RADIUS, hover);
    }

    /// A Control Center module: a rounded card with its own corner radius, a faint lift over the
    /// panel and a hairline rim, like Sequoia's.
    pub fn module(&mut self, r: Rect, radius: f32, hover: f32) {
        let rr = self.at(r);
        let rim = Some((WHITE, 0.5 * island_core::sequoia::RIM_INNER * self.alpha));
        // Softer on bright captured glass, so text keeps 4.5:1 (core glass tests).
        let lift = (0.08 + 0.05 * hover) * crate::glass::white();
        self.canvas.rounded(rr, radius * self.scale, WHITE, lift * self.alpha, rim);
    }

    /// `sym` (SF Symbols, Segoe fallback) centred in `r` at the icon size, white.
    pub fn symbol(&mut self, sym: island_core::symbols::Symbol, r: Rect, alpha: f32) {
        let rr = self.at(r);
        self.canvas.symbol(sym, rr, 15.0 * self.scale, WHITE, crate::glass::text_alpha(alpha) * self.alpha);
    }

    /// A progress ring from twelve o'clock, clockwise: a faint full track and `value` 0..1 of it lit.
    pub fn ring(&mut self, center: (f32, f32), radius: f32, value: f32, width: f32) {
        let (c, r, w, a) = (self.point(center.0, center.1), radius * self.scale, width * self.scale, self.alpha);
        let at = |t: f32| {
            let angle = t * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
            (c.0 + r * angle.cos(), c.1 + r * angle.sin())
        };
        const STEPS: usize = 48;
        let lit = (value.clamp(0.0, 1.0) * STEPS as f32).round() as usize;
        for i in 0..STEPS {
            let (p, q) = (at(i as f32 / STEPS as f32), at((i + 1) as f32 / STEPS as f32));
            let (rgb, alpha) = if i < lit { (GRAPH, 1.0) } else { (WHITE, 0.15) };
            self.canvas.line(p, q, rgb, alpha * a, w);
        }
    }

    /// The hover box over `r`: `lit` 0..1 from `Hovers::lit`, pressed when `lit` > 1.
    pub fn hover_box(&mut self, r: Rect, lit: f32) {
        if lit > 0.001 {
            let rr = self.at(r);
            let a = if lit > 1.0 { PRESS_ALPHA } else { HOVER_ALPHA * lit };
            self.canvas.rounded(rr, HOVER_RADIUS * self.scale, WHITE, a * self.alpha, None);
        }
    }

    pub fn label(&mut self, s: &str, font: Font, r: Rect, right: bool, alpha: f32) {
        let rr = self.at(r);
        self.canvas.text_in(s, font, rr, right, WHITE, crate::glass::text_alpha(alpha) * self.alpha);
    }

    /// An empty list: a glyph and one faint line, centred in `r`.
    pub fn empty(&mut self, r: Rect, glyph: &str, text: &str) {
        let rr = self.at(r);
        let icon = Font::Sized(crate::canvas::Face::Icons, false, 140);
        self.canvas.empty_line(rr, glyph, icon, text, Font::Body, WHITE, crate::glass::text_alpha(0.55) * self.alpha);
    }

    pub fn centered(&mut self, s: &str, font: Font, r: Rect, rgb: Rgb, alpha: f32) {
        let rr = self.at(r);
        self.canvas.centered(s, font, rr, rgb, alpha * self.alpha);
    }

    /// Title and subtitle beside a tile's circle, or under a section's top edge.
    pub fn two_lines(&mut self, r: Rect, title: &str, sub: &str) {
        let mid = (r.1 + r.3) / 2.0;
        self.label(title, Font::Text, (r.0, mid - 17.0, r.2, mid), false, 0.95);
        self.label(sub, Font::Body, (r.0, mid, r.2, mid + 16.0), false, 0.6);
    }

    /// A card with a round toggle on the left; `on` None means unavailable.
    pub fn tile(&mut self, r: Rect, hover: (f32, f32), glyph: &str, on: Option<bool>, title: &str, sub: &str) {
        self.card(r, hover.0);
        let (cx, cy, rad) = (r.0 + PAD + 18.0, (r.1 + r.3) / 2.0, 18.0);
        let center = self.point(cx, cy);
        let fill = if on == Some(true) { (ACCENT, 1.0) } else { (WHITE, 0.14 + 0.08 * hover.1) };
        self.canvas.circle(center, rad * self.scale, fill.0, fill.1 * self.alpha);
        let a = if on.is_some() { 1.0 } else { 0.4 };
        self.centered(glyph, Font::Icon, (cx - rad, cy - rad, cx + rad, cy + rad), WHITE, a);
        self.two_lines((cx + rad + 10.0, r.1, r.2 - PAD, r.3), title, sub);
    }

    /// A filled bar from the left (no knob), the glyph in its left end.
    pub fn slider(&mut self, r: Rect, value: f32, glyph: &str, glyph_hover: f32) {
        let (h, s, a) = (r.3 - r.1, self.scale, self.alpha);
        let rr = self.at(r);
        self.canvas.rounded(rr, h / 2.0 * s, WHITE, 0.12 * a, None);
        let end = r.0 + h + value.clamp(0.0, 1.0) * (r.2 - r.0 - h);
        let fr = self.at((r.0, r.1, end, r.3));
        self.canvas.rounded(fr, h / 2.0 * s, WHITE, 0.92 * a, None);
        let gr = self.at((r.0, r.1, r.0 + h, r.3));
        if glyph_hover > 0.001 {
            self.canvas.circle(((gr.0 + gr.2) / 2.0, (gr.1 + gr.3) / 2.0), (h / 2.0 - 2.0) * s, INK, 0.12 * glyph_hover * a);
        }
        self.canvas.centered(glyph, Font::Icon, gr, INK, 0.85 * a);
    }

    /// The last minute of values, newest at the right edge.
    pub fn graph(&mut self, g: Rect, history: &[f32]) {
        let (s, a) = (self.scale, self.alpha);
        let gr = self.at(g);
        self.canvas.rounded(gr, 8.0 * s, WHITE, 0.05 * a, None);
        let inset = 4.0 * s;
        let (w, h) = (gr.2 - gr.0, gr.3 - gr.1 - 2.0 * inset);
        let step = w / (HISTORY - 1.0);
        let n = history.len();
        let point = |i: usize, v: f32| (gr.2 - (n - 1 - i) as f32 * step, gr.3 - inset - v.clamp(0.0, 1.0) * h);
        if n > 1 {
            let points: Vec<(f32, f32)> = history.iter().enumerate().map(|(i, v)| point(i, *v)).collect();
            self.canvas.area(&points, gr.3 - 1.0, GRAPH, 0.35 * a);
        }
        for i in 1..n {
            self.canvas.line(point(i - 1, history[i - 1]), point(i, history[i]), GRAPH, a, 1.5 * s);
        }
    }

    /// A full-width text row with a hover box, for links like "Pengaturan suara…": the text lines
    /// up with the page's labels and the box reaches past it (`link_box`, also the link's hit area).
    pub fn link(&mut self, r: Rect, text: &str, lit: f32) {
        self.hover_box(link_box(r), lit);
        self.label(text, Font::Body, r, false, 0.8);
    }
}

/// A link row's hover box and hit area: its row reaching `LINK_REACH` past the text on both sides.
pub fn link_box(r: Rect) -> Rect {
    const LINK_REACH: f32 = 6.0;
    (r.0 - LINK_REACH, r.1, r.2 + LINK_REACH, r.3)
}

/// Hover fades per part of a page (linear 0.09 s), plus which part is held down.
pub struct Hovers<K: Copy + Eq + Hash> {
    fades: HashMap<K, Tween>,
    pub hover: Option<K>,
    pub pressed: Option<K>,
}

impl<K: Copy + Eq + Hash> Default for Hovers<K> {
    fn default() -> Self {
        Hovers { fades: HashMap::new(), hover: None, pressed: None }
    }
}

impl<K: Copy + Eq + Hash> Hovers<K> {
    /// Moves the hover to `k`; true when it changed.
    pub fn set(&mut self, k: Option<K>, now: Instant) -> bool {
        if k == self.hover {
            return false;
        }
        if let Some(old) = self.hover {
            if let Some(t) = self.fades.get_mut(&old) {
                t.to(0.0, HOVER_FADE, linear, now);
            }
        }
        if let Some(new) = k {
            self.fades.entry(new).or_insert_with(|| Tween::rest(0.0)).to(1.0, HOVER_FADE, linear, now);
        }
        self.hover = k;
        true
    }

    /// 0..1 while hovered or fading, 2 while pressed under the cursor.
    pub fn lit(&self, k: K, now: Instant) -> f32 {
        if self.pressed == Some(k) && self.hover == Some(k) {
            return 2.0;
        }
        self.fades.get(&k).map_or(0.0, |t| t.value(now))
    }

    pub fn busy(&mut self, now: Instant) -> bool {
        self.fades.retain(|_, t| !(t.done(now) && t.target() == 0.0));
        self.fades.values().any(|t| !t.done(now))
    }

    pub fn clear(&mut self) {
        *self = Hovers::default();
    }
}

/// The clipboard's text, control characters (newlines, tabs) removed; None when it holds no text.
pub fn clipboard_text(owner: windows::Win32::Foundation::HWND) -> Option<String> {
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;
    // SAFETY: opens the clipboard for our window, locks its text handle, copies at most the
    // locked size up to the first NUL, then unlocks and closes it.
    unsafe {
        OpenClipboard(owner).ok()?;
        let text = (|| {
            let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
            let global = HGLOBAL(handle.0);
            let ptr = GlobalLock(global) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let max = GlobalSize(global) / 2;
            let slice = std::slice::from_raw_parts(ptr, max);
            let len = slice.iter().position(|&c| c == 0).unwrap_or(max);
            let s = String::from_utf16_lossy(&slice[..len]);
            let _ = GlobalUnlock(global);
            Some(s)
        })();
        let _ = CloseClipboard();
        // The text may be a password: wipe the unfiltered copy once the filtered one is made.
        text.map(|t| {
            let kept = t.chars().filter(|c| !c.is_control()).collect();
            let mut bytes = t.into_bytes();
            bytes.fill(0);
            std::hint::black_box(&bytes);
            kept
        })
    }
}
