//! Draws with Direct2D into a 32-bit premultiplied DIB and puts it on a layered
//! window with UpdateLayeredWindow, the way the mod's bar does (no DirectComposition).

use island_core::bar::Rgb;
use island_core::symbols::{from_segoe, pick, Glyph, Symbol};
use windows::Foundation::Numerics::Matrix3x2;
use windows::core::{w, Result, HSTRING};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1DCRenderTarget, ID2D1Factory, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_BITMAP_PROPERTIES, D2D1_ELLIPSE, D2D1_ROUNDED_RECT, D2D1_DRAW_TEXT_OPTIONS, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, SRCCOPY, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER,
    BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC,
};
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

/// Text fonts are SF Pro Text (Display for `Face::Display`) when installed, else Segoe UI Variable.
#[derive(Clone, Copy)]
pub enum Font {
    /// Medium 13 px × scale (the bar's item and clock font).
    Text,
    /// Segoe Fluent Icons 15 px × scale.
    Icon,
    /// Normal 10 px: captions (the smallest text outside the bar's meters).
    Small,
    /// SemiBold 11 px: the CPU/RAM value.
    Value,
    /// Normal 11.5 px: body text in popovers and Settings.
    Body,
    /// Segoe UI Emoji 13 px, drawn in colour (weather).
    Emoji,
    /// Normal 12.5 px: the media title.
    Title,
    /// Any face, weight (true: SemiBold) and size in tenths of a px (the media panel's sizes).
    Sized(Face, bool, u16),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Face {
    Text,
    Display,
    Icons,
    /// SF Pro's SF Symbols glyphs (only through `Canvas::symbol`, which checks they exist).
    Symbols,
}

impl Font {
    fn options(self) -> D2D1_DRAW_TEXT_OPTIONS {
        match self {
            Font::Emoji => D2D1_DRAW_TEXT_OPTIONS(D2D1_DRAW_TEXT_OPTIONS_CLIP.0 | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT.0),
            _ => D2D1_DRAW_TEXT_OPTIONS_CLIP,
        }
    }
}

/// The fill for a see-through bar: invisible, but alpha 1/255 keeps it clickable.
pub const CLEAR_ALPHA: f32 = 1.0 / 255.0;

pub struct Canvas {
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    target: ID2D1DCRenderTarget,
    dc: HDC,
    bitmap: HBITMAP,
    width: i32,
    height: i32,
    scale: f32,
    text: Option<IDWriteTextFormat>,
    icon: Option<IDWriteTextFormat>,
    small: Option<IDWriteTextFormat>,
    value: Option<IDWriteTextFormat>,
    body: Option<IDWriteTextFormat>,
    emoji: Option<IDWriteTextFormat>,
    title: Option<IDWriteTextFormat>,
    sized: std::collections::HashMap<(Face, bool, u16), IDWriteTextFormat>,
    /// Draws a soft dark shadow under text: on a see-through bar it keeps text readable on light wallpaper.
    pub text_shadow: bool,
    /// The glass capture as a bitmap of this target, and the capture it was made from.
    backdrop: Option<(u64, ID2D1Bitmap)>,
    /// This frame's live-glass panel (window px after the transform, radius px), set by `glass::panel`.
    live: Option<((f32, f32, f32, f32), f32)>,
    /// The acrylic window kept under this canvas's window while it shows a live-glass panel.
    live_window: Option<crate::glass::Backdrop>,
}

/// Room a panel's `shadow` takes around it, DIP: left and right, top, bottom. The top is no more
/// than a popover's gap under the bar, so its shadow pixels never cover (and catch clicks on) the bar.
pub const SHADOW_MARGIN: (f32, f32, f32) = (24.0, 8.0, 36.0);

/// `SHADOW_MARGIN` in whole px (side, top, bottom), so the panel stays on pixel edges.
pub fn shadow_margin(scale: f32) -> (f32, f32, f32) {
    ((SHADOW_MARGIN.0 * scale).round(), (SHADOW_MARGIN.1 * scale).round(), (SHADOW_MARGIN.2 * scale).round())
}

/// A point in a window with a shadow margin (px) as panel DIP, and whether it is on the panel
/// (`panel` px wide and high); a point in the shadow is not.
pub fn panel_point(pt: (f32, f32), scale: f32, panel: (f32, f32)) -> ((f32, f32), bool) {
    let (side, top, _) = shadow_margin(scale);
    let (x, y) = (pt.0 - side, pt.1 - top);
    ((x / scale, y / scale), x >= 0.0 && y >= 0.0 && x < panel.0 && y < panel.1)
}

/// The character and font `sym` is drawn with (a drawn Wi-Fi level measures as SF's wifi).
fn symbol_glyph(sym: Symbol, tenths: u16) -> (String, Font) {
    match pick(sym, crate::fonts::has_sf) {
        Glyph::Sf(c) => (c.to_string(), Font::Sized(Face::Symbols, false, tenths)),
        Glyph::Segoe(c) => (c.to_string(), Font::Sized(Face::Icons, false, tenths)),
        Glyph::Drawn(_) => (Symbol::Wifi(3).sf().and_then(char::from_u32).unwrap_or(' ').to_string(), Font::Sized(Face::Symbols, false, tenths)),
    }
}

/// A lone Segoe Fluent Icons glyph in an icon font, as its SF Symbols glyph at the same size when
/// SF Pro has it: every page that still names Segoe glyphs draws SF Symbols. Else None (unchanged).
fn sf_swap(s: &str, font: Font) -> Option<(String, Font)> {
    let tenths = match font {
        Font::Icon => 150,
        Font::Sized(Face::Icons, _, t) => t,
        _ => return None,
    };
    let mut chars = s.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else { return None };
    let (sf, font) = symbol_glyph(from_segoe(c)?, tenths);
    // A weak Wi-Fi level through text is SF's full wifi (a toggle shows the radio, not its signal).
    matches!(font, Font::Sized(Face::Symbols, ..)).then_some((sf, font))
}

/// A soft drop shadow under text on a see-through bar: two faint passes, 1 and 2 px down.
const TEXT_SHADOW: [(f32, f32); 2] = [(1.0, 0.18), (2.0, 0.10)];

fn color(rgb: Rgb, alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: rgb.0 as f32 / 255.0, g: rgb.1 as f32 / 255.0, b: rgb.2 as f32 / 255.0, a: alpha }
}

impl Canvas {
    pub fn new() -> Result<Canvas> {
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            // Software: a 28 px strip needs no GPU, and the GPU driver alone costs ~30 MB of RAM.
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            ..Default::default()
        };
        // SAFETY: plain factory and render-target creation; `props` outlives the call.
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let target = d2d.CreateDCRenderTarget(&props)?;
            // ClearType needs an opaque background; a layered window has none.
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let dc = CreateCompatibleDC(None);
            Ok(Canvas {
                d2d,
                dwrite,
                target,
                dc,
                bitmap: HBITMAP::default(),
                width: 0,
                height: 0,
                scale: 0.0,
                text: None,
                icon: None,
                small: None,
                value: None,
                body: None,
                emoji: None,
                title: None,
                sized: std::collections::HashMap::new(),
                text_shadow: false,
                backdrop: None,
                live: None,
                live_window: None,
            })
        }
    }

    fn format(&self, family: &str, weight: DWRITE_FONT_WEIGHT, size: f32) -> Result<IDWriteTextFormat> {
        // SAFETY: creates a text format from owned strings; the trimming sign is created from it.
        unsafe {
            let f = self.dwrite.CreateTextFormat(
                &HSTRING::from(family),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("id-id"),
            )?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            let sign = self.dwrite.CreateEllipsisTrimmingSign(&f)?;
            let trimming = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
            f.SetTrimming(&trimming, &sign)?;
            Ok(f)
        }
    }

    /// Starts a frame of `width`×`height` pixels, cleared to transparent.
    pub fn begin(&mut self, width: i32, height: i32, scale: f32) -> Result<()> {
        if scale != self.scale {
            let text = crate::fonts::text_family();
            self.text = Some(self.format(text, DWRITE_FONT_WEIGHT_MEDIUM, 13.0 * scale)?);
            self.icon = Some(self.format("Segoe Fluent Icons", DWRITE_FONT_WEIGHT_NORMAL, 15.0 * scale)?);
            self.small = Some(self.format(text, DWRITE_FONT_WEIGHT_NORMAL, 10.0 * scale)?);
            self.body = Some(self.format(text, DWRITE_FONT_WEIGHT_NORMAL, 11.5 * scale)?);
            self.value = Some(self.format(text, DWRITE_FONT_WEIGHT_SEMI_BOLD, 11.0 * scale)?);
            self.emoji = Some(self.format("Segoe UI Emoji", DWRITE_FONT_WEIGHT_NORMAL, 13.0 * scale)?);
            self.title = Some(self.format(text, DWRITE_FONT_WEIGHT_NORMAL, 12.5 * scale)?);
            self.sized.clear();
            self.scale = scale;
        }
        if (width, height) != (self.width, self.height) {
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height, // top-down rows
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            // SAFETY: a new DIB is selected into our own DC; the old one is deleted after it is deselected.
            unsafe {
                let bitmap = CreateDIBSection(self.dc, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
                SelectObject(self.dc, bitmap);
                if !self.bitmap.is_invalid() {
                    let _ = DeleteObject(self.bitmap);
                }
                self.bitmap = bitmap;
            }
            self.width = width;
            self.height = height;
        }
        self.live = None;
        let rect = RECT { left: 0, top: 0, right: width, bottom: height };
        // SAFETY: binds the render target to our DC and its selected DIB for this frame.
        unsafe {
            self.target.BindDC(self.dc, &rect)?;
            self.target.BeginDraw();
            self.target.Clear(Some(&D2D1_COLOR_F::default()));
        }
        Ok(())
    }

    pub fn fill(&mut self, rect: (f32, f32, f32, f32), rgb: Rgb, alpha: f32) {
        let r = D2D_RECT_F { left: rect.0, top: rect.1, right: rect.2, bottom: rect.3 };
        // SAFETY: draws inside an open BeginDraw; the brush lives for the call.
        unsafe {
            if let Ok(brush) = self.target.CreateSolidColorBrush(&color(rgb, alpha), None) {
                self.target.FillRectangle(&r, &brush);
            }
        }
    }

    /// The Windows 11 logo (four squares), `size` px wide, vertically centred at `x`. Returns `size`.
    /// Drawn, not a glyph: Segoe Fluent Icons has no Windows logo (the mod's U+E782 is missing).
    pub fn windows_logo(&mut self, x: f32, size: f32, rgb: Rgb, alpha: f32) -> f32 {
        let top = ((self.height as f32 - size) / 2.0).round();
        self.windows_logo_at(x, top, size, rgb, alpha);
        size
    }

    /// The Windows logo with its top-left corner at (`x`, `top`).
    pub fn windows_logo_at(&mut self, x: f32, top: f32, size: f32, rgb: Rgb, alpha: f32) {
        let gap = (size / 13.0).max(1.0);
        let cell = (size - gap) / 2.0;
        for (dx, dy) in [(0.0, 0.0), (cell + gap, 0.0), (0.0, cell + gap), (cell + gap, cell + gap)] {
            self.fill((x + dx, top + dy, x + dx + cell, top + dy + cell), rgb, alpha);
        }
    }

    fn layout_format(&mut self, font: Font) -> Option<IDWriteTextFormat> {
        match font {
            Font::Text => self.text.clone(),
            Font::Icon => self.icon.clone(),
            Font::Small => self.small.clone(),
            Font::Value => self.value.clone(),
            Font::Body => self.body.clone(),
            Font::Emoji => self.emoji.clone(),
            Font::Title => self.title.clone(),
            Font::Sized(face, semibold, tenths) => {
                if let Some(f) = self.sized.get(&(face, semibold, tenths)) {
                    return Some(f.clone());
                }
                let family = match face {
                    Face::Text => crate::fonts::text_family(),
                    Face::Display => crate::fonts::display_family(),
                    Face::Icons => "Segoe Fluent Icons",
                    Face::Symbols => crate::fonts::SYMBOL_FAMILY,
                };
                let weight = if semibold { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
                let f = self.format(family, weight, tenths as f32 / 10.0 * self.scale).ok()?;
                self.sized.insert((face, semibold, tenths), f.clone());
                Some(f)
            }
        }
    }

    /// Height of `s` wrapped to `width` px.
    pub fn measure_wrapped(&mut self, s: &str, font: Font, width: f32) -> f32 {
        let Some(format) = self.layout_format(font) else { return 0.0 };
        let text: Vec<u16> = s.encode_utf16().collect();
        let mut metrics = DWRITE_TEXT_METRICS::default();
        // SAFETY: lays out an owned UTF-16 buffer and reads its metrics.
        unsafe {
            match self.dwrite.CreateTextLayout(&text, &format, width.max(1.0), f32::MAX) {
                Ok(layout) if layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP).is_ok() && layout.GetMetrics(&mut metrics).is_ok() => metrics.height,
                _ => 0.0,
            }
        }
    }

    /// `s` wrapped inside `rect`, left-aligned or centred, vertically centred.
    pub fn text_wrapped(&mut self, s: &str, font: Font, rect: (f32, f32, f32, f32), center: bool, rgb: Rgb, alpha: f32) {
        let Some(format) = self.layout_format(font) else { return };
        let text: Vec<u16> = s.encode_utf16().collect();
        // SAFETY: lays out an owned buffer and draws it inside an open BeginDraw.
        unsafe {
            let Ok(layout) = self.dwrite.CreateTextLayout(&text, &format, (rect.2 - rect.0).max(1.0), (rect.3 - rect.1).max(1.0)) else { return };
            let _ = layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            if center {
                let _ = layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
            }
            if let Ok(brush) = self.target.CreateSolidColorBrush(&color(rgb, alpha), None) {
                self.target.DrawTextLayout(D2D_POINT_2F { x: rect.0, y: rect.1 }, &layout, &brush, font.options());
            }
        }
    }

    /// Width of `s` in pixels on one line.
    pub fn measure(&mut self, s: &str, font: Font) -> f32 {
        self.measure_cut(s, font, f32::MAX)
    }

    /// Width `text` would use with the same `max_width`: the ellipsis-cut width when it doesn't fit.
    pub fn measure_cut(&mut self, s: &str, font: Font, max_width: f32) -> f32 {
        if let Some((s, font)) = sf_swap(s, font) {
            return self.measure_cut(&s, font, max_width);
        }
        let Some(format) = self.layout_format(font) else { return 0.0 };
        let text: Vec<u16> = s.encode_utf16().collect();
        let mut metrics = DWRITE_TEXT_METRICS::default();
        // SAFETY: lays out an owned UTF-16 buffer and reads its metrics.
        unsafe {
            match self.dwrite.CreateTextLayout(&text, &format, max_width.max(1.0), self.height as f32) {
                // Trailing spaces count: a caret after "beli " must move past the space.
                Ok(layout) if layout.GetMetrics(&mut metrics).is_ok() => metrics.widthIncludingTrailingWhitespace.min(max_width),
                _ => 0.0,
            }
        }
    }

    /// Draws `s` at `x`, vertically centred, cut with an ellipsis at `max_width`. Returns the width used.
    pub fn text(&mut self, s: &str, font: Font, x: f32, max_width: f32, rgb: Rgb, alpha: f32) -> f32 {
        self.text_at(s, font, x, 0.0, max_width, rgb, alpha)
    }

    /// `text` moved down by `dy` pixels (negative: up), for the rise-and-fade transitions.
    #[allow(clippy::too_many_arguments)]
    pub fn text_at(&mut self, s: &str, font: Font, x: f32, dy: f32, max_width: f32, rgb: Rgb, alpha: f32) -> f32 {
        if let Some((s, font)) = sf_swap(s, font) {
            return self.text_at(&s, font, x, dy, max_width, rgb, alpha);
        }
        let Some(format) = self.layout_format(font) else { return 0.0 };
        let text: Vec<u16> = s.encode_utf16().collect();
        let mut metrics = DWRITE_TEXT_METRICS::default();
        // SAFETY: lays out an owned buffer and draws it inside an open BeginDraw; brushes live for the call.
        unsafe {
            let Ok(layout) = self.dwrite.CreateTextLayout(&text, &format, max_width.max(1.0), self.height as f32) else {
                return 0.0;
            };
            if self.text_shadow {
                for (down, a) in TEXT_SHADOW {
                    if let Ok(shadow) = self.target.CreateSolidColorBrush(&color(Rgb(0, 0, 0), a * alpha), None) {
                        self.target.DrawTextLayout(D2D_POINT_2F { x, y: dy + down * self.scale }, &layout, &shadow, D2D1_DRAW_TEXT_OPTIONS_CLIP);
                    }
                }
            }
            if let Ok(brush) = self.target.CreateSolidColorBrush(&color(rgb, alpha), None) {
                self.target.DrawTextLayout(D2D_POINT_2F { x, y: dy }, &layout, &brush, font.options());
            }
            let _ = layout.GetMetrics(&mut metrics);
        }
        metrics.width.min(max_width)
    }

    /// A bitmap of `width`×`height` premultiplied BGRA pixels, usable with `image` on this canvas.
    pub fn bitmap(&self, width: u32, height: u32, bgra: &[u8]) -> Option<ID2D1Bitmap> {
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        // SAFETY: `bgra` holds width × height × 4 bytes and outlives the call (D2D copies it).
        unsafe {
            self.target
                .CreateBitmap(D2D_SIZE_U { width, height }, Some(bgra.as_ptr() as _), width * 4, &props)
                .ok()
        }
    }

    pub fn image(&mut self, bitmap: &ID2D1Bitmap, rect: (f32, f32, f32, f32), alpha: f32) {
        let r = D2D_RECT_F { left: rect.0, top: rect.1, right: rect.2, bottom: rect.3 };
        // SAFETY: draws a bitmap made by this render target inside an open BeginDraw.
        unsafe { self.target.DrawBitmap(bitmap, Some(&r), alpha, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None) };
    }

    /// `bitmap` filling `rect` (cropped to keep its aspect) with rounded corners.
    pub fn image_rounded(&mut self, bitmap: &ID2D1Bitmap, rect: (f32, f32, f32, f32), radius: f32, alpha: f32) {
        let rr = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: rect.0, top: rect.1, right: rect.2, bottom: rect.3 }, radiusX: radius, radiusY: radius };
        // SAFETY: a brush over a bitmap of this render target, filled inside an open BeginDraw.
        unsafe {
            let size = bitmap.GetSize();
            if size.width <= 0.0 || size.height <= 0.0 {
                return;
            }
            let (rw, rh) = (rect.2 - rect.0, rect.3 - rect.1);
            let k = (rw / size.width).max(rh / size.height);
            let m = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: rect.0 + (rw - size.width * k) / 2.0, M32: rect.1 + (rh - size.height * k) / 2.0 };
            if let Ok(brush) = self.target.CreateBitmapBrush(bitmap, None, None) {
                brush.SetInterpolationMode(D2D1_BITMAP_INTERPOLATION_MODE_LINEAR);
                brush.SetTransform(&m);
                brush.SetOpacity(alpha);
                self.target.FillRoundedRectangle(&rr, &brush);
            }
        }
    }

    /// A rounded rectangle, optionally with a 1 px border of (colour, alpha).
    pub fn rounded(&mut self, rect: (f32, f32, f32, f32), radius: f32, fill: Rgb, fill_alpha: f32, border: Option<(Rgb, f32)>) {
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left: rect.0, top: rect.1, right: rect.2, bottom: rect.3 },
            radiusX: radius,
            radiusY: radius,
        };
        // SAFETY: draws inside an open BeginDraw; brushes live for the call.
        unsafe {
            if let Ok(brush) = self.target.CreateSolidColorBrush(&color(fill, fill_alpha), None) {
                self.target.FillRoundedRectangle(&rr, &brush);
            }
            if let Some((rgb, alpha)) = border {
                let inner = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: rect.0 + 0.5, top: rect.1 + 0.5, right: rect.2 - 0.5, bottom: rect.3 - 0.5 },
                    ..rr
                };
                if let Ok(brush) = self.target.CreateSolidColorBrush(&color(rgb, alpha), None) {
                    self.target.DrawRoundedRectangle(&inner, &brush, 1.0, None);
                }
            }
        }
    }

    /// The area under a line through `points` (px, left to right) down to `bottom`, filled with
    /// `rgb` fading from `alpha` at the line's highest point to nothing at `bottom`.
    pub fn area(&mut self, points: &[(f32, f32)], bottom: f32, rgb: Rgb, alpha: f32) {
        use windows::Win32::Graphics::Direct2D::Common::{D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D1_GRADIENT_STOP};
        use windows::Win32::Graphics::Direct2D::{D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES};
        let (Some(first), Some(last)) = (points.first(), points.last()) else { return };
        let top = points.iter().map(|p| p.1).fold(bottom, f32::min);
        let pt = |x: f32, y: f32| D2D_POINT_2F { x, y };
        // SAFETY: builds a path and a gradient brush from locals and fills inside an open BeginDraw.
        unsafe {
            let Ok(path) = self.d2d.CreatePathGeometry() else { return };
            let Ok(sink) = path.Open() else { return };
            sink.BeginFigure(pt(first.0, bottom), D2D1_FIGURE_BEGIN_FILLED);
            for p in points {
                sink.AddLine(pt(p.0, p.1));
            }
            sink.AddLine(pt(last.0, bottom));
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            if sink.Close().is_err() {
                return;
            }
            let stops = [D2D1_GRADIENT_STOP { position: 0.0, color: color(rgb, alpha) }, D2D1_GRADIENT_STOP { position: 1.0, color: color(rgb, 0.0) }];
            let Ok(stops) = self.target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: pt(0.0, top), endPoint: pt(0.0, bottom) };
            if let Ok(brush) = self.target.CreateLinearGradientBrush(&props, None, &stops) {
                self.target.FillGeometry(&path, &brush, None);
            }
        }
    }

    /// A battery as on macOS, as wide as `rect` (px) and centred in it: an outline, a nub and a
    /// fill exactly `percent` long (green while charging, red at 20% or less, else `rgb`).
    pub fn battery(&mut self, rect: (f32, f32, f32, f32), percent: u8, charging: bool, rgb: Rgb, alpha: f32) {
        let w = rect.2 - rect.0;
        let (h, nub) = ((w * 0.5).round(), (w * 0.08).max(1.0));
        let top = ((rect.1 + rect.3 - h) / 2.0).round();
        let body = (rect.0, top, rect.2 - nub - 1.0, top + h);
        self.rounded(body, h * 0.3, rgb, 0.0, Some((rgb, 0.55 * alpha)));
        self.rounded((body.2 + 1.0, top + h * 0.32, rect.2, top + h * 0.68), nub / 2.0, rgb, 0.55 * alpha, None);
        let pad = (h * 0.16).max(1.5);
        let inner = (body.0 + pad, body.1 + pad, body.2 - pad, body.3 - pad);
        let fill = match (charging, percent) {
            (true, _) => Rgb(48, 209, 88),
            (false, 0..=20) => Rgb(255, 69, 58),
            _ => rgb,
        };
        let end = inner.0 + (inner.2 - inner.0) * f32::from(percent.min(100)) / 100.0;
        self.rounded((inner.0, inner.1, end, inner.3), h * 0.15, fill, alpha, None);
    }

    /// The keyboard focus ring of a field that takes keys: a soft `rgb` halo just outside `rect` (px).
    pub fn focus_ring(&mut self, rect: (f32, f32, f32, f32), radius: f32, rgb: Rgb, alpha: f32) {
        let half = 1.5 * self.scale;
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left: rect.0 - half, top: rect.1 - half, right: rect.2 + half, bottom: rect.3 + half },
            radiusX: radius + half,
            radiusY: radius + half,
        };
        // SAFETY: draws inside an open BeginDraw; the brush lives for the call.
        unsafe {
            if let Ok(brush) = self.target.CreateSolidColorBrush(&color(rgb, 0.45 * alpha), None) {
                self.target.DrawRoundedRectangle(&rr, &brush, 2.0 * half, None);
            }
        }
    }

    /// A soft drop shadow under a panel at `rect` (px), without a blur bitmap: eight wider,
    /// lower, fainter rounded rects that add up to ~0.3 black at the edge and fade out by ~28 DIP.
    pub fn shadow(&mut self, rect: (f32, f32, f32, f32), radius: f32, alpha: f32) {
        let s = self.scale;
        for i in 1..=8 {
            let t = i as f32;
            let (grow, down) = (3.5 * t * s, t * s);
            // The top rises only into the top margin, fading out at its edge rather than being cut there.
            let lift = SHADOW_MARGIN.1 * t / 8.0 * s;
            let r = (rect.0 - grow, rect.1 - lift, rect.2 + grow, rect.3 + grow + down);
            self.rounded(r, radius + grow, Rgb(0, 0, 0), alpha * 0.075 * (1.0 - t / 9.0), None);
        }
    }

    /// The glass capture filling a rounded shape: capture pixel (i, j) lands at
    /// (dx + i * k, dy + j * k) window px, smoothly scaled up (that scaling is the blur).
    pub fn backdrop(&mut self, shot: &crate::glass::Shot, k: f32, dx: f32, dy: f32, rect: (f32, f32, f32, f32), radius: f32) {
        if self.backdrop.as_ref().map(|(g, _)| *g) != Some(shot.generation) {
            self.backdrop = self.bitmap(shot.w, shot.h, &shot.px).map(|b| (shot.generation, b));
        }
        let Some((_, bitmap)) = &self.backdrop else { return };
        let rr = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: rect.0, top: rect.1, right: rect.2, bottom: rect.3 }, radiusX: radius, radiusY: radius };
        let m = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: dx, M32: dy };
        // SAFETY: a brush over a bitmap of this render target, filled inside an open BeginDraw.
        unsafe {
            if let Ok(brush) = self.target.CreateBitmapBrush(bitmap, None, None) {
                brush.SetInterpolationMode(D2D1_BITMAP_INTERPOLATION_MODE_LINEAR);
                brush.SetTransform(&m);
                self.target.FillRoundedRectangle(&rr, &brush);
            }
        }
    }

    /// Liquid Glass light on a rounded shape: a soft sheen over its top (`sheen` scales it), a
    /// 1 px rim bright along the top edge and faint down the sides, and just inside it a soft
    /// refraction ring lit top-left (both scaled by `edge`). Gradients only, no bitmaps.
    pub fn glass_edge(&mut self, rect: (f32, f32, f32, f32), radius: f32, sheen: f32, edge: f32) {
        use windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP;
        use windows::Win32::Graphics::Direct2D::{D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES};
        let (left, top, right, bottom) = rect;
        let line = |end: (f32, f32)| D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: D2D_POINT_2F { x: left, y: top },
            endPoint: D2D_POINT_2F { x: end.0, y: end.1 },
        };
        let stops = |s: &[(f32, f32)], k: f32| -> Vec<D2D1_GRADIENT_STOP> {
            s.iter().map(|&(position, a)| D2D1_GRADIENT_STOP { position, color: color(Rgb(255, 255, 255), a * k) }).collect()
        };
        let rr = |inset: f32| D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left: left + inset, top: top + inset, right: right - inset, bottom: bottom - inset },
            radiusX: (radius - inset).max(0.0),
            radiusY: (radius - inset).max(0.0),
        };
        // Bright within the corner radius at the top, so the curve itself seems to catch light.
        let bend = (radius / (bottom - top).max(1.0)).clamp(0.02, 0.4);
        let (down, diagonal) = (line((left, bottom)), line((right, bottom)));
        let ring = stops(&island_core::glass::ring_stops(), edge * 0.5);
        let s = self.scale;
        // SAFETY: draws inside an open BeginDraw; the stop arrays and brushes live for the calls.
        unsafe {
            let brush = |st: &[D2D1_GRADIENT_STOP], l: &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES| {
                let c = self.target.CreateGradientStopCollection(st, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
                self.target.CreateLinearGradientBrush(l, None, &c).ok()
            };
            if let Some(b) = brush(&stops(&[(0.0, 0.10), (0.42, 0.0), (1.0, 0.0)], sheen), &down) {
                self.target.FillRoundedRectangle(&rr(0.0), &b);
            }
            // Two overlapping strokes, so the ring's edges fall off softly instead of reading as a line.
            if let Some(b) = brush(&ring, &diagonal) {
                self.target.DrawRoundedRectangle(&rr(2.5 * s), &b, 3.0 * s, None);
                self.target.DrawRoundedRectangle(&rr(2.0 * s), &b, 1.2 * s, None);
            }
            if let Some(b) = brush(&stops(&island_core::glass::rim_stops(bend), edge), &down) {
                self.target.DrawRoundedRectangle(&rr(0.5), &b, 1.0, None);
            }
        }
    }

    /// Marks `rect` (px, under the current transform) as this frame's live-glass panel: `present`
    /// puts the acrylic backdrop under it.
    pub fn live_backdrop(&mut self, rect: (f32, f32, f32, f32), radius: f32) {
        let mut m = Matrix3x2::default();
        // SAFETY: reads the render target's transform into a local.
        unsafe { self.target.GetTransform(&mut m) };
        let p = |x: f32, y: f32| (x * m.M11 + y * m.M21 + m.M31, x * m.M12 + y * m.M22 + m.M32);
        let (a, b) = (p(rect.0, rect.1), p(rect.2, rect.3));
        self.live = Some(((a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)), radius * m.M11.abs()));
    }

    /// Hides the live-glass backdrop (the window is being hidden without another `present`).
    pub fn hide_backdrop(&mut self) {
        if let Some(b) = &mut self.live_window {
            b.hide();
        }
    }

    /// macOS's panel edge: a 1 px dark line just outside `rect` and a faint white one just inside.
    pub fn sequoia_rim(&mut self, rect: (f32, f32, f32, f32), radius: f32) {
        use island_core::sequoia::{RIM_INNER, RIM_OUTER};
        let rr = |d: f32| D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left: rect.0 + d, top: rect.1 + d, right: rect.2 - d, bottom: rect.3 - d },
            radiusX: (radius - d).max(0.0),
            radiusY: (radius - d).max(0.0),
        };
        // SAFETY: draws inside an open BeginDraw; brushes live for the call.
        unsafe {
            if let Ok(b) = self.target.CreateSolidColorBrush(&color(Rgb(0, 0, 0), RIM_OUTER), None) {
                self.target.DrawRoundedRectangle(&rr(-0.5), &b, 1.0, None);
            }
            if let Ok(b) = self.target.CreateSolidColorBrush(&color(Rgb(255, 255, 255), RIM_INNER), None) {
                self.target.DrawRoundedRectangle(&rr(0.5), &b, 1.0, None);
            }
        }
    }

    pub fn circle(&mut self, center: (f32, f32), radius: f32, rgb: Rgb, alpha: f32) {
        let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: center.0, y: center.1 }, radiusX: radius, radiusY: radius };
        // SAFETY: draws inside an open BeginDraw; the brush lives for the call.
        unsafe {
            if let Ok(brush) = self.target.CreateSolidColorBrush(&color(rgb, alpha), None) {
                self.target.FillEllipse(&e, &brush);
            }
        }
    }

    /// A circle's outline, `width` px wide (the calendar's selected day).
    pub fn circle_outline(&mut self, center: (f32, f32), radius: f32, rgb: Rgb, alpha: f32, width: f32) {
        let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: center.0, y: center.1 }, radiusX: radius, radiusY: radius };
        // SAFETY: draws inside an open BeginDraw; the brush lives for the call.
        unsafe {
            if let Ok(brush) = self.target.CreateSolidColorBrush(&color(rgb, alpha), None) {
                self.target.DrawEllipse(&e, &brush, width, None);
            }
        }
    }

    /// `s` centred in `rect` (the fallback icon's letter).
    pub fn centered(&mut self, s: &str, font: Font, rect: (f32, f32, f32, f32), rgb: Rgb, alpha: f32) {
        if let Some((s, font)) = sf_swap(s, font) {
            return self.centered(&s, font, rect, rgb, alpha);
        }
        let Some(format) = self.layout_format(font) else { return };
        let text: Vec<u16> = s.encode_utf16().collect();
        // SAFETY: lays out an owned buffer and draws it inside an open BeginDraw.
        unsafe {
            let Ok(layout) = self.dwrite.CreateTextLayout(&text, &format, rect.2 - rect.0, rect.3 - rect.1) else { return };
            let _ = layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
            if self.text_shadow {
                for (down, a) in TEXT_SHADOW {
                    if let Ok(shadow) = self.target.CreateSolidColorBrush(&color(Rgb(0, 0, 0), a * alpha), None) {
                        self.target.DrawTextLayout(D2D_POINT_2F { x: rect.0, y: rect.1 + down * self.scale }, &layout, &shadow, D2D1_DRAW_TEXT_OPTIONS_CLIP);
                    }
                }
            }
            if let Ok(brush) = self.target.CreateSolidColorBrush(&color(rgb, alpha), None) {
                self.target.DrawTextLayout(D2D_POINT_2F { x: rect.0, y: rect.1 }, &layout, &brush, font.options());
            }
        }
    }

    /// `sym` centred in `rect` (px) at `size` DIP: its SF Symbols glyph when the installed SF Pro
    /// has it, else its Segoe Fluent Icons glyph; weaker Wi-Fi levels are SF's wifi, partly dimmed.
    pub fn symbol(&mut self, sym: Symbol, rect: (f32, f32, f32, f32), size: f32, rgb: Rgb, alpha: f32) {
        let tenths = (size * 10.0).round() as u16;
        match pick(sym, crate::fonts::has_sf) {
            Glyph::Segoe(c) => self.centered(&c.to_string(), Font::Sized(Face::Icons, false, tenths), rect, rgb, alpha),
            Glyph::Sf(c) => self.centered(&c.to_string(), Font::Sized(Face::Symbols, false, tenths), rect, rgb, alpha),
            Glyph::Drawn(Symbol::Wifi(level)) => self.wifi_level(level, rect, tenths, rgb, alpha),
            Glyph::Drawn(_) => {}
        }
    }

    /// How wide `sym` draws at `size` DIP.
    pub fn symbol_width(&mut self, sym: Symbol, size: f32) -> f32 {
        let (s, font) = symbol_glyph(sym, (size * 10.0).round() as u16);
        self.measure(&s, font)
    }

    /// SF's full wifi glyph dimmed, then lit inside a circle around its dot that takes in `level`
    /// arcs (0: the dot alone), the way macOS shows a weak signal.
    fn wifi_level(&mut self, level: u8, rect: (f32, f32, f32, f32), tenths: u16, rgb: Rgb, alpha: f32) {
        use windows::Win32::Graphics::Direct2D::{D2D1_LAYER_OPTIONS_NONE, D2D1_LAYER_PARAMETERS};
        let Some(cp) = Symbol::Wifi(3).sf().and_then(char::from_u32) else { return };
        let s = cp.to_string();
        let font = Font::Sized(Face::Symbols, false, tenths);
        self.centered(&s, font, rect, rgb, island_core::sequoia::TERTIARY * alpha);
        let Some(format) = self.layout_format(font) else { return };
        let text: Vec<u16> = s.encode_utf16().collect();
        // SAFETY: lays out an owned buffer, then draws it through an ellipse layer inside an open
        // BeginDraw; the mask geometry is released after the layer is popped.
        unsafe {
            let Ok(layout) = self.dwrite.CreateTextLayout(&text, &format, rect.2 - rect.0, rect.3 - rect.1) else { return };
            let _ = layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
            let Ok(ink) = layout.GetOverhangMetrics() else { return };
            let (top, bottom) = (rect.1 - ink.top, rect.3 + ink.bottom);
            let h = (bottom - top).max(1.0);
            let center = D2D_POINT_2F { x: (rect.0 - ink.left + rect.2 + ink.right) / 2.0, y: bottom - 0.08 * h };
            let r = [0.30, 0.56, 0.70][usize::from(level.min(2))] * h;
            let Ok(mask) = self.d2d.CreateEllipseGeometry(&D2D1_ELLIPSE { point: center, radiusX: r, radiusY: r }) else { return };
            let Ok(layer) = self.target.CreateLayer(None) else { return };
            let params = D2D1_LAYER_PARAMETERS {
                contentBounds: D2D_RECT_F { left: rect.0, top: rect.1, right: rect.2, bottom: rect.3 },
                geometricMask: std::mem::ManuallyDrop::new(windows::core::Interface::cast(&mask).ok()),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2 { M11: 1.0, M22: 1.0, ..Default::default() },
                opacity: 1.0,
                opacityBrush: std::mem::ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS_NONE,
            };
            self.target.PushLayer(&params, &layer);
            if let Ok(brush) = self.target.CreateSolidColorBrush(&color(rgb, alpha), None) {
                self.target.DrawTextLayout(D2D_POINT_2F { x: rect.0, y: rect.1 }, &layout, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP);
            }
            self.target.PopLayer();
            drop(std::mem::ManuallyDrop::into_inner(params.geometricMask));
        }
    }

    /// An empty list's line: a faint glyph and `text` side by side, centred in `rect`.
    #[allow(clippy::too_many_arguments)]
    pub fn empty_line(&mut self, rect: (f32, f32, f32, f32), glyph: &str, icon: Font, text: &str, font: Font, rgb: Rgb, alpha: f32) {
        let gap = 8.0 * self.scale;
        let gw = self.measure(glyph, icon);
        let tw = self.measure_cut(text, font, (rect.2 - rect.0 - gw - gap).max(1.0));
        let x = ((rect.0 + rect.2 - gw - gap - tw) / 2.0).max(rect.0);
        self.text_in(glyph, icon, (x, rect.1, x + gw + 1.0, rect.3), false, rgb, 0.8 * alpha);
        self.text_in(text, font, (x + gw + gap, rect.1, (x + gw + gap + tw + 1.0).min(rect.2), rect.3), false, rgb, alpha);
    }

    /// `s` in `rect`, vertically centred, left- or right-aligned, cut with an ellipsis.
    pub fn text_in(&mut self, s: &str, font: Font, rect: (f32, f32, f32, f32), right: bool, rgb: Rgb, alpha: f32) {
        if let Some((s, font)) = sf_swap(s, font) {
            return self.text_in(&s, font, rect, right, rgb, alpha);
        }
        let Some(format) = self.layout_format(font) else { return };
        let text: Vec<u16> = s.encode_utf16().collect();
        // SAFETY: lays out an owned buffer and draws it inside an open BeginDraw.
        unsafe {
            let Ok(layout) = self.dwrite.CreateTextLayout(&text, &format, (rect.2 - rect.0).max(1.0), (rect.3 - rect.1).max(1.0)) else { return };
            if right {
                let _ = layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING);
            }
            if let Ok(brush) = self.target.CreateSolidColorBrush(&color(rgb, alpha), None) {
                self.target.DrawTextLayout(D2D_POINT_2F { x: rect.0, y: rect.1 }, &layout, &brush, font.options());
            }
        }
    }

    pub fn line(&mut self, a: (f32, f32), b: (f32, f32), rgb: Rgb, alpha: f32, width: f32) {
        // SAFETY: draws inside an open BeginDraw; the brush lives for the call.
        unsafe {
            if let Ok(brush) = self.target.CreateSolidColorBrush(&color(rgb, alpha), None) {
                self.target.DrawLine(D2D_POINT_2F { x: a.0, y: a.1 }, D2D_POINT_2F { x: b.0, y: b.1 }, &brush, width, None);
            }
        }
    }

    /// Clips what is drawn next to `rect` until `unclip`.
    pub fn clip(&mut self, rect: (f32, f32, f32, f32)) {
        let r = D2D_RECT_F { left: rect.0, top: rect.1, right: rect.2, bottom: rect.3 };
        // SAFETY: pushes a clip inside an open BeginDraw; `unclip` pops it before EndDraw.
        unsafe { self.target.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
    }

    pub fn unclip(&mut self) {
        // SAFETY: pops the clip pushed by `clip`.
        unsafe { self.target.PopAxisAlignedClip() };
    }

    /// Scales what is drawn next by `k` around `center` (the press squish); `k` = 1 resets.
    pub fn scale_around(&mut self, center: (f32, f32), k: f32) {
        self.scale_around_at(center, k, (0.0, 0.0));
    }

    /// `scale_around`, then moved by `offset` px (a panel drawn inside its shadow margin).
    pub fn scale_around_at(&mut self, center: (f32, f32), k: f32, offset: (f32, f32)) {
        let m = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: center.0 * (1.0 - k) + offset.0, M32: center.1 * (1.0 - k) + offset.1 };
        // SAFETY: sets the transform of our render target inside an open BeginDraw.
        unsafe { self.target.SetTransform(&m) };
    }

    pub fn transform(&self) -> Matrix3x2 {
        let mut m = Matrix3x2::default();
        // SAFETY: reads the transform of our render target into a local.
        unsafe { self.target.GetTransform(&mut m) };
        m
    }

    pub fn set_transform(&mut self, m: &Matrix3x2) {
        // SAFETY: sets the transform of our render target inside an open BeginDraw.
        unsafe { self.target.SetTransform(m) };
    }

    /// Scales what is drawn next by `k` around `center` inside the current transform (an icon in a
    /// panel that is itself opening); returns the transform to put back with `set_transform`.
    pub fn push_scale(&mut self, center: (f32, f32), k: f32) -> Matrix3x2 {
        let o = self.transform();
        let (tx, ty) = (center.0 * (1.0 - k), center.1 * (1.0 - k));
        let m = Matrix3x2 { M11: k * o.M11, M12: k * o.M12, M21: k * o.M21, M22: k * o.M22, M31: tx * o.M11 + ty * o.M21 + o.M31, M32: tx * o.M12 + ty * o.M22 + o.M32 };
        self.set_transform(&m);
        o
    }

    /// Ends the frame and shows it on `hwnd` at (`x`, `y`) with `opacity` 0..1.
    pub fn present(&mut self, hwnd: HWND, x: i32, y: i32, opacity: f32) -> Result<()> {
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (opacity.clamp(0.0, 1.0) * 255.0).round() as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let size = SIZE { cx: self.width, cy: self.height };
        // The backdrop goes first: it is under the panel, so it is never seen late. It can't fade
        // (a system backdrop on a layered window draws black), so it shows from half opacity on.
        match self.live {
            Some((r, radius)) if opacity >= 0.5 => {
                // DWM ignores the window region for a system backdrop and clips it only to its own
                // 8 DIP corners: inset far enough that those corners sit inside the panel's arc
                // (√2·(R − d − r) + r ≤ R), and at least 1 px so no acrylic edge peeks past the rim.
                let d = ((radius - 8.0 * self.scale).max(0.0) * (1.0 - std::f32::consts::FRAC_1_SQRT_2)).ceil().max(1.0) as i32;
                let rect = (x + r.0.ceil() as i32 + d, y + r.1.ceil() as i32 + d, x + r.2.floor() as i32 - d, y + r.3.floor() as i32 - d);
                if self.live_window.is_none() {
                    self.live_window = crate::glass::Backdrop::new();
                }
                if let Some(b) = &mut self.live_window {
                    b.place(rect, (radius - d as f32).max(0.0).round() as i32, hwnd);
                }
            }
            _ => self.hide_backdrop(),
        }
        // SAFETY: ends the open frame, then copies our DIB to our own layered window.
        unsafe {
            self.target.EndDraw(None, None)?;
            UpdateLayeredWindow(
                hwnd,
                None,
                Some(&POINT { x, y }),
                Some(&size),
                self.dc,
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        }
    }
}

impl Canvas {
    /// Ends the frame and copies it onto a normal (not layered) window's DC, from WM_PAINT.
    pub fn paint(&mut self, hdc: HDC, width: i32, height: i32) -> Result<()> {
        // SAFETY: ends the open frame, then copies our DIB onto the caller's paint DC.
        unsafe {
            self.target.EndDraw(None, None)?;
            BitBlt(hdc, 0, 0, width, height, self.dc, 0, 0, SRCCOPY)
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: frees the GDI objects this canvas created.
        unsafe {
            if !self.bitmap.is_invalid() {
                let _ = DeleteObject(self.bitmap);
            }
            let _ = DeleteDC(self.dc);
        }
        let _ = &self.d2d;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measure_counts_trailing_spaces_so_a_caret_moves_past_them() {
        let mut c = Canvas::new().unwrap();
        c.begin(200, 60, 1.25).unwrap();
        let font = Font::Sized(Face::Text, false, 200);
        let (a, b) = (c.measure("beli ", font), c.measure("beli", font));
        assert!(a > b + 1.0, "{a} {b}");
    }

    #[test]
    fn push_scale_keeps_the_panel_transform_and_gives_it_back() {
        let mut c = Canvas::new().unwrap();
        c.begin(100, 100, 1.0).unwrap();
        c.scale_around((50.0, 0.0), 0.9);
        let panel = c.transform();
        let old = c.push_scale((20.0, 20.0), 2.0);
        assert_eq!(old, panel);
        // The icon's center stays where the panel's transform puts it: (20, 20) -> (23, 18).
        let m = c.transform();
        let at: (f32, f32) = (20.0 * m.M11 + 20.0 * m.M21 + m.M31, 20.0 * m.M12 + 20.0 * m.M22 + m.M32);
        assert!((at.0 - 23.0).abs() < 1e-4 && (at.1 - 18.0).abs() < 1e-4, "{at:?}");
        assert!((m.M11 - 1.8).abs() < 1e-5);
        c.set_transform(&old);
        assert_eq!(c.transform(), panel);
    }

    #[test]
    fn shadow_margin_rounds_to_whole_pixels() {
        assert_eq!(shadow_margin(1.25), (30.0, 10.0, 45.0));
        assert_eq!(shadow_margin(1.5), (36.0, 12.0, 54.0));
    }

    #[test]
    fn panel_point_drops_the_margin_and_says_whether_it_is_on_the_panel() {
        // 1.25: margin 30 px left, 10 px top; the panel is 400×300 px.
        assert_eq!(panel_point((30.0, 10.0), 1.25, (400.0, 300.0)), ((0.0, 0.0), true));
        assert_eq!(panel_point((155.0, 135.0), 1.25, (400.0, 300.0)), ((100.0, 100.0), true));
        // In the shadow: left, above, right of and below the panel.
        assert!(!panel_point((10.0, 100.0), 1.25, (400.0, 300.0)).1);
        assert!(!panel_point((100.0, 5.0), 1.25, (400.0, 300.0)).1);
        assert!(!panel_point((430.0, 100.0), 1.25, (400.0, 300.0)).1);
        assert!(!panel_point((100.0, 320.0), 1.25, (400.0, 300.0)).1);
        // Still converted outside, for drags that leave the panel.
        assert_eq!(panel_point((5.0, 10.0), 1.25, (400.0, 300.0)).0, (-20.0, 0.0));
    }
}
