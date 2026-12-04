//! Thin Win32 layer. The only crate allowed to contain `unsafe`; every block carries a `// SAFETY:` line.

pub mod bar_window;
pub mod ping;
pub mod single_instance;
pub mod taskbar;
pub mod tray_host;
pub mod canvas;
pub mod fonts;
pub mod scene;
pub mod appbar;
pub mod clock;
pub mod power;
pub mod apps;
pub mod icons;
pub mod dock_window;
pub mod tray_overflow;
pub mod window_preview;
pub mod system;
pub mod cover;
pub mod popover;
pub mod glass;
pub mod settings_window;
pub mod toast;
pub mod store;
pub mod notes_window;
pub mod search_window;
pub mod focus;
pub mod widgets;

#[cfg(test)]
mod sqlite_check {
    #[test]
    fn sqlite_opens_in_memory() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        let v: String = c.query_row("select sqlite_version()", [], |r| r.get(0)).unwrap();
        assert!(v.starts_with('3'));
    }
}
