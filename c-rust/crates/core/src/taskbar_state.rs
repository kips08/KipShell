//! What KipShell changed about the Windows taskbar, kept on disk so the
//! taskbar can be put back even after a crash or a forced kill.

use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Default, PartialEq, Debug, Clone, Copy)]
pub struct TaskbarState {
    /// The taskbar's own auto-hide setting before KipShell touched it.
    pub was_autohide: bool,
    /// True while the taskbar is hidden by KipShell.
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

/// The window classes of Explorer's taskbars: the main one and one per extra monitor.
pub fn is_taskbar_class(name: &str) -> bool {
    matches!(name, "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

/// Caps immediate re-hides of a re-shown taskbar, so a show/hide fight with
/// Explorer cannot spin the bar thread; the slow timer still catches the rest.
#[derive(Default, Debug, Clone, Copy)]
pub struct RehideBudget {
    since_ms: u64,
    used: u32,
}

impl RehideBudget {
    pub const PER_SECOND: u32 = 20;

    /// Whether one more re-hide may run now (`now_ms`: a monotonic clock).
    pub fn allow(&mut self, now_ms: u64) -> bool {
        if now_ms.saturating_sub(self.since_ms) >= 1_000 {
            *self = RehideBudget { since_ms: now_ms, used: 0 };
        }
        self.used += 1;
        self.used <= Self::PER_SECOND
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

    #[test]
    fn taskbar_classes_are_the_main_and_secondary_trays_only() {
        assert!(is_taskbar_class("Shell_TrayWnd"));
        assert!(is_taskbar_class("Shell_SecondaryTrayWnd"));
        assert!(!is_taskbar_class("Shell_traywnd"));
        assert!(!is_taskbar_class("Progman"));
        assert!(!is_taskbar_class(""));
    }

    #[test]
    fn rehide_budget_caps_a_burst_then_refills_after_a_second() {
        let mut b = RehideBudget::default();
        let start = 5_000;
        for i in 0..RehideBudget::PER_SECOND {
            assert!(b.allow(start + u64::from(i)), "re-hide {i} within budget");
        }
        assert!(!b.allow(start + 500));
        assert!(!b.allow(start + 999));
        assert!(b.allow(start + 1_000));
    }

    #[test]
    fn rehide_budget_allows_the_first_call_at_any_clock_value() {
        assert!(RehideBudget::default().allow(0));
        assert!(RehideBudget::default().allow(123));
    }
}
