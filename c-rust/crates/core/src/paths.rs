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
        if std::fs::rename(&old, &dir).is_err() && !dir.exists() && std::fs::create_dir_all(&dir).is_ok() {
            // Something in it is held open: copy the files (pins, settings, taskbar state) instead.
            for entry in std::fs::read_dir(&old).into_iter().flatten().flatten() {
                if entry.path().is_file() {
                    let _ = std::fs::copy(entry.path(), dir.join(entry.file_name()));
                }
            }
        }
    }
    let _ = std::fs::create_dir_all(&dir);
    dir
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
