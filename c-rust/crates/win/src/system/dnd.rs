//! Windows' Do Not Disturb, read and set through the QuietHoursSettings COM service. It is
//! undocumented (no supported API exists on Windows 11): the class and interface ids and the
//! method slots are interop facts known from the community; a missing or changed service just
//! leaves the toggle out (None).

use std::ffi::c_void;
use windows::core::{Interface, GUID, HRESULT, IUnknown, PCWSTR, PWSTR};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_LOCAL_SERVER};

const CLSID_QUIET_HOURS: GUID = GUID::from_u128(0xF53321FA_34F8_4B7F_B9A3_361877CB94CF);
const IID_QUIET_HOURS: GUID = GUID::from_u128(0x6BFF4732_81EC_4FFB_AE67_B6C1BC29631F);
/// Notifications as usual.
const OFF: &str = "Microsoft.QuietHoursProfile.Unrestricted";
/// What Windows 11's own Do Not Disturb switch selects.
const ON: &str = "Microsoft.QuietHoursProfile.PriorityOnly";
/// After IUnknown's three: get_UserSelectedProfile, put_UserSelectedProfile.
const SLOT_GET: usize = 3;
const SLOT_PUT: usize = 4;

type Get = unsafe extern "system" fn(*mut c_void, *mut PWSTR) -> HRESULT;
type Put = unsafe extern "system" fn(*mut c_void, PCWSTR) -> HRESULT;

/// The service's IQuietHoursSettings, released on drop.
struct Settings {
    _unknown: IUnknown,
    raw: *mut c_void,
}

impl Settings {
    fn open() -> Option<Settings> {
        // SAFETY: creates the out-of-process service and asks it for the interface by id; the
        // pointer is owned by us (one reference) until Drop releases it.
        unsafe {
            let unknown: IUnknown = CoCreateInstance(&CLSID_QUIET_HOURS, None, CLSCTX_LOCAL_SERVER).ok()?;
            let mut raw = std::ptr::null_mut();
            unknown.query(&IID_QUIET_HOURS, &mut raw).ok().ok()?;
            Some(Settings { _unknown: unknown, raw })
        }
    }

    /// The vtable entry `i` as `T`.
    unsafe fn slot<T: Copy>(&self, i: usize) -> T {
        let vtable = *(self.raw as *const *const usize);
        std::mem::transmute_copy(&*vtable.add(i))
    }

    fn profile(&self) -> Option<String> {
        let mut out = PWSTR::null();
        // SAFETY: slot 3 is get_UserSelectedProfile(LPWSTR*); the string is CoTaskMemAlloc'd and
        // freed here after copying.
        unsafe {
            let hr = self.slot::<Get>(SLOT_GET)(self.raw, &mut out);
            let s = (hr.is_ok() && !out.is_null()).then(|| out.to_string().ok()).flatten();
            CoTaskMemFree(Some(out.0 as *const c_void));
            s
        }
    }

    fn select(&self, id: &str) -> Option<()> {
        let wide: Vec<u16> = id.encode_utf16().chain([0]).collect();
        // SAFETY: slot 4 is put_UserSelectedProfile(LPCWSTR); `wide` outlives the call.
        unsafe { self.slot::<Put>(SLOT_PUT)(self.raw, PCWSTR(wide.as_ptr())) }.ok().ok()
    }
}

impl Drop for Settings {
    fn drop(&mut self) {
        // SAFETY: releases the one reference `query` gave us (IUnknown::Release is slot 2).
        unsafe { self.slot::<unsafe extern "system" fn(*mut c_void) -> u32>(2)(self.raw) };
    }
}

/// Whether Do Not Disturb is on; None when the service isn't there.
pub fn read() -> Option<bool> {
    Settings::open()?.profile().map(|p| p != OFF)
}

pub fn set(on: bool) -> Option<()> {
    Settings::open()?.select(if on { ON } else { OFF })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Flips the real Do Not Disturb and puts it back. Run by hand:
    /// cargo test -p island-win dnd -- --ignored
    #[test]
    #[ignore]
    fn set_flips_do_not_disturb_from_a_worker_thread() {
        // SAFETY: COM for this test thread, multithreaded like the system workers.
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
        let was = read().expect("the QuietHours service");
        let set_ok = set(!was);
        let now = read();
        set(was);
        assert_eq!((set_ok, now, read()), (Some(()), Some(!was), Some(was)));
    }
}
