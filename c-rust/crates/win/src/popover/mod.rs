//! The one popover window under the bar. Each bar item's popover is a page in it; opening fades
//! in and grows from 94 % at its top edge, closing fades and shrinks a little, and moving to
//! another item slides and resizes the window while the pages crossfade (macOS menu bar style).
//! Closes on focus loss, Esc, or a second click on its item.

mod battery;
mod calendar;
mod control;
pub(crate) mod media;
mod menu;
mod notes;
mod sound;
pub(crate) mod todo;
mod usage;
mod weather;
mod wifi;
pub mod ui;

pub use media::View as MediaView;

use crate::canvas::{panel_point, shadow_margin, Canvas};
use crate::power;
use crate::system::{Command, Snapshot};
use island_core::bar::Rgb;
use island_core::control_layout::{lerp_rect, panel_left, Rect};
use island_core::motion::{moving, crossfade, open_time_for, ease_out_cubic, pop_close, pop_open, Tween, CLOSE, CROSSFADE, SWITCH};
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};
use ui::Ui;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, KillTimer, PostQuitMessage, RegisterClassW, SetForegroundWindow, SetTimer,
    ShowWindow, SW_HIDE, SW_SHOWNA, SW_SHOWNORMAL, WA_INACTIVE, WM_ACTIVATE, WM_CAPTURECHANGED, WM_CHAR, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

/// Not exported by the windows crate without the UI_Controls feature.
const WM_MOUSELEAVE: u32 = 0x02A3;
const TIMER: usize = 1;
/// A page's slow redraw while nothing animates (media progress, the next lyric line).
const LIVE: usize = 2;
const FRAME_MS: u32 = 16;
pub const RADIUS: f32 = 16.0;
const BELOW_BAR: f32 = 8.0;
const SCREEN_EDGE: f32 = 8.0;
const BG: Rgb = Rgb(28, 28, 32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageId {
    Sound,
    Battery,
    Usage,
    Weather,
    Wifi,
    Control,
    Calendar,
    /// The bell's panel: notifications only.
    Notifications,
    Notes,
    Todo,
    Media(MediaView),
    /// The KipShell menu under the bar's logo.
    Menu,
}

/// What a click asks the popover to do once no borrow is held (these can pump messages).
pub enum Action {
    None,
    Close,
    Uri(&'static str),
    QuickSettings,
    Run(&'static str),
    /// Bring the media app forward (by its app id).
    Activate(String),
    /// Windows' own notification panel.
    Notifications,
    /// The Notes & To-do window, on this task when given.
    OpenTodo(Option<String>),
    /// The Notes window on the notes.
    OpenNotes,
    /// KipShell's settings window.
    Settings,
    /// Lock, sleep, restart, shut down or sign out (asking first where the old menu did).
    Power(power::Power),
}

/// One popover page. Points and rects are page DIP; (0, 0) is the popover's top-left corner.
pub trait Page {
    fn id(&self) -> PageId;
    /// Asked to show `id` while open; true when this page shows it itself (another view).
    fn retarget(&mut self, _id: PageId, _now: Instant) -> bool {
        false
    }
    fn width(&self) -> f32;
    /// The popover's corner radius while this page shows.
    fn radius(&self) -> f32 {
        RADIUS
    }
    fn height(&self, v: &Snapshot) -> f32;
    fn draw(&mut self, ui: &mut Ui, v: &Snapshot);
    /// The cursor moved (None: it left); true when something must be redrawn.
    fn hover(&mut self, pt: Option<(f32, f32)>, v: &Snapshot, now: Instant) -> bool;
    /// Button down; true to capture the mouse (a drag).
    fn down(&mut self, _pt: (f32, f32), _v: &Snapshot, _now: Instant) -> bool {
        false
    }
    fn drag(&mut self, _pt: (f32, f32), _v: &Snapshot) {}
    fn up(&mut self, pt: (f32, f32), v: &Snapshot, now: Instant) -> Action;
    fn wheel(&mut self, _pt: (f32, f32), _delta: f32, _v: &Snapshot, _now: Instant) -> bool {
        false
    }
    /// A key; true when the page used it (Esc then doesn't close the popover).
    fn key(&mut self, _vk: u32, _v: &Snapshot, _now: Instant) -> bool {
        false
    }
    fn char(&mut self, _c: char, _now: Instant) -> bool {
        false
    }
    /// Still animating at `now`.
    fn busy(&mut self, now: Instant) -> bool;
    /// Milliseconds to the next slow redraw while open, if the page needs one.
    fn live_ms(&self, _v: &Snapshot) -> Option<u32> {
        None
    }
    /// New worker values; false when the page has nothing left to show (the popover closes).
    fn snapshot(&mut self, _v: &Snapshot) -> bool {
        true
    }
    fn closed(&mut self) {}
}

fn make(id: PageId, send: fn(Command)) -> Box<dyn Page> {
    match id {
        PageId::Sound => Box::new(sound::Sound::new(send)),
        PageId::Battery => Box::new(battery::Battery::new()),
        PageId::Usage => Box::new(usage::Usage::default()),
        PageId::Weather => Box::new(weather::WeatherPage),
        PageId::Wifi => Box::new(wifi::Wifi::new(send)),
        PageId::Control => Box::new(control::Control::new(send)),
        PageId::Calendar => Box::new(calendar::Calendar::new(send)),
        PageId::Notifications => Box::new(calendar::Calendar::bell(send)),
        PageId::Notes => Box::<notes::Notes>::default(),
        PageId::Todo => Box::new(todo::Todo::new(send)),
        PageId::Media(view) => Box::new(media::MediaPage::new(send, view, LYRICS.with(Cell::get))),
        PageId::Menu => Box::<menu::Menu>::default(),
    }
}

struct Pop {
    hwnd: HWND,
    canvas: Canvas,
    scale: f32,
    page: Box<dyn Page>,
    /// The page crossfading out after a switch, and when the switch began.
    /// The page fading out: since when, and the alpha it started from.
    old: Option<(Box<dyn Page>, Instant, f32)>,
    /// Window rect (screen px): from, to, and progress.
    geo: (Rect, Rect, Tween),
    /// The bar item's centre x, the bar's bottom, the screen's left/right (px).
    anchor: (f32, f32, (f32, f32)),
    opened: Instant,
    /// When closing began and the (opacity, scale) at that moment.
    closing: Option<(Instant, (f32, f32))>,
    open: bool,
    shown: bool,
    timer: bool,
    tracking: bool,
    dragging: bool,
    snap: Snapshot,
    send: fn(Command),
    on_close: fn(),
}

thread_local! {
    static POP: RefCell<Option<Pop>> = const { RefCell::new(None) };
    /// `lyrics.enabled`, for the lyrics view's empty state.
    static LYRICS: Cell<bool> = const { Cell::new(true) };
}

/// Tells the media page whether lyrics lookups are on (read once at start).
pub fn set_lyrics_enabled(on: bool) {
    LYRICS.with(|l| l.set(on));
}

fn with<T>(f: impl FnOnce(&mut Pop) -> T) -> Option<T> {
    POP.with(|p| p.try_borrow_mut().ok()?.as_mut().map(f))
}

/// Where the window should be for the current page (screen px).
fn target_rect(p: &mut Pop) -> Rect {
    let s = p.scale;
    let (w, h) = (p.page.width() * s, p.page.height(&p.snap) * s);
    let (center, bottom, screen) = p.anchor;
    let left = panel_left(center, w, screen, SCREEN_EDGE * s).round();
    let top = (bottom + BELOW_BAR * s).round();
    (left, top, left + w.round(), top + h.round())
}

fn rect_now(p: &Pop, now: Instant) -> Rect {
    let r = lerp_rect(p.geo.0, p.geo.1, p.geo.2.value(now));
    (r.0.round(), r.1.round(), r.2.round(), r.3.round())
}

/// Heads the window for the page's rect; a new target slides there from where it is.
fn follow_target(p: &mut Pop, now: Instant, animate: bool) {
    let target = target_rect(p);
    if target == p.geo.1 {
        return;
    }
    let from = rect_now(p, now);
    p.geo = (from, target, Tween::rest(0.0));
    if animate {
        p.geo.2.to(1.0, SWITCH, ease_out_cubic, now);
    } else {
        p.geo = (target, target, Tween::rest(1.0));
    }
}

/// (opacity, scale) of the whole popover at `now`.
fn presence(p: &Pop, now: Instant) -> (f32, f32) {
    match p.closing {
        Some((at, from)) => pop_close((now - at).as_secs_f32(), from),
        None => pop_open((now - p.opened).as_secs_f32()),
    }
}

fn render(p: &mut Pop, now: Instant) {
    follow_target(p, now, moving(1.0, 0.0) > 0.0);
    let r = rect_now(p, now);
    let (w, h) = ((r.2 - r.0).max(1.0), (r.3 - r.1).max(1.0));
    let s = p.scale;
    // The window is the panel plus room for its shadow; the panel keeps its screen spot.
    let (side, top, bottom) = shadow_margin(s);
    if p.canvas.begin((w + 2.0 * side) as i32, (h + top + bottom) as i32, s).is_err() {
        return;
    }
    let at = ((r.0 - side) as i32, (r.1 - top) as i32);
    let (opacity, k) = presence(p, now);
    p.canvas.scale_around((side + w / 2.0, top), moving(k, 1.0));
    let shape = (side, top, side + w, top + h);
    let radius = p.page.radius() * s;
    // Fades and scales with the panel (the window's opacity and this transform).
    p.canvas.shadow(shape, radius, 1.0);
    crate::glass::panel(&mut p.canvas, shape, radius, BG, at);
    p.canvas.clip(shape);
    let (out, fade) = p.old.as_ref().map_or((0.0, 1.0), |(_, at, start)| crossfade(*start, (now - *at).as_secs_f32()));
    let snap = p.snap.clone();
    if let Some((old, ..)) = p.old.as_mut() {
        let mut ui = Ui { canvas: &mut p.canvas, scale: s, origin: (side, top), alpha: out, now };
        old.draw(&mut ui, &snap);
    }
    let mut ui = Ui { canvas: &mut p.canvas, scale: s, origin: (side, top), alpha: fade, now };
    p.page.draw(&mut ui, &snap);
    p.canvas.unclip();
    p.canvas.scale_around((0.0, 0.0), 1.0);
    let _ = p.canvas.present(p.hwnd, at.0, at.1, opacity);
}

fn ensure_timer(p: &mut Pop) {
    if !p.timer {
        p.timer = true;
        // SAFETY: a timer on our own window.
        unsafe { SetTimer(p.hwnd, TIMER, FRAME_MS, None) };
    }
}

/// (Re)arms or stops the slow redraw.
fn arm_live(p: &Pop) {
    let ms = if p.open { p.page.live_ms(&p.snap) } else { None };
    // SAFETY: a timer on our own window.
    unsafe {
        match ms {
            Some(ms) => {
                SetTimer(p.hwnd, LIVE, ms, None);
            }
            None => {
                let _ = KillTimer(p.hwnd, LIVE);
            }
        }
    }
}

fn close_pop(p: &mut Pop) {
    if !p.open {
        return;
    }
    let now = Instant::now();
    p.closing = Some((now, presence(p, now)));
    p.open = false;
    p.dragging = false;
    p.page.closed();
    ensure_timer(p);
    arm_live(p);
    // Both only queue (a channel send, a posted message): fine with the borrow held.
    (p.send)(Command::PanelOpen(false));
    (p.on_close)();
}

/// One frame; stops the timer once nothing moves.
fn tick(p: &mut Pop) {
    let now = Instant::now();
    if let Some((at, _)) = p.closing {
        if (now - at).as_secs_f32() >= CLOSE {
            p.closing = None;
            p.shown = false;
            p.old = None;
            p.timer = false;
            p.canvas.hide_backdrop();
            // Glyphs realized at each animation scale stay cached in the canvas (~10-15 MB); a fresh one costs ~0.3 MB.
            if let Ok(c) = Canvas::new() {
                p.canvas = c;
            }
            // SAFETY: hides our own window and stops its timer.
            unsafe {
                let _ = KillTimer(p.hwnd, TIMER);
                let _ = ShowWindow(p.hwnd, SW_HIDE);
            }
            return;
        }
    }
    if p.old.as_ref().is_some_and(|(_, at, _)| (now - *at).as_secs_f32() >= CROSSFADE) {
        p.old = None;
    }
    render(p, now);
    let opening = p.closing.is_none() && (now - p.opened).as_secs_f32() < island_core::motion::OPEN_SCALE;
    let busy = opening || p.closing.is_some() || p.old.is_some() || !p.geo.2.done(now) | p.page.busy(now);
    if !busy {
        p.timer = false;
        // SAFETY: stops the timer on our own window.
        let _ = unsafe { KillTimer(p.hwnd, TIMER) };
    }
}

fn redraw(p: &mut Pop) {
    if p.shown && !p.timer {
        render(p, Instant::now());
    }
}

fn open_uri(uri: &str) {
    // SAFETY: asks the shell to open a fixed URI or program name.
    unsafe { ShellExecuteW(HWND::default(), w!("open"), &HSTRING::from(uri), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
}

fn act(action: Action) {
    match action {
        Action::None => {}
        Action::Close => close(),
        Action::Uri(u) | Action::Run(u) => {
            close();
            open_uri(u);
        }
        Action::QuickSettings => {
            close();
            power::open_quick_settings();
        }
        Action::Activate(aumid) => media::activate(&aumid),
        Action::Notifications => {
            close();
            power::open_notifications();
        }
        Action::OpenTodo(focus) => {
            close();
            crate::notes_window::open(focus);
        }
        Action::OpenNotes => {
            close();
            crate::notes_window::open_notes();
        }
        Action::Settings => {
            close();
            crate::settings_window::open();
        }
        Action::Power(p) => {
            close();
            power::perform(p);
        }
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    std::panic::catch_unwind(|| handle(hwnd, msg, wparam, lparam)).unwrap_or_else(|_| {
        // SAFETY: ends this thread's message loop with the panic code (the taskbar gets restored).
        unsafe { PostQuitMessage(crate::bar_window::PANIC_EXIT_CODE) };
        LRESULT(0)
    })
}

/// Window px -> page DIP and whether it is on the panel (not in its shadow), only while open
/// (not while closing).
fn page_point(p: &Pop, lparam: LPARAM) -> Option<((f32, f32), bool)> {
    let (x, y) = ((lparam.0 & 0xFFFF) as i16 as f32, ((lparam.0 >> 16) & 0xFFFF) as i16 as f32);
    let r = rect_now(p, Instant::now());
    p.open.then(|| panel_point((x, y), p.scale, (r.2 - r.0, r.3 - r.1)))
}

fn handle(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER if wparam.0 == TIMER => {
            with(tick);
        }
        WM_TIMER if wparam.0 == LIVE => {
            with(|p| {
                if !p.timer {
                    render(p, Instant::now());
                }
                arm_live(p);
            });
        }
        WM_ACTIVATE if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE => {
            with(close_pop);
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u32;
            with(|p| {
                let now = Instant::now();
                let snap = p.snap.clone();
                if p.page.key(vk, &snap, now) {
                    ensure_timer(p);
                    redraw(p);
                    arm_live(p);
                } else if vk == VK_ESCAPE.0 as u32 {
                    close_pop(p);
                }
            });
        }
        WM_CHAR => {
            if let Some(c) = char::from_u32(wparam.0 as u32) {
                with(|p| {
                    if p.page.char(c, Instant::now()) {
                        ensure_timer(p);
                        // Restarts a caret's blink from this keystroke.
                        arm_live(p);
                    }
                });
            }
        }
        WM_MOUSEMOVE => {
            let arm = with(|p| {
                let now = Instant::now();
                let snap = p.snap.clone();
                if let Some((pt, on)) = page_point(p, lparam) {
                    if p.dragging {
                        p.page.drag(pt, &snap);
                        redraw(p);
                    } else if p.page.hover(on.then_some(pt), &snap, now) {
                        ensure_timer(p);
                    }
                }
                !std::mem::replace(&mut p.tracking, true)
            });
            if arm == Some(true) {
                let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                // SAFETY: asks for WM_MOUSELEAVE on our own window; `t` is a local.
                let _ = unsafe { TrackMouseEvent(&mut t) };
            }
        }
        WM_MOUSELEAVE => {
            with(|p| {
                p.tracking = false;
                let snap = p.snap.clone();
                if p.page.hover(None, &snap, Instant::now()) {
                    ensure_timer(p);
                }
            });
        }
        WM_MOUSEWHEEL => {
            // The wheel's point is in screen px; pages only need to know a wheel turned over them.
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
            with(|p| {
                let snap = p.snap.clone();
                if p.open && p.page.wheel((0.0, 0.0), delta, &snap, Instant::now()) {
                    ensure_timer(p);
                }
            });
        }
        WM_LBUTTONDOWN => {
            let grab = with(|p| {
                let snap = p.snap.clone();
                let now = Instant::now();
                let grab = match page_point(p, lparam) {
                    Some((pt, true)) => p.page.down(pt, &snap, now),
                    // A click in the shadow is a click outside: close, as a click elsewhere does.
                    Some((_, false)) => {
                        close_pop(p);
                        false
                    }
                    None => false,
                };
                p.dragging = grab;
                ensure_timer(p);
                grab
            });
            if grab == Some(true) {
                // SAFETY: keeps mouse input on our window while dragging.
                unsafe { SetCapture(hwnd) };
            }
        }
        WM_LBUTTONUP => {
            let dragged = with(|p| std::mem::replace(&mut p.dragging, false)) == Some(true);
            // SAFETY: reads and ends the capture taken on button down; also when Esc or focus
            // loss already ended the drag, or the bar (same thread) would lose its mouse input.
            if unsafe { GetCapture() } == hwnd {
                let _ = unsafe { ReleaseCapture() };
            }
            let action = with(|p| {
                let snap = p.snap.clone();
                let now = Instant::now();
                let action = match page_point(p, lparam) {
                    // A drag ends wherever the cursor is; a plain click only on the panel.
                    Some((pt, on)) if on || dragged => p.page.up(pt, &snap, now),
                    _ => Action::None,
                };
                ensure_timer(p);
                arm_live(p);
                action
            });
            if let Some(a) = action {
                act(a);
            }
        }
        WM_CAPTURECHANGED => {
            with(|p| p.dragging = false);
        }
        // SAFETY: default handling with the arguments we were given.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}

fn create(send: fn(Command), on_close: fn()) -> windows::core::Result<()> {
    let canvas = Canvas::new()?;
    // SAFETY: class registration and window creation on this thread with static strings.
    let hwnd = unsafe {
        let instance = GetModuleHandleW(PCWSTR::null())?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: w!("KipShellPopover"),
            hCursor: crate::scene::arrow_cursor(),
            ..Default::default()
        };
        RegisterClassW(&class);
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("KipShellPopover"),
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
    let now = Instant::now();
    POP.with(|p| {
        *p.borrow_mut() = Some(Pop {
            hwnd,
            canvas,
            scale: 1.0,
            page: make(PageId::Control, send),
            old: None,
            geo: ((0.0, 0.0, 0.0, 0.0), (0.0, 0.0, 0.0, 0.0), Tween::rest(1.0)),
            anchor: (0.0, 0.0, (0.0, 0.0)),
            opened: now,
            closing: None,
            open: false,
            shown: false,
            timer: false,
            tracking: false,
            dragging: false,
            snap: Snapshot::default(),
            send,
            on_close,
        })
    });
    Ok(())
}

/// Opens page `id` under `slot` (the bar item, screen px) below `bar_bottom`, kept inside
/// `screen` (left, right px). A second click on the open page closes it; another page while
/// open switches to it. Returns whether the popover is now open.
pub fn toggle(id: PageId, slot: Rect, bar_bottom: f32, screen: (f32, f32), scale: f32, snap: Snapshot, send: fn(Command), on_close: fn()) -> bool {
    if POP.with(|p| p.borrow().is_none()) && create(send, on_close).is_err() {
        return false;
    }
    // The caller whose item is lit hears about the close (the bar has one message per kind).
    let open = with(|p| {
        p.on_close = on_close;
        p.open.then(|| p.page.id())
    })
    .flatten();
    match open {
        Some(open) if open == id => {
            close();
            return false;
        }
        Some(_) => return switch(id, slot),
        None => {}
    }
    // The glass behind it, taken before it shows (or with it left out, while it fades out).
    if let Some(h) = with(|p| p.hwnd) {
        crate::glass::capture(crate::bar_window::metrics().2, &[h]);
    }
    let hwnd = with(|p| {
        let now = Instant::now();
        p.page.closed();
        (p.page, p.old) = (make(id, send), None);
        (p.scale, p.snap, p.anchor) = (scale, snap, ((slot.0 + slot.2) / 2.0, bar_bottom, screen));
        follow_target(p, now, false);
        // Reopened while fading out: carry on from the opacity on screen, not from nothing.
        let shown_for = p.closing.map_or(0.0, |_| open_time_for(presence(p, now).0));
        (p.opened, p.closing, p.open, p.shown) = (now - Duration::from_secs_f32(shown_for), None, true, true);
        render(p, now);
        ensure_timer(p);
        arm_live(p);
        p.hwnd
    });
    let Some(hwnd) = hwnd else { return false };
    send(Command::PanelOpen(true));
    // SAFETY: shows our own window and gives it focus, so a click elsewhere closes it.
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNA);
        let _ = SetForegroundWindow(hwnd);
    }
    true
}

/// Moves the open popover to page `id` under `slot`; false when closed or already there.
pub fn switch(id: PageId, slot: Rect) -> bool {
    with(|p| {
        if !p.open || p.page.id() == id {
            return false;
        }
        let now = Instant::now();
        p.anchor.0 = (slot.0 + slot.2) / 2.0;
        if !p.page.retarget(id, now) {
            // The page going out may itself still be fading in: start from where it is.
            let start = p.old.as_ref().map_or(1.0, |(_, at, from)| crossfade(*from, (now - *at).as_secs_f32()).1);
            let mut old = std::mem::replace(&mut p.page, make(id, p.send));
            old.closed();
            p.old = Some((old, now, start));
        }
        ensure_timer(p);
        arm_live(p);
        true
    })
    .unwrap_or(false)
}

/// On screen, closing included (a borrowed slot counts as shown).
pub fn is_shown() -> bool {
    POP.with(|p| p.try_borrow().map_or(true, |p| p.as_ref().is_some_and(|p| p.shown)))
}

/// The page that is open (not closing), if any.
pub fn open_page() -> Option<PageId> {
    with(|p| p.open.then(|| p.page.id())).flatten()
}

pub fn close() {
    with(close_pop);
}

/// A new snapshot from the workers.
pub fn update(snap: Snapshot) {
    with(|p| {
        let keep = p.page.snapshot(&snap);
        p.snap = snap;
        if !keep {
            close_pop(p);
        }
        if p.shown {
            // The page's height may follow the values (outputs, networks): slide to it.
            if target_rect(p) != p.geo.1 {
                ensure_timer(p);
            }
            redraw(p);
        }
        arm_live(p);
    });
}

/// Closes the window and drops its canvas now, before exit (see `tray_overflow::destroy`).
pub fn destroy() {
    if let Some(hwnd) = with(|p| p.hwnd) {
        // SAFETY: destroys our own window on its own thread; no borrow held.
        let _ = unsafe { DestroyWindow(hwnd) };
    }
    POP.with(|p| p.borrow_mut().take());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shadow_margin_never_reaches_up_over_the_bar() {
        // The window's top (panel top minus the shadow margin) must stay below the bar, or its
        // shadow pixels would catch clicks meant for the bar's items.
        for s in [1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 3.0] {
            let bar_bottom = (28.0 * s as f32).round();
            let panel_top = (bar_bottom + BELOW_BAR * s).round();
            assert!(panel_top - shadow_margin(s).1 >= bar_bottom, "scale {s}");
        }
    }
}
