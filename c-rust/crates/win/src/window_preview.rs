//! Live previews of an app's windows above its dock icon (like the Windows taskbar): one card
//! per window with its title and a DWM thumbnail. Click a card to bring that window up; closes
//! when it loses focus or on Esc.

use crate::canvas::{Canvas, Font};
use island_core::bar::Rgb;
use std::cell::RefCell;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_RECTDESTINATION, DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, PostQuitMessage, RegisterClassW, SetForegroundWindow, ShowWindow, SW_HIDE,
    SW_SHOWNA, WA_INACTIVE, WM_ACTIVATE, WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

/// Not exported by the windows crate without the UI_Controls feature.
const WM_MOUSELEAVE: u32 = 0x02A3;
const PAD: f32 = 8.0;
const GAP: f32 = 6.0;
const INSET: f32 = 8.0;
const TITLE: f32 = 26.0;
const THUMB_W: f32 = 200.0;
const THUMB_H: f32 = 124.0;
const RADIUS: f32 = 10.0;
const PANEL: Rgb = Rgb(32, 32, 38);
const ACCENT: Rgb = Rgb(76, 160, 255);

struct Preview {
    hwnd: HWND,
    canvas: Canvas,
    /// DIP → screen px, already shrunk when the cards would not fit the monitor.
    scale: f32,
    /// Bottom centre the panel stands on (screen px).
    anchor: POINT,
    /// The monitor's left/right edges, to keep the panel on it.
    edges: (i32, i32),
    windows: Vec<(isize, String)>,
    front: isize,
    /// One DWM thumbnail per window (0 when DWM refused).
    thumbs: Vec<isize>,
    hover: Option<usize>,
    shown: bool,
    on_close: fn(),
}

thread_local! {
    static PREVIEW: RefCell<Option<Preview>> = const { RefCell::new(None) };
}

fn with<T>(f: impl FnOnce(&mut Preview) -> T) -> Option<T> {
    PREVIEW.with(|p| p.try_borrow_mut().ok()?.as_mut().map(f))
}

fn card_w() -> f32 {
    THUMB_W + 2.0 * INSET
}

fn card_h() -> f32 {
    TITLE + THUMB_H + INSET
}

fn size_dip(n: usize) -> (f32, f32) {
    (2.0 * PAD + n as f32 * card_w() + n.saturating_sub(1) as f32 * GAP, 2.0 * PAD + card_h())
}

/// Card `i`'s rect in DIP.
fn card(i: usize) -> (f32, f32, f32, f32) {
    let x = PAD + i as f32 * (card_w() + GAP);
    (x, PAD, x + card_w(), PAD + card_h())
}

/// Where window `i`'s thumbnail goes in window px: its box, fitted to the source's shape.
fn thumb_rect(p: &Preview, i: usize) -> RECT {
    let c = card(i);
    let (bx, by) = (c.0 + INSET, c.1 + TITLE);
    let (mut w, mut h) = (THUMB_W, THUMB_H);
    // SAFETY: asks DWM for the size of a thumbnail we registered.
    if let Ok(src) = unsafe { DwmQueryThumbnailSourceSize(p.thumbs[i]) } {
        if src.cx > 0 && src.cy > 0 {
            let fit = (THUMB_W / src.cx as f32).min(THUMB_H / src.cy as f32);
            (w, h) = (src.cx as f32 * fit, src.cy as f32 * fit);
        }
    }
    let (x, y) = (bx + (THUMB_W - w) / 2.0, by + (THUMB_H - h) / 2.0);
    let s = p.scale;
    RECT { left: (x * s).round() as i32, top: (y * s).round() as i32, right: ((x + w) * s).round() as i32, bottom: ((y + h) * s).round() as i32 }
}

fn render(p: &mut Preview) {
    let s = p.scale;
    let (wd, hd) = size_dip(p.windows.len());
    let (w, h) = ((wd * s).ceil() as i32, (hd * s).ceil() as i32);
    if p.canvas.begin(w, h, s).is_err() {
        return;
    }
    p.canvas.rounded((0.0, 0.0, w as f32, h as f32), RADIUS * s, PANEL, 1.0, Some((Rgb(255, 255, 255), 0.13)));
    for i in 0..p.windows.len() {
        let c = card(i);
        let r = (c.0 * s, c.1 * s, c.2 * s, c.3 * s);
        if p.hover == Some(i) {
            p.canvas.rounded(r, 6.0 * s, Rgb(255, 255, 255), 0.10, None);
        }
        if p.windows[i].0 == p.front {
            p.canvas.rounded((r.0 + 24.0 * s, r.3 - 3.0 * s, r.2 - 24.0 * s, r.3 - 1.0 * s), 1.0 * s, ACCENT, 1.0, None);
        }
        let title = (r.0 + INSET * s, r.1, r.2 - INSET * s, r.1 + TITLE * s);
        p.canvas.centered(&p.windows[i].1, Font::Text, title, Rgb(255, 255, 255), 0.9);
    }
    let x = (p.anchor.x - w / 2).clamp(p.edges.0, (p.edges.1 - w).max(p.edges.0));
    let _ = p.canvas.present(p.hwnd, x, p.anchor.y - h, 1.0);
    for i in 0..p.thumbs.len() {
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_SOURCECLIENTAREAONLY,
            rcDestination: thumb_rect(p, i),
            fVisible: BOOL(1),
            fSourceClientAreaOnly: BOOL(0),
            ..Default::default()
        };
        // SAFETY: updates a thumbnail we registered, with a local properties struct.
        let _ = unsafe { DwmUpdateThumbnailProperties(p.thumbs[i], &props) };
    }
}

fn unregister(p: &mut Preview) {
    for t in p.thumbs.drain(..).filter(|&t| t != 0) {
        // SAFETY: releases a thumbnail we registered.
        let _ = unsafe { DwmUnregisterThumbnail(t) };
    }
}

/// Hides the panel; returns the dock's callback to run once no borrow is held.
fn hide(p: &mut Preview) -> Option<fn()> {
    if !p.shown {
        return None;
    }
    p.shown = false;
    p.hover = None;
    unregister(p);
    // SAFETY: hides our own window.
    let _ = unsafe { ShowWindow(p.hwnd, SW_HIDE) };
    Some(p.on_close)
}

fn close() {
    if let Some(Some(on_close)) = with(hide) {
        on_close();
    }
}

fn hit(p: &Preview, x: f32, y: f32) -> Option<usize> {
    let (x, y) = (x / p.scale, y / p.scale);
    (0..p.windows.len()).find(|&i| {
        let c = card(i);
        x >= c.0 && x < c.2 && y >= c.1 && y < c.3
    })
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    std::panic::catch_unwind(|| handle(hwnd, msg, wparam, lparam)).unwrap_or_else(|_| {
        // SAFETY: ends this thread's message loop with the panic code (the taskbar gets restored).
        unsafe { PostQuitMessage(crate::bar_window::PANIC_EXIT_CODE) };
        LRESULT(0)
    })
}

fn point(lparam: LPARAM) -> (f32, f32) {
    ((lparam.0 & 0xFFFF) as i16 as f32, ((lparam.0 >> 16) & 0xFFFF) as i16 as f32)
}

fn handle(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_ACTIVATE if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE => close(),
        WM_KEYDOWN if wparam.0 == VK_ESCAPE.0 as usize => close(),
        WM_MOUSEMOVE => {
            let (x, y) = point(lparam);
            with(|p| {
                let hover = hit(p, x, y);
                if hover != p.hover {
                    p.hover = hover;
                    render(p);
                }
            });
            let mut track = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            // SAFETY: asks for WM_MOUSELEAVE on our own window.
            let _ = unsafe { TrackMouseEvent(&mut track) };
        }
        WM_MOUSELEAVE => {
            with(|p| {
                p.hover = None;
                render(p);
            });
        }
        WM_LBUTTONUP => {
            let (x, y) = point(lparam);
            if let Some(Some(target)) = with(|p| hit(p, x, y).map(|i| p.windows[i].0)) {
                close();
                crate::apps::focus(target);
            }
        }
        // SAFETY: default handling with the arguments we were given.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}

fn create(on_close: fn()) -> windows::core::Result<()> {
    let canvas = Canvas::new()?;
    // SAFETY: class registration and window creation on this thread with static strings.
    let hwnd = unsafe {
        let instance = GetModuleHandleW(PCWSTR::null())?;
        let class = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance.into(), lpszClassName: w!("KipShellWindowPreview"), hCursor: crate::scene::arrow_cursor(), ..Default::default() };
        RegisterClassW(&class);
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("KipShellWindowPreview"),
            w!("KipShell"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            HWND::default(),
            None,
            instance,
            None,
        )?
    };
    PREVIEW.with(|p| {
        *p.borrow_mut() = Some(Preview {
            hwnd,
            canvas,
            scale: 1.0,
            anchor: POINT::default(),
            edges: (0, 0),
            windows: Vec::new(),
            front: 0,
            thumbs: Vec::new(),
            hover: None,
            shown: false,
            on_close,
        })
    });
    Ok(())
}

pub fn is_open() -> bool {
    PREVIEW.with(|p| p.try_borrow().map_or(true, |p| p.as_ref().is_some_and(|p| p.shown)))
}

/// Shows previews of `windows` (handle, title) standing on `anchor` (bottom centre, screen px).
/// `front` gets the accent mark. `on_close` runs when the panel goes away, with no borrow held.
pub fn show(anchor: POINT, scale: f32, windows: Vec<(isize, String)>, front: isize, on_close: fn()) {
    if PREVIEW.with(|p| p.borrow().is_none()) && create(on_close).is_err() {
        on_close();
        return;
    }
    close();
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: reads the monitor under the anchor into a local struct.
    let _ = unsafe { GetMonitorInfoW(MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST), &mut info) };
    let edges = (info.rcMonitor.left, info.rcMonitor.right);
    // Many windows: shrink the cards so the row still fits the monitor.
    let room = (edges.1 - edges.0) as f32;
    let scale = scale.min(room / size_dip(windows.len()).0);
    let open = with(|p| {
        p.thumbs = windows
            .iter()
            // SAFETY: registers a thumbnail of a top-level window onto our own top-level window.
            .map(|(h, _)| unsafe { DwmRegisterThumbnail(p.hwnd, HWND(*h as _)) }.unwrap_or(0))
            .collect();
        (p.anchor, p.edges, p.scale, p.windows, p.front, p.on_close, p.shown, p.hover) =
            (anchor, edges, scale, windows, front, on_close, true, None);
        render(p);
        p.hwnd
    });
    if let Some(hwnd) = open {
        // SAFETY: shows our own window and gives it focus, so a click elsewhere closes it.
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNA);
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

/// Closes the window and drops its canvas now, before exit: a thread-local destructor at
/// ExitProcess would release D2D/DWrite under the loader lock and can hang.
pub fn destroy() {
    if let Some(hwnd) = with(|p| { unregister(p); p.hwnd }) {
        // SAFETY: destroys our own window on its own thread; no borrow held.
        let _ = unsafe { DestroyWindow(hwnd) };
    }
    PREVIEW.with(|o| o.borrow_mut().take());
}
