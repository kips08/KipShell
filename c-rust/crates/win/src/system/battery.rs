//! Battery wear: design and full-charge capacity and the cycle count, read from the battery
//! driver (IOCTL_BATTERY_QUERY_INFORMATION). A few milliseconds, so the battery page reads it
//! once each time it opens, on the UI thread.

use windows::core::PCWSTR;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
    DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
};
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, HWND};
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Power::{
    BatteryInformation, BATTERY_INFORMATION, BATTERY_QUERY_INFORMATION, GUID_DEVICE_BATTERY, IOCTL_BATTERY_QUERY_INFORMATION,
    IOCTL_BATTERY_QUERY_TAG,
};

/// (design mWh, full-charge mWh, cycles) of the first battery; None without one.
pub fn capacity() -> Option<(u32, u32, u32)> {
    // SAFETY: a device info set owned by this function and destroyed before returning; the detail
    // buffer is u32-aligned and as large as the first call asked for.
    unsafe {
        let set = SetupDiGetClassDevsW(Some(&GUID_DEVICE_BATTERY), PCWSTR::null(), HWND::default(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE).ok()?;
        let mut iface = SP_DEVICE_INTERFACE_DATA { cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
        let mut path = None;
        if SetupDiEnumDeviceInterfaces(set, None, &GUID_DEVICE_BATTERY, 0, &mut iface).is_ok() {
            let mut need = 0u32;
            let _ = SetupDiGetDeviceInterfaceDetailW(set, &iface, None, 0, Some(&mut need), None);
            let mut buf = vec![0u32; (need as usize).div_ceil(4).max(2)];
            let detail = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*detail).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(set, &iface, Some(detail), need, None, None).is_ok() {
                path = PCWSTR((*detail).DevicePath.as_ptr()).to_hstring().ok();
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
        let path = path?;
        let h = CreateFileW(&path, GENERIC_READ.0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, None).ok()?;
        let read = || {
            let (wait, mut tag, mut n) = (0u32, 0u32, 0u32);
            DeviceIoControl(h, IOCTL_BATTERY_QUERY_TAG, Some(&wait as *const _ as _), 4, Some(&mut tag as *mut _ as _), 4, Some(&mut n), None).ok()?;
            let query = BATTERY_QUERY_INFORMATION { BatteryTag: tag, InformationLevel: BatteryInformation, AtRate: 0 };
            let mut info = BATTERY_INFORMATION::default();
            DeviceIoControl(
                h,
                IOCTL_BATTERY_QUERY_INFORMATION,
                Some(&query as *const _ as _),
                std::mem::size_of_val(&query) as u32,
                Some(&mut info as *mut _ as _),
                std::mem::size_of_val(&info) as u32,
                Some(&mut n),
                None,
            )
            .ok()?;
            (tag != 0).then_some((info.DesignedCapacity, info.FullChargedCapacity, info.CycleCount))
        };
        let out = read();
        let _ = CloseHandle(h);
        out
    }
}

#[cfg(test)]
mod tests {
    /// Reads the real battery (read-only); a desktop without one just gets None.
    #[test]
    fn capacity_reads_sane_values_when_there_is_a_battery() {
        if let Some((design, full, _cycles)) = super::capacity() {
            eprintln!("design {design} full {full}");
            assert!(design > 0 && full > 0);
        }
    }
}
