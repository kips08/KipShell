//! Opens one popover page under a fake bar item with sample values, for screenshots.
//! Usage: popover_preview [control|battery|usage|weather] [seconds]

use island_core::weather::Weather;
use island_win::popover::{self, PageId};
use island_win::system::{Command, Snapshot, WeatherState, Wifi};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, GetSystemMetrics, PeekMessageW, TranslateMessage, MSG, PM_REMOVE, SM_CXSCREEN};

fn sample() -> Snapshot {
    let history: Vec<f32> = (0..60).map(|i| 0.2 + 0.15 * ((i as f32) / 6.0).sin().abs()).collect();
    Snapshot {
        battery: Some((76, false)),
        cpu: Some(0.23),
        ram: Some(0.61),
        cpu_history: history.clone(),
        ram_history: history,
        volume: Some((0.45, false)),
        outputs: vec![("a".into(), "Speakers (Realtek Audio)".into(), true), ("b".into(), "Headphones".into(), false)],
        wifi: Some(Wifi { on: true, connected: true, ssid: "Rumah".into(), signal: 80 }),
        bluetooth: Some(false),
        brightness: Some(60),
        weather: WeatherState::Ready(Weather {
            temp_c: 27.4,
            code: 2,
            is_day: true,
            place: "Bandung".into(),
            feels_c: None,
            humidity: None,
            wind_kmh: None,
            high_c: None,
            low_c: None,
            updated: "10.00".into(),
        }),
        ..Snapshot::default()
    }
}

fn ignore(_: Command) {}
fn closed() {}

fn main() {
    let page = match std::env::args().nth(1).as_deref() {
        Some("battery") => PageId::Battery,
        Some("usage") => PageId::Usage,
        Some("weather") => PageId::Weather,
        _ => PageId::Control,
    };
    let seconds: u64 = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(4);
    // SAFETY: one-time DPI setup; reads the screen width.
    let width = unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        GetSystemMetrics(SM_CXSCREEN) as f32
    };
    let scale = width / 1536.0;
    let slot = (width - 200.0, 4.0, width - 170.0, 30.0);
    popover::toggle(page, slot, 36.0, (0.0, width), scale, sample(), ignore, closed);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
    let mut msg = MSG::default();
    while std::time::Instant::now() < end {
        // SAFETY: the standard message pump on this thread.
        unsafe {
            while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    popover::destroy();
}
