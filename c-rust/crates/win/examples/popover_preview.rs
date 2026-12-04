//! Opens one popover page under a fake bar item with sample values, for screenshots.
//! Usage: popover_preview [control|battery|usage|weather|calendar|notifications|todo|todo-error|notes|notes-error|media|lyrics|menu|search] [seconds] [glass]
//! PREVIEW_OFFSCREEN=1: the popover opens off-screen and never takes the focus (capture it with PrintWindow).
//! search: the Alt+Space panel; PREVIEW_QUERY types into it (and into the to-do page's quick add).
//! PREVIEW_EMPTY=1: no notifications and no to-dos (the empty states). PREVIEW_MEDIA=1|<image>: a song plays.

use island_core::weather::Weather;
use island_win::popover::{self, PageId};
use island_win::system::{Command, Notice, Snapshot, WeatherState, Wifi};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, GetSystemMetrics, PeekMessageW, TranslateMessage, MSG, PM_REMOVE, SM_CXSCREEN};

/// Three overdue, three due later today, three undated (eight show) and one in three days.
fn sample_board(now: i64) -> island_core::todo::Board {
    use island_core::todo::{Board, Priority, Task};
    let tasks = [
        ("Kirim laporan bulanan ke atasan sebelum rapat evaluasi", Some(now - 26 * 3600)),
        ("Bayar tagihan listrik", Some(now - 3 * 3600)),
        ("Telepon dokter gigi", Some(now - 20 * 60)),
        ("Rapat tim desain", Some(now + 30 * 60)),
        ("Jemput anak sekolah", Some(now + 60 * 60)),
        ("Review pull request teman", Some(now + 90 * 60)),
        ("Beli susu dan roti", None),
        ("Baca bab 3 buku Rust yang dipinjam dari perpustakaan kota", None),
        ("Cuci mobil", None),
        ("Presentasi ke klien", Some(now + 3 * 86_400)),
    ];
    let tasks = tasks
        .iter()
        .enumerate()
        .map(|(i, (title, due))| Task {
            id: format!("{{00000000-0000-0000-0000-{i:012}}}"),
            group: island_win::store::TUGAS.into(),
            parent: None,
            title: (*title).into(),
            description: String::new(),
            due: *due,
            priority: Priority::None,
            done_at: None,
            created_at: now - i as i64,
            updated_at: now,
            deleted_at: None,
            repeat: island_core::todo::Repeat::None,
        })
        .collect();
    let notes = [
        ("Ide desain dock", "Ikon lebih besar saat hover, garis pemisah tipis sebelum Tong Sampah", true),
        ("Resep nasi goreng", "Bawang merah, bawang putih, kecap manis, telur, cabai rawit secukupnya", true),
        ("", "Catatan tanpa judul yang disematkan", true),
        ("Daftar belanja", "Tidak disematkan, jadi tidak tampil", false),
    ];
    let notes = notes
        .iter()
        .enumerate()
        .map(|(i, (title, body, pinned))| island_core::todo::Note {
            id: format!("{{10000000-0000-0000-0000-{i:012}}}"),
            group: island_win::store::CATATAN.into(),
            title: (*title).into(),
            body: (*body).into(),
            pinned: *pinned,
            created_at: now - i as i64,
            updated_at: now - i as i64,
            deleted_at: None,
        })
        .collect();
    Board { tasks, notes, ..Board::default() }
}

fn sample() -> Snapshot {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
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
        dnd: Some(true),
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
        notices: Some(vec![
            Notice { id: 1, app: "Pesan".into(), aumid: String::new(), title: "Contoh pengirim".into(), body: "Ini contoh isi notifikasi yang cukup panjang untuk terpotong".into(), time: now - 120 },
            Notice { id: 2, app: "Kalender".into(), aumid: String::new(), title: "Rapat mingguan".into(), body: "Mulai 15 menit lagi".into(), time: now - 3 * 3600 },
        ]),
        board: Some(std::sync::Arc::new(sample_board(now))),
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
        Some("calendar") => PageId::Calendar,
        Some("notifications") => PageId::Notifications,
        Some("todo" | "todo-error") => PageId::Todo,
        Some("notes" | "notes-error") => PageId::Notes,
        Some("menu") => PageId::Menu,
        Some("media") => PageId::Media(popover::MediaView::Player),
        Some("lyrics") => PageId::Media(popover::MediaView::Lyrics),
        _ => PageId::Control,
    };
    let seconds: u64 = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(4);
    let glass = std::env::args().nth(3).as_deref() == Some("glass");
    island_win::glass::set_enabled(glass);
    // SAFETY: one-time DPI setup; reads the screen width.
    let width = unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        GetSystemMetrics(SM_CXSCREEN) as f32
    };
    let scale = width / 1536.0;
    let mut slot = (width - 200.0, 4.0, width - 170.0, 30.0);
    let mut screen = (0.0, width);
    if std::env::var("PREVIEW_OFFSCREEN").is_ok() {
        (slot, screen) = ((-3990.0, 4.0, -3970.0, 30.0), (-4000.0, -2000.0));
        extern "system" fn no_activation(code: i32, wp: windows::Win32::Foundation::WPARAM, lp: windows::Win32::Foundation::LPARAM) -> windows::Win32::Foundation::LRESULT {
            use windows::Win32::UI::WindowsAndMessaging::{CallNextHookEx, HCBT_ACTIVATE, HHOOK};
            if code == HCBT_ACTIVATE as i32 {
                return windows::Win32::Foundation::LRESULT(1);
            }
            // SAFETY: passes the event on unchanged.
            unsafe { CallNextHookEx(HHOOK::default(), code, wp, lp) }
        }
        // SAFETY: a CBT hook on this thread only that refuses activation, so the popover's
        // SetForegroundWindow can't take the focus from whatever the user is doing.
        let _ = unsafe {
            windows::Win32::UI::WindowsAndMessaging::SetWindowsHookExW(
                windows::Win32::UI::WindowsAndMessaging::WH_CBT,
                Some(no_activation),
                None,
                windows::Win32::System::Threading::GetCurrentThreadId(),
            )
        };
    }
    // Glass: bright stripes behind the popover, so the blur shows in screenshots.
    let mut stripes = island_win::canvas::Canvas::new().unwrap();
    if glass {
        use island_core::bar::Rgb;
        use windows::core::w;
        use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DefWindowProcW, RegisterClassW, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE};
        extern "system" fn proc_(h: HWND, m: u32, wp: windows::Win32::Foundation::WPARAM, lp: windows::Win32::Foundation::LPARAM) -> windows::Win32::Foundation::LRESULT {
            // SAFETY: default handling.
            unsafe { DefWindowProcW(h, m, wp, lp) }
        }
        // SAFETY: a plain layered window for the background.
        let hwnd = unsafe {
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc_), lpszClassName: w!("PreviewStripes"), ..Default::default() });
            CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW, w!("PreviewStripes"), w!(""), WS_POPUP | WS_VISIBLE, 0, 0, 1, 1, HWND::default(), None, None, None).unwrap()
        };
        let (sw, sh) = (700, 700);
        stripes.begin(sw, sh, 1.0).unwrap();
        // PREVIEW_BACKDROP=bright|dark: a solid page instead, to check the glass dim adapts.
        match std::env::var("PREVIEW_BACKDROP").as_deref() {
            Ok("bright") => stripes.fill((0.0, 0.0, sw as f32, sh as f32), Rgb(245, 245, 240), 1.0),
            Ok("dark") => stripes.fill((0.0, 0.0, sw as f32, sh as f32), Rgb(20, 22, 30), 1.0),
            _ => {
                for i in 0..18 {
                    let rgb = [Rgb(255, 60, 60), Rgb(60, 200, 90), Rgb(60, 120, 255), Rgb(255, 220, 40)][i % 4];
                    stripes.fill((i as f32 * 40.0, 0.0, i as f32 * 40.0 + 20.0, sh as f32), rgb, 1.0);
                }
            }
        }
        stripes.present(hwnd, width as i32 - sw, 0, 1.0).unwrap();
    }
    let mut snap = sample();
    // PREVIEW_MEDIA: a song playing, for Now Playing; a path to an image file is its cover.
    let media_page = matches!(std::env::args().nth(1).as_deref(), Some("media" | "lyrics"));
    if let Some(cover) = std::env::var("PREVIEW_MEDIA").ok().or(media_page.then(String::new)) {
        // SAFETY: COM on this thread for the WIC cover decode, as the bar thread has it.
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED) };
        snap.media = Some(island_win::system::Media {
            key: "a|b|c".into(), aumid: "Spotify.exe".into(), app: "Spotify".into(), title: "Sampai Jadi Debu".into(), artist: "Banda Neira".into(),
            playing: true, position: 30.0, duration: 240.0, updated: std::time::Instant::now(), can_prev: true, can_toggle: true, can_next: true,
            can_seek: true, video: false, cover: std::fs::read(cover).ok().map(std::sync::Arc::new),
        });
        let lines = ["Kopi hangat dan kabar dari kota", "Kita berjalan tanpa peta", "Langkah kecil di jalan yang panjang", "Mengikuti lampu yang menyala", "", "Pulang saat senja tiba", "Membawa cerita yang sama", "Esok kita mulai lagi"]
            .iter()
            .enumerate()
            .map(|(i, t)| island_core::lyrics::Line { at: 24.0 + i as f64 * 3.0, text: (*t).into() })
            .collect();
        let found = island_core::lyrics::Found { lines, synced: true, instrumental: false };
        snap.lyrics = ("a|b|c".into(), island_win::system::LyricsState::Found(std::sync::Arc::new(found)));
    }
    // PREVIEW_EMPTY: no notifications and no to-dos, for the empty states.
    if std::env::var("PREVIEW_EMPTY").is_ok() {
        (snap.notices, snap.board) = (Some(Vec::new()), Some(std::sync::Arc::default()));
    }
    if std::env::args().nth(1).as_deref() == Some("todo-error") || std::env::args().nth(1).as_deref() == Some("notes-error") {
        (snap.board, snap.store_error) = (None, true);
    }
    // PREVIEW_FOCUS: a Fokus session running (its Control Center module and countdown).
    if std::env::var("PREVIEW_FOCUS").is_ok() {
        island_win::focus::toggle(None, ignore);
    }
    let search = std::env::args().nth(1).as_deref() == Some("search");
    if search {
        // SAFETY: COM on this thread for the app icons, as the bar thread has it.
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED) };
        island_win::search_window::toggle(snap);
        if let Ok(q) = std::env::var("PREVIEW_QUERY") {
            island_win::search_window::type_text(&q);
        }
    } else {
        popover::toggle(page, slot, 36.0, screen, scale, snap, ignore, closed);
        if let Ok(q) = std::env::var("PREVIEW_QUERY") {
            use windows::core::w;
            use windows::Win32::Foundation::{LPARAM, WPARAM};
            use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_CHAR};
            // SAFETY: posts characters to our own popover window, found by its class.
            unsafe {
                if let Ok(h) = FindWindowW(w!("KipShellPopover"), None) {
                    for c in q.encode_utf16() {
                        let _ = PostMessageW(h, WM_CHAR, WPARAM(c as usize), LPARAM(0));
                    }
                }
            }
        }
    }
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
    island_win::search_window::destroy();
}
