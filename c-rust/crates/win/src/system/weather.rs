//! Weather from Open-Meteo over WinHTTP. The place comes from `weather.city`, or once from
//! Windows location when no city is set.

use island_core::weather::{forecast_url, geocode_url, parse_forecast, parse_geocode, Weather};
use windows::Foundation::TimeSpan;
use windows::Devices::Geolocation::{GeolocationAccessStatus, Geolocator};
use super::http::{get, HttpError};
use super::wait_async;

const TIMEOUT_MS: i32 = 10_000;
const MAX_BYTES: usize = 256 * 1024;

/// Windows' location, rounded to about a kilometre before it goes anywhere (as the mod did).
fn windows_location() -> Option<(f64, f64)> {
    if wait_async(Geolocator::RequestAccessAsync().ok()?, 10)? != GeolocationAccessStatus::Allowed {
        return None;
    }
    // A position up to 30 minutes old is fine; give up after 10 s.
    let (max_age, timeout) = (TimeSpan { Duration: 30 * 60 * 10_000_000 }, TimeSpan { Duration: 10 * 10_000_000 });
    let pos = wait_async(Geolocator::new().ok()?.GetGeopositionAsyncWithAgeAndTimeout(max_age, timeout).ok()?, 10)?;
    let p = pos.Coordinate().ok()?.Point().ok()?.Position().ok()?;
    let round = |v: f64| (v * 100.0).round() / 100.0;
    Some((round(p.Latitude), round(p.Longitude)))
}

/// Where to ask for weather: (lat, lon, place), kept between refreshes.
pub fn locate(city: Option<&str>) -> Result<(f64, f64, String), String> {
    match city.map(str::trim).filter(|c| !c.is_empty()) {
        Some(city) => {
            let json = get(&geocode_url(city), TIMEOUT_MS, MAX_BYTES).map_err(unreachable)?;
            parse_geocode(&json).ok_or_else(|| format!("Kota \"{city}\" tidak ditemukan"))
        }
        None => windows_location()
            .map(|(lat, lon)| (lat, lon, "Lokasi saat ini".to_owned()))
            .ok_or_else(|| "Isi weather.city di settings.json".to_owned()),
    }
}

pub fn fetch(place: &(f64, f64, String)) -> Result<Weather, String> {
    let json = get(&forecast_url(place.0, place.1), TIMEOUT_MS, MAX_BYTES).map_err(unreachable)?;
    parse_forecast(&json, &place.2).ok_or_else(|| "Data cuaca tidak terbaca".to_owned())
}

/// A failed request, as the panel says it (a busy or failing server is not an unknown city).
fn unreachable(e: HttpError) -> String {
    match e {
        HttpError::Network => "Tidak bisa terhubung ke layanan cuaca".to_owned(),
        HttpError::Status(code) => format!("Layanan cuaca sedang bermasalah ({code})"),
    }
}