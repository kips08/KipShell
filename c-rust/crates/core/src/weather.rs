//! Open-Meteo: URLs, JSON parsing, and WMO weather codes as emoji and Indonesian labels.

use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct Weather {
    pub temp_c: f32,
    pub code: u8,
    pub is_day: bool,
    pub place: String,
}

pub fn geocode_url(city: &str) -> String {
    format!("https://geocoding-api.open-meteo.com/v1/search?count=1&format=json&language=id&name={}", encode(city))
}

pub fn forecast_url(lat: f64, lon: f64) -> String {
    format!("https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,weather_code,is_day&timezone=auto")
}

pub(crate) fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

/// First match: (latitude, longitude, "name, region").
pub fn parse_geocode(json: &str) -> Option<(f64, f64, String)> {
    let v: Value = serde_json::from_str(json).ok()?;
    let r = v.get("results")?.get(0)?;
    let name = r.get("name")?.as_str()?;
    let place = match r.get("admin1").and_then(Value::as_str) {
        Some(region) if region != name => format!("{name}, {region}"),
        _ => name.to_owned(),
    };
    Some((r.get("latitude")?.as_f64()?, r.get("longitude")?.as_f64()?, place))
}

pub fn parse_forecast(json: &str, place: &str) -> Option<Weather> {
    let v: Value = serde_json::from_str(json).ok()?;
    let c = v.get("current")?;
    Some(Weather {
        temp_c: c.get("temperature_2m")?.as_f64()? as f32,
        code: c.get("weather_code")?.as_u64()?.min(255) as u8,
        is_day: c.get("is_day").and_then(Value::as_u64).unwrap_or(1) == 1,
        place: place.to_owned(),
    })
}

/// The mod's emoji per code (drawn with the colour emoji font).
pub fn emoji(code: u8, is_day: bool) -> &'static str {
    match code {
        0 | 1 if !is_day => "🌙",
        0 => "☀️",
        1 => "🌤️",
        2 => "⛅",
        3 | 45 | 48 => "☁️",
        51..=55 | 80..=82 => "🌦️",
        71..=75 | 85 | 86 => "🌨️",
        77 => "❄️",
        95..=99 => "⛈️",
        _ => "🌧️",
    }
}

pub fn label(code: u8) -> &'static str {
    match code {
        0 => "Cerah",
        1 => "Cerah berawan",
        2 => "Berawan sebagian",
        3 => "Mendung",
        45 | 48 => "Berkabut",
        51..=55 => "Gerimis",
        56 | 57 => "Gerimis beku",
        61 => "Hujan ringan",
        63 => "Hujan",
        65 => "Hujan lebat",
        66 | 67 => "Hujan beku",
        71..=77 => "Salju",
        80..=82 => "Hujan lokal",
        85 | 86 => "Hujan salju",
        95 => "Badai petir",
        96 | 99 => "Badai petir disertai es",
        _ => "Hujan",
    }
}

/// "28°"
pub fn degrees(temp_c: f32) -> String {
    format!("{}°", temp_c.round() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forecast_json_gives_current_weather() {
        let json = r#"{"latitude":-6.2,"current":{"time":"2026-11-27T17:00","temperature_2m":27.6,"weather_code":63,"is_day":0}}"#;
        let w = parse_forecast(json, "Jakarta").unwrap();
        assert_eq!(w, Weather { temp_c: 27.6, code: 63, is_day: false, place: "Jakarta".into() });
        assert_eq!(degrees(w.temp_c), "28°");
    }

    #[test]
    fn broken_or_partial_json_gives_none() {
        assert_eq!(parse_forecast("{not json", "x"), None);
        assert_eq!(parse_forecast(r#"{"current":{"weather_code":1}}"#, "x"), None);
        assert_eq!(parse_geocode(r#"{"generationtime_ms":0.5}"#), None);
    }

    #[test]
    fn geocode_takes_the_first_result_with_its_region() {
        let json = r#"{"results":[{"name":"Bogor","latitude":-6.59,"longitude":106.79,"admin1":"Jawa Barat"},{"name":"Other"}]}"#;
        assert_eq!(parse_geocode(json), Some((-6.59, 106.79, "Bogor, Jawa Barat".into())));
    }

    #[test]
    fn city_names_are_percent_encoded() {
        assert!(geocode_url("Jakarta Selatan").ends_with("name=Jakarta%20Selatan"));
        assert!(forecast_url(-6.2, 106.8166).contains("latitude=-6.2000&longitude=106.8166"));
    }

    #[test]
    fn codes_map_to_labels_and_night_emoji() {
        assert_eq!(label(63), "Hujan");
        assert_eq!(label(2), "Berawan sebagian");
        assert_eq!(emoji(0, false), "🌙");
        assert_eq!(emoji(0, true), "☀️");
        assert_eq!(emoji(96, true), "⛈️");
    }
}
