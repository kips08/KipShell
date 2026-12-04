//! Desktop widgets: one layered window per enabled widget, kept at the bottom of the z-order on
//! the primary monitor's work area (above the wallpaper, under every app). Drag one anywhere:
//! on release it glides to the nearest grid cell and comes back there. Runs on the bar thread and reads the bar's snapshot.

mod calendar;
mod clock;
mod music;
mod reminders;
mod weather;

use crate::canvas::{panel_point, shadow_margin, Canvas};
use crate::popover::ui::Ui;
use crate::system::{Command, Snapshot};
use island_core::sequoia::PANEL_TINT;
use island_core::settings::{read_key, write_key, Settings};
use island_core::motion::{ease_out_cubic, linear};
use island_core::widgets::{clamp_position, default_positions, snap_free, Kind, ALL, RADIUS};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::time::Instant;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetForegroundWindow, GetWindow, GetWindowLongW, KillTimer, PostMessageW, PostQuitMessage, RegisterClassW, SetTimer,
    SetWindowPos, SystemParametersInfoW, GWL_EXSTYLE, GW_HWNDPREV, HWND_BOTTOM, HWND_TOP, HWND_TOPMOST, MA_NOACTIVATE, SPI_GETWORKAREA, SPI_SETWORKAREA, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WINDOWPOS, WM_APP, WM_CAPTURECHANGED, WM_DISPLAYCHANGE,
    WM_DPICHANGED, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_SETTINGCHANGE, WM_TIMECHANGE, WM_TIMER,
    WM_WINDOWPOSCHANGING, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

/// Not exported by the windows crate without the UI_Controls feature.
const WM_MOUSELEAVE: u32 = 0x02A3;
const MSG_RESCALE: u32 = WM_APP + 1;
/// One-shot redraw when the body's content moves on (next lyric line, progress).
const LIVE: usize = 1;
/// 16 ms frames while the body animates (scroll, hover fades).
const ANIM: usize = 2;
const FRAME_MS: u32 = 16;
/// Px the cursor travels before a press becomes a drag.
const DRAG_SLOP: i32 = 4;
/// Seconds a dropped widget takes to glide into its grid cell.
const SETTLE: f32 = 0.22;
/// Darker than the popovers' glass: the desktop under it may be a bright wallpaper.
const TINT_ALPHA: f32 = 0.62;
const SHADOW_ALPHA: f32 = 0.6;

/// One widget's content. Points and rects are panel DIP; (0, 0) is its top-left corner.
trait Widget {
    fn kind(&self) -> Kind;
    fn size(&self) -> (f32, f32);
    fn draw(&mut self, ui: &mut Ui, snap: &Snapshot, now: Instant);
    /// New worker values; true when the widget must be redrawn.
    fn snapshot(&mut self, snap: &Snapshot) -> bool;
    /// Milliseconds to the next redraw while nothing else changes.
    fn live_ms(&self, snap: &Snapshot) -> Option<u32>;
    /// The settings that shape it (lyric lines, highlight colour).
    fn settings(&mut self, _s: &Settings) {}
    fn busy(&mut self, _now: Instant) -> bool {
        false
    }
    /// The cursor moved (None: it left); true when something must be redrawn.
    fn hover(&mut self, _pt: Option<(f32, f32)>, _snap: &Snapshot, _now: Instant) -> bool {
        false
    }
    /// A click (a press without a drag).
    fn up(&mut self, _pt: (f32, f32), _snap: &Snapshot) -> Option<Command> {
        None
    }
    /// The wheel turned `notches` (positive: away from the user); true when it scrolled.
    fn wheel(&mut self, _notches: f32, _now: Instant) -> bool {
        false
    }
    /// Whether a click at `pt` opens the To-do window (opened after `up`, with no borrow held).
    fn todo_at(&self, _pt: (f32, f32)) -> bool {
        false
    }
    fn closed(&mut self) {}
}

fn make(kind: Kind, s: &Settings) -> Box<dyn Widget> {
    let mut body: Box<dyn Widget> = match kind {
        Kind::Music => Box::new(music::Music::new()),
        Kind::Clock => Box::new(clock::Clock),
        Kind::Calendar => Box::new(calendar::Calendar),
        Kind::Weather => Box::new(weather::Weather::new()),
        Kind::Reminders => Box::new(reminders::Reminders::new()),
    };
    body.settings(s);
    body
}

struct Drag {
    start_cursor: POINT,
    start_pos: (f32, f32),
    moved: bool,
}

struct Win {
    hwnd: HWND,
    canvas: Canvas,
    /// DIP from the work area's top-left.
    pos: (f32, f32),
    drag: Option<Drag>,
    /// Gliding from a drop point to its grid cell: from, to, since.
    settle: Option<((f32, f32), (f32, f32), Instant)>,
    tracking: bool,
    anim: bool,
    body: Box<dyn Widget>,
}

struct Host {
    wins: Vec<Win>,
    snap: Snapshot,
    settings: Settings,
    /// The settings file the positions are kept in.
    path: PathBuf,
    work: RECT,
    scale: f32,
}

thread_local! {
    static WIDGETS: RefCell<Option<Host>> = const { RefCell::new(None) };
    /// The desktop is in front (Show Desktop raised it over every app): the widgets sit just above it.
    static ON_DESKTOP: Cell<bool> = const { Cell::new(false) };
}

fn with<T>(f: impl FnOnce(&mut Host) -> T) -> Option<T> {
    WIDGETS.with(|h| h.try_borrow_mut().ok()?.as_mut().map(f))
}

fn work_area() -> RECT {
    let mut r = RECT::default();
    // SAFETY: SPI_GETWORKAREA writes a RECT into the local.
    let _ = unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut r as *mut RECT as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    r
}

fn work_rect(r: RECT) -> island_core::control_layout::Rect {
    (r.left as f32, r.top as f32, r.right as f32, r.bottom as f32)
}

fn pos_key(kind: Kind) -> String {
    format!("widget.{}.pos", kind.id())
}

fn render(w: &mut Win, snap: &Snapshot, work: RECT, s: f32) {
    let now = Instant::now();
    // The dock's glass on this thread must not lift the widgets' text.
    crate::glass::no_glass();
    let (pw, ph) = w.body.size();
    let (wp, hp) = ((pw * s).round(), (ph * s).round());
    let (side, top, bottom) = shadow_margin(s);
    if w.canvas.begin((wp + 2.0 * side) as i32, (hp + top + bottom) as i32, s).is_err() {
        return;
    }
    let shape = (side, top, side + wp, top + hp);
    let radius = RADIUS * s;
    w.canvas.shadow(shape, radius, SHADOW_ALPHA);
    w.canvas.rounded(shape, radius, PANEL_TINT, TINT_ALPHA, None);
    w.canvas.sequoia_rim(shape, radius);
    w.canvas.clip(shape);
    let mut ui = Ui { canvas: &mut w.canvas, scale: s, origin: (side, top), alpha: 1.0, now };
    w.body.draw(&mut ui, snap, now);
    w.canvas.unclip();
    if let Some((from, to, at)) = w.settle {
        let u = ease_out_cubic(linear(at.elapsed().as_secs_f32() / SETTLE));
        w.pos = (from.0 + (to.0 - from.0) * u, from.1 + (to.1 - from.1) * u);
        if u >= 1.0 {
            w.settle = None;
        }
    }
    let x = work.left + (w.pos.0 * s).round() as i32 - side as i32;
    let y = work.top + (w.pos.1 * s).round() as i32 - top as i32;
    let _ = w.canvas.present(w.hwnd, x, y, 1.0);
}

/// Re-arms the one-shot redraw and runs frames while the body animates.
fn arm(w: &mut Win, snap: &Snapshot) {
    let busy = w.settle.is_some() || w.body.busy(Instant::now());
    // SAFETY: timers on our own window.
    unsafe {
        match w.body.live_ms(snap) {
            Some(ms) => {
                SetTimer(w.hwnd, LIVE, ms.max(1), None);
            }
            None => {
                let _ = KillTimer(w.hwnd, LIVE);
            }
        }
        if busy && !w.anim {
            SetTimer(w.hwnd, ANIM, FRAME_MS, None);
        } else if !busy && w.anim {
            let _ = KillTimer(w.hwnd, ANIM);
        }
    }
    w.anim = busy;
}

fn redraw(w: &mut Win, snap: &Snapshot, work: RECT, s: f32) {
    render(w, snap, work, s);
    arm(w, snap);
}

/// The window's widget with the host's shared values.
fn with_win<T>(hwnd: HWND, f: impl FnOnce(&mut Win, &Snapshot, RECT, f32, &Path) -> T) -> Option<T> {
    with(|h| {
        let Host { wins, snap, work, scale, path, .. } = h;
        wins.iter_mut().find(|w| w.hwnd == hwnd).map(|w| f(w, snap, *work, *scale, path))
    })
    .flatten()
}

fn create(body: Box<dyn Widget>, pos: (f32, f32)) -> Option<Win> {
    let canvas = Canvas::new().ok()?;
    // SAFETY: window creation on this thread with static strings; the class was registered in
    // `start`. HWND_BOTTOM puts it under every app from the start.
    let hwnd = unsafe {
        let instance = GetModuleHandleW(PCWSTR::null()).ok()?;
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("KipShellWidget"),
            w!("KipShell"),
            WS_POPUP | WS_VISIBLE,
            0,
            0,
            1,
            1,
            HWND::default(),
            None,
            instance,
            None,
        )
        .ok()?;
        let _ = SetWindowPos(hwnd, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        hwnd
    };
    let mut canvas = canvas;
    canvas.text_shadow = true;
    Some(Win { hwnd, canvas, pos, drag: None, settle: None, tracking: false, anim: false, body })
}

fn destroy(mut w: Win) {
    w.body.closed();
    // SAFETY: destroys our own window on its own thread.
    let _ = unsafe { DestroyWindow(w.hwnd) };
}

/// Starts the widgets enabled in `settings`; positions are kept in `state_dir`'s settings file.
pub fn start(state_dir: &Path, settings: &Settings, snap: &Snapshot) {
    // SAFETY: class registration on this thread with a static name and a wndproc that lives for
    // the whole program.
    unsafe {
        if let Ok(instance) = GetModuleHandleW(PCWSTR::null()) {
            let class = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: instance.into(),
                lpszClassName: w!("KipShellWidget"),
                hCursor: crate::scene::arrow_cursor(),
                ..Default::default()
            };
            RegisterClassW(&class);
        }
    }
    let host = Host {
        wins: Vec::new(),
        snap: snap.clone(),
        settings: settings.clone(),
        path: Settings::file(state_dir),
        work: work_area(),
        scale: crate::bar_window::metrics().0,
    };
    WIDGETS.with(|h| *h.borrow_mut() = Some(host));
    apply_settings(settings);
}

/// Creates the newly enabled widgets, closes the disabled ones and redraws the rest with `s`.
pub fn apply_settings(s: &Settings) {
    // Windows are made and destroyed with no borrow held: both send messages to `wndproc`.
    let Some((gone, wanted, path, work, scale)) = with(|h| {
        h.settings = s.clone();
        let (keep, gone): (Vec<Win>, Vec<Win>) = std::mem::take(&mut h.wins).into_iter().partition(|w| s.widget_on(w.body.kind()));
        h.wins = keep;
        let wanted: Vec<Kind> = ALL.into_iter().filter(|&k| s.widget_on(k) && !h.wins.iter().any(|w| w.body.kind() == k)).collect();
        (gone, wanted, h.path.clone(), h.work, h.scale)
    }) else {
        return;
    };
    gone.into_iter().for_each(destroy);
    let slots = default_positions(work_rect(work), scale, &ALL.into_iter().filter(|&k| s.widget_on(k)).map(|k| (k, k.size())).collect::<Vec<_>>());
    let mut fresh = Vec::new();
    for kind in wanted {
        let body = make(kind, s);
        let saved = read_key::<[f32; 2]>(&path, &pos_key(kind)).map(|p| (p[0], p[1]));
        let pos = saved.or_else(|| slots.iter().find(|(k, _)| *k == kind).map(|(_, p)| *p)).unwrap_or_default();
        if let Some(w) = create(body, pos) {
            fresh.push(w);
        }
    }
    with(|h| {
        h.wins.extend(fresh);
        let Host { wins, snap, work, scale, settings, .. } = h;
        wins.iter_mut().for_each(|w| w.body.settings(settings));
        // Saved spots from before the grid line up too.
        place_all(wins, *work, *scale);
        for w in wins.iter_mut() {
            redraw(w, snap, *work, *scale);
        }
    });
}

/// New worker values: redraws the widgets they change.
pub fn update(snap: &Snapshot) {
    with(|h| {
        h.snap = snap.clone();
        let Host { wins, work, scale, .. } = h;
        for w in wins.iter_mut() {
            if w.body.snapshot(snap) && w.drag.is_none() {
                redraw(w, snap, *work, *scale);
            }
        }
    });
}

/// The work area or DPI changed: keeps every widget inside and redraws it at the new scale.
pub fn rescale() {
    with(|h| {
        (h.work, h.scale) = (work_area(), crate::bar_window::metrics().0);
        let Host { wins, snap, work, scale, .. } = h;
        place_all(wins, *work, *scale);
        for w in wins.iter_mut() {
            redraw(w, snap, *work, *scale);
        }
    });
}

/// Another window came to the front: Show Desktop raises the desktop over every app, so the
/// widgets follow it up while it is in front and go back to the bottom after.
pub fn foreground() {
    // SAFETY: reads the foreground window; no pointers.
    let front = unsafe { GetForegroundWindow() };
    let desktop = matches!(crate::scene::class_name(front).as_str(), "Progman" | "WorkerW");
    if !desktop && !ON_DESKTOP.with(Cell::get) {
        return;
    }
    ON_DESKTOP.with(|c| c.set(desktop));
    let hwnds: Vec<HWND> = with(|h| h.wins.iter().map(|w| w.hwnd).collect()).unwrap_or_default();
    // SAFETY: z-order reads and moves of our own windows and the desktop's handle.
    unsafe {
        let after = if desktop {
            // Just above the desktop: under the window over it, or on top when that is topmost
            // (going under a topmost window would make ours topmost too).
            match GetWindow(front, GW_HWNDPREV) {
                Ok(prev) if !hwnds.contains(&prev) && GetWindowLongW(prev, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0 => prev,
                _ => HWND_TOP,
            }
        } else {
            HWND_BOTTOM
        };
        for hwnd in hwnds {
            let _ = SetWindowPos(hwnd, after, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

/// For screenshots (widget_preview): the widgets over every window, without taking the focus.
pub fn raise_for_preview() {
    ON_DESKTOP.with(|c| c.set(true));
    let hwnds: Vec<HWND> = with(|h| h.wins.iter().map(|w| w.hwnd).collect()).unwrap_or_default();
    for hwnd in hwnds {
        // SAFETY: z-order move of our own window.
        let _ = unsafe { SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    }
}

/// Closes every widget window now, before exit.
pub fn destroy_all() {
    let wins = with(|h| std::mem::take(&mut h.wins)).unwrap_or_default();
    wins.into_iter().for_each(destroy);
    WIDGETS.with(|h| h.borrow_mut().take());
}

/// Dragging or animating (a borrowed host counts as busy).
pub fn is_busy() -> bool {
    WIDGETS.with(|h| {
        h.try_borrow_mut().map_or(true, |mut h| h.as_mut().is_some_and(|h| h.wins.iter_mut().any(|w| w.drag.is_some() || w.settle.is_some() || w.body.busy(Instant::now()))))
    })
}

fn cursor() -> POINT {
    let mut p = POINT::default();
    // SAFETY: writes the cursor position into a local.
    let _ = unsafe { GetCursorPos(&mut p) };
    p
}

/// Window px -> panel DIP and whether it is on the panel (not in its shadow).
fn panel_at(w: &Win, s: f32, lparam: LPARAM) -> ((f32, f32), bool) {
    let (x, y) = ((lparam.0 & 0xFFFF) as i16 as f32, ((lparam.0 >> 16) & 0xFFFF) as i16 as f32);
    let (pw, ph) = w.body.size();
    panel_point((x, y), s, ((pw * s).round(), (ph * s).round()))
}

/// Where a widget is (or is gliding to), DIP from the work-area origin.
fn rect_of(w: &Win) -> island_core::control_layout::Rect {
    let p = w.settle.map_or(w.pos, |(_, to, _)| to);
    let (sw, sh) = w.body.size();
    (p.0, p.1, p.0 + sw, p.1 + sh)
}

/// Puts every widget on the grid, in order, each on a cell the ones before it leave free.
fn place_all(wins: &mut [Win], work: RECT, s: f32) {
    let mut taken = Vec::with_capacity(wins.len());
    for w in wins.iter_mut() {
        settle_now(w);
        w.pos = snap_free(w.pos, w.body.size(), work_rect(work), s, &taken);
        taken.push(rect_of(w));
    }
}

/// Ends `hwnd`'s drag: a moved widget glides to the nearest free grid cell and keeps it in the
/// settings file. The drag that ended, if any (unmoved: a click).
fn end_drag(hwnd: HWND, redraw_now: bool) -> Option<Drag> {
    with(|h| {
        let others: Vec<_> = h.wins.iter().filter(|w| w.hwnd != hwnd).map(rect_of).collect();
        let Host { wins, snap, work, scale, path, .. } = h;
        let w = wins.iter_mut().find(|w| w.hwnd == hwnd)?;
        let drag = w.drag.take()?;
        if drag.moved {
            let to = snap_free(w.pos, w.body.size(), work_rect(*work), *scale, &others);
            w.settle = Some((w.pos, to, Instant::now()));
            let _ = write_key(path, &pos_key(w.body.kind()), &[to.0, to.1]);
        }
        if redraw_now {
            redraw(w, snap, *work, *scale);
        }
        Some(drag)
    })
    .flatten()
}

/// Ends a glide at once, at its grid cell.
fn settle_now(w: &mut Win) {
    if let Some((_, to, _)) = w.settle.take() {
        w.pos = to;
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    std::panic::catch_unwind(|| handle(hwnd, msg, wparam, lparam)).unwrap_or_else(|_| {
        // SAFETY: ends this thread's message loop with the panic code (the taskbar gets restored).
        unsafe { PostQuitMessage(crate::bar_window::PANIC_EXIT_CODE) };
        LRESULT(0)
    })
}

fn handle(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_WINDOWPOSCHANGING => {
            // SAFETY: for WM_WINDOWPOSCHANGING, lparam points at a WINDOWPOS the caller owns and
            // reads back once we return.
            if let Some(pos) = unsafe { (lparam.0 as *mut WINDOWPOS).as_mut() } {
                // Whatever raises it (a click, Alt+Tab, an app), it stays under every window,
                // except over the desktop while Show Desktop has it in front.
                if !pos.flags.contains(SWP_NOZORDER) && !ON_DESKTOP.with(Cell::get) {
                    pos.hwndInsertAfter = HWND_BOTTOM;
                }
            }
            // SAFETY: default handling with the arguments we were given.
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        }
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_TIMER if wparam.0 == LIVE => {
            // SAFETY: stops the one-shot timer on our own window; `arm` sets it again if needed.
            let _ = unsafe { KillTimer(hwnd, LIVE) };
            with_win(hwnd, |w, snap, work, s, _| redraw(w, snap, work, s));
        }
        WM_TIMER if wparam.0 == ANIM => {
            with_win(hwnd, |w, snap, work, s, _| redraw(w, snap, work, s));
        }
        WM_LBUTTONDOWN => {
            let grab = with_win(hwnd, |w, _, _, s, _| {
                let on = panel_at(w, s, lparam).1;
                if on {
                    settle_now(w);
                    w.drag = Some(Drag { start_cursor: cursor(), start_pos: w.pos, moved: false });
                }
                on
            });
            if grab == Some(true) {
                // SAFETY: keeps mouse input on our window while the button is down.
                unsafe { SetCapture(hwnd) };
            }
        }
        WM_MOUSEMOVE => {
            let arm_leave = with_win(hwnd, |w, snap, work, s, _| {
                let now = Instant::now();
                if let Some(d) = &mut w.drag {
                    let c = cursor();
                    let (dx, dy) = (c.x - d.start_cursor.x, c.y - d.start_cursor.y);
                    d.moved |= dx.abs() > DRAG_SLOP || dy.abs() > DRAG_SLOP;
                    if d.moved {
                        let to = (d.start_pos.0 + dx as f32 / s, d.start_pos.1 + dy as f32 / s);
                        w.pos = clamp_position(to, w.body.size(), work_rect(work), s);
                        // `present` moves the layered window with the frame.
                        render(w, snap, work, s);
                    }
                } else {
                    let (pt, on) = panel_at(w, s, lparam);
                    if w.body.hover(on.then_some(pt), snap, now) {
                        redraw(w, snap, work, s);
                    }
                }
                !std::mem::replace(&mut w.tracking, true)
            });
            if arm_leave == Some(true) {
                let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                // SAFETY: asks for WM_MOUSELEAVE on our own window; `t` is a local.
                let _ = unsafe { TrackMouseEvent(&mut t) };
            }
        }
        WM_MOUSELEAVE => {
            with_win(hwnd, |w, snap, work, s, _| {
                w.tracking = false;
                if w.drag.is_none() && w.body.hover(None, snap, Instant::now()) {
                    redraw(w, snap, work, s);
                }
            });
        }
        WM_MOUSEWHEEL => {
            let notches = ((wparam.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
            with_win(hwnd, |w, snap, work, s, _| {
                if w.body.wheel(notches, Instant::now()) {
                    redraw(w, snap, work, s);
                }
            });
        }
        WM_LBUTTONUP => {
            // The drag is taken first: releasing the capture sends WM_CAPTURECHANGED.
            let ended = end_drag(hwnd, false);
            // SAFETY: reads and ends the capture taken on button down.
            if unsafe { GetCapture() } == hwnd {
                let _ = unsafe { ReleaseCapture() };
            }
            let (cmd, todo) = with_win(hwnd, |w, snap, work, s, _| {
                let (pt, on) = panel_at(w, s, lparam);
                let click = on && ended.is_some_and(|d| !d.moved);
                let cmd = if click { w.body.up(pt, snap) } else { None };
                redraw(w, snap, work, s);
                (cmd, click && w.body.todo_at(pt))
            })
            .unwrap_or_default();
            if let Some(cmd) = cmd {
                crate::bar_window::send_command(cmd);
            }
            if todo {
                crate::notes_window::open(None);
            }
        }
        WM_CAPTURECHANGED => {
            end_drag(hwnd, true);
        }
        WM_DPICHANGED | WM_DISPLAYCHANGE => {
            // SAFETY: posts a plain message to our own window (rescaled from the loop, not nested).
            let _ = unsafe { PostMessageW(hwnd, MSG_RESCALE, WPARAM(0), LPARAM(0)) };
        }
        WM_TIMECHANGE => {
            // The clock or time zone moved: the calendar's midnight timer is re-aimed.
            // SAFETY: posts a plain message to our own window.
            let _ = unsafe { PostMessageW(hwnd, MSG_RESCALE, WPARAM(0), LPARAM(0)) };
        }
        WM_SETTINGCHANGE if wparam.0 as u32 == SPI_SETWORKAREA.0 => {
            // SAFETY: posts a plain message to our own window.
            let _ = unsafe { PostMessageW(hwnd, MSG_RESCALE, WPARAM(0), LPARAM(0)) };
        }
        MSG_RESCALE => rescale(),
        // SAFETY: default handling with the arguments we were given.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}
