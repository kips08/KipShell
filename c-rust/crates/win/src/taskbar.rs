//! Hides the Windows taskbar and always puts it back. The state is saved
//! before anything changes, so `restore` works even from another process.

use island_core::{is_taskbar_class, RehideBudget, TaskbarState};
use std::cell::Cell;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Shell::{SHAppBarMessage, ABM_GETSTATE, ABM_SETSTATE, APPBARDATA};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetClassNameW, GetWindowThreadProcessId, IsWindowVisible, ShowWindowAsync, EVENT_OBJECT_SHOW,
    OBJID_WINDOW, SHOW_WINDOW_CMD, SW_HIDE, SW_SHOWNA, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
};

/// True between `hide` and `restore`: only then does the watch re-hide a shown taskbar.
static HIDDEN: AtomicBool = AtomicBool::new(false);

thread_local! {
    static BUDGET: Cell<RehideBudget> = Cell::new(RehideBudget::default());
}

const ABS_AUTOHIDE: u32 = 0x1;

/// Explorer's taskbar: the first `Shell_TrayWnd` not owned by this process (our tray host has that class too).
fn main_taskbar() -> Option<HWND> {
    // SAFETY: reads our own process id.
    let own = unsafe { GetCurrentProcessId() };
    let mut after = HWND::default();
    loop {
        // SAFETY: walks top-level windows by class; `after` is null or a handle from the previous call.
        let hwnd = unsafe { FindWindowExW(HWND::default(), after, w!("Shell_TrayWnd"), PCWSTR::null()) }.ok()?;
        if hwnd.is_invalid() {
            return None;
        }
        let mut pid = 0;
        // SAFETY: reads the owning process id of a window handle into a local.
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid != own {
            return Some(hwnd);
        }
        after = hwnd;
    }
}

/// The main taskbar and every secondary-monitor taskbar.
fn all_taskbars() -> Vec<HWND> {
    let mut list: Vec<HWND> = main_taskbar().into_iter().collect();
    let mut after = HWND::default();
    loop {
        // SAFETY: walks top-level windows by class; `after` is a window handle from the previous call or null.
        match unsafe {
            FindWindowExW(HWND::default(), after, w!("Shell_SecondaryTrayWnd"), PCWSTR::null())
        } {
            Ok(hwnd) if !hwnd.is_invalid() => {
                list.push(hwnd);
                after = hwnd;
            }
            _ => break,
        }
    }
    list
}

fn appbar_data() -> APPBARDATA {
    APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        hWnd: main_taskbar().unwrap_or_default(),
        ..Default::default()
    }
}

fn autohide_is_on() -> bool {
    let mut data = appbar_data();
    // SAFETY: `data` is a valid, correctly sized APPBARDATA for the call's duration.
    let state = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data) } as u32;
    state & ABS_AUTOHIDE != 0
}

fn set_autohide(on: bool) {
    let mut data = appbar_data();
    data.lParam = LPARAM(if on { ABS_AUTOHIDE as isize } else { 0 });
    // SAFETY: `data` is a valid, correctly sized APPBARDATA for the call's duration.
    unsafe { SHAppBarMessage(ABM_SETSTATE, &mut data) };
}

fn show_all(cmd: SHOW_WINDOW_CMD) {
    for hwnd in all_taskbars() {
        // SAFETY: hwnd came from FindWindow; ShowWindowAsync tolerates a window that has since closed.
        // Async: a busy Explorer must not stall the island's UI thread.
        let _ = unsafe { ShowWindowAsync(hwnd, cmd) };
    }
}

fn save(state: TaskbarState, state_file: &Path) -> windows::core::Result<()> {
    state.save(state_file).map_err(|e| windows::core::Error::new(windows::Win32::Foundation::E_FAIL, e.to_string()))
}

/// Whether any taskbar is on screen (Explorer restarted, or another program showed it).
pub fn is_any_visible() -> bool {
    // SAFETY: IsWindowVisible only reads a flag of a window handle from FindWindow.
    all_taskbars().into_iter().any(|hwnd| unsafe { IsWindowVisible(hwnd) }.as_bool())
}

/// Hides every taskbar. Safe to call again after Explorer restarts.
pub fn hide(state_file: &Path) -> windows::core::Result<()> {
    // No taskbar yet (Explorer still starting): its auto-hide reading would be wrong.
    main_taskbar().ok_or_else(not_ready)?;
    // Saved before anything changes: a crash right after still leaves a way back.
    save(TaskbarState::load(state_file).before_hide(autohide_is_on()), state_file)?;
    set_autohide(true);
    show_all(SW_HIDE);
    HIDDEN.store(true, Ordering::Relaxed);
    Ok(())
}

/// Shows every taskbar again and puts back the user's own auto-hide setting.
pub fn restore(state_file: &Path) -> windows::core::Result<()> {
    // First, so the watch (if still installed) never fights the show below.
    HIDDEN.store(false, Ordering::Relaxed);
    let state = TaskbarState::load(state_file);
    show_all(SW_SHOWNA);
    set_autohide(state.was_autohide);
    // Explorer gone or hung (logoff, crash): keep the mark so the next start restores.
    let after = match main_taskbar() {
        Some(_) => state.after_restore(autohide_is_on()),
        None => state,
    };
    save(after, state_file)?;
    if after.hidden_by_us { Err(not_ready()) } else { Ok(()) }
}

fn not_ready() -> windows::core::Error {
    windows::core::Error::new(windows::Win32::Foundation::E_FAIL, "Explorer's taskbar is not available")
}

/// Re-hides a taskbar the moment Explorer shows it again (the auto-hide reveal at the
/// screen edge, a new Explorer) instead of on the next slow poll. Out of context: nothing
/// is injected into Explorer. Call `unwatch` on the same thread; events arrive through its loop.
pub fn watch() -> HWINEVENTHOOK {
    install(0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)
}

pub fn unwatch(hook: HWINEVENTHOOK) {
    // SAFETY: removes a hook this thread installed; a null hook is simply refused.
    let _ = unsafe { UnhookWinEvent(hook) };
}

/// `pid` 0: all processes (Explorer may restart); a test passes its own so the real taskbar is never seen.
fn install(pid: u32, flags: u32) -> HWINEVENTHOOK {
    // SAFETY: an out-of-context hook with a static callback.
    unsafe { SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(on_show), pid, 0, flags) }
}

#[cfg(test)]
const TEST_CLASS: &str = "KipShellTestTrayWnd";

extern "system" fn on_show(_: HWINEVENTHOOK, _: u32, hwnd: HWND, object: i32, child: i32, _: u32, _: u32) {
    if !HIDDEN.load(Ordering::Relaxed) || object != OBJID_WINDOW.0 || child != 0 || hwnd.is_invalid() {
        return;
    }
    let mut buf = [0u16; 64];
    // SAFETY: writes the window's class name into a local buffer.
    let n = unsafe { GetClassNameW(hwnd, &mut buf) }.max(0) as usize;
    let class = String::from_utf16_lossy(&buf[..n]);
    #[cfg(test)]
    let ours = is_taskbar_class(&class) || class == TEST_CLASS;
    #[cfg(not(test))]
    let ours = is_taskbar_class(&class);
    if !ours {
        return;
    }
    // SAFETY: reads a monotonic clock.
    let now = unsafe { GetTickCount64() };
    let allowed = BUDGET.with(|b| {
        let mut budget = b.get();
        let ok = budget.allow(now);
        b.set(budget);
        ok
    });
    if allowed {
        // SAFETY: async, so a busy Explorer cannot stall the bar thread; tolerates a closed window.
        let _ = unsafe { ShowWindowAsync(hwnd, SW_HIDE) };
    }
}

/// Run first by the island and the watchdog: undoes a hide that a crash left behind.
pub fn recover_if_needed(state_file: &Path) {
    if TaskbarState::load(state_file).hidden_by_us {
        let _ = restore(state_file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::{LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, PeekMessageW, RegisterClassW, ShowWindow,
        MSG, PM_REMOVE, SW_SHOWNOACTIVATE, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
    };

    extern "system" fn plain_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        // SAFETY: default handling for our own test window.
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    /// Pumps this thread's queue (where out-of-context events arrive) until `done` or 1.5 s.
    fn pump_until(done: impl Fn() -> bool) -> bool {
        let end = std::time::Instant::now() + std::time::Duration::from_millis(1500);
        while std::time::Instant::now() < end {
            let mut msg = MSG::default();
            // SAFETY: drains and dispatches this thread's own messages.
            while unsafe { PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE) }.as_bool() {
                unsafe { DispatchMessageW(&msg) };
            }
            if done() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        done()
    }

    #[test]
    fn watch_rehides_a_shown_tray_window_only_while_hidden() {
        // A stand-in window of our own, off-screen: the real taskbar is never touched.
        let class: Vec<u16> = TEST_CLASS.encode_utf16().chain([0]).collect();
        // SAFETY: registers a plain class and creates a tiny off-screen, non-activating popup.
        let hwnd = unsafe {
            let wc = WNDCLASSW {
                lpfnWndProc: Some(plain_proc),
                hInstance: GetModuleHandleW(PCWSTR::null()).unwrap_or_default().into(),
                lpszClassName: PCWSTR(class.as_ptr()),
                ..Default::default()
            };
            RegisterClassW(&wc);
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                PCWSTR(class.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                -32000,
                -32000,
                1,
                1,
                HWND::default(),
                None,
                None,
                None,
            )
            .unwrap()
        };
        // Our own process only: never the owner's real taskbar, and not skipped as our own.
        // SAFETY: reads our own process id.
        let hook = install(unsafe { GetCurrentProcessId() }, WINEVENT_OUTOFCONTEXT);
        assert!(!hook.is_invalid());
        // SAFETY: reads the visibility flag of our own window.
        let visible = || unsafe { IsWindowVisible(hwnd) }.as_bool();

        HIDDEN.store(true, Ordering::Relaxed);
        // SAFETY: shows our own off-screen window without activating it.
        let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
        assert!(pump_until(|| !visible()), "the watch hides a re-shown tray at once");

        HIDDEN.store(false, Ordering::Relaxed);
        // SAFETY: as above.
        let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
        assert!(pump_until(|| false) || visible(), "after restore the watch leaves it shown");

        unwatch(hook);
        // SAFETY: destroys the window this test made.
        let _ = unsafe { DestroyWindow(hwnd) };
    }
}
