//! `%APPDATA%\KipShell\settings.json`. Keys are dotted names.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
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
    /// Which new items `items` has been given (2: the to-do item); see `upgrade_items`.
    #[serde(rename = "bar.itemsVersion")]
    pub items_version: u32,
    /// Bar, popovers and dock on frosted glass (true) or solid (false).
    #[serde(rename = "appearance.glass")]
    pub glass: bool,
    /// Whether the switch to glass by default has been made for this file; see `upgrade_glass`.
    #[serde(rename = "appearance.glassVersion")]
    pub glass_version: u32,
    /// The screen edge the dock sits on.
    #[serde(rename = "dock.position")]
    pub dock_edge: crate::dock::Edge,
    /// When the dock hides: always (until the cursor touches its edge), or only while a window covers it.
    #[serde(rename = "dock.hide")]
    pub dock_hide: DockHide,
    /// Dock icon size at rest, DIP (clamped to `DOCK_ICON`).
    #[serde(rename = "dock.iconSize")]
    pub dock_icon: f32,
    /// Largest magnification under the cursor; 1 turns it off (clamped to `DOCK_MAGNIFY`).
    #[serde(rename = "dock.magnification")]
    pub dock_magnify: f32,
    /// Reminders a new deadline gets, minutes before it (read through `todo_offsets`).
    #[serde(rename = "todo.reminders")]
    pub todo_reminders: Vec<i64>,
    /// The time a deadline picked or typed without one gets, minutes after midnight (`todo_due_min`).
    #[serde(rename = "todo.dueTime")]
    pub todo_due_time: u32,
    /// Finished to-dos show opened (not folded under "n selesai") in the Notes & To-do window.
    #[serde(rename = "todo.showDone")]
    pub todo_show_done: bool,
    /// Reminder toasts play Windows' notification sound.
    #[serde(rename = "todo.sound")]
    pub todo_sound: bool,
    /// Do Not Disturb during Fokus work phases (the owner's own setting comes back after).
    #[serde(rename = "focus.dnd")]
    pub focus_dnd: bool,
    /// Musik & Lirik widget on the desktop.
    #[serde(rename = "widget.music")]
    pub widget_music: bool,
    /// Analog clock widget on the desktop.
    #[serde(rename = "widget.clock")]
    pub widget_clock: bool,
    /// Month calendar widget on the desktop.
    #[serde(rename = "widget.calendar")]
    pub widget_calendar: bool,
    /// Weather widget on the desktop (runs the weather lookup even with `bar.weather` off).
    #[serde(rename = "widget.weather")]
    pub widget_weather: bool,
    /// Next to-dos widget on the desktop.
    #[serde(rename = "widget.reminders")]
    pub widget_reminders: bool,
    /// Lyric lines in the Musik & Lirik widget (read through `lyric_lines`).
    #[serde(rename = "widget.lyricLines")]
    pub widget_lyric_lines: u32,
    /// Highlight colour of the line being sung.
    #[serde(rename = "widget.lyricColor")]
    pub widget_lyric_color: crate::widgets::LyricColor,
}

/// `dock.hide`: hidden until the cursor touches the edge, or shown until a window covers it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DockHide {
    Always,
    #[default]
    Windows,
}

/// 1: glass became the default with the Sequoia look; files from before get it switched on once.
pub const GLASS_VERSION: u32 = 1;
pub const DOCK_ICON: (f32, f32) = (24.0, 72.0);
pub const DOCK_MAGNIFY: (f32, f32) = (1.0, 2.5);

impl Default for Settings {
    fn default() -> Settings {
        Settings { hide_when_maximized: false, weather: true, usage: true, battery_percent: true, city: None, lyrics: true, items: None, items_version: 0, glass: true, glass_version: 0, dock_edge: crate::dock::Edge::Bottom, dock_hide: DockHide::Windows, dock_icon: 32.0, dock_magnify: 1.7,
            todo_reminders: crate::todo::DEFAULT_OFFSETS.to_vec(), todo_due_time: crate::todo::DEFAULT_DUE_MIN, todo_show_done: false, todo_sound: true, focus_dnd: true,
            widget_music: true, widget_clock: true, widget_calendar: false, widget_weather: false, widget_reminders: false, widget_lyric_lines: 5, widget_lyric_color: crate::widgets::LyricColor::Pink }
    }
}

impl Settings {
    pub fn file(dir: &Path) -> PathBuf {
        dir.join("settings.json")
    }

    /// Missing or unreadable file: defaults. Key by key, so one bad value resets only itself
    /// (and the next save doesn't write defaults over the rest).
    pub fn load(path: &Path) -> Settings {
        use serde_json::{Map, Value};
        let Ok(Value::Object(mut map)) = serde_json::to_value(Settings::default()) else { return Settings::default() };
        let file: Map<String, Value> = read_map(path);
        for (key, value) in file {
            if map.contains_key(&key) {
                let mut trial = map.clone();
                trial.insert(key, value);
                if serde_json::from_value::<Settings>(Value::Object(trial.clone())).is_ok() {
                    map = trial;
                }
            }
        }
        serde_json::from_value(Value::Object(map)).unwrap_or_default()
    }

    /// Dock icon size and magnification inside their ranges (hand-edited files can hold anything).
    pub fn dock_sizes(&self) -> (f32, f32) {
        let clamp = |v: f32, (lo, hi): (f32, f32), def: f32| if v.is_finite() { v.clamp(lo, hi) } else { def };
        (clamp(self.dock_icon, DOCK_ICON, 32.0), clamp(self.dock_magnify, DOCK_MAGNIFY, 1.7))
    }

    /// The reminder offsets, sorted, without repeats or values outside 0 to a week (hand-edited files).
    pub fn todo_offsets(&self) -> Vec<i64> {
        let mut v: Vec<i64> = self.todo_reminders.iter().copied().filter(|o| (0..=7 * 1440).contains(o)).collect();
        v.sort();
        v.dedup();
        v
    }

    /// The default deadline time, or 09.00 for a value past midnight.
    pub fn todo_due_min(&self) -> u32 {
        if self.todo_due_time < 1440 { self.todo_due_time } else { crate::todo::DEFAULT_DUE_MIN }
    }

    pub fn widget_on(&self, k: crate::widgets::Kind) -> bool {
        use crate::widgets::Kind;
        match k {
            Kind::Music => self.widget_music,
            Kind::Clock => self.widget_clock,
            Kind::Calendar => self.widget_calendar,
            Kind::Weather => self.widget_weather,
            Kind::Reminders => self.widget_reminders,
        }
    }

    pub fn set_widget(&mut self, k: crate::widgets::Kind, on: bool) {
        use crate::widgets::Kind;
        *match k {
            Kind::Music => &mut self.widget_music,
            Kind::Clock => &mut self.widget_clock,
            Kind::Calendar => &mut self.widget_calendar,
            Kind::Weather => &mut self.widget_weather,
            Kind::Reminders => &mut self.widget_reminders,
        } = on;
    }

    /// The lyric line count, 3 to 5 (hand-edited files can hold anything).
    pub fn lyric_lines(&self) -> usize {
        self.widget_lyric_lines.clamp(3, 5) as usize
    }

    /// Adds items newer than the saved `bar.items` once; true when something changed (save it).
    pub fn upgrade_items(&mut self) -> bool {
        let version = self.items_version;
        if version >= crate::bar_items::ITEMS_VERSION {
            return false;
        }
        self.items = self.items.take().map(|l| crate::bar_items::with_new_items(l, version));
        self.items_version = crate::bar_items::ITEMS_VERSION;
        true
    }

    /// Switches glass on once for files saved before it was the default; true when it changed
    /// something (save it). The owner's choice after that sticks.
    pub fn upgrade_glass(&mut self) -> bool {
        if self.glass_version >= GLASS_VERSION {
            return false;
        }
        self.glass = true;
        self.glass_version = GLASS_VERSION;
        true
    }

    /// Writes our keys into the file, keeping keys we don't know.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let serde_json::Value::Object(ours) = serde_json::to_value(self)? else { return Ok(()) };
        update(path, |map| map.extend(ours))
    }
}

/// The file's keys; an unparseable file is copied to `settings.json.bad` first, since the next save replaces it.
fn read_map(path: &Path) -> serde_json::Map<String, serde_json::Value> {
    let Ok(bytes) = std::fs::read(path) else { return Default::default() };
    serde_json::from_slice(&bytes).unwrap_or_else(|_| {
        if !bytes.trim_ascii().is_empty() {
            let _ = std::fs::write(path.with_extension("json.bad"), &bytes);
        }
        Default::default()
    })
}

/// Changes the file's map through a temp file and a rename, so a crash mid-write never leaves a half file.
fn update(path: &Path, change: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>)) -> std::io::Result<()> {
    // One writer at a time: the bar thread and the slow worker (Fokus) share the file and its temp.
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut map = read_map(path);
    change(&mut map);
    let tmp = path.with_extension("json.tmp");
    let mut f = std::fs::File::create(&tmp)?;
    std::io::Write::write_all(&mut f, serde_json::to_string_pretty(&map)?.as_bytes())?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

/// A key `Settings` doesn't carry (a window's place): read alone, so a stale `Settings` copy never writes over it.
pub fn read_key<T: serde::de::DeserializeOwned>(path: &Path, key: &str) -> Option<T> {
    serde_json::from_value(read_map(path).remove(key)?).ok()
}

pub fn write_key<T: Serialize>(path: &Path, key: &str, value: &T) -> std::io::Result<()> {
    let value = serde_json::to_value(value)?;
    update(path, |map| {
        map.insert(key.to_string(), value);
    })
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

    /// Fokus writes focus.dndOwed from the slow worker while the bar thread saves settings.
    #[test]
    fn writes_from_two_threads_never_lose_a_key() {
        let p = tmp("threads", None);
        let writers: Vec<_> = (0..4)
            .map(|t| {
                let p = p.clone();
                std::thread::spawn(move || {
                    for i in 0..25 {
                        let _ = write_key(&p, &format!("k{t}.{i}"), &i);
                    }
                })
            })
            .collect();
        writers.into_iter().for_each(|w| w.join().unwrap());
        assert_eq!(read_map(&p).len(), 100);
    }

    #[test]
    fn unparseable_file_is_kept_as_bad_before_defaults() {
        let p = tmp("corrupt", Some("{\"bar.weather\": false, oops"));
        let bad = p.with_extension("json.bad");
        let _ = std::fs::remove_file(&bad);
        assert!(Settings::load(&p).weather);
        assert_eq!(std::fs::read_to_string(&bad).unwrap(), "{\"bar.weather\": false, oops");
        // A save after that writes defaults to settings.json; the copy stays.
        Settings::default().save(&p).unwrap();
        assert!(bad.exists());
        let _ = std::fs::remove_file(&bad);
        // Missing or empty files are not worth a copy.
        let e = tmp("empty", Some(""));
        Settings::load(&e);
        assert!(!e.with_extension("json.bad").exists());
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
    fn items_version_defaults_to_zero_and_round_trips() {
        assert_eq!(Settings::load(&tmp("version-missing", None)).items_version, 0);
        let p = tmp("version", None);
        Settings { items_version: 2, ..Settings::default() }.save(&p).unwrap();
        assert_eq!(Settings::load(&p).items_version, 2);
    }

    #[test]
    fn saved_items_get_todo_once() {
        let mut s = Settings { items: Some(vec!["wifi".into(), "clock".into()]), ..Settings::default() };
        assert!(s.upgrade_items());
        assert_eq!(s.items, Some(vec!["wifi".to_string(), "next".to_string(), "notes".to_string(), "todo".to_string(), "notifications".to_string(), "clock".to_string()]));
        assert_eq!(s.items_version, 5);
        // Removed by the user afterwards: stays removed.
        s.items = Some(vec!["clock".into()]);
        assert!(!s.upgrade_items());
        assert_eq!(s.items, Some(vec!["clock".to_string()]));
    }

    #[test]
    fn glass_is_on_by_default_and_read_from_its_key() {
        assert!(Settings::load(&tmp("glass-missing", None)).glass);
        assert!(!Settings::load(&tmp("glass", Some(r#"{"appearance.glass": false, "appearance.glassVersion": 1}"#))).glass);
    }

    #[test]
    fn glass_migration_runs_once() {
        let p = tmp("glass-migrate", Some(r#"{"appearance.glass": false}"#));
        let mut s = Settings::load(&p);
        assert!(s.upgrade_glass(), "an old false is switched on once");
        assert!(s.glass);
        s.glass = false;
        s.save(&p).unwrap();
        let mut back = Settings::load(&p);
        assert!(!back.upgrade_glass(), "the owner's later choice sticks");
        assert!(!back.glass);
    }

    #[test]
    fn save_round_trips_every_key() {
        let p = tmp("roundtrip", None);
        let s = Settings { hide_when_maximized: true, weather: false, usage: false, battery_percent: false, city: Some("Bandung".into()), lyrics: false, items: Some(vec!["clock".into()]), items_version: 2, glass: true, glass_version: 1, dock_edge: crate::dock::Edge::Left, dock_hide: DockHide::Always, dock_icon: 40.0, dock_magnify: 1.0,
            todo_reminders: vec![60], todo_due_time: 480, todo_show_done: true, todo_sound: false, focus_dnd: false,
            widget_music: false, widget_clock: false, widget_calendar: true, widget_weather: true, widget_reminders: true, widget_lyric_lines: 3, widget_lyric_color: crate::widgets::LyricColor::Teal };
        s.save(&p).unwrap();
        let back = Settings::load(&p);
        assert!(back.hide_when_maximized && !back.weather && !back.usage && !back.battery_percent && !back.lyrics && back.glass);
        assert_eq!(back.city.as_deref(), Some("Bandung"));
        assert_eq!(back.items, Some(vec!["clock".to_string()]));
        assert_eq!((back.dock_edge, back.dock_icon, back.dock_magnify), (crate::dock::Edge::Left, 40.0, 1.0));
        assert_eq!((back.todo_offsets(), back.todo_due_min(), back.todo_show_done, back.todo_sound), (vec![60], 480, true, false));
        assert!(!back.focus_dnd);
        assert_eq!(back, s);
    }

    #[test]
    fn widget_defaults() {
        use crate::widgets::{Kind, LyricColor, ALL};
        let s = Settings::load(&tmp("widget-default", None));
        let on: Vec<bool> = ALL.iter().map(|&k| s.widget_on(k)).collect();
        assert_eq!(on, [true, true, false, false, false]);
        assert_eq!((s.lyric_lines(), s.widget_lyric_color), (5, LyricColor::Pink));
        let mut s = s;
        s.set_widget(Kind::Weather, true);
        s.set_widget(Kind::Music, false);
        assert!(s.widget_weather && !s.widget_music);
    }

    #[test]
    fn odd_widget_values_fall_back() {
        use crate::widgets::LyricColor;
        let s = Settings::load(&tmp("widget-many", Some(r#"{"widget.lyricLines": 9}"#)));
        assert_eq!(s.lyric_lines(), 5);
        let s = Settings::load(&tmp("widget-few", Some(r#"{"widget.lyricLines": 1}"#)));
        assert_eq!(s.lyric_lines(), 3);
        let p = tmp("widget-color", Some(r#"{"widget.lyricColor": "magenta", "widget.lyricLines": 4, "widget.calendar": true}"#));
        let s = Settings::load(&p);
        assert_eq!((s.widget_lyric_color, s.lyric_lines(), s.widget_calendar), (LyricColor::Pink, 4, true), "an unknown colour resets only itself");
    }

    #[test]
    fn dock_defaults_match_the_mod_and_odd_values_are_clamped() {
        let s = Settings::load(&tmp("dock-default", None));
        assert_eq!((s.dock_edge, s.dock_sizes()), (crate::dock::Edge::Bottom, (32.0, 1.7)));
        let p = tmp("dock-odd", Some(r#"{"dock.position": "right", "dock.iconSize": 500, "dock.magnification": 0.2}"#));
        let s = Settings::load(&p);
        assert_eq!((s.dock_edge, s.dock_sizes()), (crate::dock::Edge::Right, (72.0, 1.0)));
    }

    #[test]
    fn dock_hide_defaults_to_windows_and_reads_both_names() {
        assert_eq!(Settings::default().dock_hide, DockHide::Windows);
        let p = tmp("dock-hide", Some(r#"{"dock.hide": "always"}"#));
        assert_eq!(Settings::load(&p).dock_hide, DockHide::Always);
        let p = tmp("dock-hide-bad", Some(r#"{"dock.hide": "sometimes", "dock.iconSize": 40}"#));
        let s = Settings::load(&p);
        assert_eq!((s.dock_hide, s.dock_icon), (DockHide::Windows, 40.0), "an unknown value resets only itself");
        assert_eq!(serde_json::to_value(DockHide::Windows).unwrap(), "windows");
    }

    #[test]
    fn todo_defaults_and_odd_values() {
        let s = Settings::load(&tmp("todo-default", None));
        assert_eq!((s.todo_offsets(), s.todo_due_min(), s.todo_show_done, s.todo_sound), (vec![0, 15], 9 * 60, false, true));
        let p = tmp("todo-odd", Some(r#"{"todo.reminders": [-5, 60, 99999, 0, 60], "todo.dueTime": 5000, "todo.showDone": true, "todo.sound": false}"#));
        let s = Settings::load(&p);
        assert_eq!((s.todo_offsets(), s.todo_due_min(), s.todo_show_done, s.todo_sound), (vec![0, 60], 9 * 60, true, false));
    }

    #[test]
    fn save_keeps_keys_it_does_not_know() {
        let p = tmp("unknown", Some(r#"{"future.key": 7, "bar.weather": true}"#));
        let mut s = Settings::load(&p);
        s.weather = false;
        s.save(&p).unwrap();
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        assert_eq!(v["future.key"], 7);
        assert_eq!(v["bar.weather"], false);
    }

    #[test]
    fn save_over_a_corrupt_file_writes_a_valid_one() {
        let p = tmp("corrupt-save", Some("{not json"));
        Settings::default().save(&p).unwrap();
        assert!(serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(&p).unwrap()).is_ok());
    }

    #[test]
    fn one_bad_value_resets_only_its_own_key() {
        let p = tmp("one-bad", Some(r#"{"dock.position": "top", "weather.city": "Bandung", "bar.usage": false, "dock.iconSize": "big"}"#));
        let s = Settings::load(&p);
        assert_eq!(s.city.as_deref(), Some("Bandung"));
        assert!(!s.usage);
        assert_eq!((s.dock_edge, s.dock_icon), (crate::dock::Edge::Bottom, 32.0));
    }

    #[test]
    fn corrupt_file_falls_back_to_defaults() {
        assert!(!Settings::load(&tmp("bad", Some("{not json"))).hide_when_maximized);
    }

    #[test]
    fn a_lone_key_survives_settings_saves() {
        let p = tmp("lone-key", Some(r#"{"bar.weather": false}"#));
        write_key(&p, "notes.window", &[1, 2, 3, 4]).unwrap();
        Settings::load(&p).save(&p).unwrap();
        assert_eq!(read_key::<[i32; 4]>(&p, "notes.window"), Some([1, 2, 3, 4]));
        assert!(!Settings::load(&p).weather);
        assert_eq!(read_key::<[i32; 4]>(&tmp("lone-missing", None), "notes.window"), None);
    }
}
