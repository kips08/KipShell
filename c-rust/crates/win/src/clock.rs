//! The bar's clock text in the user's locale, e.g. "Kam 26 Nov  14.05".

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx, ENUM_DATE_FORMATS_FLAGS, TIME_FORMAT_FLAGS, TIME_NOSECONDS};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::SystemInformation::GetLocalTime;

/// Whether the user turned on seconds in the taskbar clock.
fn show_seconds() -> bool {
    let mut value = 0u32;
    let mut size = 4u32;
    // SAFETY: reads a DWORD into a local of the stated size.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced"),
            w!("ShowSecondsInSystemClock"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    status.is_ok() && value != 0
}

fn wide(buf: &[u16], n: i32) -> String {
    String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize])
}

/// Today's local date: (year, month 1..12, day).
pub fn today() -> (i32, u32, u32) {
    // SAFETY: returns a plain struct by value.
    let t: SYSTEMTIME = unsafe { GetLocalTime() };
    (t.wYear as i32, t.wMonth as u32, t.wDay as u32)
}

/// The local time: (hour 0..23, minute, second, millisecond).
pub fn time() -> (u32, u32, u32, u32) {
    // SAFETY: returns a plain struct by value.
    let t: SYSTEMTIME = unsafe { GetLocalTime() };
    (t.wHour as u32, t.wMinute as u32, t.wSecond as u32, t.wMilliseconds as u32)
}

/// The clock text and the milliseconds until the next whole second.
pub fn now() -> (String, u32) {
    // SAFETY: fills a local SYSTEMTIME, then formats it into local buffers (a null locale name = user default).
    unsafe {
        let time: SYSTEMTIME = GetLocalTime();
        let mut date = [0u16; 64];
        let dn = GetDateFormatEx(PCWSTR::null(), ENUM_DATE_FORMATS_FLAGS(0), Some(&time), w!("ddd d MMM"), Some(&mut date), PCWSTR::null());
        let flags = if show_seconds() { TIME_FORMAT_FLAGS(0) } else { TIME_NOSECONDS };
        let mut clock = [0u16; 64];
        let tn = GetTimeFormatEx(PCWSTR::null(), flags, Some(&time), PCWSTR::null(), Some(&mut clock));
        (format!("{}  {}", wide(&date, dn), wide(&clock, tn)), 1000 - time.wMilliseconds as u32 + 15)
    }
}

/// Local time's seconds east of UTC, daylight saving included.
pub fn local_offset() -> i64 {
    use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    let mut tz = TIME_ZONE_INFORMATION::default();
    // SAFETY: fills a local struct.
    let kind = unsafe { GetTimeZoneInformation(&mut tz) };
    // 2 = TIME_ZONE_ID_DAYLIGHT; UTC = local + bias (minutes).
    let bias = tz.Bias + if kind == 2 { tz.DaylightBias } else { 0 };
    -i64::from(bias) * 60
}
