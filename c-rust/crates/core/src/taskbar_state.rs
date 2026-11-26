//! What Island Dock changed about the Windows taskbar, kept on disk so the
//! taskbar can be put back even after a crash or a forced kill.

use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Default, PartialEq, Debug, Clone, Copy)]
pub struct TaskbarState {
    /// The taskbar's own auto-hide setting before Island Dock touched it.
    pub was_autohide: bool,
    /// True while the taskbar is hidden by Island Dock.
    pub hidden_by_us: bool,
}

impl TaskbarState {
    pub fn file(dir: &Path) -> PathBuf {
        dir.join("taskbar-state.json")
    }

    /// The state to save right before hiding. A second hide (Explorer restarted)
    /// must not take our own auto-hide for the user's setting.
    pub fn before_hide(self, current_autohide: bool) -> TaskbarState {
        if self.hidden_by_us {
            self
        } else {
            TaskbarState { was_autohide: current_autohide, hidden_by_us: true }
        }
    }

    /// The state to save after a restore, given the auto-hide setting Explorer reports now.
    /// Stays marked while the user's setting isn't back, so the next start tries again.
    pub fn after_restore(self, autohide_now: bool) -> TaskbarState {
        TaskbarState { hidden_by_us: self.hidden_by_us && autohide_now != self.was_autohide, ..self }
    }

    /// Missing or unreadable file: nothing was changed.
    pub fn load(path: &Path) -> TaskbarState {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Written to a temporary file and renamed, so a crash mid-write never
    /// leaves a half file behind.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(self)?)?;
        std::fs::rename(&tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "island-core-test-{}-{}",
            std::process::id(),
            name
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TaskbarState::file(&dir)
    }

    #[test]
    fn load_missing_file_is_default() {
        assert_eq!(TaskbarState::load(&tmp("missing")), TaskbarState::default());
    }

    #[test]
    fn load_corrupt_file_is_default() {
        let p = tmp("corrupt");
        std::fs::write(&p, "{not json").unwrap();
        assert_eq!(TaskbarState::load(&p), TaskbarState::default());
    }

    #[test]
    fn save_then_load_roundtrip() {
        let p = tmp("roundtrip");
        let s = TaskbarState { was_autohide: true, hidden_by_us: true };
        s.save(&p).unwrap();
        assert_eq!(TaskbarState::load(&p), s);
    }

    #[test]
    fn before_hide_records_current_autohide_the_first_time() {
        let s = TaskbarState::default().before_hide(true);
        assert_eq!(s, TaskbarState { was_autohide: true, hidden_by_us: true });
    }

    #[test]
    fn before_hide_again_keeps_the_original_setting() {
        // Explorer restarted: auto-hide is on now only because we turned it on.
        let first = TaskbarState::default().before_hide(false);
        assert_eq!(first.before_hide(true), first);
    }

    #[test]
    fn after_restore_clears_the_mark_when_the_setting_is_back() {
        let s = TaskbarState { was_autohide: false, hidden_by_us: true };
        assert_eq!(s.after_restore(false), TaskbarState { was_autohide: false, hidden_by_us: false });
    }

    #[test]
    fn after_restore_keeps_the_mark_when_explorer_did_not_take_it() {
        // Logoff: Explorer already gone, auto-hide is still on from our hide.
        let s = TaskbarState { was_autohide: false, hidden_by_us: true };
        assert_eq!(s.after_restore(true), s);
    }

    #[test]
    fn save_leaves_no_tmp_file() {
        let p = tmp("notmp");
        TaskbarState { was_autohide: false, hidden_by_us: true }.save(&p).unwrap();
        assert!(!p.with_extension("json.tmp").exists());
    }
}
