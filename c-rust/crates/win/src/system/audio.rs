//! Core Audio on the system thread: default output volume/mute, the active outputs, and
//! switching the default output (IPolicyConfig, the undocumented interface every switcher uses).
// IPolicyConfig's methods keep their COM vtable names.
#![allow(non_snake_case)]

use std::ffi::c_void;
use windows::core::{interface, IUnknown, IUnknown_Vtbl, GUID, HRESULT, HSTRING, PCWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eCommunications, eConsole, eMultimedia, eRender, ERole, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
    DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ};

const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn GetMixFormat(&self, id: PCWSTR, format: *mut *mut c_void) -> HRESULT;
    fn GetDeviceFormat(&self, id: PCWSTR, default: i32, format: *mut *mut c_void) -> HRESULT;
    fn ResetDeviceFormat(&self, id: PCWSTR) -> HRESULT;
    fn SetDeviceFormat(&self, id: PCWSTR, endpoint: *mut c_void, mix: *mut c_void) -> HRESULT;
    fn GetProcessingPeriod(&self, id: PCWSTR, default: i32, default_period: *mut i64, min_period: *mut i64) -> HRESULT;
    fn SetProcessingPeriod(&self, id: PCWSTR, period: *mut i64) -> HRESULT;
    fn GetShareMode(&self, id: PCWSTR, mode: *mut c_void) -> HRESULT;
    fn SetShareMode(&self, id: PCWSTR, mode: *mut c_void) -> HRESULT;
    fn GetPropertyValue(&self, id: PCWSTR, key: *const c_void, value: *mut c_void) -> HRESULT;
    fn SetPropertyValue(&self, id: PCWSTR, key: *const c_void, value: *mut c_void) -> HRESULT;
    fn SetDefaultEndpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
    fn SetEndpointVisibility(&self, id: PCWSTR, visible: i32) -> HRESULT;
}

pub struct Audio {
    devices: IMMDeviceEnumerator,
}

/// An active output: its id, its friendly name, and whether it is the default.
pub type Output = (String, String, bool);

fn device_id(device: &IMMDevice) -> Option<String> {
    // SAFETY: GetId returns a COM-allocated string we free after copying.
    unsafe {
        let id = device.GetId().ok()?;
        let s = id.to_string().ok();
        CoTaskMemFree(Some(id.0 as _));
        s
    }
}

fn device_name(device: &IMMDevice) -> Option<String> {
    // SAFETY: reads one property into a PROPVARIANT we own and frees the string COM allocated.
    unsafe {
        let store = device.OpenPropertyStore(STGM_READ).ok()?;
        let value = store.GetValue(&PKEY_Device_FriendlyName).ok()?;
        let text = PropVariantToStringAlloc(&value).ok()?;
        let s = text.to_string().ok();
        CoTaskMemFree(Some(text.0 as _));
        s
    }
}

impl Audio {
    pub fn new() -> Option<Audio> {
        // SAFETY: creates the system device enumerator on this COM thread.
        let devices = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok()?;
        Some(Audio { devices })
    }

    fn default_device(&self) -> Option<IMMDevice> {
        // SAFETY: asks the enumerator for the default output; None when there is no output.
        unsafe { self.devices.GetDefaultAudioEndpoint(eRender, eConsole) }.ok()
    }

    fn volume(&self) -> Option<IAudioEndpointVolume> {
        // SAFETY: activates the volume interface on a device we hold.
        unsafe { self.default_device()?.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) }.ok()
    }

    /// Level 0..1 and mute of the default output.
    pub fn read(&self) -> Option<(f32, bool)> {
        let v = self.volume()?;
        // SAFETY: plain getters on an interface we hold.
        unsafe { Some((v.GetMasterVolumeLevelScalar().ok()?, v.GetMute().ok()?.as_bool())) }
    }

    /// Sets the level; dragging up from muted unmutes, as Windows' own slider does.
    pub fn set_level(&self, level: f32) {
        let Some(v) = self.volume() else { return };
        // SAFETY: setters on an interface we hold; a null event context is allowed.
        unsafe {
            let _ = v.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), std::ptr::null());
            if level > 0.0 && v.GetMute().is_ok_and(|m| m.as_bool()) {
                let _ = v.SetMute(false, std::ptr::null());
            }
        }
    }

    pub fn toggle_mute(&self) {
        let Some(v) = self.volume() else { return };
        // SAFETY: getter then setter on an interface we hold.
        unsafe {
            if let Ok(m) = v.GetMute() {
                let _ = v.SetMute(!m.as_bool(), std::ptr::null());
            }
        }
    }

    pub fn outputs(&self) -> Vec<Output> {
        let default = self.default_device().and_then(|d| device_id(&d));
        let mut out = Vec::new();
        // SAFETY: walks the active output collection by index; every device is ours to query.
        unsafe {
            let Ok(list) = self.devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else { return out };
            for i in 0..list.GetCount().unwrap_or(0) {
                let Ok(device) = list.Item(i) else { continue };
                let (Some(id), Some(name)) = (device_id(&device), device_name(&device)) else { continue };
                let is_default = default.as_deref() == Some(id.as_str());
                out.push((id, name, is_default));
            }
        }
        out
    }

    /// Makes `id` the default output for every role, like the Windows sound flyout.
    pub fn set_default(&self, id: &str) {
        let id = HSTRING::from(id);
        // SAFETY: creates the policy object and calls SetDefaultEndpoint with a live wide string.
        unsafe {
            let Ok(policy) = CoCreateInstance::<_, IPolicyConfig>(&CLSID_POLICY_CONFIG, None, CLSCTX_ALL) else { return };
            for role in [eConsole, eMultimedia, eCommunications] {
                let _ = policy.SetDefaultEndpoint(PCWSTR(id.as_ptr()), role);
            }
        }
    }
}
