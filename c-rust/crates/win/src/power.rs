//! The KipShell menu's power actions (sleep, restart, shut down, lock, sign out), and the Win-key shortcuts.

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LUID};
use windows::Win32::Security::{
    AdjustTokenPrivileges, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED, SE_SHUTDOWN_NAME, TOKEN_ADJUST_PRIVILEGES,
    TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Shutdown::{
    ExitWindowsEx, LockWorkStation, EWX_HYBRID_SHUTDOWN, EWX_LOGOFF, EWX_POWEROFF, EWX_REBOOT, SHTDN_REASON_FLAG_PLANNED,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_A, VK_LWIN, VK_N, VK_X,
};
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDYES, MB_ICONQUESTION, MB_SETFOREGROUND, MB_YESNO};

/// What the KipShell menu's power rows do.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Power {
    Sleep,
    Restart,
    ShutDown,
    Lock,
    SignOut,
}

/// The question asked before an action that closes the user's apps (the mod's islandPowerConfirm).
fn confirmation(action: Power) -> Option<&'static str> {
    match action {
        Power::Restart => Some("Yakin ingin memulai ulang komputer?"),
        Power::ShutDown => Some("Yakin ingin mematikan komputer?"),
        Power::SignOut => Some("Yakin ingin keluar dari akun ini?"),
        _ => None,
    }
}

/// Runs `action`, asking first when it closes the user's apps. Runs a modal loop: call with no borrow held.
pub fn perform(action: Power) {
    if let Some(question) = confirmation(action) {
        // SAFETY: modal message box with owned strings.
        let answer = unsafe { MessageBoxW(HWND::default(), &HSTRING::from(question), w!("KipShell"), MB_YESNO | MB_ICONQUESTION | MB_SETFOREGROUND) };
        if answer != IDYES {
            return;
        }
    }
    run(action);
}

fn enable_shutdown_privilege() {
    // SAFETY: adjusts our own process token; the handle is closed after.
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token).is_err() {
            return;
        }
        let mut luid = LUID::default();
        if LookupPrivilegeValueW(PCWSTR::null(), SE_SHUTDOWN_NAME, &mut luid).is_ok() {
            let mut privileges = TOKEN_PRIVILEGES { PrivilegeCount: 1, ..Default::default() };
            privileges.Privileges[0].Luid = luid;
            privileges.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
            let _ = AdjustTokenPrivileges(token, false, Some(&privileges), 0, None, None);
        }
        let _ = CloseHandle(token);
    }
}

fn run(action: Power) {
    enable_shutdown_privilege();
    // SAFETY: system power calls with constant arguments.
    unsafe {
        let _ = match action {
            Power::Sleep => {
                SetSuspendState(false, false, false);
                Ok(())
            }
            Power::Restart => ExitWindowsEx(EWX_REBOOT, SHTDN_REASON_FLAG_PLANNED),
            // Hybrid, like Start's Shut down (fast startup).
            Power::ShutDown => ExitWindowsEx(EWX_POWEROFF | EWX_HYBRID_SHUTDOWN, SHTDN_REASON_FLAG_PLANNED),
            Power::Lock => LockWorkStation(),
            Power::SignOut => ExitWindowsEx(EWX_LOGOFF, SHTDN_REASON_FLAG_PLANNED),
        };
    }
}

/// Opens Start, as pressing the Windows key does.
pub fn open_start() {
    win_shortcut(None);
}

/// Win+A: Windows' own Quick Settings (the control panel's footer link).
pub fn open_quick_settings() {
    win_shortcut(Some(VK_A));
}

/// Win+N: calendar and notifications, as clicking the taskbar clock does.
pub fn open_notifications() {
    win_shortcut(Some(VK_N));
}

/// Win+X: the Start button's right-click menu.
pub fn open_quick_link() {
    win_shortcut(Some(VK_X));
}

/// Presses Win, or Win plus `key`.
fn win_shortcut(key: Option<VIRTUAL_KEY>) {
    let event = |vk, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: flags, ..Default::default() } },
    };
    let mut inputs = vec![event(VK_LWIN, Default::default())];
    if let Some(k) = key {
        inputs.extend([event(k, Default::default()), event(k, KEYEVENTF_KEYUP)]);
    }
    inputs.push(event(VK_LWIN, KEYEVENTF_KEYUP));
    // SAFETY: keyboard events from a local array of correctly sized INPUTs.
    unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
}
