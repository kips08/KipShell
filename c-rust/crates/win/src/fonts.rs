//! Which font families KipShell draws with: SF Pro when the user has it installed, else Segoe.
//! Resolved once per process from DirectWrite's system collection (per-user fonts included).
//! `KIPSHELL_NO_SF=1` pretends SF Pro is missing, to look at the fallback.

use island_core::sequoia::choose_family;
use island_core::symbols::Symbol;
use std::collections::HashSet;
use std::sync::OnceLock;
use windows::core::HSTRING;
use windows::Win32::Foundation::BOOL;
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL,
};

pub const SYMBOL_FAMILY: &str = "SF Pro";

struct Resolved {
    text: &'static str,
    display: &'static str,
    /// The SF code points the installed SF Pro has; None without SF Pro.
    sf: Option<HashSet<u32>>,
}

fn resolved() -> &'static Resolved {
    static R: OnceLock<Resolved> = OnceLock::new();
    R.get_or_init(resolve)
}

fn resolve() -> Resolved {
    let collection = if std::env::var_os("KIPSHELL_NO_SF").is_some() { None } else { system_collection() };
    let has = |name: &str| collection.as_ref().is_some_and(|c| find(c, name).is_some());
    Resolved {
        text: choose_family(&["SF Pro Text", "Segoe UI Variable Text"], has),
        display: choose_family(&["SF Pro Display", "Segoe UI Variable Display"], has),
        sf: collection.as_ref().and_then(|c| sf_points(c)),
    }
}

fn system_collection() -> Option<IDWriteFontCollection> {
    // SAFETY: plain factory call; the collection is an owned COM pointer.
    unsafe {
        let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
        let mut c = None;
        factory.GetSystemFontCollection(&mut c, false).ok()?;
        c
    }
}

fn find(c: &IDWriteFontCollection, name: &str) -> Option<u32> {
    let (mut index, mut exists) = (0u32, BOOL(0));
    // SAFETY: looks a name up in a live collection; out-params are locals.
    unsafe { c.FindFamilyName(&HSTRING::from(name), &mut index, &mut exists).ok()? };
    exists.as_bool().then_some(index)
}

fn sf_points(c: &IDWriteFontCollection) -> Option<HashSet<u32>> {
    let index = find(c, SYMBOL_FAMILY)?;
    // SAFETY: reads a family and its regular font from a live collection, then asks it about code points.
    unsafe {
        let font = c
            .GetFontFamily(index)
            .ok()?
            .GetFirstMatchingFont(DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL)
            .ok()?;
        Some(Symbol::ALL.iter().filter_map(|s| s.sf()).filter(|&cp| font.HasCharacter(cp).is_ok_and(|b| b.as_bool())).collect())
    }
}

/// Body text: SF Pro Text, else Segoe UI Variable Text.
pub fn text_family() -> &'static str {
    resolved().text
}

/// Large text (20 px and up): SF Pro Display, else Segoe UI Variable Display.
pub fn display_family() -> &'static str {
    resolved().display
}

/// Whether the installed SF Pro has a glyph at `cp`.
pub fn has_sf(cp: u32) -> bool {
    resolved().sf.as_ref().is_some_and(|s| s.contains(&cp))
}
