//! Wi-Fi state from WlanAPI: radio on/off, connected network name and signal.

use std::ffi::c_void;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::WiFi::{
    dot11_radio_state_on, wlan_interface_state_connected, wlan_intf_opcode_current_connection,
    wlan_intf_opcode_radio_state, WlanCloseHandle, WlanEnumInterfaces, WlanFreeMemory, WlanOpenHandle,
    WlanQueryInterface, WLAN_CONNECTION_ATTRIBUTES, WLAN_INTERFACE_INFO_LIST, WLAN_RADIO_STATE,
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wifi {
    pub on: bool,
    pub connected: bool,
    pub ssid: String,
    pub signal: u32,
}

pub struct Wlan(HANDLE);

impl Drop for Wlan {
    fn drop(&mut self) {
        // SAFETY: closes the client handle we opened.
        unsafe { WlanCloseHandle(self.0, None) };
    }
}

impl Wlan {
    pub fn open() -> Option<Wlan> {
        let (mut version, mut handle) = (0u32, HANDLE::default());
        // SAFETY: opens a WLAN client handle into locals.
        let err = unsafe { WlanOpenHandle(2, None, &mut version, &mut handle) };
        (err == 0).then_some(Wlan(handle))
    }

    /// The first wireless interface's state; None without a Wi-Fi adapter.
    pub fn read(&self) -> Option<Wifi> {
        // SAFETY: WLAN queries into WLAN-allocated buffers, each freed with WlanFreeMemory after
        // copying out what we need; pointers are read only within the sizes WLAN reports.
        unsafe {
            let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
            if WlanEnumInterfaces(self.0, None, &mut list) != 0 || list.is_null() {
                return None;
            }
            let info = ((*list).dwNumberOfItems > 0).then(|| (*list).InterfaceInfo[0]);
            WlanFreeMemory(list as *const c_void);
            let info = info?;
            let mut wifi = Wifi::default();

            let (mut size, mut data) = (0u32, std::ptr::null_mut::<c_void>());
            if WlanQueryInterface(self.0, &info.InterfaceGuid, wlan_intf_opcode_radio_state, None, &mut size, &mut data, None) == 0
                && !data.is_null()
            {
                let radio = &*(data as *const WLAN_RADIO_STATE);
                let phys = (radio.dwNumberOfPhys as usize).min(radio.PhyRadioState.len());
                wifi.on = radio.PhyRadioState[..phys]
                    .iter()
                    .any(|p| p.dot11SoftwareRadioState == dot11_radio_state_on && p.dot11HardwareRadioState == dot11_radio_state_on);
                WlanFreeMemory(data);
            }

            if info.isState == wlan_interface_state_connected {
                let (mut size, mut data) = (0u32, std::ptr::null_mut::<c_void>());
                if WlanQueryInterface(self.0, &info.InterfaceGuid, wlan_intf_opcode_current_connection, None, &mut size, &mut data, None) == 0
                    && !data.is_null()
                {
                    let conn = &*(data as *const WLAN_CONNECTION_ATTRIBUTES);
                    let ssid = &conn.wlanAssociationAttributes.dot11Ssid;
                    let len = (ssid.uSSIDLength as usize).min(ssid.ucSSID.len());
                    wifi.ssid = String::from_utf8_lossy(&ssid.ucSSID[..len]).into_owned();
                    wifi.signal = conn.wlanAssociationAttributes.wlanSignalQuality;
                    wifi.connected = true;
                    wifi.on = true;
                    WlanFreeMemory(data);
                }
            }
            Some(wifi)
        }
    }
}
