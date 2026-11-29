//! Where KipShell keeps its files: %APPDATA%\KipShell (moved from %APPDATA%\IslandDock).

use std::path::{Path, PathBuf};

/// `%APPDATA%\KipShell`, created when missing.
pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    data_dir_in(&base)
}

pub fn data_dir_in(base: &Path) -> PathBuf {
    let dir = base.join("KipShell");
    let old = base.join("IslandDock");
    if !dir.exists() && old.is_dir() {
        // The app was called Island Dock: carry its pins, settings and taskbar state over.
        // A second process racing us loses the rename and then finds the new folder in place.
        if std::fs::rename(&old, &dir).is_err() && !dir.exists() && !copy_over(&old, &dir) {
            // Couldn't copy everything: keep using the old folder and try again next start.
            return old;
        }
    }
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Something in `old` is held open: copies its files into `dir` through a temp folder, so a copy
/// that fails partway never leaves a half folder that would win from then on.
fn copy_over(old: &Path, dir: &Path) -> bool {
    let tmp = dir.with_extension("tmp");
    let _ = std::fs::remove_dir_all(&tmp);
    let copied = std::fs::create_dir_all(&tmp).is_ok()
        && std::fs::read_dir(old).is_ok_and(|entries| {
            entries.flatten().filter(|e| e.path().is_file()).all(|e| std::fs::copy(e.path(), tmp.join(e.file_name())).is_ok())
        });
    if copied && (std::fs::rename(&tmp, dir).is_ok() || dir.exists()) {
        let _ = std::fs::remove_dir_all(&tmp);
        return true;
    }
    let _ = std::fs::remove_dir_all(&tmp);
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh(tag: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!("island-core-paths-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        base
    }

    #[test]
    fn data_dir_is_kipshell_and_created() {
        let base = fresh("new");
        let dir = data_dir_in(&base);
        assert_eq!(dir, base.join("KipShell"));
        assert!(dir.is_dir());
    }

    #[test]
    fn old_island_dock_folder_moves_over_with_its_files() {
        let base = fresh("move");
        std::fs::create_dir_all(base.join("IslandDock")).unwrap();
        std::fs::write(base.join("IslandDock").join("dock.json"), "[1]").unwrap();
        let dir = data_dir_in(&base);
        assert_eq!(std::fs::read_to_string(dir.join("dock.json")).unwrap(), "[1]");
        assert!(!base.join("IslandDock").exists());
    }

    #[test]
    fn a_migration_that_cannot_finish_keeps_using_the_old_folder() {
        use std::os::windows::fs::OpenOptionsExt;
        let base = fresh("held");
        let old = base.join("IslandDock");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("dock.json"), "[1]").unwrap();
        // Held with no sharing at all: the folder can't be renamed and the file can't be copied.
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(old.join("dock.json")).unwrap();
        assert_eq!(data_dir_in(&base), old);
        assert!(!base.join("KipShell").exists(), "no half-migrated folder that would win next time");
        drop(held);
        let dir = data_dir_in(&base);
        assert_eq!(dir, base.join("KipShell"), "tried again on the next start");
        assert_eq!(std::fs::read_to_string(dir.join("dock.json")).unwrap(), "[1]");
    }

    #[test]
    fn an_existing_kipshell_folder_wins() {
        let base = fresh("both");
        std::fs::create_dir_all(base.join("IslandDock")).unwrap();
        std::fs::write(base.join("IslandDock").join("dock.json"), "old").unwrap();
        std::fs::create_dir_all(base.join("KipShell")).unwrap();
        std::fs::write(base.join("KipShell").join("dock.json"), "new").unwrap();
        let dir = data_dir_in(&base);
        assert_eq!(std::fs::read_to_string(dir.join("dock.json")).unwrap(), "new");
        assert!(base.join("IslandDock").exists(), "never deleted when both exist");
    }
}
