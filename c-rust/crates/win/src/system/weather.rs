//! Weather from Open-Meteo over WinHTTP. The place comes from `weather.city`, or once from
//! Windows location when no city is set.

use island_core::weather::{forecast_url, geocode_url, parse_forecast, parse_geocode, Weather};
use std::time::{Duration, Instant};
use windows::core::{w, RuntimeType, HSTRING};
use windows::Foundation::{AsyncStatus, IAsyncOperation, TimeSpan};
use windows::Devices::Geolocation::{GeolocationAccessStatus, Geolocator};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpReadData,
    WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts, INTERNET_DEFAULT_HTTPS_PORT,
    WINHTTP_OPTION_IPV6_FAST_FALLBACK,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS,
};

const TIMEOUT_MS: i32 = 10_000;
const MAX_BYTES: usize = 256 * 1024;

struct Handle(*mut std::ffi::c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: closes a WinHTTP handle we opened.
            let _ = unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

/// GET over HTTPS; the body as text, or None on any failure.
fn get(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let (host, path) = rest.split_at(rest.find('/')?);
    // SAFETY: WinHTTP calls on handles we own (closed by `Handle`); the read buffer is a local
    // Vec and WinHTTP writes at most its length.
    unsafe {
        let session = Handle(WinHttpOpen(w!("IslandDock/0.1"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0));
        if session.0.is_null() {
            return None;
        }
        WinHttpSetTimeouts(session.0, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS).ok()?;
        // Try IPv4 alongside IPv6: on networks whose IPv6 route is dead (seen on a phone
        // hotspot's NAT64) every request otherwise times out. Ignored before Windows 10 2004.
        let on: u32 = 1;
        let _ = WinHttpSetOption(Some(session.0), WINHTTP_OPTION_IPV6_FAST_FALLBACK, Some(&on.to_ne_bytes()));
        let conn = Handle(WinHttpConnect(session.0, &HSTRING::from(host), INTERNET_DEFAULT_HTTPS_PORT, 0));
        if conn.0.is_null() {
            return None;
        }
        let req = Handle(WinHttpOpenRequest(conn.0, w!("GET"), &HSTRING::from(path), None, None, std::ptr::null(), WINHTTP_OPEN_REQUEST_FLAGS(WINHTTP_FLAG_SECURE.0)));
        if req.0.is_null() {
            return None;
        }
        if let Err(e) = WinHttpSendRequest(req.0, None, None, 0, 0, 0).and_then(|_| WinHttpReceiveResponse(req.0, std::ptr::null_mut())) {
            eprintln!("weather: {host} failed: {e}");
            return None;
        }
        let mut body = Vec::new();
        loop {
            let mut avail = 0u32;
            WinHttpQueryDataAvailable(req.0, &mut avail).ok()?;
            if avail == 0 || body.len() > MAX_BYTES {
                break;
            }
            let mut chunk = vec![0u8; avail as usize];
            let mut read = 0u32;
            WinHttpReadData(req.0, chunk.as_mut_ptr() as _, avail, &mut read).ok()?;
            body.extend_from_slice(&chunk[..read as usize]);
        }
        String::from_utf8(body).ok()
    }
}

/// Waits for a WinRT operation at most 10 s (the location service can sit on it at sign-in).
fn wait<T: RuntimeType>(op: IAsyncOperation<T>) -> Option<T> {
    let deadline = Instant::now() + Duration::from_secs(10);
    while op.Status().ok()? == AsyncStatus::Started {
        if Instant::now() > deadline {
            let _ = op.Cancel();
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    op.GetResults().ok()
}

/// Windows' location, rounded to about a kilometre before it goes anywhere (as the mod did).
fn windows_location() -> Option<(f64, f64)> {
    if wait(Geolocator::RequestAccessAsync().ok()?)? != GeolocationAccessStatus::Allowed {
        return None;
    }
    // A position up to 30 minutes old is fine; give up after 10 s.
    let (max_age, timeout) = (TimeSpan { Duration: 30 * 60 * 10_000_000 }, TimeSpan { Duration: 10 * 10_000_000 });
    let pos = wait(Geolocator::new().ok()?.GetGeopositionAsyncWithAgeAndTimeout(max_age, timeout).ok()?)?;
    let p = pos.Coordinate().ok()?.Point().ok()?.Position().ok()?;
    let round = |v: f64| (v * 100.0).round() / 100.0;
    Some((round(p.Latitude), round(p.Longitude)))
}

/// Where to ask for weather: (lat, lon, place), kept between refreshes.
pub fn locate(city: Option<&str>) -> Result<(f64, f64, String), String> {
    match city.map(str::trim).filter(|c| !c.is_empty()) {
        Some(city) => {
            let json = get(&geocode_url(city)).ok_or("Tidak bisa terhubung ke layanan cuaca")?;
            parse_geocode(&json).ok_or_else(|| format!("Kota \"{city}\" tidak ditemukan"))
        }
        None => windows_location()
            .map(|(lat, lon)| (lat, lon, "Lokasi saat ini".to_owned()))
            .ok_or_else(|| "Isi weather.city di settings.json".to_owned()),
    }
}

pub fn fetch(place: &(f64, f64, String)) -> Result<Weather, String> {
    let json = get(&forecast_url(place.0, place.1)).ok_or("Tidak bisa terhubung ke layanan cuaca")?;
    parse_forecast(&json, &place.2).ok_or_else(|| "Data cuaca tidak terbaca".to_owned())
}
