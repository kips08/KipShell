//! `%APPDATA%\IslandDock\settings.json`. Keys follow the mod's dotted names.

use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Default, Deserialize)]
pub struct Settings {
    /// Hide the bar while a window is maximized; it shows again with the cursor at the top edge.
    #[serde(rename = "bar.hideWhenMaximized", default)]
    pub hide_when_maximized: bool,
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
    fn corrupt_file_falls_back_to_defaults() {
        assert!(!Settings::load(&tmp("bad", Some("{not json"))).hide_when_maximized);
    }
}
