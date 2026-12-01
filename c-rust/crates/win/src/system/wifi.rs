//! Wi-Fi from WlanAPI: radio on/off, the connected network, the networks around, and connecting
//! with a profile (the popover's password flow).

use island_core::wifi::{patch_key, profile_xml, ConnectState, Network, Secret, Security};
use std::ffi::c_void;
use std::sync::mpsc::{channel, Sender};
use std::time::{Duration, Instant};
use windows::core::{GUID, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{BOOL, HANDLE};
use windows::Win32::NetworkManagement::WiFi::{
    dot11_BSS_type_infrastructure, dot11_radio_state_on, wlan_connection_mode_profile, wlan_interface_state_connected,
    wlan_intf_opcode_current_connection, wlan_intf_opcode_radio_state, wlan_notification_acm_connection_attempt_fail,
    wlan_notification_acm_connection_complete, WlanCloseHandle, WlanConnect, WlanDeleteProfile, WlanEnumInterfaces,
    WlanFreeMemory, WlanGetAvailableNetworkList, WlanGetProfile, WlanOpenHandle, WlanQueryInterface,
    WlanRegisterNotification, WlanScan, WlanSetProfile, DOT11_AUTH_ALGO_80211_OPEN, DOT11_AUTH_ALGO_RSNA_PSK,
    DOT11_AUTH_ALGO_WPA3_SAE, L2_NOTIFICATION_DATA, WLAN_AVAILABLE_NETWORK_CONNECTED, WLAN_AVAILABLE_NETWORK_HAS_PROFILE,
    WLAN_AVAILABLE_NETWORK_LIST, WLAN_CONNECTION_ATTRIBUTES, WLAN_CONNECTION_NOTIFICATION_DATA, WLAN_CONNECTION_PARAMETERS,
    WLAN_INTERFACE_INFO_LIST, WLAN_NOTIFICATION_SOURCES, WLAN_NOTIFICATION_SOURCE_ACM, WLAN_PROFILE_USER, WLAN_RADIO_STATE,
    WLAN_REASON_CODE_MSMSEC_AUTH_START_TIMEOUT, WLAN_REASON_CODE_MSMSEC_PSK_MISMATCH_SUSPECTED,
};

const ATTEMPT: Duration = Duration::from_secs(15);
/// One connect at a time: a second attempt must not read the first one's temporary profile as its backup.
static CONNECTING: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListError {
    /// Windows refused the list: location access is off (Windows 11 24H2 and later).
    Denied,
    Other,
}

pub fn list_error(code: u32) -> ListError {
    if code == 5 { ListError::Denied } else { ListError::Other }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Connected,
    WrongPassword,
    Failed,
}

/// The profile calls the connect flow needs; a fake stands in for WLAN in tests.
pub trait WlanOps {
    /// The profile's XML (key protected) and its flags (all-user or per-user).
    fn profile(&self, name: &str) -> Option<(String, u32)>;
    fn set_profile(&self, name: &str, xml: &str, flags: u32) -> Result<(), u32>;
    fn delete_profile(&self, name: &str);
    fn connect(&self, name: &str) -> Result<(), u32>;
}

fn connect_then(ops: &impl WlanOps, name: &str, wait: impl FnOnce() -> Outcome) -> ConnectState {
    if ops.connect(name).is_err() {
        return ConnectState::Failed;
    }
    match wait() {
        Outcome::Connected => ConnectState::Connected,
        Outcome::WrongPassword => ConnectState::WrongPassword,
        Outcome::Failed => ConnectState::Failed,
    }
}

/// Connects to `net`. A user's existing profile is only replaced when the new password connects;
/// otherwise its saved XML goes back as it was. A profile made for a new network is removed again
/// when it fails. `wait` gives the result of the connect request.
pub fn connect_flow(ops: &impl WlanOps, net: &Network, pw: Option<Secret>, wait: impl FnOnce() -> Outcome) -> ConnectState {
    let _one = CONNECTING.lock().unwrap_or_else(|e| e.into_inner());
    // Windows drops the scan's has-profile flag when a saved profile no longer matches the network
    // (WPA2 -> WPA3): a profile named after the SSID is still the user's, never a new one.
    let saved_name = net.profile.clone().or_else(|| ops.profile(&net.ssid).map(|_| net.ssid.clone()));
    match (saved_name, pw) {
        (Some(name), None) => connect_then(ops, &name, wait),
        (Some(name), Some(pw)) => {
            // No backup, no replace: there would be nothing to put back.
            let Some((old, old_flags)) = ops.profile(&name) else { return ConnectState::Failed };
            // Only the key changes; a saved profile without one gets a fresh profile under its name.
            let Some(xml) = patch_key(&old, &pw, net.sae).or_else(|| profile_xml(&name, &net.ssid, net.security, net.sae, Some(&pw))) else {
                return ConnectState::Failed;
            };
            drop(pw);
            if ops.set_profile(&name, xml.as_str(), old_flags).is_err() {
                return ConnectState::Failed;
            }
            let state = connect_then(ops, &name, wait);
            if state != ConnectState::Connected {
                if let Err(code) = ops.set_profile(&name, &old, old_flags).or_else(|_| ops.set_profile(&name, &old, old_flags)) {
                    island_core::log::write(&format!("wifi: restoring the saved profile failed ({code})"));
                }
            }
            state
        }
        (None, pw) => {
            if net.security == Security::Personal && pw.is_none() {
                return ConnectState::Failed;
            }
            let name = net.ssid.as_str();
            let Some(xml) = profile_xml(name, &net.ssid, net.security, net.sae, pw.as_ref()) else { return ConnectState::Failed };
            drop(pw);
            if ops.set_profile(name, xml.as_str(), WLAN_PROFILE_USER).is_err() {
                return ConnectState::Failed;
            }
            let state = connect_then(ops, name, wait);
            if state != ConnectState::Connected {
                ops.delete_profile(name);
            }
            state
        }
    }
}

fn outcome(reason: u32) -> Outcome {
    match reason {
        0 => Outcome::Connected,
        WLAN_REASON_CODE_MSMSEC_PSK_MISMATCH_SUSPECTED | WLAN_REASON_CODE_MSMSEC_AUTH_START_TIMEOUT => Outcome::WrongPassword,
        _ => Outcome::Failed,
    }
}

fn wide(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// ACM connection results: (profile name, reason code) into the channel in the context.
unsafe extern "system" fn on_notification(data: *mut L2_NOTIFICATION_DATA, ctx: *mut c_void) {
    // SAFETY: WLAN passes a valid notification for the duration of the call and our registered
    // context (a live Sender, freed only after unregistering); the payload is read only when it
    // is at least as large as the connection struct.
    unsafe {
        let Some(d) = data.as_ref() else { return };
        let code = d.NotificationCode as i32;
        if d.NotificationSource != WLAN_NOTIFICATION_SOURCE_ACM
            || (code != wlan_notification_acm_connection_complete.0 && code != wlan_notification_acm_connection_attempt_fail.0)
            || d.pData.is_null()
            || (d.dwDataSize as usize) < std::mem::size_of::<WLAN_CONNECTION_NOTIFICATION_DATA>()
        {
            return;
        }
        let c = &*(d.pData as *const WLAN_CONNECTION_NOTIFICATION_DATA);
        let tx = &*(ctx as *const Sender<(String, u32)>);
        let _ = tx.send((wide(&c.strProfileName), c.wlanReasonCode));
    }
}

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

    fn interface(&self) -> Option<GUID> {
        // SAFETY: enumerates into a WLAN buffer, copies the first GUID, frees the buffer.
        unsafe {
            let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
            if WlanEnumInterfaces(self.0, None, &mut list) != 0 || list.is_null() {
                return None;
            }
            let guid = ((*list).dwNumberOfItems > 0).then(|| (*list).InterfaceInfo[0].InterfaceGuid);
            WlanFreeMemory(list as *const c_void);
            guid
        }
    }

    /// Asks the adapter to scan; results show up in `networks` a few seconds later.
    pub fn scan(&self) {
        if let Some(g) = self.interface() {
            // SAFETY: a scan request on our handle and interface; no buffers.
            unsafe { WlanScan(self.0, &g, None, None, None) };
        }
    }

    /// The networks around, one entry per network Windows lists (not merged).
    pub fn networks(&self) -> Result<Vec<Network>, ListError> {
        let g = self.interface().ok_or(ListError::Other)?;
        // SAFETY: WLAN allocates the list; entries are read within dwNumberOfItems and the list
        // is freed after copying.
        unsafe {
            let mut list: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
            let err = WlanGetAvailableNetworkList(self.0, &g, 0, None, &mut list);
            if err != 0 || list.is_null() {
                return Err(list_error(err));
            }
            let n = (*list).dwNumberOfItems as usize;
            let items = std::slice::from_raw_parts((*list).Network.as_ptr(), n);
            let out = items
                .iter()
                .map(|a| {
                    let len = (a.dot11Ssid.uSSIDLength as usize).min(a.dot11Ssid.ucSSID.len());
                    let algo = a.dot11DefaultAuthAlgorithm;
                    let (security, sae) = if algo == DOT11_AUTH_ALGO_RSNA_PSK {
                        (Security::Personal, false)
                    } else if algo == DOT11_AUTH_ALGO_WPA3_SAE {
                        (Security::Personal, true)
                    } else if algo == DOT11_AUTH_ALGO_80211_OPEN && !a.bSecurityEnabled.as_bool() {
                        (Security::Open, false)
                    } else {
                        // shortcut: WPA1-PSK (TKIP) and OWE also land here and open the Windows
                        // flyout instead of the password field; add them if anyone still meets them.
                        (Security::Enterprise, false)
                    };
                    Network {
                        ssid: String::from_utf8_lossy(&a.dot11Ssid.ucSSID[..len]).into_owned(),
                        signal: a.wlanSignalQuality,
                        security,
                        sae,
                        profile: (a.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0).then(|| wide(&a.strProfileName)),
                        connected: a.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0,
                    }
                })
                .collect();
            WlanFreeMemory(list as *const c_void);
            Ok(out)
        }
    }

    /// One connect attempt, waiting up to 15 s for Windows' answer.
    pub fn attempt(&self, net: &Network, pw: Option<Secret>) -> ConnectState {
        let (tx, rx) = channel::<(String, u32)>();
        let ctx = Box::into_raw(Box::new(tx));
        // SAFETY: registers our callback with a context that stays alive until unregistered below.
        let registered = unsafe {
            WlanRegisterNotification(self.0, WLAN_NOTIFICATION_SOURCE_ACM, BOOL(1), Some(on_notification), Some(ctx as *const c_void), None, None)
        } == 0;
        let name = net.profile.clone().unwrap_or_else(|| net.ssid.clone());
        let state = connect_flow(self, net, pw, || {
            if !registered {
                return Outcome::Failed;
            }
            let deadline = Instant::now() + ATTEMPT;
            while let Ok((profile, reason)) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                if profile == name {
                    return outcome(reason);
                }
            }
            Outcome::Failed
        });
        // SAFETY: unregisters (no more callbacks after it returns), then frees the context.
        unsafe {
            if registered {
                WlanRegisterNotification(self.0, WLAN_NOTIFICATION_SOURCES(0), BOOL(1), None, None, None, None);
            }
            drop(Box::from_raw(ctx));
        }
        state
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

impl WlanOps for Wlan {
    fn profile(&self, name: &str) -> Option<(String, u32)> {
        let g = self.interface()?;
        // SAFETY: WLAN allocates the XML string; it is copied and freed. The key stays protected.
        unsafe {
            let (mut xml, mut flags) = (PWSTR::null(), 0u32);
            if WlanGetProfile(self.0, &g, &HSTRING::from(name), None, &mut xml, Some(&mut flags), None) != 0 || xml.is_null() {
                return None;
            }
            let text = xml.to_string().ok();
            WlanFreeMemory(xml.0 as *const c_void);
            text.map(|t| (t, flags))
        }
    }

    fn set_profile(&self, _name: &str, xml: &str, flags: u32) -> Result<(), u32> {
        let g = self.interface().ok_or(0u32)?;
        let mut reason = 0u32;
        // The XML can hold the key: its UTF-16 copy is wiped after the call (UTF-16 never needs
        // more units than UTF-8 bytes, so the buffer does not grow).
        let mut wide: Vec<u16> = Vec::with_capacity(xml.len() + 1);
        wide.extend(xml.encode_utf16());
        wide.push(0);
        // SAFETY: writes a profile from our NUL-terminated buffer, alive for the call; reason is a local.
        let err = unsafe { WlanSetProfile(self.0, &g, flags, PCWSTR(wide.as_ptr()), PCWSTR::null(), BOOL(1), None, &mut reason) };
        wide.fill(0);
        std::hint::black_box(&wide);
        if err == 0 { Ok(()) } else { Err(err) }
    }

    fn delete_profile(&self, name: &str) {
        if let Some(g) = self.interface() {
            // SAFETY: deletes the named profile on our interface.
            unsafe { WlanDeleteProfile(self.0, &g, &HSTRING::from(name), None) };
        }
    }

    fn connect(&self, name: &str) -> Result<(), u32> {
        let g = self.interface().ok_or(0u32)?;
        let name = HSTRING::from(name);
        let params = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: wlan_connection_mode_profile,
            strProfile: PCWSTR(name.as_ptr()),
            pDot11Ssid: std::ptr::null_mut(),
            pDesiredBssidList: std::ptr::null_mut(),
            dot11BssType: dot11_BSS_type_infrastructure,
            dwFlags: 0,
        };
        // SAFETY: params and the name it points to live through the call.
        let err = unsafe { WlanConnect(self.0, &g, &params, None) };
        if err == 0 { Ok(()) } else { Err(err) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use island_core::wifi::{ConnectState, Network, Secret, Security};
    use std::cell::RefCell;

    #[derive(Default)]
    struct Fake {
        profiles: RefCell<Vec<(String, String, u32)>>, // name, xml, flags
        connect_ok: bool,
        /// WlanGetProfile fails (the backup can't be read).
        unreadable: bool,
        log: RefCell<Vec<String>>,
    }

    impl WlanOps for Fake {
        fn profile(&self, name: &str) -> Option<(String, u32)> {
            if self.unreadable {
                return None;
            }
            self.profiles.borrow().iter().find(|p| p.0 == name).map(|p| (p.1.clone(), p.2))
        }
        fn set_profile(&self, name: &str, xml: &str, flags: u32) -> Result<(), u32> {
            self.log.borrow_mut().push(format!("set {name} {flags}"));
            let mut ps = self.profiles.borrow_mut();
            ps.retain(|p| p.0 != name);
            ps.push((name.to_string(), xml.to_string(), flags));
            Ok(())
        }
        fn delete_profile(&self, name: &str) {
            self.log.borrow_mut().push(format!("delete {name}"));
            self.profiles.borrow_mut().retain(|p| p.0 != name);
        }
        fn connect(&self, name: &str) -> Result<(), u32> {
            self.log.borrow_mut().push(format!("connect {name}"));
            if self.connect_ok { Ok(()) } else { Err(1) }
        }
    }

    fn net(ssid: &str, profile: Option<&str>) -> Network {
        Network { ssid: ssid.into(), signal: 80, security: Security::Personal, sae: false, profile: profile.map(Into::into), connected: false }
    }

    fn pw() -> Option<Secret> {
        Some(Secret::new("newpassword".into()))
    }

    #[test]
    fn new_network_failure_deletes_only_the_new_profile() {
        let f = Fake { connect_ok: true, ..Default::default() };
        f.profiles.borrow_mut().push(("Other".into(), "<x/>".into(), 0));
        let r = connect_flow(&f, &net("Cafe", None), pw(), || Outcome::WrongPassword);
        assert_eq!(r, ConnectState::WrongPassword);
        assert_eq!(*f.log.borrow(), ["set Cafe 2", "connect Cafe", "delete Cafe"]);
        assert_eq!(f.profiles.borrow().len(), 1);
    }

    #[test]
    fn restore_puts_back_the_saved_profile() {
        let f = Fake { connect_ok: true, ..Default::default() };
        f.profiles.borrow_mut().push(("Home".into(), "<old protected/>".into(), 0));
        let r = connect_flow(&f, &net("Home", Some("Home")), pw(), || Outcome::Failed);
        assert_eq!(r, ConnectState::Failed);
        assert_eq!(*f.profiles.borrow(), [("Home".to_string(), "<old protected/>".to_string(), 0)]);
        assert_eq!(f.log.borrow()[0], "set Home 0"); // the new XML kept the saved scope
    }

    #[test]
    fn known_network_connects_without_touching_profiles() {
        let f = Fake { connect_ok: true, ..Default::default() };
        f.profiles.borrow_mut().push(("Home".into(), "<old/>".into(), 0));
        assert_eq!(connect_flow(&f, &net("Home", Some("Home")), None, || Outcome::Connected), ConnectState::Connected);
        assert_eq!(*f.log.borrow(), ["connect Home"]);
    }

    #[test]
    fn replaced_profile_stays_after_success() {
        let f = Fake { connect_ok: true, ..Default::default() };
        f.profiles.borrow_mut().push(("Home".into(), "<old/>".into(), 0));
        assert_eq!(connect_flow(&f, &net("Home", Some("Home")), pw(), || Outcome::Connected), ConnectState::Connected);
        assert!(f.profiles.borrow()[0].1.contains("newpassword"));
    }

    #[test]
    fn unflagged_network_with_a_saved_profile_is_restored_not_deleted() {
        // Windows drops the has-profile flag when the saved profile no longer matches (WPA2 -> WPA3).
        let f = Fake { connect_ok: true, ..Default::default() };
        f.profiles.borrow_mut().push(("Home".into(), "<user's own/>".into(), 2));
        let r = connect_flow(&f, &net("Home", None), pw(), || Outcome::WrongPassword);
        assert_eq!(r, ConnectState::WrongPassword);
        assert_eq!(*f.profiles.borrow(), [("Home".to_string(), "<user's own/>".to_string(), 2)]);
        assert!(!f.log.borrow().iter().any(|l| l.starts_with("delete")));
    }

    #[test]
    fn unreadable_backup_leaves_the_saved_profile_alone() {
        let f = Fake { connect_ok: true, unreadable: true, ..Default::default() };
        f.profiles.borrow_mut().push(("Home".into(), "<old/>".into(), 0));
        assert_eq!(connect_flow(&f, &net("Home", Some("Home")), pw(), || Outcome::Connected), ConnectState::Failed);
        assert!(f.log.borrow().is_empty());
    }

    #[test]
    fn attempts_run_one_at_a_time() {
        let f = Fake { connect_ok: true, ..Default::default() };
        f.profiles.borrow_mut().push(("Home".into(), "<old/>".into(), 0));
        let r = connect_flow(&f, &net("Home", Some("Home")), pw(), || {
            assert!(CONNECTING.try_lock().is_err(), "another attempt could read this one's profile as its backup");
            Outcome::Failed
        });
        assert_eq!(r, ConnectState::Failed);
    }

    #[test]
    fn per_user_profile_keeps_its_scope_through_replace_and_restore() {
        let f = Fake { connect_ok: true, ..Default::default() };
        f.profiles.borrow_mut().push(("Home".into(), "<old/>".into(), WLAN_PROFILE_USER));
        assert_eq!(connect_flow(&f, &net("Home", Some("Home")), pw(), || Outcome::WrongPassword), ConnectState::WrongPassword);
        assert_eq!(*f.log.borrow(), ["set Home 2", "connect Home", "set Home 2"]);
        assert_eq!(*f.profiles.borrow(), [("Home".to_string(), "<old/>".to_string(), WLAN_PROFILE_USER)]);
    }

    #[test]
    fn replace_keeps_the_users_profile_settings() {
        let f = Fake { connect_ok: true, ..Default::default() };
        let saved = "<WLANProfile><connectionMode>manual</connectionMode><authentication>WPA2PSK</authentication><keyType>passPhrase</keyType><protected>true</protected><keyMaterial>01000000AB</keyMaterial></WLANProfile>";
        f.profiles.borrow_mut().push(("Home".into(), saved.into(), 0));
        assert_eq!(connect_flow(&f, &net("Home", Some("Home")), pw(), || Outcome::Connected), ConnectState::Connected);
        let now = f.profiles.borrow()[0].1.clone();
        assert!(now.contains("<connectionMode>manual</connectionMode>") && now.contains("<keyMaterial>newpassword</keyMaterial>"));
    }

    #[test]
    fn access_denied_maps_to_denied() {
        assert_eq!(list_error(5), ListError::Denied);
        assert_eq!(list_error(1062), ListError::Other);
    }
}
