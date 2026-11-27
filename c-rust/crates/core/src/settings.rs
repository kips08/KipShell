//! `%APPDATA%\IslandDock\settings.json`. Keys follow the mod's dotted names.

use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Hide the bar while a window is maximized; it shows again with the cursor at the top edge.
    #[serde(rename = "bar.hideWhenMaximized")]
    pub hide_when_maximized: bool,
    /// Weather item on the bar (Open-Meteo).
    #[serde(rename = "bar.weather")]
    pub weather: bool,
    /// CPU/RAM item on the bar.
    #[serde(rename = "bar.usage")]
    pub usage: bool,
    /// Battery percent text beside the battery glyph.
    #[serde(rename = "bar.batteryPercent")]
    pub battery_percent: bool,
    /// City for the weather; without one, Windows location is asked once.
    #[serde(rename = "weather.city")]
    pub city: Option<String>,
    /// Look up lyrics on lrclib.net (sends the song's title and artist there).
    #[serde(rename = "lyrics.enabled")]
    pub lyrics: bool,
    /// Right-side bar items, left to right (ids in `bar_items`); None: the default order.
    #[serde(rename = "bar.items")]
    pub items: Option<Vec<String>>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { hide_when_maximized: false, weather: true, usage: true, battery_percent: true, city: None, lyrics: true, items: None }
    }
}

impl Settings {
    pub fn file(dir: &Path) -> PathBuf {
        dir.join("settings.json")
    }

    /// Missing or unreadable file: defaults.
    pub fn load(path: &Path) -> Settings {
        std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str, body: Option<&str>) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("island-settings-{name}-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&p);
        if let Some(b) = body {
            std::fs::write(&p, b).unwrap();
        }
        p
    }

    #[test]
    fn missing_file_keeps_the_bar_visible_over_maximized_windows() {
        assert!(!Settings::load(&tmp("missing", None)).hide_when_maximized);
    }

    #[test]
    fn hide_when_maximized_is_read_from_its_key() {
        let p = tmp("on", Some(r#"{"bar.hideWhenMaximized": true}"#));
        assert!(Settings::load(&p).hide_when_maximized);
    }

    #[test]
    fn quick_items_are_on_and_no_city_by_default() {
        let s = Settings::load(&tmp("quick-default", None));
        assert!(s.weather && s.usage && s.battery_percent && s.lyrics);
        assert_eq!(s.city, None);
    }

    #[test]
    fn quick_items_and_city_are_read_from_their_keys() {
        let p = tmp("quick", Some(r#"{"bar.weather": false, "bar.usage": false, "bar.batteryPercent": false, "weather.city": "Bandung", "lyrics.enabled": false}"#));
        let s = Settings::load(&p);
        assert!(!s.weather && !s.usage && !s.battery_percent && !s.lyrics);
        assert_eq!(s.city.as_deref(), Some("Bandung"));
    }

    #[test]
    fn settings_reads_bar_items() {
        let p = tmp("items", Some(r#"{"bar.items": ["clock", "wifi"]}"#));
        assert_eq!(Settings::load(&p).items, Some(vec!["clock".to_string(), "wifi".to_string()]));
        assert_eq!(Settings::load(&tmp("items-missing", None)).items, None);
    }

    #[test]
    fn corrupt_file_falls_back_to_defaults() {
        assert!(!Settings::load(&tmp("bad", Some("{not json"))).hide_when_maximized);
    }
}
