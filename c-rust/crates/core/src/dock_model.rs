//! What the dock shows (pins, then running apps) and what a click on an item does.

use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};

/// A pinned app. `app_id` is the AppUserModelID, or the lowercase exe path when there is none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pin {
    pub app_id: String,
    pub path: String,
    pub name: String,
    /// The shortcut's target exe, lowercase: windows rarely carry the AppUserModelID the pin has.
    #[serde(default)]
    pub target: String,
}

/// A top-level window the dock should show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    pub hwnd: isize,
    pub app_id: String,
    pub exe: String,
    pub title: String,
}

/// One dock icon: a pin and/or a running app, with its windows in z-order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub app_id: String,
    pub pin: Option<Pin>,
    pub windows: Vec<isize>,
}

fn belongs(window: &Window, pin: &Pin) -> bool {
    window.app_id == pin.app_id
        // Only windows without an id of their own: Chrome's other profiles get their own icon, as on the taskbar.
        || (!pin.target.is_empty() && window.app_id == window.exe && window.exe.to_lowercase() == pin.target)
        || (pin.path.to_lowercase().ends_with(".exe") && window.exe.to_lowercase() == pin.path.to_lowercase())
}

/// Pins first (in pin order), then unpinned running apps (in order of first appearance).
pub fn items(pins: &[Pin], windows: &[Window]) -> Vec<Item> {
    let mut out: Vec<Item> =
        pins.iter().map(|p| Item { app_id: p.app_id.clone(), pin: Some(p.clone()), windows: Vec::new() }).collect();
    for w in windows {
        let slot = match out.iter().position(|i| i.pin.as_ref().is_some_and(|p| belongs(w, p))) {
            Some(i) => i,
            None => match out.iter().position(|i| i.pin.is_none() && i.app_id == w.app_id) {
                Some(i) => i,
                None => {
                    out.push(Item { app_id: w.app_id.clone(), pin: None, windows: Vec::new() });
                    out.len() - 1
                }
            },
        };
        out[slot].windows.push(w.hwnd);
    }
    out
}

/// Keeps unpinned apps where they first appeared: the window list comes in z-order, which
/// changes on every minimize or focus. `order` remembers the app ids seen (pruned to those present).
pub fn keep_order(order: &mut Vec<String>, list: Vec<Item>) -> Vec<Item> {
    let (pinned, mut running): (Vec<Item>, Vec<Item>) = list.into_iter().partition(|i| i.pin.is_some());
    order.retain(|id| running.iter().any(|i| &i.app_id == id));
    for item in &running {
        if !order.contains(&item.app_id) {
            order.push(item.app_id.clone());
        }
    }
    running.sort_by_key(|i| order.iter().position(|id| *id == i.app_id));
    pinned.into_iter().chain(running).collect()
}

#[derive(Debug, PartialEq, Eq)]
pub enum ClickAction {
    Launch,
    Focus(isize),
    Minimize(isize),
}

pub fn on_click(item: &Item, foreground: isize, last_focused: Option<isize>) -> ClickAction {
    let wins = &item.windows;
    match wins.as_slice() {
        [] => ClickAction::Launch,
        [only] if *only == foreground => ClickAction::Minimize(*only),
        [only] => ClickAction::Focus(*only),
        _ => match wins.iter().position(|&w| w == foreground) {
            Some(i) => ClickAction::Focus(wins[(i + 1) % wins.len()]),
            None => ClickAction::Focus(last_focused.filter(|l| wins.contains(l)).unwrap_or(wins[0])),
        },
    }
}

/// A name for an app the shell could not name: from its exe ("whatsapp.root.exe" -> "Whatsapp"),
/// else from its AppUserModelID ("Family.WhatsAppDesktop_hash!App" -> "WhatsAppDesktop").
pub fn fallback_name(app_id: &str, exe: &str) -> String {
    let path = if exe.is_empty() && app_id.contains('\\') { app_id } else { exe };
    let raw = if path.is_empty() {
        // "Publisher.Name_hash!App": the Name part.
        let family = app_id.split('!').next().unwrap_or("").split('_').next().unwrap_or("");
        family.rsplit('.').next().unwrap_or("")
    } else {
        let mut stem = path.rsplit('\\').next().unwrap_or(path);
        // Launcher-style suffixes ("whatsapp.root.exe", "x.app.main.exe") say nothing about the app.
        while let Some((head, tail)) = stem.rsplit_once('.') {
            if !["exe", "root", "app", "main"].contains(&tail.to_lowercase().as_str()) {
                break;
            }
            stem = head;
        }
        stem
    };
    let mut chars = raw.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

pub struct Pins;

impl Pins {
    pub fn file(dir: &Path) -> PathBuf {
        dir.join("dock.json")
    }

    /// None when the file is missing or unreadable: the caller imports the taskbar's pins then.
    pub fn load(path: &Path) -> Option<Vec<Pin>> {
        serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
    }

    /// Written to a temporary file and renamed, so a crash mid-write never leaves a half file.
    pub fn save(path: &Path, pins: &[Pin]) -> io::Result<()> {
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(pins)?)?;
        std::fs::rename(&tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pin(app_id: &str, path: &str) -> Pin {
        Pin { app_id: app_id.into(), path: path.into(), name: app_id.into(), target: String::new() }
    }

    fn win(hwnd: isize, app_id: &str, exe: &str) -> Window {
        Window { hwnd, app_id: app_id.into(), exe: exe.into(), title: format!("w{hwnd}") }
    }

    fn item(windows: &[isize]) -> Item {
        Item { app_id: "a".into(), pin: None, windows: windows.to_vec() }
    }

    #[test]
    fn pins_come_first_then_unpinned_running_apps() {
        let pins = [pin("chrome", "c.lnk"), pin("word", "w.lnk")];
        let wins = [win(1, "claude", "claude.exe"), win(2, "word", "winword.exe"), win(3, "notepad", "n.exe"), win(4, "claude", "claude.exe")];
        let got = items(&pins, &wins);
        let ids: Vec<&str> = got.iter().map(|i| i.app_id.as_str()).collect();
        assert_eq!(ids, ["chrome", "word", "claude", "notepad"]);
        assert!(got[0].windows.is_empty());
        assert_eq!(got[1].windows, [2]);
        assert_eq!(got[2].windows, [1, 4]);
        assert!(got[2].pin.is_none());
    }

    #[test]
    fn windows_group_under_their_pin_by_app_id_or_exe() {
        let pins = [pin("chrome", r"C:\Apps\Chrome.exe")];
        let wins = [win(1, "other-id", r"c:\apps\chrome.exe"), win(2, "chrome", "x.exe")];
        let got = items(&pins, &wins);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].windows, [1, 2]);
    }

    #[test]
    fn windows_group_under_their_pin_by_shortcut_target() {
        let word = Pin { target: "c:/office/winword.exe".into(), ..pin("Microsoft.Office.WINWORD.EXE.15", "Word.lnk") };
        let got = items(&[word], &[win(1, "c:/office/winword.exe", "c:/office/winword.exe")]);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].windows, [1]);
        // A window with its own AppUserModelID (a second Chrome profile) stays a separate icon, as on the taskbar.
        let chrome = Pin { target: "c:/chrome.exe".into(), ..pin("Chrome", "Chrome.lnk") };
        assert_eq!(items(&[chrome], &[win(2, "Chrome.Profile3", "c:/chrome.exe")]).len(), 2);
    }

    #[test]
    fn unpinned_apps_keep_their_place_when_the_z_order_changes() {
        let pins = [pin("chrome", "c.lnk")];
        let mut order = Vec::new();
        let first = keep_order(&mut order, items(&pins, &[win(1, "a", "a.exe"), win(2, "b", "b.exe")]));
        let ids = |l: &[Item]| l.iter().map(|i| i.app_id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&first), ["chrome", "a", "b"]);
        // "a" minimized: "b" is now first in z-order, but the dock keeps a, b.
        let second = keep_order(&mut order, items(&pins, &[win(2, "b", "b.exe"), win(1, "a", "a.exe")]));
        assert_eq!(ids(&second), ["chrome", "a", "b"]);
        // A new app goes last; a closed one leaves no gap and is forgotten.
        let third = keep_order(&mut order, items(&pins, &[win(3, "c", "c.exe"), win(2, "b", "b.exe")]));
        assert_eq!(ids(&third), ["chrome", "b", "c"]);
        assert_eq!(order, ["b", "c"]);
    }

    #[test]
    fn click_without_windows_launches() {
        assert_eq!(on_click(&item(&[]), 0, None), ClickAction::Launch);
    }

    #[test]
    fn click_on_the_foreground_single_window_minimizes() {
        assert_eq!(on_click(&item(&[7]), 7, None), ClickAction::Minimize(7));
        assert_eq!(on_click(&item(&[7]), 9, None), ClickAction::Focus(7));
    }

    #[test]
    fn click_cycles_through_several_windows() {
        let it = item(&[1, 2, 3]);
        assert_eq!(on_click(&it, 1, None), ClickAction::Focus(2));
        assert_eq!(on_click(&it, 3, None), ClickAction::Focus(1));
        assert_eq!(on_click(&it, 99, Some(2)), ClickAction::Focus(2));
        assert_eq!(on_click(&it, 99, Some(42)), ClickAction::Focus(1));
    }

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("island-pins-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Pins::file(&dir)
    }

    #[test]
    fn pins_round_trip_and_missing_file_is_none() {
        let p = tmp("roundtrip");
        assert_eq!(Pins::load(&p), None);
        let pins = vec![pin("chrome", "c.lnk"), pin("word", "w.lnk")];
        Pins::save(&p, &pins).unwrap();
        assert_eq!(Pins::load(&p), Some(pins));
    }

    #[test]
    fn corrupt_pins_file_is_none_not_a_panic() {
        let p = tmp("corrupt");
        std::fs::write(&p, "[{oops").unwrap();
        assert_eq!(Pins::load(&p), None);
    }

    #[test]
    fn fallback_names_are_cleaned_exe_or_app_id_names() {
        assert_eq!(fallback_name("x", r"c:\program files\windowsapps\whatsapp\whatsapp.root.exe"), "Whatsapp");
        assert_eq!(fallback_name("x", r"c:\windows\notepad.exe"), "Notepad");
        assert_eq!(fallback_name("x", r"c:\tools\code - insiders.exe"), "Code - insiders");
        assert_eq!(fallback_name("x", r"c:\tools\electron.app.main.exe"), "Electron");
        assert_eq!(fallback_name(r"c:\tools\foo.exe", ""), "Foo");
        assert_eq!(fallback_name("5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App", ""), "WhatsAppDesktop");
        assert_eq!(fallback_name("Chrome", ""), "Chrome");
        assert_eq!(fallback_name("", ""), "");
    }
}
