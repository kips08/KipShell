//! Keeps a strip at the top of the primary monitor so maximized windows start below the bar.
//! A killed bar needs no cleanup: Explorer drops a dead window's strip within a second (tested).

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::Shell::{SHAppBarMessage, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA};

fn data(hwnd: HWND) -> APPBARDATA {
    APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: hwnd, ..Default::default() }
}

/// Registers `hwnd` as an appbar; Explorer sends `callback_msg` on changes. Again after TaskbarCreated.
pub fn register(hwnd: HWND, callback_msg: u32) -> bool {
    if cfg!(test) {
        return true; // unit tests must not resize the user's windows
    }
    let mut d = data(hwnd);
    d.uCallbackMessage = callback_msg;
    // SAFETY: `d` is a correctly sized APPBARDATA for our own window.
    unsafe { SHAppBarMessage(ABM_NEW, &mut d) != 0 }
}

/// Reserves `px` pixels along the top of `monitor` (0 gives the strip back).
/// Returns the top Explorer granted (below other top appbars, if any).
pub fn set_thickness(hwnd: HWND, monitor: RECT, px: i32) -> i32 {
    if cfg!(test) {
        return monitor.top;
    }
    let mut d = data(hwnd);
    d.uEdge = ABE_TOP;
    d.rc = RECT { bottom: monitor.top + px, ..monitor };
    // SAFETY: `d` is a correctly sized APPBARDATA for our own registered window.
    unsafe {
        SHAppBarMessage(ABM_QUERYPOS, &mut d);
        // Explorer may move the top down past other appbars; keep our thickness from there.
        d.rc.bottom = d.rc.top + px;
        SHAppBarMessage(ABM_SETPOS, &mut d);
    }
    d.rc.top
}

pub fn unregister(hwnd: HWND) {
    if cfg!(test) {
        return;
    }
    let mut d = data(hwnd);
    // SAFETY: `d` is a correctly sized APPBARDATA for our own window.
    unsafe { SHAppBarMessage(ABM_REMOVE, &mut d) };
}
