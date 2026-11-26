//! One copy per user session, held by a named mutex.

use windows::core::HSTRING;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;

/// Keeps the mutex while alive.
pub struct InstanceGuard(HANDLE);

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateMutexW and is closed only here.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// `None` when another copy already holds `name`.
pub fn acquire(name: &str) -> Option<InstanceGuard> {
    // SAFETY: plain call with a valid, owned wide string; no security attributes.
    let handle = unsafe { CreateMutexW(None, false, &HSTRING::from(name)) }.ok()?;
    // SAFETY: reads the calling thread's last-error value set by CreateMutexW just above.
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        drop(InstanceGuard(handle));
        return None;
    }
    Some(InstanceGuard(handle))
}
