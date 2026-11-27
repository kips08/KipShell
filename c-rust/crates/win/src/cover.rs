//! Album covers: the media worker's encoded bytes decoded with WIC on the UI thread (COM is
//! initialised there), scaled down once, plus the average colour the media panel tints with.

use island_core::bar::Rgb;
use island_core::media::tint;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::core::Interface;

/// Covers are drawn at most 96 px × scale (the panel); 192 covers a 200 % screen.
const MAX_SIDE: u32 = 192;

/// Premultiplied BGRA pixels, ready for `Canvas::bitmap` on any canvas.
pub struct Cover {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    pub tint: Rgb,
}

/// Decodes `bytes` (JPEG, PNG, …); None for anything WIC cannot read.
pub fn decode(bytes: &[u8]) -> Option<Cover> {
    // SAFETY: WIC objects created and used on this thread; the stream reads from `bytes`, which
    // outlives every object here, and each CopyPixels buffer is sized stride × height.
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let decoder = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 {
            return None;
        }
        let k = (MAX_SIDE as f32 / w.max(h) as f32).min(1.0);
        let (width, height) = (((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1));
        let scaler = wic.CreateBitmapScaler().ok()?;
        scaler.Initialize(&frame, width, height, WICBitmapInterpolationModeFant).ok()?;
        let pixels = wic.CreateFormatConverter().ok()?;
        pixels.Initialize(&scaler, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut bgra = vec![0u8; (width * height * 4) as usize];
        pixels.CopyPixels(std::ptr::null(), width * 4, &mut bgra).ok()?;
        // The average colour: Fant scaling to one pixel averages them all.
        let one = wic.CreateBitmapScaler().ok()?;
        one.Initialize(&pixels.cast::<IWICBitmapSource>().ok()?, 1, 1, WICBitmapInterpolationModeFant).ok()?;
        let mut px = [0u8; 4];
        one.CopyPixels(std::ptr::null(), 4, &mut px).ok()?;
        let a = px[3].max(1) as u32;
        let straight = |v: u8| (v as u32 * 255 / a).min(255) as u8;
        Some(Cover { width, height, bgra, tint: tint(straight(px[2]), straight(px[1]), straight(px[0])) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

    /// A 4×2 PNG: left half (200, 100, 50), right half (100, 50, 25).
    const PNG: &[u8] = &[137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 4, 0, 0, 0, 2, 8, 2, 0, 0, 0, 240, 202, 234, 52, 0, 0, 0, 24, 73, 68, 65, 84, 120, 156, 99, 56, 145, 98, 116, 34, 197, 40, 197, 72, 50, 197, 72, 146, 1, 153, 3, 0, 118, 118, 8, 53, 50, 39, 173, 92, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130];

    #[test]
    fn decode_keeps_the_size_and_tints_with_the_lifted_average() {
        // SAFETY: COM for WIC on this test thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let c = decode(PNG).expect("decodes");
        assert_eq!((c.width, c.height, c.bgra.len()), (4, 2, 32));
        assert_eq!(&c.bgra[..4], &[50, 100, 200, 255]);
        let Rgb(r, g, b) = c.tint;
        assert_eq!(r, 255);
        assert!((126..=128).contains(&g) && (62..=65).contains(&b), "tint {:?}", c.tint);
    }

    #[test]
    fn decode_rejects_bytes_that_are_not_an_image() {
        // SAFETY: COM for WIC on this test thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        assert!(decode(b"not an image").is_none());
    }
}
