//! Which tray icons sit on the bar (pinned); the rest open from the arrow.
//! Keys: lowercase exe path, then "|uid" or "|{GUID}"; the same form older pin lists use, so they import as is.

use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};

/// A GUID as Windows writes it: "{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}", from its in-memory bytes.
pub fn guid_string(b: &[u8; 16]) -> String {
    let d1 = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let d2 = u16::from_le_bytes([b[4], b[5]]);
    let d3 = u16::from_le_bytes([b[6], b[7]]);
    let tail: String = b[10..].iter().map(|x| format!("{x:02X}")).collect();
    format!("{{{d1:08X}-{d2:04X}-{d3:04X}-{:02X}{:02X}-{tail}}}", b[8], b[9])
}

/// An icon's key. `exe` may be empty when the icon has no window to ask (GUID-only icons).
pub fn tray_key(exe: &str, uid: u32, guid: Option<[u8; 16]>) -> String {
    let id = match guid {
        Some(g) => guid_string(&g),
        None => uid.to_string(),
    };
    format!("{}|{id}", exe.to_lowercase())
}

/// Pinned by its key; a GUID icon whose program is unknown matches a pin with the same GUID.
pub fn is_pinned(pinned: &[String], key: &str) -> bool {
    // Case-blind: an imported list may come back lowercased (GUIDs included).
    if pinned.iter().any(|p| p.eq_ignore_ascii_case(key)) {
        return true;
    }
    // "|{GUID}": the program is unknown, the GUID alone names the icon.
    key.starts_with("|{") && pinned.iter().any(|p| p.to_lowercase().ends_with(&key.to_lowercase()))
}

/// An imported pin list: keys separated by line breaks (stored as U+001E).
pub fn decode_mod_list(text: &str) -> Vec<String> {
    text.split(['\n', '\u{1E}']).filter(|k| !k.is_empty()).map(str::to_lowercase).collect()
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrayPins {
    pub pinned: Vec<String>,
}

impl TrayPins {
    pub fn file(dir: &Path) -> PathBuf {
        dir.join("tray.json")
    }

    /// None when missing or unreadable: the caller imports older pins then.
    pub fn load(path: &Path) -> Option<TrayPins> {
        serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(&tmp, path)
    }

    /// Pins or unpins `key`.
    pub fn toggle(&mut self, key: &str) {
        match self.pinned.iter().position(|p| p == key) {
            Some(i) => {
                self.pinned.remove(i);
            }
            None => self.pinned.push(key.to_owned()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GUID: [u8; 16] = [0xDC, 0xE2, 0x82, 0xBA, 0x05, 0xF4, 0xAD, 0x47, 0xB0, 0x32, 0xCF, 0x0F, 0xAA, 0x0E, 0x39, 0x33];

    #[test]
    fn guid_is_written_like_windows() {
        assert_eq!(guid_string(&GUID), "{BA82E2DC-F405-47AD-B032-CF0FAA0E3933}");
    }

    #[test]
    fn keys_match_the_mod() {
        assert_eq!(tray_key(r"C:\Program Files\Fortinet\FortiClient\FortiTray.exe", 129, None), r"c:\program files\fortinet\forticlient\fortitray.exe|129");
        assert_eq!(tray_key(r"C:\Windows\x.exe", 7, Some(GUID)), r"c:\windows\x.exe|{BA82E2DC-F405-47AD-B032-CF0FAA0E3933}");
    }

    #[test]
    fn guid_icon_without_a_program_matches_by_guid() {
        let pinned = vec![r"c:\windows\x.exe|{BA82E2DC-F405-47AD-B032-CF0FAA0E3933}".to_string()];
        assert!(is_pinned(&pinned, &tray_key("", 0, Some(GUID))));
        assert!(!is_pinned(&pinned, &tray_key("", 0, None)));
        assert!(!is_pinned(&pinned, r"c:\windows\x.exe|1"));
        // A lowercased list (decode_mod_list) still matches the GUID as Windows writes it.
        let lowered = decode_mod_list(&pinned[0]);
        assert!(is_pinned(&lowered, &tray_key(r"C:\Windows\x.exe", 0, Some(GUID))));
    }

    #[test]
    fn mod_list_splits_on_stored_line_breaks() {
        assert_eq!(decode_mod_list("A.exe|1\u{1E}b.exe|2\n\u{1E}"), ["a.exe|1", "b.exe|2"]);
        assert!(decode_mod_list("").is_empty());
    }

    #[test]
    fn toggle_pins_then_unpins() {
        let mut p = TrayPins::default();
        p.toggle("a|1");
        assert_eq!(p.pinned, ["a|1"]);
        p.toggle("a|1");
        assert!(p.pinned.is_empty());
    }

    #[test]
    fn pins_round_trip_and_missing_is_none() {
        let dir = std::env::temp_dir().join(format!("island-tray-pins-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = TrayPins::file(&dir);
        assert_eq!(TrayPins::load(&path), None);
        let pins = TrayPins { pinned: vec!["a|1".into()] };
        pins.save(&path).unwrap();
        assert_eq!(TrayPins::load(&path), Some(pins));
    }
}
