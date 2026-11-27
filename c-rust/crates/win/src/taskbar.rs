//! Hides the Windows taskbar and always puts it back. The state is saved
//! before anything changes, so `restore` works even from another process.

use island_core::TaskbarState;
use std::path::Path;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Shell::{SHAppBarMessage, ABM_GETSTATE, ABM_SETSTATE, APPBARDATA};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetWindowThreadProcessId, IsWindowVisible, ShowWindowAsync, SHOW_WINDOW_CMD, SW_HIDE, SW_SHOWNA,
};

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
    Ok(())
}

/// Shows every taskbar again and puts back the user's own auto-hide setting.
pub fn restore(state_file: &Path) -> windows::core::Result<()> {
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

/// Run first by the island and the watchdog: undoes a hide that a crash left behind.
pub fn recover_if_needed(state_file: &Path) {
    if TaskbarState::load(state_file).hidden_by_us {
        let _ = restore(state_file);
    }
}
