//! KipShell's own log: %LOCALAPPDATA%\KipShell\kipshell.log, about 1 MB, plus one older copy
//! (`.log.1`). Only KipShell's own words go in: never notification, note, to-do or lyric text,
//! nor Wi-Fi passwords.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_BYTES: u64 = 1 << 20;

/// `%LOCALAPPDATA%\KipShell\kipshell.log` (the temp folder without LOCALAPPDATA).
pub fn file() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("KipShell").join("kipshell.log")
}

/// One line in KipShell's log; errors are ignored (a log must never take the shell down).
pub fn write(line: &str) {
    append(&file(), line, MAX_BYTES);
}

/// Appends "<unix secs> <line>" to `path`; a file already `max` bytes long first becomes
/// `<name>.1`, replacing the older copy.
pub fn append(path: &Path, line: &str, max: u64) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::metadata(path).is_ok_and(|m| m.len() >= max) {
        let mut old = path.as_os_str().to_owned();
        old.push(".1");
        let _ = std::fs::rename(path, old);
    }
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{secs} {line}");
    }
}

/// The part of a panic message that is ours: Rust appends the values involved (a string sliced
/// at a bad index, an `unwrap`ped error, assert operands), which may be the user's text.
pub fn panic_text(msg: &str) -> &str {
    let end = [": ", "\n", " '", " of `", " when slicing `"].iter().filter_map(|m| msg.find(m)).min().unwrap_or(msg.len());
    &msg[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn append_rotates_at_the_limit_keeping_one_old_copy() {
        let dir = std::env::temp_dir().join(format!("island-core-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("kipshell.log");
        append(&path, "satu", 20);
        append(&path, "dua", 20);
        let first = std::fs::read_to_string(&path).unwrap();
        assert!(first.contains(" satu\n") && first.ends_with(" dua\n"), "{first}");
        append(&path, "tiga", 20);
        assert_eq!(std::fs::read_to_string(dir.join("kipshell.log.1")).unwrap(), first);
        assert!(std::fs::read_to_string(&path).unwrap().ends_with(" tiga\n"));
        append(&path, "empat", 20);
        append(&path, "lima", 20);
        assert!(!std::fs::read_to_string(dir.join("kipshell.log.1")).unwrap().contains("satu"), "only one old copy");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn panic_text_drops_the_values_rust_appends() {
        let s = "abcdé".to_owned();
        let msg = std::panic::catch_unwind(|| s[..5].len()).unwrap_err();
        let msg = msg.downcast_ref::<String>().unwrap();
        assert!(panic_text(msg).ends_with("is not a char boundary; it is inside"), "{msg}");
        assert_eq!(panic_text("called `Result::unwrap()` on an `Err` value: Os { code: 5 }"), "called `Result::unwrap()` on an `Err` value");
        assert_eq!(panic_text("tray pins: rahasia"), "tray pins");
        assert_eq!(panic_text("assertion `left == right` failed\n  left: \"x\""), "assertion `left == right` failed");
        assert_eq!(panic_text("index out of bounds: the len is 3 but the index is 5"), "index out of bounds");
        assert_eq!(panic_text("begin <= end (4 <= 2) when slicing `rahasia`"), "begin <= end (4 <= 2)");
    }
}
