//! Where Island Dock keeps its files: %APPDATA%\IslandDock.

use std::path::{Path, PathBuf};

/// `%APPDATA%\IslandDock`, created when missing.
pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    data_dir_in(&base)
}

pub fn data_dir_in(base: &Path) -> PathBuf {
    let dir = base.join("IslandDock");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_dir_in_appends_island_dock_and_creates_it() {
        let base = std::env::temp_dir().join(format!("island-core-paths-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let dir = data_dir_in(&base);
        assert_eq!(dir, base.join("IslandDock"));
        assert!(dir.is_dir());
    }
}
