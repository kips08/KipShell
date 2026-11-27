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
