//! App and tray icons as Direct2D bitmaps, cached per canvas (bitmaps belong to one render target).

use crate::canvas::Canvas;
use std::collections::HashMap;
use windows::core::HSTRING;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY};
use windows::Win32::UI::WindowsAndMessaging::{GetIconInfo, HICON, ICONINFO};

/// Most icons the cache keeps; the least recently used goes first.
const MAX_ICONS: usize = 64;

struct Pixels {
    width: u32,
    height: u32,
    bgra: Vec<u8>,
}

/// 32-bit top-down BGRA pixels of a bitmap.
fn dib_pixels(bitmap: HBITMAP) -> Option<Pixels> {
    let mut info = BITMAP::default();
    // SAFETY: reads the bitmap's header into a local of the right size.
    let ok = unsafe { GetObjectW(bitmap, std::mem::size_of::<BITMAP>() as i32, Some(&mut info as *mut _ as _)) };
    if ok == 0 || info.bmWidth <= 0 || info.bmHeight <= 0 {
        return None;
    }
    let (width, height) = (info.bmWidth as u32, info.bmHeight as u32);
    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bgra = vec![0u8; (width * height * 4) as usize];
    // SAFETY: copies the bitmap into a buffer sized width × height × 4 using the screen DC.
    let lines = unsafe {
        let dc = GetDC(None);
        let n = GetDIBits(dc, bitmap, 0, height, Some(bgra.as_mut_ptr() as _), &mut bmi, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        n
    };
    (lines == height as i32).then_some(Pixels { width, height, bgra })
}

/// Direct2D wants premultiplied alpha; icons usually come straight. A colour above its alpha means straight.
fn premultiply(p: &mut Pixels) {
    let straight = p.bgra.chunks_exact(4).any(|c| c[0] > c[3] || c[1] > c[3] || c[2] > c[3]);
    if straight {
        for c in p.bgra.chunks_exact_mut(4) {
            let a = c[3] as u32;
            for v in &mut c[..3] {
                *v = (*v as u32 * a / 255) as u8;
            }
        }
    }
}

fn shell_pixels(source: &str, px: u32) -> Option<Pixels> {
    // SAFETY: COM calls on a shell item we create; the bitmap we get is deleted after copying.
    unsafe {
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(source), None).ok()?;
        let bitmap = factory.GetImage(SIZE { cx: px as i32, cy: px as i32 }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK).ok()?;
        let pixels = dib_pixels(bitmap);
        let _ = DeleteObject(bitmap);
        let mut pixels = pixels?;
        premultiply(&mut pixels);
        Some(pixels)
    }
}

fn icon_pixels(hicon: isize) -> Option<Pixels> {
    let mut info = ICONINFO::default();
    // SAFETY: GetIconInfo copies the icon's bitmaps; we delete both after reading them.
    unsafe {
        GetIconInfo(HICON(hicon as _), &mut info).ok()?;
        let color = dib_pixels(info.hbmColor);
        let mask = dib_pixels(info.hbmMask);
        let _ = DeleteObject(info.hbmColor);
        let _ = DeleteObject(info.hbmMask);
        let mut color = color?;
        if color.bgra.chunks_exact(4).all(|c| c[3] == 0) {
            // An old icon without alpha: the mask says which pixels are transparent (white = transparent).
            let mask = mask?;
            for (c, m) in color.bgra.chunks_exact_mut(4).zip(mask.bgra.chunks_exact(4)) {
                c[3] = if m[0] == 0 { 255 } else { 0 };
            }
        }
        premultiply(&mut color);
        Some(color)
    }
}

/// Bitmaps by key; a failed read is cached too, so a broken shortcut isn't retried every frame.
#[derive(Default)]
pub struct Icons {
    cache: HashMap<String, (Option<ID2D1Bitmap>, u64)>,
    tick: u64,
}

impl Icons {
    fn get_or(&mut self, key: String, read: impl FnOnce() -> Option<Pixels>, canvas: &Canvas) -> Option<&ID2D1Bitmap> {
        self.tick += 1;
        let tick = self.tick;
        if !self.cache.contains_key(&key) {
            if self.cache.len() >= MAX_ICONS {
                if let Some(oldest) = self.cache.iter().min_by_key(|(_, (_, t))| *t).map(|(k, _)| k.clone()) {
                    self.cache.remove(&oldest);
                }
            }
            let bitmap = read().and_then(|p| canvas.bitmap(p.width, p.height, &p.bgra));
            self.cache.insert(key.clone(), (bitmap, tick));
        }
        let entry = self.cache.get_mut(&key)?;
        entry.1 = tick;
        entry.0.as_ref()
    }

    /// The icon for `key` (an app id), read from the first `sources` path that has one.
    pub fn for_app(&mut self, canvas: &Canvas, key: &str, sources: &[String], px: u32) -> Option<&ID2D1Bitmap> {
        self.get_or(format!("{key}@{px}"), || sources.iter().find_map(|s| shell_pixels(s, px)), canvas)
    }

    /// A tray icon by its handle.
    pub fn for_hicon(&mut self, canvas: &Canvas, hicon: isize) -> Option<&ID2D1Bitmap> {
        self.get_or(format!("hicon:{hicon}"), || icon_pixels(hicon), canvas)
    }

    /// Drops icons whose key no longer passes `keep` (apps gone from the dock, tray icons replaced).
    pub fn retain(&mut self, mut keep: impl FnMut(&str) -> bool) {
        self.cache.retain(|k, _| keep(k.split('@').next().unwrap_or(k)));
    }

    /// After the render target was recreated, every bitmap is invalid.
    pub fn clear(&mut self) {
        self.cache.clear();
    }
}
