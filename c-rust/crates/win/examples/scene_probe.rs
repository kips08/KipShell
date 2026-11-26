//! Prints the scene and the focused app every 500 ms for 20 s (TRAY_SPIKE_LOG-style file in SCENE_LOG if set).

use island_win::scene;
use windows::Win32::UI::HiDpi::{GetDpiForSystem, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};

fn main() {
    // SAFETY: one-time process DPI setup, then a plain query.
    let scale = unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        GetDpiForSystem() as f32 / 96.0
    };
    let bar_height = (28.0 * scale).round() as i32;
    let log = std::env::var_os("SCENE_LOG");
    let mut last = String::new();
    for i in 0..40 {
        let line = format!("{:?} | {:?}", scene::read(bar_height), scene::focused());
        if line != last {
            let out = format!("{:>5.1}s {line}", i as f32 / 2.0);
            println!("{out}");
            if let Some(path) = &log {
                use std::io::Write;
                if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                    let _ = writeln!(f, "{out}");
                }
            }
            last = line;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}
