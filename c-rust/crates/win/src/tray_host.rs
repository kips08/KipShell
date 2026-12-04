//! Our own `Shell_TrayWnd`: kept above Explorer's so `Shell_NotifyIcon` reaches it
//! first. Every message is passed on to Explorer unchanged, so its tray keeps working.

use island_core::tray_protocol::{stray_menu_fix, icon_rect_reply, parse_copydata, TrayCommand, TrayIconData, TrayStore};
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, GetWindowThreadProcessId, EVENT_SYSTEM_MENUPOPUPSTART, SWP_NOZORDER, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS};
use std::cell::RefCell;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    FindWindowExW, GetCursorPos, GetMessageW, IsWindow, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW,
    KillTimer, SendMessageTimeoutW, SendNotifyMessageW, SetTimer, SetWindowPos, TranslateMessage, ASFW_ANY, HWND_BROADCAST, HWND_TOPMOST, MSG,
    MSGFLT_ALLOW, SMTO_ABORTIFHUNG, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WM_CONTEXTMENU, WM_COPYDATA,
    WM_LBUTTONUP, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const REASSERT_TIMER: usize = 1;
const REASSERT_INTERVAL_MS: u32 = 5000;
/// Some apps (FortiClient) skip the TaskbarCreated sent right at start; a second one a few
/// seconds later brings them in (measured: 8 s works).
const REBROADCAST_TIMER: usize = 2;
const REBROADCAST_DELAY_MS: u32 = 8000;
const FORWARD_TIMEOUT_MS: u32 = 1000;

struct State {
    store: TrayStore,
    taskbar_created_msg: u32,
    /// Explorer's taskbar window when the icons were collected. TaskbarCreated also arrives
    /// without a restart (our own broadcast, some shell changes); only a new window means
    /// the apps are re-adding everything.
    explorer: isize,
}

type OnChange = Box<dyn FnMut(&TrayStore)>;

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static ON_CHANGE: RefCell<Option<OnChange>> = const { RefCell::new(None) };
}

pub struct TrayHost {
    hwnd: HWND,
}

impl TrayHost {
    /// Brings our window back above Explorer's (run on TaskbarCreated and every 5 s).
    pub fn reassert(&self) {
        reassert(self.hwnd);
    }

    /// Destroys the tray window before the message loop is gone: apps (and our own
    /// SHAppBarMessage calls) would otherwise keep sending to a window nobody serves.
    pub fn close(self) {
        // SAFETY: destroys our own window on the thread that created it.
        let _ = unsafe { DestroyWindow(self.hwnd) };
        STATE.with(|s| s.borrow_mut().take());
        ON_CHANGE.with(|c| c.borrow_mut().take());
    }
}

fn reassert(hwnd: HWND) {
    // SAFETY: changes only the z-order of our own window.
    let _ = unsafe { SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
}

/// Explorer's taskbar window: the first `Shell_TrayWnd` that isn't ours.
fn explorer_tray(ours: HWND) -> Option<HWND> {
    let mut after = HWND::default();
    loop {
        // SAFETY: walks top-level windows by class name; `after` is null or a handle from the last call.
        let hwnd = unsafe { FindWindowExW(HWND::default(), after, w!("Shell_TrayWnd"), PCWSTR::null()) }.ok()?;
        if hwnd.is_invalid() {
            return None;
        }
        if hwnd != ours {
            return Some(hwnd);
        }
        after = hwnd;
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // A panic must not cross into Windows (that aborts): end the loop instead.
    std::panic::catch_unwind(|| handle(hwnd, msg, wparam, lparam)).unwrap_or_else(|_| {
        // SAFETY: ends this thread's message loop.
        unsafe { PostQuitMessage(101) };
        LRESULT(0)
    })
}

fn handle(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_COPYDATA => on_copydata(hwnd, wparam, lparam),
        WM_TIMER if wparam.0 == REBROADCAST_TIMER => {
            // SAFETY: stops a timer on our own window, then broadcasts a registered message.
            unsafe {
                let _ = KillTimer(hwnd, REBROADCAST_TIMER);
            }
            broadcast_taskbar_created();
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == REASSERT_TIMER => {
            reassert(hwnd);
            // Icons whose window closed without NIM_DELETE (an app crashed).
            // Guid-only icons carry no window (hwnd 0) and are kept.
            update_store(|store| {
                // SAFETY: IsWindow only checks whether a handle still names a window.
                store.retain(|icon| icon.hwnd == 0 || unsafe { IsWindow(HWND(icon.hwnd as usize as *mut _)) }.as_bool())
            });
            LRESULT(0)
        }
        _ => {
            let taskbar_created = STATE.with(|s| s.borrow().as_ref().map_or(0, |s| s.taskbar_created_msg));
            if msg == taskbar_created && taskbar_created != 0 {
                reassert(hwnd);
                let now = explorer_tray(hwnd).map_or(0, |h| h.0 as isize);
                let restarted = STATE.with(|s| {
                    let mut s = s.borrow_mut();
                    let state = s.as_mut()?;
                    Some(std::mem::replace(&mut state.explorer, now) != now)
                });
                if restarted == Some(true) {
                    // Explorer restarted: every app adds its icons again, some with new windows.
                    update_store(|store| {
                        let had_icons = !store.icons().is_empty();
                        store.clear();
                        had_icons
                    });
                }
            }
            // SAFETY: default handling with the arguments we were given.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

/// Runs `change` on the icons; tells `on_change` when it returns true. `on_change` gets a
/// copy and runs with no borrow held, so it may pump messages that re-enter wndproc.
fn update_store(change: impl FnOnce(&mut TrayStore) -> bool) {
    let changed = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let state = s.as_mut()?;
        change(&mut state.store).then(|| state.store.clone())
    });
    let Some(store) = changed else { return };
    let Some(mut f) = ON_CHANGE.with(|c| c.borrow_mut().take()) else { return };
    f(&store);
    ON_CHANGE.with(|c| *c.borrow_mut() = Some(f));
}

fn on_copydata(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: for WM_COPYDATA lParam points to a COPYDATASTRUCT whose lpData holds cbData
    // readable bytes, valid until we return; a null lParam (a hand-posted message) is refused.
    let (dw_data, bytes) = unsafe {
        let Some(cds) = (lparam.0 as *const COPYDATASTRUCT).as_ref() else { return LRESULT(0) };
        let bytes = if cds.lpData.is_null() || cds.cbData == 0 {
            &[][..]
        } else {
            std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize)
        };
        (cds.dwData, bytes)
    };
    // Where an icon is: ours to answer, the icons sit on our bar.
    let mut cursor = POINT::default();
    // SAFETY: reads the cursor position into a local.
    let _ = unsafe { GetCursorPos(&mut cursor) };
    if let Some(reply) = icon_rect_reply(dw_data, bytes, (cursor.x, cursor.y)) {
        #[cfg(not(test))]
        island_core::log::write(&format!("tray: icon rect asked, answered at {},{}", cursor.x, cursor.y));
        return LRESULT(reply);
    }
    let parsed = parse_copydata(dw_data, bytes);
    if let Ok(message) = &parsed {
        update_store(|store| {
            store.apply(message);
            true
        });
    }

    // Always passed on: Explorer keeps its own tray, flyouts and anchors working.
    let mut result = 0usize;
    let answered = explorer_tray(hwnd).is_some_and(|explorer| {
        // SAFETY: re-sends the same WM_COPYDATA; lParam stays valid until we return, and
        // the system copies the data again for Explorer's process.
        unsafe {
            SendMessageTimeoutW(
                explorer,
                WM_COPYDATA,
                wparam,
                lparam,
                SMTO_ABORTIFHUNG,
                FORWARD_TIMEOUT_MS,
                Some(&mut result),
            )
        }
        .0 != 0
    });
    if answered {
        return LRESULT(result as isize);
    }
    // Explorer gone or hung: say yes to adds and changes so apps don't retry in a loop.
    let accepted = matches!(&parsed, Ok(m) if matches!(m.command, TrayCommand::Add | TrayCommand::Modify));
    LRESULT(accepted as isize)
}

/// Creates the tray window on this thread. `on_change` runs after each change to the icons.
pub fn start(on_change: impl FnMut(&TrayStore) + 'static) -> windows::core::Result<TrayHost> {
    // SAFETY: registration and creation on this thread with static strings; the wndproc
    // lives for the whole program.
    unsafe {
        let instance = GetModuleHandleW(PCWSTR::null())?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: w!("Shell_TrayWnd"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("Shell_TrayWnd"),
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            HWND::default(),
            None,
            instance,
            None,
        )?;
        let taskbar_created_msg = RegisterWindowMessageW(w!("TaskbarCreated"));
        // Apps at a lower integrity level must still reach us if we run elevated.
        let _ = ChangeWindowMessageFilterEx(hwnd, WM_COPYDATA, MSGFLT_ALLOW, None);
        let _ = ChangeWindowMessageFilterEx(hwnd, taskbar_created_msg, MSGFLT_ALLOW, None);
        STATE.with(|s| {
            let explorer = explorer_tray(hwnd).map_or(0, |h| h.0 as isize);
            *s.borrow_mut() = Some(State { store: TrayStore::default(), taskbar_created_msg, explorer })
        });
        ON_CHANGE.with(|c| *c.borrow_mut() = Some(Box::new(on_change)));
        reassert(hwnd);
        SetTimer(hwnd, REASSERT_TIMER, REASSERT_INTERVAL_MS, None);
        // Running apps add their icons again on this, now to us.
        broadcast_taskbar_created();
        SetTimer(hwnd, REBROADCAST_TIMER, REBROADCAST_DELAY_MS, None);
        Ok(TrayHost { hwnd })
    }
}

fn broadcast_taskbar_created() {
    let msg = STATE.with(|s| s.borrow().as_ref().map_or(0, |s| s.taskbar_created_msg));
    // SAFETY: broadcasts a registered message without waiting on any window.
    let _ = unsafe { SendNotifyMessageW(HWND_BROADCAST, msg, WPARAM(0), LPARAM(0)) };
}

/// Runs this thread's message loop until WM_QUIT.
pub fn message_loop() {
    let mut msg = MSG::default();
    // SAFETY: standard message loop on the thread that owns the window.
    unsafe {
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn make_long(low: u32, high: u32) -> isize {
    ((high & 0xFFFF) << 16 | (low & 0xFFFF)) as i32 as isize
}

/// After a right-click is sent, a menu opening in the screen's corner within this long is moved to the cursor.
const MENU_FIX_MS: u64 = 2000;
static MENU_FIX_UNTIL: AtomicU64 = AtomicU64::new(0);
/// The cursor at that right-click: x in the low 32 bits, y in the high.
static MENU_FIX_AT: AtomicU64 = AtomicU64::new(0);
/// The icon's process: only its menu is moved, never another app's opened meanwhile.
static MENU_FIX_PID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

thread_local! {
    static MENU_HOOK: Cell<bool> = const { Cell::new(false) };
}

/// Watches for the icon's menu (the hook is installed on first use and kept; it returns at once when not armed).
fn arm_menu_fix(cursor: POINT, owner: HWND) {
    let mut pid = 0;
    // SAFETY: reads the icon window's process id into a local (0 when the window is gone).
    unsafe { GetWindowThreadProcessId(owner, Some(&mut pid)) };
    MENU_FIX_PID.store(pid, Ordering::Relaxed);
    MENU_FIX_AT.store((cursor.x as u32 as u64) | ((cursor.y as u32 as u64) << 32), Ordering::Relaxed);
    // SAFETY: reads the tick count.
    MENU_FIX_UNTIL.store(unsafe { GetTickCount64() } + MENU_FIX_MS, Ordering::Relaxed);
    MENU_HOOK.with(|installed| {
        if !installed.get() {
            // SAFETY: an out-of-context hook with a static callback; events arrive through this thread's loop.
            let hook = unsafe {
                SetWinEventHook(EVENT_SYSTEM_MENUPOPUPSTART, EVENT_SYSTEM_MENUPOPUPSTART, None, Some(on_menu), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)
            };
            installed.set(!hook.is_invalid());
        }
    });
}

extern "system" fn on_menu(_: HWINEVENTHOOK, _: u32, hwnd: HWND, _: i32, _: i32, _: u32, _: u32) {
    // SAFETY: reads the tick count, the menu window's rect and the cursor's monitor; moves that menu
    // without activating it or changing its size or z-order.
    unsafe {
        if GetTickCount64() > MENU_FIX_UNTIL.load(Ordering::Relaxed) {
            return;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid != MENU_FIX_PID.load(Ordering::Relaxed) {
            return;
        }
        // Only the icon's own menu, the first to open: its submenus sit by it, not by the cursor.
        MENU_FIX_UNTIL.store(0, Ordering::Relaxed);
        let at = MENU_FIX_AT.load(Ordering::Relaxed);
        let cursor = POINT { x: at as u32 as i32, y: (at >> 32) as u32 as i32 };
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r).is_err() {
            return;
        }
        // shortcut: the cursor's monitor stands for the menu's too, upgrade for a menu stuck on another screen.
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST), &mut info).as_bool() {
            return;
        }
        let m = info.rcMonitor;
        if let Some((x, y)) = stray_menu_fix([r.left, r.top, r.right, r.bottom], (cursor.x, cursor.y), [m.left, m.top, m.right, m.bottom]) {
            let _ = SetWindowPos(hwnd, HWND::default(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            #[cfg(not(test))]
            island_core::log::write("tray: menu opened far from the icon, moved to the cursor");
        }
    }
}

/// Sends an icon's app the click the taskbar would send (left, or right for its menu).
pub fn send_click(icon: &TrayIconData, right: bool) {
    let mut cursor = POINT::default();
    // SAFETY: reads the cursor position into a local; lets the icon's app take the foreground.
    unsafe {
        let _ = GetCursorPos(&mut cursor);
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    let target = HWND(icon.hwnd as usize as *mut core::ffi::c_void);
    if right {
        arm_menu_fix(cursor, target);
    }
    let events: &[u32] = if right { &[WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU] } else { &[WM_LBUTTONUP] };
    for &event in events {
        let (wparam, lparam) = if icon.version >= 4 {
            (make_long(cursor.x as u32, cursor.y as u32) as usize, make_long(event, icon.uid))
        } else {
            (icon.uid as usize, event as isize)
        };
        // SAFETY: posts the app's own callback message to the window it registered.
        let _ = unsafe { PostMessageW(target, icon.callback_message, WPARAM(wparam), LPARAM(lparam)) };
    }
}
