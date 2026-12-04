//! The native controls of the Notes & To-do window: EDITs and date/time pickers, dark. Every
//! function here sends messages to a control, so callers hold no `RefCell` borrow.

use island_core::bar::Rgb;
use std::sync::OnceLock;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, EndPaint, GdiFlush, SelectObject, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS,
    PAINTSTRUCT, SRCCOPY, CreateFontW, CreateSolidBrush, HBRUSH, HFONT, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, FW_NORMAL, FW_SEMIBOLD, OUT_DEFAULT_PRECIS,
};
use windows::Win32::System::ApplicationInstallationAndServicing::{ActivateActCtx, CreateActCtxW, DeactivateActCtx, ACTCTXW};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::UI::Controls::{
    InitCommonControlsEx, SetWindowTheme, DTM_GETSYSTEMTIME, DTM_SETFORMATW, DTM_SETSYSTEMTIME, DTS_SHOWNONE, DTS_TIMEFORMAT, EM_SETCUEBANNER, EM_SETLIMITTEXT,
    EM_SETSEL, GDT_NONE, GDT_VALID, ICC_DATE_CLASSES, INITCOMMONCONTROLSEX,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, FindWindowExW, GetClientRect, GetWindowTextLengthW, GetWindowTextW, PostMessageW, SendMessageW, SetWindowTextW, ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_MULTILINE,
    ES_WANTRETURN, HMENU, WINDOW_STYLE, WM_APP, WM_CHAR, WM_ERASEBKGND, WM_KEYDOWN, WM_PAINT, WM_SETFONT, WS_CHILD, WS_TABSTOP, WS_VSCROLL,
};

pub const TEXT: Rgb = Rgb(235, 235, 240);
pub const FIELD: Rgb = Rgb(32, 32, 36);
/// The search box's fill (a shade lighter than the sidebar).
pub const SEARCH: Rgb = Rgb(44, 44, 50);
/// Posted to the parent when Enter or Esc is pressed in a single-line EDIT: wParam = control id, lParam = key.
pub const WM_EDIT_KEY: u32 = WM_APP + 1;

pub fn colorref(c: Rgb) -> COLORREF {
    COLORREF(c.0 as u32 | (c.1 as u32) << 8 | (c.2 as u32) << 16)
}

/// Brushes for WM_CTLCOLOREDIT, made once and kept for the process (two GDI objects).
pub fn brush(search: bool) -> HBRUSH {
    static BRUSHES: OnceLock<(isize, isize)> = OnceLock::new();
    // SAFETY: two solid brushes, never deleted (they live as long as the process may draw controls).
    let (field, search_b) = *BRUSHES.get_or_init(|| unsafe { (CreateSolidBrush(colorref(FIELD)).0 as isize, CreateSolidBrush(colorref(SEARCH)).0 as isize) });
    HBRUSH((if search { search_b } else { field }) as _)
}

/// comctl32 v6 (themed controls: dark scrollbars and pickers) through shell32's own manifest,
/// since kipshell.exe carries none. shortcut: without resource 124 we get unthemed v5 controls; ship an exe manifest if that ever happens.
fn act_ctx() -> Option<HANDLE> {
    static CTX: OnceLock<Option<isize>> = OnceLock::new();
    let h = *CTX.get_or_init(|| {
        let mut dir = [0u16; 260];
        // SAFETY: fills a local buffer; the context is kept for the process.
        unsafe {
            let n = GetSystemDirectoryW(Some(&mut dir)) as usize;
            let source = HSTRING::from(format!("{}\\shell32.dll", String::from_utf16_lossy(&dir[..n])));
            let ctx = ACTCTXW {
                cbSize: std::mem::size_of::<ACTCTXW>() as u32,
                dwFlags: 8, // ACTCTX_FLAG_RESOURCE_NAME_VALID
                lpSource: PCWSTR(source.as_ptr()),
                lpResourceName: PCWSTR(124 as *const u16),
                ..Default::default()
            };
            CreateActCtxW(&ctx).ok().map(|h| h.0 as isize)
        }
    });
    h.map(|h| HANDLE(h as _))
}

/// Runs `f` (control creation) with comctl32 v6 active.
fn themed<T>(f: impl FnOnce() -> T) -> T {
    let mut cookie = 0usize;
    // SAFETY: activates our process-lifetime context around `f` and deactivates it after.
    let on = act_ctx().is_some_and(|h| unsafe { ActivateActCtx(h, &mut cookie).is_ok() });
    let out = f();
    if on {
        // SAFETY: the cookie came from the ActivateActCtx above on this thread.
        let _ = unsafe { DeactivateActCtx(0, cookie) };
    }
    out
}

pub fn init() {
    themed(|| {
        let icc = INITCOMMONCONTROLSEX { dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_DATE_CLASSES };
        // SAFETY: registers the date picker class; `icc` is a local.
        let _ = unsafe { InitCommonControlsEx(&icc) };
    });
}

/// SF Pro (else Segoe UI Variable) at `px` pixels (Display for the big title).
pub fn font(px: f32, semibold: bool, display: bool) -> HFONT {
    let face = HSTRING::from(if display { crate::fonts::display_family() } else { crate::fonts::text_family() });
    let weight = if semibold { FW_SEMIBOLD } else { FW_NORMAL };
    // SAFETY: creates a font from constants; the caller deletes it with the window.
    unsafe {
        CreateFontW(-(px.round() as i32), 0, 0, 0, weight.0 as i32, 0, 0, 0, DEFAULT_CHARSET.0 as u32, OUT_DEFAULT_PRECIS.0 as u32, CLIP_DEFAULT_PRECIS.0 as u32, CLEARTYPE_QUALITY.0 as u32, 0, &face)
    }
}

pub fn set_font(h: HWND, f: HFONT) {
    // SAFETY: tells our own control to use a font that outlives it.
    unsafe { SendMessageW(h, WM_SETFONT, WPARAM(f.0 as usize), LPARAM(1)) };
}

fn child(parent: HWND, class: PCWSTR, id: u16, style: WINDOW_STYLE) -> HWND {
    themed(|| {
        // SAFETY: a hidden child of our own window; `place` shows and moves it.
        unsafe {
            let instance = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            let h = CreateWindowExW(Default::default(), class, PCWSTR::null(), WS_CHILD | WS_TABSTOP | style, 0, 0, 0, 0, parent, HMENU(id as _), instance, None)
                .unwrap_or_default();
            let _ = SetWindowTheme(h, w!("DarkMode_Explorer"), PCWSTR::null());
            h
        }
    })
}

/// An EDIT: one line (Enter and Esc reach the parent as WM_EDIT_KEY) or many, with a placeholder.
pub fn edit(parent: HWND, id: u16, multiline: bool, limit: usize, cue: &str) -> HWND {
    let style = if multiline { ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN | WS_VSCROLL.0 as i32 } else { ES_AUTOHSCROLL };
    let h = child(parent, w!("EDIT"), id, WINDOW_STYLE(style as u32));
    let cue = HSTRING::from(cue);
    // SAFETY: messages to our own control; the cue string is copied by the control.
    unsafe {
        SendMessageW(h, EM_SETLIMITTEXT, WPARAM(limit), LPARAM(0));
        SendMessageW(h, EM_SETCUEBANNER, WPARAM(1), LPARAM(cue.as_ptr() as isize));
        if !multiline {
            let _ = SetWindowSubclass(h, Some(single_line), 1, 0);
        }
    }
    h
}

/// Enter and Esc in a one-line EDIT: posted to the parent instead of the beep.
unsafe extern "system" fn single_line(h: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
    let key = wparam.0 as u16;
    let ours = key == VK_RETURN.0 || key == VK_ESCAPE.0;
    match msg {
        WM_KEYDOWN if ours => {
            // SAFETY: posts to our own parent window; reads our own control id.
            unsafe {
                let parent = windows::Win32::UI::WindowsAndMessaging::GetParent(h).unwrap_or_default();
                let id = windows::Win32::UI::WindowsAndMessaging::GetDlgCtrlID(h);
                let _ = PostMessageW(parent, WM_EDIT_KEY, WPARAM(id as usize), LPARAM(key as isize));
            }
            LRESULT(0)
        }
        // The matching WM_CHAR ('\r', ESC) would beep.
        WM_CHAR if key == 0x0D || key == 0x1B => LRESULT(0),
        // SAFETY: the rest goes to the EDIT itself.
        _ => unsafe { DefSubclassProc(h, msg, wparam, lparam) },
    }
}

/// A date picker (with a box to clear it) or a time picker.
pub fn picker(parent: HWND, id: u16, time: bool) -> HWND {
    let style = if time { DTS_TIMEFORMAT } else { DTS_SHOWNONE };
    let h = child(parent, w!("SysDateTimePick32"), id, WINDOW_STYLE(style));
    let format = HSTRING::from(if time { "HH.mm" } else { "ddd d MMM yyyy" });
    // SAFETY: the format string is copied by the control; the subclasses live as long as the controls.
    unsafe {
        SendMessageW(h, DTM_SETFORMATW, WPARAM(0), LPARAM(format.as_ptr() as isize));
        let _ = SetWindowSubclass(h, Some(dark_paint), 2, 0);
        // The time picker's arrows are a child of their own.
        if let Ok(arrows) = FindWindowExW(h, None, w!("msctls_updown32"), PCWSTR::null()) {
            let _ = SetWindowSubclass(arrows, Some(dark_paint), 2, 0);
        }
    }
    h
}

/// The pickers ignore the dark theme and WM_CTLCOLOR*: they draw into a bitmap, then `darken` it.
unsafe extern "system" fn dark_paint(h: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT if wparam.0 == 0 => {
            // SAFETY: paints our own control through a DIB of its client size, freed before returning.
            unsafe {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(h, &mut ps);
                let mut rc = RECT::default();
                let _ = GetClientRect(h, &mut rc);
                let (w, ht) = (rc.right, rc.bottom);
                let info = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -ht, biPlanes: 1, biBitCount: 32, ..Default::default() },
                    ..Default::default()
                };
                let mem = CreateCompatibleDC(hdc);
                let mut bits = std::ptr::null_mut();
                if let (true, Ok(bmp)) = (w > 0 && ht > 0, CreateDIBSection(mem, &info, DIB_RGB_COLORS, &mut bits, None, 0)) {
                    let old = SelectObject(mem, bmp);
                    DefSubclassProc(h, WM_PAINT, WPARAM(mem.0 as usize), LPARAM(0));
                    let _ = GdiFlush();
                    darken(std::slice::from_raw_parts_mut(bits as *mut u8, (w * ht * 4) as usize));
                    let _ = BitBlt(hdc, 0, 0, w, ht, mem, 0, 0, SRCCOPY);
                    SelectObject(mem, old);
                    let _ = DeleteObject(bmp);
                }
                let _ = DeleteDC(mem);
                let _ = EndPaint(h, &ps);
            }
            LRESULT(0)
        }
        // SAFETY: the rest goes to the control itself.
        _ => unsafe { DefSubclassProc(h, msg, wparam, lparam) },
    }
}

/// Light-on-dark from dark-on-light BGRA: greys flip onto TEXT (black) .. FIELD (white); colours (the check box, the selection) stay.
fn darken(px: &mut [u8]) {
    for p in px.chunks_exact_mut(4) {
        let (max, min) = (p[0].max(p[1]).max(p[2]), p[0].min(p[1]).min(p[2]));
        if max - min > 24 {
            continue;
        }
        let t = (p[0] as f32 + p[1] as f32 + p[2] as f32) / 765.0;
        let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        (p[0], p[1], p[2]) = (mix(TEXT.2, FIELD.2), mix(TEXT.1, FIELD.1), mix(TEXT.0, FIELD.0));
    }
}

/// The picker's (year, month, day, hour, minute), or None when its box is cleared.
pub fn time_of(h: HWND) -> Option<(i32, u32, u32, u32, u32)> {
    let mut st = SYSTEMTIME::default();
    // SAFETY: the control fills a local SYSTEMTIME.
    let r = unsafe { SendMessageW(h, DTM_GETSYSTEMTIME, WPARAM(0), LPARAM(&mut st as *mut _ as isize)) };
    (r.0 as u32 == GDT_VALID.0).then(|| (st.wYear as i32, st.wMonth as u32, st.wDay as u32, st.wHour as u32, st.wMinute as u32))
}

pub fn set_time(h: HWND, t: Option<(i32, u32, u32, u32, u32)>) {
    let Some((y, mo, d, hh, mm)) = t else {
        // SAFETY: clears our own picker.
        unsafe { SendMessageW(h, DTM_SETSYSTEMTIME, WPARAM(GDT_NONE.0 as usize), LPARAM(0)) };
        return;
    };
    let st = SYSTEMTIME { wYear: y as u16, wMonth: mo as u16, wDay: d as u16, wHour: hh as u16, wMinute: mm as u16, ..Default::default() };
    // SAFETY: the control copies a local SYSTEMTIME.
    unsafe { SendMessageW(h, DTM_SETSYSTEMTIME, WPARAM(GDT_VALID.0 as usize), LPARAM(&st as *const _ as isize)) };
}

pub fn text(h: HWND) -> String {
    // SAFETY: reads our own control's text into a buffer of its length.
    unsafe {
        let n = GetWindowTextLengthW(h).max(0) as usize;
        let mut buf = vec![0u16; n + 1];
        let got = GetWindowTextW(h, &mut buf).max(0) as usize;
        String::from_utf16_lossy(&buf[..got]).replace("\r\n", "\n")
    }
}

/// Sets the text (an EDIT sends EN_CHANGE back: callers mark it quiet) and selects all of it when `select`.
/// Lines are stored with "\n"; an EDIT breaks lines only at "\r\n" (`text` turns them back).
pub fn set_text(h: HWND, s: &str, select: bool) {
    // SAFETY: our own control; the string is copied.
    unsafe {
        let _ = SetWindowTextW(h, &HSTRING::from(s.replace("\r\n", "\n").replace('\n', "\r\n")));
        if select {
            SendMessageW(h, EM_SETSEL, WPARAM(0), LPARAM(-1));
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn darken_flips_greys_and_keeps_colours() {
        let mut px = [255, 255, 255, 0, 0, 0, 0, 0, 215, 120, 0, 0];
        super::darken(&mut px);
        assert_eq!(&px[..3], &[36, 32, 32], "white becomes the field");
        assert_eq!(&px[4..7], &[240, 235, 235], "black becomes the text");
        assert_eq!(&px[8..11], &[215, 120, 0], "blue stays");
    }
}
