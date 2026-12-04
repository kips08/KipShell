//! Shows desktop widgets with sample values for a few seconds, for screenshots. Positions are kept
//! in a temp dir, never in the user's settings.
//! Usage: widget_preview [music|clock|calendar|weather|reminders|all] [seconds] [lines 3-5] [colour]
//! colour: white, pink, orange, yellow, green, teal, blue, purple.
//! PREVIEW_STATE=none|searching|plain|instrumental|paused: another music state. PREVIEW_COVER=<image>: a cover.
//! PREVIEW_WEATHER=night|waiting|failed|off: another weather state. PREVIEW_TODO=empty|error: another to-do state.

use island_core::lyrics::{Found, Line};
use island_core::settings::Settings;
use island_core::todo::{Board, Priority, Repeat, Task};
use island_core::weather::Weather;
use island_core::widgets::{Kind, ALL, PALETTE};
use island_win::system::{LyricsState, Media, Snapshot, WeatherState};
use island_win::widgets;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE};

/// Made-up lines, one every 2.5 s from the start, so the highlight moves while you watch.
const LINES: [&str; 12] = [
    "Pagi datang pelan di jendela",
    "Kopi hangat dan kabar dari kota",
    "Kita berjalan tanpa peta",
    "Mengikuti lampu yang menyala",
    "",
    "Langkah kecil di jalan yang panjang sekali sampai tak terlihat ujungnya",
    "Hujan turun, kita tetap tertawa",
    "Lagu lama diputar berulang",
    "Setiap baris terasa pulang",
    "Malam tiba, bintang tak bersuara",
    "Kita tetap di sini berdua",
    "Sampai pagi datang lagi",
];

fn weather(state: &str) -> WeatherState {
    let w = |is_day| Weather {
        temp_c: 28.4,
        code: if is_day { 2 } else { 0 },
        is_day,
        place: "Jakarta".into(),
        feels_c: None,
        humidity: None,
        wind_kmh: None,
        high_c: Some(31.0),
        low_c: Some(24.0),
        updated: String::new(),
    };
    match state {
        "night" => WeatherState::Ready(w(false)),
        "waiting" => WeatherState::Waiting,
        "failed" => WeatherState::Failed(String::new()),
        "off" => WeatherState::Off,
        _ => WeatherState::Ready(w(true)),
    }
}

/// Made-up to-dos: one overdue, two due later today, two undated.
fn board(state: &str) -> Option<Arc<Board>> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let task = |i: usize, title: &str, due: Option<i64>| Task {
        id: format!("t{i}"),
        group: "g".into(),
        parent: None,
        title: title.into(),
        description: String::new(),
        due,
        priority: Priority::None,
        done_at: None,
        created_at: i as i64,
        updated_at: 0,
        deleted_at: None,
        repeat: Repeat::None,
    };
    let tasks = match state {
        "empty" => Vec::new(),
        _ => vec![
            task(0, "Kirim laporan mingguan ke tim", Some(now - 3600)),
            task(1, "Bayar listrik", Some(now + 60)),
            task(2, "Telepon Ibu", Some(now + 120)),
            task(3, "Beli kopi", None),
            task(4, "Baca bab 4", None),
        ],
    };
    Some(Arc::new(Board { tasks, ..Default::default() }))
}

fn sample(state: &str) -> Snapshot {
    let key = "Preview|Lagu Contoh|KipShell".to_string();
    let media = Media {
        key: key.clone(),
        aumid: "Spotify.exe".into(),
        app: "Spotify".into(),
        title: "Lagu Contoh untuk Widget".into(),
        artist: "Band Contoh".into(),
        playing: state != "paused",
        position: 4.0,
        duration: 200.0,
        updated: Instant::now(),
        can_prev: true,
        can_toggle: true,
        can_next: true,
        can_seek: true,
        video: false,
        cover: std::env::var("PREVIEW_COVER").ok().and_then(|p| std::fs::read(p).ok()).map(Arc::new),
    };
    let synced = state != "plain";
    let lines = LINES.iter().enumerate().map(|(i, t)| Line { at: if synced { i as f64 * 2.5 } else { -1.0 }, text: (*t).into() }).collect();
    let lyrics = match state {
        "searching" => LyricsState::Searching,
        "instrumental" => LyricsState::Instrumental,
        _ => LyricsState::Found(Arc::new(Found { lines, synced, instrumental: false })),
    };
    match state {
        "none" => Snapshot::default(),
        _ => Snapshot { media: Some(media), lyrics: (key, lyrics), ..Default::default() },
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let which = args.get(1).map_or("music", String::as_str);
    let seconds: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(8);
    let mut settings = Settings::default();
    for k in ALL {
        settings.set_widget(k, which == "all" || which == k.id());
    }
    if !ALL.iter().any(|k: &Kind| settings.widget_on(*k)) {
        eprintln!("unknown widget '{which}'");
        return;
    }
    if let Some(n) = args.get(3).and_then(|s| s.parse().ok()) {
        settings.widget_lyric_lines = n;
    }
    if let Some(c) = args.get(4).and_then(|c| PALETTE.iter().find(|p| format!("{:?}", p.0).eq_ignore_ascii_case(c))) {
        settings.widget_lyric_color = c.0;
    }
    // SAFETY: one-time DPI setup for this process.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let dir = std::env::temp_dir().join("kipshell-widget-preview");
    let _ = std::fs::create_dir_all(&dir);
    let env = |k: &str| std::env::var(k).unwrap_or_default();
    let todo = env("PREVIEW_TODO");
    let snap = Snapshot { weather: weather(&env("PREVIEW_WEATHER")), board: board(&todo), store_error: todo == "error", ..sample(&env("PREVIEW_STATE")) };
    widgets::start(&dir, &settings, &snap);
    widgets::update(&snap);
    // PREVIEW_TOP: over every window for a screenshot, without minimizing anything.
    if std::env::var("PREVIEW_TOP").is_ok() {
        widgets::raise_for_preview();
    }
    let end = Instant::now() + Duration::from_secs(seconds);
    let mut msg = MSG::default();
    while Instant::now() < end {
        // SAFETY: the standard message pump on this thread.
        unsafe {
            while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    widgets::destroy_all();
}
