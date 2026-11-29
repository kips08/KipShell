//! The Windows-logo menu: sleep, restart, shut down, lock, sign out; and opening Start.

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LUID, POINT, WPARAM};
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
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, MessageBoxW, PostMessageW, SetForegroundWindow,
    TrackPopupMenu, IDYES, MB_ICONQUESTION, MB_SETFOREGROUND, MB_YESNO, MF_SEPARATOR, MF_STRING, TPM_NONOTIFY,
    TPM_RETURNCMD, WM_NULL,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Action {
    Settings = 1,
    Notes,
    Sleep,
    Restart,
    ShutDown,
    Lock,
    SignOut,
}

const ITEMS: [(Action, &str); 7] = [
    (Action::Settings, "Pengaturan KipShell…"),
    (Action::Notes, "Notes & To-do"),
    (Action::Sleep, "Tidur"),
    (Action::Restart, "Mulai ulang"),
    (Action::ShutDown, "Matikan"),
    (Action::Lock, "Kunci"),
    (Action::SignOut, "Keluar"),
];

/// The question asked before an action that closes the user's apps (the mod's islandPowerConfirm).
fn confirmation(action: Action) -> Option<&'static str> {
    match action {
        Action::Restart => Some("Yakin ingin memulai ulang komputer?"),
        Action::ShutDown => Some("Yakin ingin mematikan komputer?"),
        Action::SignOut => Some("Yakin ingin keluar dari akun ini?"),
        _ => None,
    }
}

/// Shows the menu at the cursor and runs what was picked. Runs a modal loop: call with no borrow held.
pub fn show_menu(owner: HWND) {
    let mut cursor = POINT::default();
    // SAFETY: a popup menu owned by this function, shown modally on our own window, then destroyed.
    let picked = unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        for (i, (action, label)) in ITEMS.iter().enumerate() {
            if i == 2 || i == 5 {
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            }
            let _ = AppendMenuW(menu, MF_STRING, *action as usize, &HSTRING::from(*label));
        }
        let _ = GetCursorPos(&mut cursor);
        // Without this the menu stays open when the user clicks elsewhere (documented TrackPopupMenu quirk).
        let _ = SetForegroundWindow(owner);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY, cursor.x, cursor.y, 0, owner, None).0 as usize;
        let _ = PostMessageW(owner, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        cmd
    };
    let Some((action, _)) = ITEMS.iter().find(|(a, _)| *a as usize == picked) else { return };
    if *action == Action::Settings {
        crate::settings_window::open();
        return;
    }
    if *action == Action::Notes {
        crate::notes_window::open(None);
        return;
    }
    if let Some(question) = confirmation(*action) {
        // SAFETY: modal message box with owned strings.
        let answer = unsafe { MessageBoxW(owner, &HSTRING::from(question), w!("KipShell"), MB_YESNO | MB_ICONQUESTION | MB_SETFOREGROUND) };
        if answer != IDYES {
            return;
        }
    }
    run(*action);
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

fn run(action: Action) {
    enable_shutdown_privilege();
    // SAFETY: system power calls with constant arguments.
    unsafe {
        let _ = match action {
            Action::Settings | Action::Notes => Ok(()),
            Action::Sleep => {
                SetSuspendState(false, false, false);
                Ok(())
            }
            Action::Restart => ExitWindowsEx(EWX_REBOOT, SHTDN_REASON_FLAG_PLANNED),
            // Hybrid, like Start's Shut down (fast startup).
            Action::ShutDown => ExitWindowsEx(EWX_POWEROFF | EWX_HYBRID_SHUTDOWN, SHTDN_REASON_FLAG_PLANNED),
            Action::Lock => LockWorkStation(),
            Action::SignOut => ExitWindowsEx(EWX_LOGOFF, SHTDN_REASON_FLAG_PLANNED),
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
