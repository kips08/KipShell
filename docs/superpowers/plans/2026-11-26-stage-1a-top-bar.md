# Tahap 1A — Bar Atas: Rencana Implementasi

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Bar placeholder diganti dengan bar atas sungguhan:
- transparan saat tidak ada jendela yang di-maximize,
- sembunyi saat ada jendela yang di-maximize, lalu muncul dengan warna jendela itu saat mouse ke tepi atas,
- berisi logo Windows dengan menu, nama dan judul aplikasi aktif, serta jam.

**Pembagian Tahap 1 (keputusan rencana ini):** spec tahap 1 berisi dua subsistem terpisah. Karena itu dibagi dua:
- **1A (rencana ini):** bar atas. Taskbar Windows **tetap terlihat**, sehingga tahap ini bisa dipakai sendiri tanpa dock.
- **1B (rencana berikutnya):** dock dan tray di bar. Baru di tahap itu taskbar disembunyikan. Tray ikut 1B karena tray di bar baru berguna setelah taskbar hilang.

**Architecture:**
- `island-core` mendapat logika murni bar yang diuji tanpa Windows:
  - keputusan tampil, sembunyi, atau transparan,
  - warna teks,
  - label aplikasi,
  - animasi pegas.
- `island-win` mendapat jendela bar sungguhan:
  - Direct2D ke DIB, lalu `UpdateLayeredWindow`,
  - pendaftaran appbar,
  - pembacaan keadaan layar.
- Cara gambar meniru mod (layered window + Direct2D DC render target, tanpa DirectComposition).
- `island-dock` hanya menyambungkan semuanya.

**Tech Stack:**
- Rust stable GNU,
- `windows` 0.58 (tambahan feature: Direct2D, DirectWrite, Dwm, HiDpi, Accessibility, KeyboardAndMouse, Globalization, Shutdown, Power, Storage_FileSystem),
- `serde_json`.

**Spec:** `docs/superpowers/specs/2026-11-26-island-dock-design.md` (bagian 2 "Bar atas", 4, 5, 7, 9 tahap 1).
**Acuan perilaku:** `C:\ProgramData\Windhawk\ModsSource\local@macbook-menubar-dock.wh.cpp` (nomor baris di bawah = baris file itu).

**Belum di 1A, dengan sengaja:**
- Klik jam untuk membuka panel kalender/agenda (Tahap 5).
- "Panel terbuka" dan "banner notifikasi" sebagai alasan bar tetap terlihat. Keduanya baru ada setelah sistem panel dan notifikasi dibuat; `Scene` diperluas saat itu.
- Nama tampilan AUMID untuk aplikasi packaged (1B).
- Monitor selain monitor utama.

## Global Constraints

- Target Windows 11 24H2+, hanya monitor utama, per-monitor DPI aware v2.
- `unsafe` hanya di `island-win`, dan setiap blok diberi `// SAFETY:` satu baris.
- Wndproc dan callback tidak boleh memegang borrow `RefCell` saat memanggil kode lain. Badan wndproc dibungkus `catch_unwind` (pola `bar_window::call`/`wndproc` dari Tahap 0).
- RAM working set island saat diam ≤ 60 MB, dan tidak naik terus.
- Tahap 1A **tidak menyembunyikan taskbar**, tetapi `taskbar::recover_if_needed` tetap dijalankan saat start.
- **Mod Windhawk "Mac Island & Dock" harus dimatikan pengguna sebelum uji manual apa pun.** Uji Tahap 0 yang dijalankan bersamaan dengan mod membuat dock mod hilang. Langkah verifikasi yang menjalankan island diawali dengan meminta pengguna mematikan mod, dan diakhiri dengan pengingat untuk menyalakannya lagi.
- Nilai visual dari mod:
  - tinggi `round(28 × scale)`, dengan scale = DPI/96,
  - padding 12×scale, spasi 6×scale,
  - font "Segoe UI Variable Text" SemiBold 13px×scale,
  - ikon "Segoe Fluent Icons" 15px,
  - logo glyph `U+E782`,
  - garis bawah 1px dengan alpha 0.08 (L14743, L104417-51, L104587, L107966).
- Bahasa UI Indonesia. Hari, tanggal, dan jam memakai locale pengguna (`LOCALE_NAME_USER_DEFAULT`).
- Kelas jendela tetap `"IslandDockBar"`, karena watchdog mem-ping kelas ini.

## Review Focus

1. **Explorer restart saat bar berjalan:** pendaftaran appbar hilang. Bar harus mendaftar ulang saat `TaskbarCreated`. Karena island elevated, pesan itu harus diizinkan lewat `ChangeWindowMessageFilterEx`. Work area harus kembali menyisakan strip bar.
2. **Island dimatikan paksa saat strip appbar tersimpan:** work area tidak boleh tertinggal berlubang 28 px selamanya. Watchdog memanggil `appbar::release_stale()` (ABM_REMOVE dengan hwnd mati) setelah island berhenti.
3. **Jendela di-maximize dan di-restore berulang cepat, termasuk Win+↑/↓:** bar tidak berkedip tanpa henti, dan tidak ada lingkaran "lepas strip → jendela membesar → dianggap maximize lagi". Keputusan sembunyi didasarkan pada `IsZoomed`, bukan ukuran jendela.
4. **Aplikasi layar penuh (video F11, game, presentasi):** bar tidak tampil di atasnya, juga saat mouse ke tepi atas.
5. **Jendela aplikasi elevated atau yang hang di depan:** pembacaan nama, judul, dan ikon tidak boleh menggantung thread UI. Semua `SendMessage` ke jendela lain memakai `SendMessageTimeoutW(SMTO_ABORTIFHUNG, 50)`.

---

### Task 1: Logika bar di core

**Files:**
- Create: `c-rust/crates/core/src/bar.rs`
- Modify: `c-rust/crates/core/src/lib.rs` (tambah `pub mod bar;`)

**Interfaces — Produces:**
```rust
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub struct Rgb(pub u8, pub u8, pub u8);
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Scene { pub maximized: Option<Option<Rgb>>, pub fullscreen: bool, pub cursor_at_top: bool }
//  maximized: None = tidak ada jendela maximize; Some(c) = ada, dengan warnanya kalau terbaca
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum Fill { Clear, Solid(Rgb) }
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub struct Look { pub shown: bool, pub reserve: bool, pub fill: Fill }
pub fn look(scene: &Scene) -> Look;
pub fn text_color(fill: Fill) -> Rgb;               // putih, atau hampir hitam (5,5,8) jika luminance > 0.6
pub fn luminance(c: Rgb) -> f32;                    // 0.299r + 0.587g + 0.114b, skala 0..1
pub fn app_label(name: &str, title: &str) -> String;
pub struct Spring { pub value: f32, pub velocity: f32 }
impl Spring { pub fn step(&mut self, target: f32, seconds: f32, damping: f32, dt: f32) -> bool; }
pub const FALLBACK_FILL: Rgb = Rgb(0, 0, 0);        // tema Black milik mod
```

Aturan `look` (mod L102557-79 dan L109813):

| Scene | Look |
|---|---|
| fullscreen | `shown: false, reserve: false` |
| tidak ada maximize | `shown: true, reserve: true, fill: Clear` |
| ada maximize, mouse tidak di atas | `shown: false, reserve: false` |
| ada maximize, mouse di atas | `shown: true, reserve: false` (melayang di atas jendela, tanpa mengubah ukurannya), `fill: Solid(warna jendela, atau FALLBACK_FILL)` |

`app_label`:
- buang akhiran `" - name"`, `" — name"`, atau `" – name"` dari judul,
- hasil `"name · title"`,
- hanya `name` jika judul kosong atau sama dengan nama (L110822-50).

`Spring::step`: pegas dengan ω = 8/seconds (L111630-35). Mengembalikan `true` selama masih bergerak (|selisih| > 0.001 atau |kecepatan| > 0.001), lalu `value` dipaku ke target.

- [ ] **Step 1: Tulis test yang gagal** di `bar.rs`:
  - `nothing_maximized_is_clear_and_reserved`
  - `maximized_hides_and_releases_the_strip`
  - `cursor_at_top_over_maximized_shows_its_color_without_reserving`
  - `maximized_without_color_uses_fallback`
  - `fullscreen_hides_even_with_cursor_at_top`
  - `text_is_dark_on_light_fill_and_white_otherwise`: `Solid(Rgb(240,240,240))` → `Rgb(5,5,8)`; `Clear` → putih; `Solid(Rgb(30,30,30))` → putih
  - `app_label_strips_the_app_suffix`: `("Google Chrome","YouTube - Google Chrome")` → `"Google Chrome · YouTube"`
  - `app_label_drops_a_title_equal_to_the_name`: `("Notepad","Notepad")` → `"Notepad"`
  - `spring_reaches_its_target_and_stops`: 200 langkah dt=1/60 menuju 1.0 (seconds 1.25, damping 0.62) → `value == 1.0`, dan step terakhir mengembalikan `false`

- [ ] **Step 2: Jalankan, pastikan gagal.** Run: `& .\tools\cargo.ps1 test -p island-core bar`. Expected: error kompilasi, `look` tidak ditemukan.
- [ ] **Step 3: Implementasi** sesuai Interfaces dan tabel di atas.
- [ ] **Step 4: Jalankan.** Run: `& .\tools\cargo.ps1 test`. Expected: semua lulus (28 test lama + 9 baru).
- [ ] **Step 5: Commit:** `feat(core): bar look, text color, app label, spring`

---

### Task 2: Kanvas Direct2D berlapis

**Files:**
- Create: `c-rust/crates/win/src/canvas.rs`
- Create: `c-rust/crates/win/examples/canvas_preview.rs`
- Modify: `c-rust/crates/win/Cargo.toml` (feature `Win32_Graphics_Direct2D`, `Win32_Graphics_Direct2D_Common`, `Win32_Graphics_DirectWrite`, `Win32_Graphics_Dxgi_Common`, `Win32_UI_HiDpi`), `win/src/lib.rs`

**Interfaces:**
- Consumes: `island_core::bar::Rgb`
- Produces:
```rust
pub struct Canvas { /* factory D2D + DWrite, DIB 32bpp premultiplied, DC render target, text formats */ }
pub enum Font { Text, Icon }    // Segoe UI Variable Text SemiBold 13×scale / Segoe Fluent Icons 15×scale
impl Canvas {
    pub fn new() -> windows::core::Result<Canvas>;
    pub fn begin(&mut self, width: i32, height: i32, scale: f32) -> windows::core::Result<()>; // DIB dibuat ulang hanya bila ukuran berubah
    pub fn fill(&mut self, rect: (f32, f32, f32, f32), rgb: Rgb, alpha: f32);
    pub fn text(&mut self, s: &str, font: Font, x: f32, max_width: f32, rgb: Rgb, alpha: f32) -> f32; // mengembalikan lebar yang terpakai; terpotong dengan elipsis per karakter
    pub fn measure(&mut self, s: &str, font: Font) -> f32;
    pub fn present(&mut self, hwnd: HWND, x: i32, y: i32, opacity: f32) -> windows::core::Result<()>; // EndDraw + UpdateLayeredWindow(ULW_ALPHA, SourceConstantAlpha = opacity×255)
}
```

- `Fill::Clear` digambar sebagai ARGB(0,0,0,1/255), sehingga tidak terlihat tetapi tetap bisa diklik (mod L107900-03).
- Teks di atas bar transparan mendapat bayangan 1px hitam dengan alpha 0.35 supaya terbaca di atas wallpaper terang. Ini tambahan dari rencana; mod tidak punya bayangan ini. Catat sebagai ruling bila hasilnya jelek.

- [ ] **Step 1: Contoh `canvas_preview`.** Jendela layered 600×28×scale di tengah layar menggambar tiga strip berganti setiap 2 s: `Clear`, `Solid(Rgb(240,240,240))`, `Solid(Rgb(32,96,200))`. Isinya teks `"Google Chrome · YouTube"`, glyph `U+E782`, dan teks sangat panjang dengan max_width 140 supaya elipsis terlihat. Keluar setelah 8 s.
- [ ] **Step 2: Run:** `& .\tools\cargo.ps1 run -p island-win --example canvas_preview`. Expected:
  - tiga strip terlihat,
  - teks tajam dan berwarna benar (putih/gelap sesuai `text_color`),
  - elipsis muncul,
  - logo Windows tampil,
  - bagian `Clear` tembus ke wallpaper,
  - proses keluar dengan kode 0.
  Ambil screenshot sebagai bukti.
- [ ] **Step 3: Commit:** `feat(win): layered Direct2D canvas`

---

### Task 3: Membaca keadaan layar

**Files:**
- Create: `c-rust/crates/win/src/scene.rs`
- Create: `c-rust/crates/win/examples/scene_probe.rs`
- Modify: `win/Cargo.toml` (feature `Win32_Graphics_Dwm`, `Win32_UI_Accessibility`, `Win32_Storage_FileSystem`), `win/src/lib.rs`

**Interfaces:**
- Consumes: `island_core::bar::{Scene, Rgb}`
- Produces:
```rust
pub fn read(bar: HWND, bar_height: i32) -> Scene;
pub struct Focused { pub name: String, pub title: String, pub is_desktop: bool }
pub fn focused() -> Focused;
pub fn watch_foreground(notify: HWND, msg: u32) -> windows::core::Result<()>; // SetWinEventHook(EVENT_SYSTEM_FOREGROUND, WINEVENT_OUTOFCONTEXT) → PostMessage(notify, msg)
```

- **maximized:** jendela pertama dalam urutan `EnumWindows` yang memenuhi semua syarat berikut (mod L9840-9869):
  - terlihat dan `IsZoomed`,
  - bukan `IsIconic`, tidak di-cloak (`DWMWA_CLOAKED`),
  - di monitor utama,
  - bukan milik proses sendiri,
  - kelasnya bukan Progman/WorkerW/Shell_TrayWnd/Shell_SecondaryTrayWnd.
- **Warnanya** (mod L109821-70), dicoba berurutan:
  1. `DWMWA_CAPTION_COLOR` (35), jika < 0xFFFFFFFE,
  2. satu piksel `GetPixel` di x = max(60, lebar/3), y = bar_height + 4,
  3. `None`.
- **fullscreen:** jika salah satu berlaku:
  - `SHQueryUserNotificationState` ∈ {BUSY, RUNNING_D3D_FULL_SCREEN, PRESENTATION_MODE},
  - jendela depan (bukan desktop/shell) menutup seluruh rect monitor.
- **cursor_at_top:** `cursor.y ≤ monitor.top + bar_height` dan x di dalam monitor (L102557).
- **focused:**
  - Ambil proses jendela depan, lalu jalankan `QueryFullProcessImageNameW`.
  - Nama = `FileDescription` dari `GetFileVersionInfoW`. Jika gagal, pakai nama exe tanpa `.exe`.
  - Judul dari `InternalGetWindowText`, maksimal 256 karakter.
  - Untuk `ApplicationFrameHost.exe`, nama diganti judul jendela dan judulnya dikosongkan. Nama tampilan dari AUMID ditunda ke 1B, bersama pengelompokan dock.
  - Desktop (Progman/WorkerW) → `is_desktop`, dengan nama `"Desktop"`.

- [ ] **Step 1: Contoh `scene_probe`.** Mencetak `Scene` dan `Focused` setiap 500 ms selama 20 s.
- [ ] **Step 2: Run** contoh itu sambil: membuka Notepad lalu maximize dan restore, membuka video YouTube layar penuh (F11), mengarahkan mouse ke tepi atas, dan klik desktop. Expected:
  - `maximized` berubah Some/None mengikuti maximize, dengan warna terbaca untuk aplikasi yang punya caption color,
  - `fullscreen: true` saat F11,
  - `cursor_at_top` mengikuti mouse,
  - nama `"Notepad"`, `"Google Chrome"` (dengan judul tab), dan `"Desktop"` muncul dengan benar.
- [ ] **Step 3: Commit:** `feat(win): read screen scene and focused app`

---

### Task 4: Appbar

**Files:**
- Create: `c-rust/crates/win/src/appbar.rs`
- Modify: `win/src/lib.rs`, `c-rust/crates/watchdog/src/main.rs`

**Interfaces — Produces:**
```rust
pub fn register(hwnd: HWND, callback_msg: u32) -> bool;   // ABM_NEW
pub fn set_thickness(hwnd: HWND, px: i32);                // ABM_QUERYPOS + ABM_SETPOS di tepi atas monitor utama; px 0 = lepas strip
pub fn unregister(hwnd: HWND);                            // ABM_REMOVE
pub fn release_stale();                                   // ABM_REMOVE untuk jendela "IslandDockBar" yang sudah tidak ada (dipanggil watchdog)
```

- `set_thickness` hanya memanggil `ABM_SETPOS` bila tebalnya berubah.
- Saat `TaskbarCreated`, bar memanggil `register` lalu `set_thickness` lagi (Review Focus 1).
- Watchdog memanggil `release_stale()` tepat setelah `taskbar::restore` (Review Focus 2).
  - Jika ternyata Explorer sudah membersihkan appbar milik jendela mati dengan sendirinya, fungsi ini boleh kosong dengan ruling yang mencatat bukti ujinya.

- [ ] **Step 1: Uji manual** lewat `canvas_preview` yang sementara mendaftar appbar 28 px. Maximize Notepad: tepi atasnya harus berada di bawah strip. `taskkill /f` contoh itu, lalu jalankan `release_stale()` lewat watchdog (atau contoh kecil). Maximize ulang: Notepad harus kembali menempel ke tepi atas layar.
- [ ] **Step 2: Commit:** `feat(win): appbar reservation and stale cleanup`

---

### Task 5: Bar sungguhan

**Files:**
- Modify: `c-rust/crates/win/src/bar_window.rs` (ganti placeholder; pertahankan pola `call`/`catch_unwind`, `PANIC_EXIT_CODE`, dan dua test re-entrancy/panic)
- Modify: `c-rust/crates/island-dock/src/main.rs`

**Interfaces:**
- Consumes: `bar::{look, text_color, app_label, Spring}`, `Canvas`, `scene::{read, focused, watch_foreground}`, `appbar::*`
- Produces: `bar_window::run(on_end_session: impl FnMut() + 'static) -> i32`
  - `keep_taskbar_hidden` dibuang karena 1A tidak menyembunyikan taskbar. 1B menambahkannya kembali.

**Perilaku:**
- **Timer 120 ms** (`CHECK_TIMER`, mod L27403): `scene::read` → `look`.
  - Jika `reserve` berubah, panggil `appbar::set_thickness(28×scale atau 0)`.
  - Jika `shown` berubah, target pegas opasitas menjadi 1 atau 0. Muncul memakai seconds 1.25 dan damping 0.62; hilang memakai 0.95 (L27316-17).
  - Saat opasitas 0, jendela dipindah ke (−32000, −32000).
- **Hook foreground** memicu pemeriksaan yang sama langsung, tanpa menunggu timer.
- **Timer animasi** 16 ms hanya hidup selama `Spring::step` mengembalikan `true`. Saat diam, hanya timer 120 ms dan timer jam yang jalan.
- **Tata letak**, dari kiri ke kanan:
  - padding, logo `U+E782` di slot 26×scale, spasi, lalu `app_label` (maks 280×scale, atau 140×scale tanpa judul),
  - jam rata kanan, sesuai default mod: `islandClockCenter` 0, `islandBarAlign` 0,
  - garis bawah 1px dengan alpha 0.08, hanya untuk `Fill::Solid`.
- **Jam:**
  - format `"<ddd> <d MMM>  <waktu>"` dengan dua spasi,
  - tanggal dari `GetDateFormatEx(LOCALE_NAME_USER_DEFAULT, "ddd d MMM")`, waktu dari `GetTimeFormatEx` dengan locale pengguna,
  - detik ikut `HKCU\...\Explorer\Advanced\ShowSecondsInSystemClock`,
  - timer disejajarkan ke detik: `1000 − ms + 15` (L102142).
- **Logo:**
  - **Klik kiri:** menu Win32 (`TrackPopupMenu`) berisi Tidur, Mulai ulang, Matikan, Kunci, Keluar.
    - Mulai ulang, Matikan, dan Keluar meminta konfirmasi `MessageBoxW` "Yakin …?" (mod `islandPowerConfirm` 1).
    - Aksinya: `SetSuspendState`, `ExitWindowsEx(EWX_REBOOT / EWX_POWEROFF / EWX_LOGOFF)` dengan privilege `SE_SHUTDOWN_NAME`, dan `LockWorkStation`.
    - Panel D2D bergaya Apple menu ditunda sampai ada sistem panel (Tahap 2).
  - **Klik kanan:** `SendInput` VK_LWIN turun lalu naik (L117033-43).
- **TaskbarCreated:** daftar ulang appbar. Pesan ini diizinkan lewat `ChangeWindowMessageFilterEx` karena island elevated.
- **WM_ENDSESSION:** `appbar::unregister`, lalu `on_end_session`.
- **WM_DPICHANGED / WM_DISPLAYCHANGE:** hitung ulang scale dan tinggi, lalu `set_thickness`.
- **main.rs:**
  - `recover_if_needed` (sisa Tahap 0), lalu `bar_window::run(|| { let _ = taskbar::restore(..) })`,
  - **tanpa** `taskbar::hide`,
  - `SetProcessDpiAwarenessContext(PER_MONITOR_AWARE_V2)` sebelum jendela dibuat.

- [ ] **Step 1: Pastikan dua test lama di `bar_window` tetap ada dan lulus.** Sesuaikan ke signature baru: callback re-entrancy sekarang `on_end_session`, dipicu dengan `SendMessageW(own_bar(), WM_ENDSESSION, 1, 0)`. Run: `& .\tools\cargo.ps1 test`. Expected: semua lulus.
- [ ] **Step 2: Minta pengguna mematikan mod Windhawk**, lalu jalankan `c-rust\target\release\island-watchdog.exe`. Expected, dicek bersama pengguna:
  - Desktop kosong: bar transparan, logo, "Desktop", dan jam terlihat di atas wallpaper. Jendela yang di-maximize mulai di bawah bar.
  - Chrome di-maximize: bar memudar hilang dan Chrome naik ke tepi atas. Mouse ke tepi atas: bar muncul dengan warna caption Chrome dan teks yang kontras, tanpa mengubah ukuran Chrome.
  - Video F11: bar tidak muncul, juga saat mouse di atas.
  - Klik kiri logo: menu tampil. Pilih "Kunci" dan layar terkunci. Klik kanan logo: Start terbuka.
  - Jam sama dengan jam taskbar Windows.
  - `Stop-Process -Name explorer`: setelah Explorer kembali, strip bar tersisa lagi (Review Focus 1).
  - `Stop-Process -Name island-dock -Force`: watchdog menjalankan island baru, dan work area tidak berlubang dua.
- [ ] **Step 3: Commit:** `feat: real top bar (clear on desktop, hides over maximized, logo menu, app label, clock)`

---

### Task 6: RAM dan ringkasan

**Files:**
- Create: `docs/spikes/2026-11-stage-1a-results.md`

- [ ] **Step 1:** Jalankan watchdog selama 10 menit dalam pemakaian biasa (berpindah aplikasi, maximize/restore). Ukur RAM dengan sampel per menit seperti Tahap 0. Expected: working set island ≤ 60 MB dan tidak naik dari menit ke menit.
- [ ] **Step 2:** Tulis ringkasan berisi: hasil setiap butir Task 5 Step 2, angka RAM, dan screenshot bar.
- [ ] **Step 3:** Hentikan island dan watchdog, jalankan `tools\restore-taskbar.ps1`, lalu ingatkan pengguna untuk menyalakan mod Windhawk lagi.
- [ ] **Step 4: Commit:** `docs: stage 1a results`
