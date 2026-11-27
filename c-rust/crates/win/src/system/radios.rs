//! Bluetooth and Wi-Fi radios through WinRT `Windows.Devices.Radios` (blocking `.get()`, so
//! system thread only).

use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};

fn radios() -> Option<Vec<Radio>> {
    if Radio::RequestAccessAsync().ok()?.get().ok()? != RadioAccessStatus::Allowed {
        return None;
    }
    Some(Radio::GetRadiosAsync().ok()?.get().ok()?.into_iter().collect())
}

/// On/off of the first radio of `kind`; None when there is none or access is denied.
pub fn state(kind: RadioKind) -> Option<bool> {
    let radio = radios()?.into_iter().find(|r| r.Kind().ok() == Some(kind))?;
    Some(radio.State().ok()? == RadioState::On)
}

pub fn set(kind: RadioKind, on: bool) {
    let Some(radios) = radios() else { return };
    for r in radios.into_iter().filter(|r| r.Kind().ok() == Some(kind)) {
        if let Ok(op) = r.SetStateAsync(if on { RadioState::On } else { RadioState::Off }) {
            let _ = op.get();
        }
    }
}

pub use windows::Devices::Radios::RadioKind as Kind;
