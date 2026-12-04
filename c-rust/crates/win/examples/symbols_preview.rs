//! Draws every `Symbol` through `Canvas::symbol` (with its Segoe fallback beside it) and a text
//! sample into a BMP: `cargo run --example symbols_preview -- out.bmp`. KIPSHELL_NO_SF=1 shows
//! the fallback. `-- out.bmp 0x140 0x200` instead draws SF Pro's glyphs U+100140..U+1001FF with
//! their offsets, to find code points. Nothing on screen.

use island_core::bar::Rgb;
use island_core::symbols::Symbol;
use island_win::canvas::{Canvas, Face, Font};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, SelectObject, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS,
};

const SCALE: f32 = 2.0;
const COLS: usize = 10;
const CELL: f32 = 44.0;

fn hex(s: &str) -> u32 {
    u32::from_str_radix(s.trim_start_matches("0x"), 16).expect("hex offset")
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).cloned().unwrap_or_else(|| "symbols.bmp".into());
    let range = (args.len() >= 4).then(|| (hex(&args[2]), hex(&args[3])));
    let count = range.map_or(Symbol::ALL.len(), |(a, b)| (b - a) as usize);
    let rows = count.div_ceil(COLS);
    let (w, h) = ((COLS as f32 * CELL * 2.0 * SCALE) as i32, ((rows as f32 * CELL + 60.0) * SCALE) as i32);
    let mut c = Canvas::new().expect("canvas");
    c.begin(w, h, SCALE).expect("begin");
    c.fill((0.0, 0.0, w as f32, h as f32), Rgb(40, 40, 44), 1.0);
    let (white, orange) = (Rgb(255, 255, 255), Rgb(255, 200, 120));
    for i in 0..count {
        let (x, y) = ((i % COLS) as f32 * CELL * 2.0 * SCALE, (i / COLS) as f32 * CELL * SCALE);
        let (left, right) = ((x, y, x + CELL * SCALE, y + CELL * SCALE), (x + CELL * SCALE, y, x + 2.0 * CELL * SCALE, y + CELL * SCALE));
        match range {
            Some((a, _)) => {
                let cp = a + i as u32;
                let g = char::from_u32(0x10_0000 + cp).unwrap().to_string();
                c.centered(&g, Font::Sized(Face::Symbols, false, 180), left, white, 0.85);
                c.centered(&format!("{cp:X}"), Font::Sized(Face::Text, false, 110), right, orange, 0.85);
            }
            None => {
                let sym = Symbol::ALL[i];
                c.symbol(sym, left, 18.0, white, 0.85);
                c.centered(&sym.segoe().to_string(), Font::Sized(Face::Icons, false, 180), right, orange, 0.85);
            }
        }
    }
    let y = rows as f32 * CELL * SCALE;
    c.text_in(
        &format!("{} · Kamis 4 Des 07.40 · Wi-Fi Bluetooth Fokus", island_win::fonts::text_family()),
        Font::Text,
        (12.0 * SCALE, y, w as f32, y + 28.0 * SCALE),
        false,
        white,
        0.85,
    );
    c.text_in("Body 11.5 sekunder · Small caption", Font::Body, (12.0 * SCALE, y + 28.0 * SCALE, w as f32, y + 56.0 * SCALE), false, white, 0.55);

    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    // SAFETY: an offscreen DIB on our own DC; the canvas blits its frame into it, then we read it.
    let px = unsafe {
        let dc = CreateCompatibleDC(None);
        let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0).expect("dib");
        SelectObject(dc, bmp);
        c.paint(dc, w, h).expect("paint");
        std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec()
    };
    let mut file = Vec::new();
    file.extend_from_slice(b"BM");
    file.extend_from_slice(&(54 + px.len() as u32).to_le_bytes());
    file.extend_from_slice(&[0; 4]);
    file.extend_from_slice(&54u32.to_le_bytes());
    file.extend_from_slice(&40u32.to_le_bytes());
    file.extend_from_slice(&w.to_le_bytes());
    file.extend_from_slice(&(-h).to_le_bytes());
    file.extend_from_slice(&1u16.to_le_bytes());
    file.extend_from_slice(&32u16.to_le_bytes());
    file.extend_from_slice(&[0; 24]);
    file.extend_from_slice(&px);
    std::fs::write(&out, file).expect("write");
}
