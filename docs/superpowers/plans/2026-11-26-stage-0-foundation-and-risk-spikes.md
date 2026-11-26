# Tahap 0 — Fondasi & Spike Risiko: Rencana Implementasi

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Menyiapkan workspace Rust, lalu membuktikan bahwa tiga hal paling berisiko bisa dikerjakan tanpa Windhawk:
1. menyembunyikan dan selalu mengembalikan taskbar Windows,
2. watchdog yang menjalankan ulang island saat crash atau hang,
3. menerima ikon tray tanpa injeksi.

**Architecture:** Workspace Cargo berisi crate-crate berikut:
- `island-core`: logika murni yang bisa diuji tanpa Windows UI (kebijakan restart, status taskbar, parser protokol tray).
- `island-win`: lapisan tipis Win32 dan satu-satunya tempat `unsafe`.
- `island-dock`: aplikasi utama. Di tahap ini isinya bar placeholder.
- `island-watchdog`: proses kecil pengawas.

Spike tray dibuat sebagai `examples/tray_spike.rs` di `island-win`.

**Tech Stack:**
- Rust stable dengan target `x86_64-pc-windows-gnu`
- crate `windows` (Microsoft, versi 0.6x terbaru, dikunci di Cargo.lock)
- `serde` + `serde_json`
- PowerShell untuk skrip alat bantu

**Spec:** `docs/superpowers/specs/2026-11-26-island-dock-design.md` (bagian 4, 5, 7, 9 tahap 0)

## Global Constraints

- Target Windows 11 24H2+, hanya monitor utama.
- `unsafe` **hanya** boleh ada di crate `island-win`. Setiap blok `unsafe` diberi komentar `// SAFETY:` satu baris.
- RAM working set island saat diam ≤ 60 MB. Watchdog < 5 MB.
- Data aplikasi disimpan di `%APPDATA%\IslandDock\`, log di `%APPDATA%\IslandDock\logs\`.
- Taskbar Windows **harus selalu dikembalikan** setelah island berhenti, baik karena keluar normal, crash, dimatikan paksa, logoff, maupun shutdown.
- Kebijakan watchdog:
  - hang = heartbeat > 10 s,
  - menyerah jika crash > 3× dalam 5 menit, lalu taskbar dikembalikan dan notifikasi ditampilkan.
- Syarat lulus tray: semua ikon tray aplikasi muncul dalam 2 detik, klik kiri dan klik kanan bekerja, dan flyout Windows (volume, jaringan, Action Center) tetap berfungsi.
- Island dan watchdog berjalan elevated lewat Task Scheduler ("run with highest privileges").
- Lisensi GPL-3.0.

## Review Focus

1. **Explorer di-restart** (crash atau `taskkill /f /im explorer.exe`): taskbar muncul lagi. Island harus menyembunyikannya kembali saat menerima pesan `TaskbarCreated`, dan tray host harus merebut ulang posisinya.
2. **Island dan watchdog sama-sama dimatikan paksa**: saat island atau watchdog dijalankan lagi, keduanya membaca `taskbar-state.json`. Jika di file tercatat `hidden_by_us: true`, status auto-hide asli dipulihkan dulu sebelum apa pun.
3. **Island dijalankan dua kali**: instance kedua langsung keluar dengan kode 0 dan tidak menyentuh taskbar.
4. **Logoff atau shutdown saat island berjalan**: `WM_ENDSESSION` memulihkan auto-hide asli, supaya setelah login berikutnya taskbar tidak tertinggal dalam mode auto-hide jika island gagal start.
5. **Aplikasi mengirim data tray yang terpotong atau tidak dikenal** (cbData pendek, signature salah, `dwData` bukan 1): parser mengembalikan `Err`, pesan tetap diteruskan ke Explorer, dan island tidak panik.

---

## Struktur file

```
c-rust/
├── Cargo.toml                         workspace
├── rust-toolchain.toml                stable, x86_64-pc-windows-gnu
├── crates/
│   ├── core/  (island-core)
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── paths.rs               lokasi %APPDATA%\IslandDock
│   │       ├── restart_policy.rs      keputusan watchdog
│   │       ├── taskbar_state.rs       simpan/muat status taskbar
│   │       └── tray_protocol.rs       parser WM_COPYDATA Shell_NotifyIcon + TrayStore
│   ├── win/   (island-win)
│   │   ├── Cargo.toml
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── taskbar.rs             sembunyikan/kembalikan taskbar
│   │   │   ├── single_instance.rs     mutex instance tunggal
│   │   │   ├── bar_window.rs          jendela bar placeholder + heartbeat
│   │   │   └── tray_host.rs           jendela Shell_TrayWnd milik kita
│   │   └── examples/tray_spike.rs     spike: daftar ikon tray di konsol
│   ├── island-dock/                   bin: aplikasi utama
│   │   └── src/main.rs
│   └── watchdog/  (island-watchdog)   bin: pengawas
│       └── src/main.rs
tools/
├── restore-taskbar.ps1                darurat: kembalikan taskbar
├── install-autostart.ps1              daftarkan Task Scheduler (elevated)
├── enable-pageheap.ps1                (sudah ada)
└── disable-pageheap.ps1               (sudah ada)
```

---

### Task 1: Toolchain + workspace + repo

**Files:**
- Create: `.gitignore`, `README.md`, `LICENSE` (teks GPL-3.0)
- Create: `c-rust/Cargo.toml`, `c-rust/rust-toolchain.toml`
- Create: `c-rust/crates/core/Cargo.toml`, `c-rust/crates/core/src/lib.rs`
- Create: `c-rust/crates/win/Cargo.toml`, `c-rust/crates/win/src/lib.rs`
- Create: `c-rust/crates/island-dock/Cargo.toml`, `src/main.rs`
- Create: `c-rust/crates/watchdog/Cargo.toml`, `src/main.rs`

**Interfaces:**
- Produces: nama crate `island-core`, `island-win`, `island-dock`, `island-watchdog`. Biner yang dihasilkan: `island-dock.exe`, `island-watchdog.exe`.

- [ ] **Step 1: Pasang rustup (perlu izin pengguna, mengunduh dari rustup.rs)**

Run: `winget install --id Rustlang.Rustup -e`, lalu `rustup toolchain install stable-x86_64-pc-windows-gnu` dan `rustup default stable-x86_64-pc-windows-gnu`
Expected: `cargo --version` dan `rustc --version` mencetak versi.

- [ ] **Step 2: `git init`, `.gitignore` (`target/`, `*.log`), `LICENSE` GPL-3.0, README singkat (tujuan + cara build)**

- [ ] **Step 3: Buat workspace**
  - `rust-toolchain.toml` berisi `channel = "stable"` dan `targets = ["x86_64-pc-windows-gnu"]`.
  - Workspace `resolver = "2"`, `members = ["crates/*"]`.
  - `[profile.release]` diisi `opt-level = "s"`, `lto = true`, `codegen-units = 1`, `panic = "unwind"`. `unwind` dipertahankan agar `catch_unwind` bekerja.
  - `island-win` bergantung pada `windows` dengan fitur yang dibutuhkan task berikutnya: `Win32_Foundation`, `Win32_UI_WindowsAndMessaging`, `Win32_UI_Shell`, `Win32_System_Threading`, `Win32_Graphics_Gdi`, `Win32_System_DataExchange`, `Win32_System_LibraryLoader`.
  - Kedua biner memakai `#![windows_subsystem = "windows"]`.

- [ ] **Step 4: Build**

Run: `cargo build --release` (dari `c-rust/`)
Expected: sukses, dan `target/release/island-dock.exe` serta `island-watchdog.exe` terbentuk.

- [ ] **Step 5: Commit** — `chore: scaffold rust workspace`

---

### Task 2: Status taskbar yang tahan crash

**Files:**
- Create: `c-rust/crates/core/src/paths.rs`, `c-rust/crates/core/src/taskbar_state.rs`
- Create: `c-rust/crates/win/src/taskbar.rs`, `c-rust/crates/win/examples/taskbar_toggle.rs`
- Create: `tools/restore-taskbar.ps1`

**Interfaces:**
- Produces (core):
  - `paths::data_dir() -> PathBuf`: `%APPDATA%\IslandDock`, dibuat jika belum ada.
  - `paths::data_dir_in(base: &Path) -> PathBuf`: versi yang bisa diuji.
  - `TaskbarState { was_autohide: bool, hidden_by_us: bool }` dengan derive `Serialize, Deserialize, Default, PartialEq, Debug`.
  - `TaskbarState::load(path: &Path) -> TaskbarState`: file hilang atau rusak → `Default`.
  - `TaskbarState::save(&self, path: &Path) -> io::Result<()>`: ditulis atomik (tulis ke `.tmp` lalu rename).
  - `TaskbarState::file(dir: &Path) -> PathBuf`: `dir.join("taskbar-state.json")`.
- Produces (win):
  - `taskbar::hide(state_file: &Path) -> windows::core::Result<()>`
  - `taskbar::restore(state_file: &Path) -> windows::core::Result<()>`
  - `taskbar::recover_if_needed(state_file: &Path)`: dipanggil di awal oleh island dan watchdog.

- [ ] **Step 1: Tulis test core yang gagal** (`taskbar_state.rs`, `#[cfg(test)]`, memakai direktori sementara di `std::env::temp_dir()` dengan nama unik)

```rust
#[test] fn load_missing_file_is_default() { assert_eq!(TaskbarState::load(&tmp("missing")), TaskbarState::default()); }
#[test] fn load_corrupt_file_is_default() { /* tulis "{not json" */ assert_eq!(TaskbarState::load(&p), TaskbarState::default()); }
#[test] fn save_then_load_roundtrip() { let s = TaskbarState { was_autohide: true, hidden_by_us: true }; s.save(&p).unwrap(); assert_eq!(TaskbarState::load(&p), s); }
#[test] fn save_leaves_no_tmp_file() { s.save(&p).unwrap(); assert!(!p.with_extension("json.tmp").exists()); }
```

- [ ] **Step 2: Jalankan dan pastikan gagal** — `cargo test -p island-core taskbar_state` → FAIL (belum ada implementasi)

- [ ] **Step 3: Implementasi `paths.rs` dan `taskbar_state.rs`**

- [ ] **Step 4: Jalankan dan pastikan lulus** — `cargo test -p island-core` → PASS

- [ ] **Step 5: Implementasi `taskbar.rs`**

`hide`:
1. Baca status auto-hide asli via `SHAppBarMessage(ABM_GETSTATE)`.
2. Simpan `TaskbarState { was_autohide, hidden_by_us: true }` **lebih dulu**.
3. Set `ABM_SETSTATE` ke `ABS_AUTOHIDE`.
4. `ShowWindow(SW_HIDE)` untuk `Shell_TrayWnd` dan semua `Shell_SecondaryTrayWnd`.

`restore`:
1. `ShowWindow(SW_SHOWNA)` untuk semua jendela taskbar.
2. Set `ABM_SETSTATE` ke nilai `was_autohide`.
3. Simpan `hidden_by_us: false`.

`recover_if_needed`: jika file berisi `hidden_by_us: true`, panggil `restore`.

- [ ] **Step 6: Tulis `tools/restore-taskbar.ps1`**

Skrip ini melakukan hal yang sama dengan `restore` lewat P/Invoke `SHAppBarMessage` + `ShowWindow` (pakai `Add-Type`). Nilai auto-hide dibaca dari `%APPDATA%\IslandDock\taskbar-state.json`. Jika file tidak ada, default-nya auto-hide **mati**.

- [ ] **Step 7: Verifikasi manual**

Jalankan example kecil `cargo run -p island-win --example taskbar_toggle` (buat di `crates/win/examples/taskbar_toggle.rs`: hide → tunggu 5 s → restore).
Expected:
- Taskbar hilang selama 5 detik lalu kembali.
- Pengaturan auto-hide Windows sama seperti sebelumnya.
- Jika proses dimatikan di tengah (Ctrl+C), `tools/restore-taskbar.ps1` mengembalikannya.

- [ ] **Step 8: Commit** — `feat: crash-safe taskbar hide/restore`

---

### Task 3: Bar placeholder, instance tunggal, dan keluar dengan bersih

**Files:**
- Create: `c-rust/crates/win/src/single_instance.rs`, `c-rust/crates/win/src/bar_window.rs`
- Modify: `c-rust/crates/island-dock/src/main.rs`

**Interfaces:**
- Consumes: `taskbar::{hide, restore, recover_if_needed}`, `TaskbarState::file`, `paths::data_dir`
- Produces:
  - `single_instance::acquire(name: &str) -> Option<InstanceGuard>`. `None` berarti sudah ada instance lain. Nama mutex: `Global\IslandDock.Island`.
  - Kelas jendela bar: `"IslandDockBar"`. Watchdog memakai nama ini untuk cek heartbeat.
  - `bar_window::run(on_taskbar_created: impl FnMut()) -> i32`: loop pesan. Return value menjadi exit code.

- [ ] **Step 1: Implementasi `single_instance.rs`** (`CreateMutexW` + cek `ERROR_ALREADY_EXISTS`)

- [ ] **Step 2: Implementasi `bar_window.rs`**
  - Jendela popup topmost `WS_EX_TOOLWINDOW | WS_EX_TOPMOST`, setinggi 32 px di tepi atas monitor utama, berwarna gelap, bertuliskan teks GDI "Island Dock".
  - Daftarkan pesan `RegisterWindowMessageW("TaskbarCreated")`, dan panggil `on_taskbar_created` saat pesan itu datang.
  - Tangani `WM_ENDSESSION` (wParam TRUE) dengan memanggil `taskbar::restore`.
  - Tangani `WM_CLOSE` dengan `DestroyWindow` dan `PostQuitMessage(0)`.

- [ ] **Step 3: Rangkai `island-dock/main.rs`**
  1. `acquire` instance; kalau gagal → exit 0.
  2. `recover_if_needed`
  3. `hide`
  4. `run(|| hide(...))` (sembunyikan ulang setiap kali Explorer restart)
  5. `restore`
  6. Exit dengan kode dari `run`.

  Seluruh isi `main` dibungkus `std::panic::catch_unwind`. Jika panik, panggil `restore` lalu exit dengan kode 101.

- [ ] **Step 4: Verifikasi manual** (Review Focus 1, 3, 4)

Run: `target/release/island-dock.exe`
Expected:
- Bar placeholder muncul dan taskbar hilang.
- Menjalankan exe kedua tidak mengubah apa pun.
- `taskkill /f /im explorer.exe` lalu `start explorer`: taskbar hilang lagi dalam ±2 s.
- Menutup bar (Alt+F4) mengembalikan taskbar.

- [ ] **Step 5: Commit** — `feat: placeholder bar with single instance and clean exit`

---

### Task 4: Watchdog

**Files:**
- Create: `c-rust/crates/core/src/restart_policy.rs`
- Modify: `c-rust/crates/watchdog/src/main.rs`
- Create: `tools/install-autostart.ps1`

**Interfaces:**
- Consumes: `taskbar::{restore, recover_if_needed}`, kelas jendela `"IslandDockBar"`
- Produces (core):
  - `enum ExitKind { Clean, Crash, Hang }`
  - `enum Decision { Restart, GiveUp, Stop }`
  - `RestartPolicy::new(max_crashes: u32, window: Duration) -> Self`
  - `RestartPolicy::on_exit(&mut self, now: Instant, kind: ExitKind) -> Decision`
  - Konstanta: `HANG_TIMEOUT = 10 s`, `MAX_CRASHES = 3`, `CRASH_WINDOW = 5 min`, `PING_INTERVAL = 2 s`

- [ ] **Step 1: Tulis test core yang gagal**

```rust
#[test] fn clean_exit_stops() { assert_eq!(p().on_exit(t0, ExitKind::Clean), Decision::Stop); }
#[test] fn three_crashes_restart() { for i in 0..3 { assert_eq!(p().on_exit(t0 + secs(i*10), Crash), Restart) } } // satu policy yang sama
#[test] fn fourth_crash_within_window_gives_up() { /* 4 crash dalam 5 menit */ assert_eq!(last, Decision::GiveUp); }
#[test] fn old_crashes_expire() { /* 3 crash di t0..t0+20s, lalu crash ke-4 di t0+6min */ assert_eq!(last, Decision::Restart); }
#[test] fn hang_counts_as_crash() { /* 4 Hang dalam window */ assert_eq!(last, Decision::GiveUp); }
```

- [ ] **Step 2: Jalankan dan pastikan gagal** — `cargo test -p island-core restart_policy` → FAIL

- [ ] **Step 3: Implementasi `restart_policy.rs`** (`VecDeque<Instant>` berisi waktu crash; buang entri yang lebih tua dari `window`; `GiveUp` jika jumlahnya > `max_crashes`)

- [ ] **Step 4: Jalankan dan pastikan lulus** — `cargo test -p island-core` → PASS

- [ ] **Step 5: Implementasi `watchdog/main.rs`**
  - Instance tunggal dengan mutex `Global\IslandDock.Watchdog`.
  - `recover_if_needed`, lalu jalankan `island-dock.exe` dari folder yang sama (`CreateProcessW`).
  - Loop setiap `PING_INTERVAL`:
    - Jika proses sudah keluar: exit code 0 → `Clean`, selain itu → `Crash`.
    - Jika belum: `FindWindowW("IslandDockBar")` lalu `SendMessageTimeoutW(WM_NULL, SMTO_ABORTIFHUNG, 2000)`. Gagal terus selama ≥ `HANG_TIMEOUT` → `TerminateProcess` dan anggap `Hang`.
  - Setiap kali island berhenti: panggil `taskbar::restore` lebih dulu, baru minta keputusan dari policy.
    - `Restart` → jalankan lagi.
    - `GiveUp` → tampilkan `MessageBoxW` "Island Dock berhenti karena crash berulang. Taskbar Windows dikembalikan." lalu exit.
    - `Stop` → exit.
  - Catat kejadian di `logs/watchdog.log`.

- [ ] **Step 6: Tulis `tools/install-autostart.ps1`**

Daftarkan task `IslandDock` dengan `Register-ScheduledTask`:
- trigger `-AtLogOn` untuk user saat ini,
- `-RunLevel Highest`,
- aksi menjalankan `island-watchdog.exe` (path dari parameter `-ExePath`),
- tanpa batas waktu eksekusi.

Sediakan juga `-Uninstall`.

- [ ] **Step 7: Verifikasi manual** (Review Focus 2)

Jalankan `island-watchdog.exe`, lalu cek:
- `taskkill /f /im island-dock.exe` → bar kembali dalam ≤ 3 s.
- Ulangi 4× dengan cepat → muncul pesan "menyerah" dan taskbar kembali.
- `taskkill /f /im island-watchdog.exe` lalu `taskkill /f /im island-dock.exe` → taskbar masih tersembunyi. Jalankan `island-dock.exe` → taskbar dipulihkan dulu, lalu disembunyikan lagi oleh island. Jalankan `tools/restore-taskbar.ps1` → taskbar kembali.

- [ ] **Step 8: Commit** — `feat: watchdog with restart policy and autostart script`

---

### Task 5: Spike tray host

**Files:**
- Create: `c-rust/crates/core/src/tray_protocol.rs`
- Create: `c-rust/crates/win/src/tray_host.rs`, `c-rust/crates/win/examples/tray_spike.rs`
- Create: `docs/spikes/2026-11-tray-host.md` (hasil spike: lulus atau gagal + catatan)

**Interfaces:**
- Produces (core):
  - `enum TrayCommand { Add, Modify, Delete, SetFocus, SetVersion }` (NIM_ADD=0 … NIM_SETVERSION=4)
  - `struct TrayIconData { hwnd: u32, uid: u32, flags: u32, callback_message: u32, hicon: u32, tip: String, state: u32, state_mask: u32, version: u32, guid: Option<[u8; 16]> }`
  - `struct TrayMessage { command: TrayCommand, data: TrayIconData }`
  - `enum ParseError { NotTrayMessage, TooShort, BadSignature, UnknownCommand(u32) }`
  - `parse_copydata(dw_data: usize, bytes: &[u8]) -> Result<TrayMessage, ParseError>`
  - `struct TrayStore` dengan method `apply(&mut self, msg: &TrayMessage)` dan `icons(&self) -> &[TrayIconData]`. Kunci identitas ikon: `guid` jika ada (flag `NIF_GUID` = 0x20), selain itu `(hwnd, uid)`.
- Produces (win):
  - `tray_host::start(on_change: impl FnMut(&TrayStore) + 'static) -> windows::core::Result<TrayHost>`
  - `TrayHost::reassert(&self)`: dipanggil saat `TaskbarCreated` dan setiap 5 s.

Tata letak byte yang dikirim `Shell_NotifyIcon` lewat `WM_COPYDATA` (`dwData == 1`). Semua field little-endian. Handle selalu 32-bit, juga di Windows 64-bit:

```
off  size  field
0    4     dwSignature   = 0x34753423
4    4     dwMessage     (NIM_*)
8    4     cbSize
12   4     hWnd
16   4     uID
20   4     uFlags        (NIF_MESSAGE=1, NIF_ICON=2, NIF_TIP=4, NIF_STATE=8, NIF_INFO=0x10, NIF_GUID=0x20)
24   4     uCallbackMessage
28   4     hIcon
32   256   szTip         [u16; 128]
288  4     dwState
292  4     dwStateMask
296  512   szInfo        [u16; 256]
808  4     uTimeout/uVersion
812  128   szInfoTitle   [u16; 64]
940  4     dwInfoFlags
944  16    guidItem
960  4     hBalloonIcon
```

Byte minimal yang diterima adalah 32 (sampai `hIcon`). Field setelah itu hanya dibaca jika byte-nya ada dan flag-nya diset.

- [ ] **Step 1: Tulis test core yang gagal** (buat helper `fn build(msg: u32, flags: u32, hwnd: u32, uid: u32, tip: &str, guid: Option<[u8;16]>) -> Vec<u8>` di modul test, yang menyusun byte sesuai tabel di atas)

```rust
#[test] fn rejects_other_dwdata() { assert_eq!(parse_copydata(2, &build(0,0,1,1,"",None)), Err(ParseError::NotTrayMessage)); }
#[test] fn rejects_short() { assert_eq!(parse_copydata(1, &[0u8; 20]), Err(ParseError::TooShort)); }
#[test] fn rejects_bad_signature() { let mut b = build(0,0,1,1,"",None); b[0] = 0; assert_eq!(parse_copydata(1,&b), Err(ParseError::BadSignature)); }
#[test] fn rejects_unknown_command() { assert_eq!(parse_copydata(1,&build(9,0,1,1,"",None)), Err(ParseError::UnknownCommand(9))); }
#[test] fn parses_add_with_tip() { let m = parse_copydata(1,&build(0, 1|2|4, 0x1234, 7, "Volume", None)).unwrap(); assert_eq!(m.command, TrayCommand::Add); assert_eq!(m.data.tip, "Volume"); assert_eq!((m.data.hwnd, m.data.uid), (0x1234, 7)); }
#[test] fn tip_ignored_without_nif_tip() { assert_eq!(parse_copydata(1,&build(0, 1, 1, 1, "x", None)).unwrap().data.tip, ""); }
#[test] fn store_add_modify_delete() { /* Add → 1 ikon; Modify tip → tip berubah, tetap 1; Delete → 0 */ }
#[test] fn store_keys_by_guid_when_present() { /* dua Add dengan guid sama tapi hwnd beda → 1 ikon */ }
```

- [ ] **Step 2: Jalankan dan pastikan gagal** — `cargo test -p island-core tray_protocol` → FAIL

- [ ] **Step 3: Implementasi `tray_protocol.rs`** (string tip dipotong di null pertama, `String::from_utf16_lossy`)

- [ ] **Step 4: Jalankan dan pastikan lulus** — `cargo test -p island-core` → PASS

- [ ] **Step 5: Implementasi `tray_host.rs`**
  - Daftarkan kelas jendela `"Shell_TrayWnd"`, lalu buat jendela 0×0 dengan `WS_EX_TOPMOST | WS_EX_TOOLWINDOW` supaya `FindWindow("Shell_TrayWnd")` milik aplikasi lain menemukan jendela kita lebih dulu.
  - Di `WM_COPYDATA`:
    1. `parse_copydata` → `store.apply` → `on_change`, hanya jika berhasil diparse.
    2. **Selalu** teruskan pesan yang sama ke `Shell_TrayWnd` milik Explorer (cari dengan `FindWindowExW` sambil melewati hwnd kita) memakai `SendMessageTimeoutW(…, SMTO_ABORTIFHUNG, 1000)`.
    3. Kembalikan hasil dari Explorer. Jika Explorer tidak menjawab, kembalikan TRUE untuk `NIM_ADD`/`NIM_MODIFY`.
  - Setelah jendela dibuat: `PostMessageW(HWND_BROADCAST, TaskbarCreated)` agar aplikasi yang sudah berjalan mendaftarkan ulang ikonnya.
  - `reassert`: `SetWindowPos(HWND_TOPMOST, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)`.

- [ ] **Step 6: Implementasi `examples/tray_spike.rs`**
  - Jalankan `tray_host::start`. Setiap kali ada perubahan, cetak ke konsol daftar ikon (`hwnd`, `uid`, `tip`) beserta waktu sejak start.
  - Ketik `c <index>` → kirim `callback_message` dengan `WM_LBUTTONUP`. Ketik `r <index>` → kirim `WM_RBUTTONUP` atau `WM_CONTEXTMENU`, sesuai `version` (4 = gaya baru: `lParam` = event | uID << 16, `wParam` = koordinat). Sebelum mengirim, panggil `AllowSetForegroundWindow(ASFW_ANY)`.

- [ ] **Step 7: Verifikasi manual terhadap syarat lulus spec**

Run: `cargo run -p island-win --example tray_spike` (sebagai admin)

Expected (ini syarat lulus):
- Dalam 2 detik, semua ikon aplikasi yang terlihat di tray Windows tercetak.
- Perintah `c` dan `r` membuka jendela atau menu aplikasi yang benar.
- Klik ikon volume, jaringan, dan Action Center di taskbar Windows asli (taskbar tidak disembunyikan di spike ini): flyout tetap muncul dan berfungsi.
- Buka atau tutup sebuah aplikasi tray (misalnya Spotify): ikonnya bertambah atau hilang.
- `taskkill /f /im explorer.exe` + `start explorer`: daftar terisi ulang.

- [ ] **Step 8: Catat hasilnya di `docs/spikes/2026-11-tray-host.md`**

Catat lulus atau gagal per butir, jumlah ikon yang terlihat dibanding di Explorer, dan masalah yang ditemukan. **Jika gagal, hentikan tahap ini dan laporkan ke pengguna** sebelum memilih fallback (spec bagian 5).

- [ ] **Step 9: Commit** — `spike: tray host without injection`

---

### Task 6: Uji RAM dan ringkasan tahap

**Files:**
- Create: `docs/spikes/2026-11-stage-0-results.md`

- [ ] **Step 1: Ukur RAM**

Jalankan watchdog yang menjalankan island selama 10 menit, lalu cek:
`Get-Process island-dock,island-watchdog | Select Name, @{n='WS_MB';e={[int]($_.WorkingSet64/1MB)}}`
Expected: island ≤ 60 MB, watchdog < 5 MB.

- [ ] **Step 2: Tulis ringkasan**

Isi ringkasan: hasil Task 2–5, angka RAM, dan keputusan lanjut ke Tahap 1 atau fallback tray.

- [ ] **Step 3: Commit** — `docs: stage 0 results`
