//! Opens the Notes & To-do window over a sample board kept in memory (no database), for
//! screenshots. %APPDATA% points at a temp folder, so the real settings.json is never touched;
//! edits go nowhere (there is no store worker).
//! Usage: notes_preview [seconds] [task|note|empty|deleted]

use island_core::todo::{Board, Group, Kind, Note, Priority, Reminder, Task};
use island_win::notes_window;
use island_win::store::{CATATAN, TUGAS};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE};

fn id(n: u32) -> String {
    format!("{{00000000-0000-0000-0000-{n:012}}}")
}

fn sample(now: i64) -> Board {
    let group = |n: u32, kind, parent: Option<u32>, name: &str, builtin| Group { id: id(n), kind, parent: parent.map(id), name: name.into(), sort: n as i64, builtin };
    let groups = vec![
        Group { id: TUGAS.into(), ..group(0, Kind::Task, None, "Tugas", true) },
        Group { id: CATATAN.into(), ..group(0, Kind::Note, None, "Catatan", true) },
        group(10, Kind::Task, None, "Kantor", false),
        group(11, Kind::Task, None, "Rumah", false),
        group(12, Kind::Note, None, "Ide", false),
        group(13, Kind::Note, Some(12), "Proyek", false),
    ];
    let task = |n: u32, g: String, title: &str, due: Option<i64>, priority, done: bool| Task {
        id: id(n),
        group: g,
        parent: None,
        title: title.into(),
        description: String::new(),
        due,
        priority,
        done_at: done.then_some(now - 600),
        created_at: now - n as i64,
        updated_at: now,
        deleted_at: None,
        repeat: island_core::todo::Repeat::None,
    };
    let mut tasks = vec![
        Task { repeat: island_core::todo::Repeat::Weekly, description: "Ringkas angka penjualan Q4, lampirkan grafik, kirim ke Bu Rina.\nCek ulang total sebelum dikirim.".into(), ..task(100, id(10), "Kirim laporan bulanan", Some(now + 4 * 3600), Priority::High, false) },
        task(101, TUGAS.into(), "Bayar listrik", Some(now - 2 * 3600), Priority::Medium, false),
        task(102, id(11), "Beli kopi", None, Priority::None, true),
        task(103, id(11), "Servis motor", Some(now + 3 * 86_400), Priority::Low, false),
        task(104, TUGAS.into(), "Telepon dokter gigi", Some(now + 2 * 3600), Priority::None, false),
        task(105, id(10), "Rapat evaluasi", None, Priority::None, true),
    ];
    for (n, title, done) in [(200, "Draft", true), (201, "Minta data ke tim", false), (202, "Kirim", false)] {
        tasks.push(Task { parent: Some(id(100)), ..task(n, id(10), title, None, Priority::None, done) });
    }
    tasks.push(Task { deleted_at: Some(now - 3600), ..task(300, TUGAS.into(), "Tugas lama yang dihapus", None, Priority::None, false) });
    let note = |n: u32, g: String, title: &str, body: &str, pinned| Note { id: id(n), group: g, title: title.into(), body: body.into(), pinned, created_at: now - n as i64, updated_at: now - n as i64, deleted_at: None };
    let notes = vec![
        note(400, id(12), "Ide aplikasi", "Pengingat minum air\nTerhubung ke kalender\nMode fokus", true),
        note(401, CATATAN.into(), "Resep nasi goreng", "Bawang putih, kecap manis, telur, cabai.\nTumis bumbu dulu.", false),
        note(402, id(13), "Proyek rumah", "Cat ulang kamar depan", false),
    ];
    let reminders = vec![
        Reminder { id: id(500), task: id(100), offset_min: 0, fired_at: None, snoozed_until: None },
        Reminder { id: id(501), task: id(100), offset_min: 15, fired_at: None, snoozed_until: None },
    ];
    Board { groups, notes, tasks, reminders }
}

fn main() {
    let dir = std::env::temp_dir().join("kipshell-notes-preview");
    let _ = std::fs::create_dir_all(dir.join("KipShell"));
    std::env::set_var("APPDATA", &dir);
    let mut args = std::env::args().skip(1);
    let secs: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(20);
    let focus = match args.next().as_deref() {
        Some("note") => Some(id(400)),
        Some("empty") => None,
        Some("deleted") => Some(id(300)),
        _ => Some(id(100)),
    };
    // SAFETY: one-time process DPI setup.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    notes_window::snapshot(&Arc::new(sample(now)));
    notes_window::open(focus);
    let end = Instant::now() + Duration::from_secs(secs);
    let mut msg = MSG::default();
    while Instant::now() < end {
        // SAFETY: the standard message pump on this thread.
        unsafe {
            while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    notes_window::destroy();
}
