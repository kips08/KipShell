# Tahap 1B — Dock, Tray di Bar, Taskbar Disembunyikan: Rencana Implementasi

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Island Dock bisa menggantikan taskbar Windows sepenuhnya:
- **Dock di bawah** dengan pin, aplikasi yang berjalan, magnifikasi, pantulan, titik indikator, dan auto-hide.
- **Ikon tray di bar atas.** Klik kiri dan kanan diteruskan ke aplikasinya.
- **Tombol Quick Settings di bar** supaya Wi-Fi, volume, dan baterai tetap terjangkau sebelum Tahap 2.
- **Taskbar Windows disembunyikan** selama island berjalan, dan selalu dikembalikan.

**Architecture:**
- `island-core` mendapat logika dock murni yang diuji: ukuran rak, magnifikasi, posisi ikon, pantulan, model item (pin + jendela berjalan), dan keputusan klik.
- `island-win` mendapat:
  - enumerasi jendela dan identitas aplikasi (AUMID),
  - ikon lewat `IShellItemImageFactory`/WIC,
  - jendela dock berlapis yang memakai `Canvas` yang sama dengan bar,
  - integrasi `tray_host` ke proses island.
- Semua jendela (bar, dock, tray host) berjalan di satu thread UI. `tray_host` dan `bar_window` berbagi satu message loop.

**Tech Stack:**
- Rust stable GNU, `windows` 0.58.
- Feature tambahan: `Win32_Graphics_Imaging`, `Win32_UI_Shell_PropertiesSystem`, `Win32_System_Com`, `Win32_UI_Shell_Common`, `Win32_Storage_EnhancedStorage` (PKEY), `Win32_System_Com_StructuredStorage`.
- `serde_json`.

**Spec:** `docs/superpowers/specs/2026-11-26-island-dock-design.md` (bagian 2 "Dock", 4, 5 "Tray", 8 "Dock, fase awal", 9 tahap 1).

**Acuan perilaku:** `C:\ProgramData\Windhawk\ModsSource\local@mac-island-dock-fork.wh.cpp`. Nomor baris di bawah merujuk ke file itu.

Di mod, dock adalah taskbar Windows yang didandani lewat injeksi. Karena itu klik, pengelompokan, dan jump list dari mod adalah perilaku Windows sendiri, dan di sini ditulis ulang.

## Global Constraints

- Semua constraint Tahap 1A tetap berlaku: `unsafe` hanya di `island-win` dengan `// SAFETY:`, tidak ada borrow saat memanggil kode yang bisa memompa pesan, wndproc dibungkus `catch_unwind`, RAM ≤ 60 MB, dan mod Windhawk dimatikan sebelum uji manual apa pun.
- **Kecepatan animasi pengguna 125%.** Semua durasi di bawah dikali 0,8 (`AnimationMs = ms × 100 / 125`, L2882-2894). Nilai di rencana ini adalah nilai **setelah** dikali.
- **Nilai dock** (pengaturan pengguna sama dengan default mod, L1271-1810). Semua dalam DIP, lalu dikali scale DPI monitor utama:
  - ikon 32, jarak antar-ikon 8, jarak bawah 2, sudut maks 22,
  - background menyala dengan opasitas 50%, warna gelap RGB(30,30,36), border 1px putih dengan alpha 0x21/255,
  - titik indikator menyala, tanpa pemisah,
  - magnifikasi 1,7 dengan jangkauan 150, pantulan saat membuka aplikasi,
  - muncul: jeda 0 ms, lalu 208 ms. Sembunyi: jeda 400 ms, lalu 176 ms.
  - fullscreen guard menyala.
- **Ukuran rak** (`DockMetrics`, L5040-5095), dengan f = ikon/46:
  - padTop = 12f, padBottom = 9f, dotRoom = 7 (jarak titik 3 + ukuran titik 4),
  - padSide = max(10f, r − √(r² − (r − padTop)²) + padTop), dengan r = min(22, tinggi/2),
  - tinggi rak = padTop + ikon + dotRoom + padBottom.
  - Untuk ikon 32: rak ≈ 53,6 tinggi, padSide ≈ 13,1.
- **Fork pengguna:** tinggi rak tetap pada tinggi diamnya (L7098-7117). Ikon yang membesar keluar ke atas rak, dan rak hanya melebar.
- **Taskbar Windows disembunyikan** memakai `taskbar::hide` dari Tahap 0. `main_taskbar` harus melewati `Shell_TrayWnd` milik proses sendiri (tray host).

## Review Focus

1. **Explorer restart saat taskbar disembunyikan dan tray host berjalan:**
   - taskbar disembunyikan lagi,
   - tray host kembali di atas `Shell_TrayWnd` Explorer,
   - ikon tray terisi ulang,
   - bar dan dock tetap jalan,
   - `taskbar::hide` tidak menyembunyikan jendela tray host milik sendiri.
2. **Aplikasi yang hang atau elevated di dock:** membaca ikon, judul, atau AUMID tidak boleh menggantung thread UI. Tidak ada `SendMessage` tanpa timeout ke jendela lain. Klik ke aplikasi elevated harus tetap memindah fokus (island berjalan elevated).
3. **Island dimatikan paksa saat taskbar disembunyikan:** watchdog mengembalikan taskbar (`hidden_by_us` true), dan tidak ada strip appbar atau jendela dock yang tertinggal.
4. **Aplikasi membuka dan menutup puluhan jendela dengan cepat** (misalnya Chrome dengan banyak jendela pop-up): dock tidak berkedip tanpa henti, RAM tidak naik terus, dan cache ikon tidak tumbuh tanpa batas.
5. **Shortcut pin rusak** (target hilang, aplikasi di-uninstall): dock tetap jalan, item tampil dengan ikon cadangan, dan klik tidak membuat panic.

---

### Task 1: Ukuran dan gerak dock di core

**Files:**
- Create: `c-rust/crates/core/src/dock.rs`
- Modify: `core/src/lib.rs`

**Interfaces — Produces:**
```rust
pub struct DockMetrics { pub pad_top: f32, pub pad_side: f32, pub pad_bottom: f32, pub dot_room: f32, pub height: f32, pub radius: f32 }
pub fn metrics(icon: f32, corner_radius: f32) -> DockMetrics;
/// Target magnification per icon from the cursor (DIP), measured from each icon's resting centre (L6913-6953).
pub fn magnify(rest_centers: &[f32], cursor_x: Option<f32>, max_scale: f32, range: f32) -> Vec<f32>;
/// Smooths one value toward its target: mag += (target - mag) * (1 - e^(-18 dt)), snapping within 0.002 (L6878-6880).
pub fn follow(current: f32, target: f32, dt: f32) -> f32;
/// Centres after magnification: neighbours move outward, the row widens on both sides (L7025-7027).
pub fn layout(rest_centers: &[f32], icon: f32, scales: &[f32]) -> Vec<f32>;
/// Bounce lift 0..1 at `t` seconds since it started; None when finished. Groups of 3 bounces × 0.336 s + 0.2 s pause, height (1 - 0.18 b) · 4p(1 - p) (L3473-3500).
pub fn bounce(t: f32, groups: u32) -> Option<f32>;
pub const BOUNCE_GROUP_SECONDS: f32 = 3.0 * 0.336 + 0.2;
```

- [ ] **Step 1: Test** (gagal karena belum ada):
  - `metrics_for_32px_icon_match_the_mod`: tinggi ∈ 53,6 ± 0,1, pad_side ∈ 13,1 ± 0,1, radius 22.
  - `magnify_peaks_under_the_cursor_and_fades_to_one_at_range`: kursor tepat di pusat → 1,7; jarak 75 → 1,35 ± 0,001; jarak ≥ 150 → 1,0; `None` → semua 1,0.
  - `follow_moves_part_way_and_snaps_when_close`
  - `layout_without_magnification_keeps_rest_centres`
  - `layout_pushes_neighbours_out_symmetrically`: 3 ikon, yang tengah 1,7 → ikon kiri bergeser −11,2 dan ikon kanan +11,2 (32 × 0,7 / 2).
  - `bounce_runs_three_shrinking_hops_per_group_then_stops`: puncak hop 1 = 1,0, hop 2 = 0,82, hop 3 = 0,64; `bounce(t > groups × BOUNCE_GROUP_SECONDS) == None`.
- [ ] **Step 2: Run** `& .\tools\cargo.ps1 test -p island-core dock`. Expected: gagal kompilasi.
- [ ] **Step 3: Implementasi** sesuai rumus di Interfaces.
- [ ] **Step 4: Run** `& .\tools\cargo.ps1 test`. Expected: semua lulus.
- [ ] **Step 5: Commit:** `feat(core): dock metrics, magnification, layout, bounce`

---

### Task 2: Model item dock di core

**Files:**
- Create: `c-rust/crates/core/src/dock_model.rs`
- Modify: `core/src/lib.rs`

**Interfaces — Produces:**
```rust
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pin { pub app_id: String, pub path: String, pub name: String }   // app_id = AUMID atau path exe (huruf kecil)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window { pub hwnd: isize, pub app_id: String, pub exe: String, pub title: String }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item { pub app_id: String, pub pin: Option<Pin>, pub windows: Vec<isize> }
pub fn items(pins: &[Pin], windows: &[Window]) -> Vec<Item>;            // pin dulu (urut pin), lalu aplikasi berjalan tanpa pin (urut kemunculan)
#[derive(Debug, PartialEq, Eq)]
pub enum ClickAction { Launch, Focus(isize), Minimize(isize) }
pub fn on_click(item: &Item, foreground: isize, last_focused: Option<isize>) -> ClickAction;
pub struct Pins;  impl Pins { pub fn file(dir: &Path) -> PathBuf; pub fn load(path: &Path) -> Option<Vec<Pin>>; pub fn save(path: &Path, pins: &[Pin]) -> io::Result<()>; }
```

- **Pencocokan jendela ke pin:** `app_id` jendela sama dengan `pin.app_id`, atau `exe` jendela (huruf kecil) sama dengan `pin.path` yang berakhiran `.exe`.
- **`on_click`:**
  - tanpa jendela → `Launch`,
  - satu jendela yang sedang di depan → `Minimize`,
  - satu jendela lain → `Focus`,
  - beberapa jendela → `Focus` jendela berikutnya setelah yang sedang di depan (berputar). Jika tidak ada yang di depan, `last_focused`, atau jendela pertama.
- **Penyimpanan pin:** `dock.json`, disimpan atomik (tmp + rename), seperti `TaskbarState`. Fungsi `load` mengembalikan `None` bila file tidak ada, sebagai tanda impor pertama.

- [ ] **Step 1: Test:**
  - `pins_come_first_then_unpinned_running_apps`
  - `windows_group_under_their_pin_by_app_id_or_exe`
  - `click_without_windows_launches`
  - `click_on_the_foreground_single_window_minimizes`
  - `click_cycles_through_several_windows`
  - `pins_round_trip_and_missing_file_is_none`
  - `corrupt_pins_file_is_none_not_a_panic`
- [ ] **Step 2–4:** RED → implementasi → `& .\tools\cargo.ps1 test` hijau.
- [ ] **Step 5: Commit:** `feat(core): dock items, click decision, pins file`

---

### Task 3: Jendela, identitas aplikasi, dan ikon di win

**Files:**
- Create: `c-rust/crates/win/src/apps.rs`, `c-rust/crates/win/src/icons.rs`, `c-rust/crates/win/examples/apps_probe.rs`
- Modify: `win/Cargo.toml` (feature di Tech Stack), `win/src/lib.rs`, `win/src/canvas.rs`

**Interfaces — Produces:**
```rust
// apps.rs
pub fn windows() -> Vec<island_core::dock_model::Window>;   // aturan Alt+Tab: terlihat, tidak di-cloak, tanpa owner (atau WS_EX_APPWINDOW), bukan WS_EX_TOOLWINDOW, berjudul, bukan proses sendiri
pub fn import_taskbar_pins() -> Vec<Pin>;                    // .lnk di %APPDATA%\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar
pub fn launch(pin_or_app: &Item);                            // ShellExecuteW: path .lnk, path exe, atau "shell:AppsFolder\<AUMID>"
pub fn focus(hwnd: isize); pub fn minimize(hwnd: isize); pub fn close(hwnd: isize);  // close = PostMessage WM_CLOSE
pub fn recent_documents(app_id: &str, max: usize) -> Vec<(String, String)>;          // IApplicationDocumentLists ADLT_RECENT → (nama, parsing path)
pub fn open_path(path: &str);
// icons.rs
pub struct Icons;  // cache app_id → ID2D1Bitmap, maks 64 entri (LRU sederhana), dibuang saat app hilang dari dock
impl Icons { pub fn for_app(&mut self, canvas: &Canvas, item: &Item, px: u32) -> Option<&ID2D1Bitmap>; pub fn for_hicon(&mut self, canvas: &Canvas, key: isize, hicon: isize, px: u32) -> Option<&ID2D1Bitmap>; }
// canvas.rs (tambahan)
pub fn image(&mut self, bitmap: &ID2D1Bitmap, rect: (f32, f32, f32, f32), alpha: f32);
pub fn rounded(&mut self, rect: (f32, f32, f32, f32), radius: f32, fill: Rgb, fill_alpha: f32, border: Option<(Rgb, f32)>);
pub fn circle(&mut self, center: (f32, f32), radius: f32, rgb: Rgb, alpha: f32);
```

- **AUMID jendela:** `SHGetPropertyStoreForWindow` → `PKEY_AppUserModel_ID`. Jika kosong, `app_id` = path exe dalam huruf kecil.
- **AUMID .lnk:** `IShellLinkW` (target) + `IPropertyStore` dari link (`PKEY_AppUserModel_ID`).
  - Mod memakai `IAppResolver8` yang tidak terdokumentasi. Di sini, jika AUMID kosong, pencocokan jatuh ke path exe target.
- **Ikon:** `SHCreateItemFromParsingName` dipanggil untuk path .lnk, path exe, atau `shell:AppsFolder\<AUMID>`. Lalu `IShellItemImageFactory::GetImage(px, SIIGBF_ICONONLY)` → HBITMAP → WIC (`CreateBitmapFromHBITMAP`, `WICBitmapUseAlpha`) → `ID2D1RenderTarget::CreateBitmapFromWicBitmap`.
- **Ikon tray:** HICON → `CreateBitmapFromHICON`.
- **Ikon cadangan** jika gagal: kotak bulat abu-abu dengan huruf pertama nama (Review Focus 5).
- **COM:** `CoInitializeEx(COINIT_APARTMENTTHREADED)` sekali di thread UI, di awal `bar_window::run`.
- **Bitmap D2D** terikat ke render target. Software render target dari Tahap 1A tidak hilang saat `BindDC`; jika `EndDraw` mengembalikan `D2DERR_RECREATE_TARGET`, cache ikon dikosongkan.

- [ ] **Step 1: Contoh `apps_probe`** mencetak `windows()`, `import_taskbar_pins()`, dan `recent_documents` untuk Word. Lalu menggambar ikon semua item ke PNG lewat Canvas.
  - Expected: Chrome, File Explorer, dan Word dari pin terbaca dengan app_id dan ikonnya.
  - Jendela Claude, Chrome, dan Explorer yang sedang terbuka muncul dengan app_id yang cocok dengan pinnya.
  - PNG berisi ikon yang tajam.
- [ ] **Step 2: Commit:** `feat(win): app windows, ids, pins import, icons`

---

### Task 4: Jendela dock

**Files:**
- Create: `c-rust/crates/win/src/dock_window.rs`
- Modify: `win/src/bar_window.rs` (`run` juga membuat dock), `win/src/lib.rs`

**Interfaces:**
- Consumes: Task 1, Task 2, Task 3, `Canvas`, `scene::read` (fullscreen)
- Produces: `dock_window::create(state_dir: &Path) -> windows::core::Result<HWND>` dan `dock_window::on_timer` / `on_message`, dipanggil dari wndproc dock milik sendiri (kelas `"IslandDockDock"`).

**Perilaku:**
- **Jendela:** `WS_EX_LAYERED | TOPMOST | TOOLWINDOW | NOACTIVATE`, selebar monitor utama.
  - Tinggi jendela = `ceil(2 + padBottom + 7 + ikon × (1,7 + 0,55) + 4)` (L5129-5138, dengan tinggi taskbar 0). Ruang ini cukup untuk ikon yang membesar dan memantul.
  - Rak digambar di dasar jendela, berjarak 2 DIP dari tepi layar.
  - Jendela tidak memesan work area.
- **Item:** `items(pins, apps::windows())`, disegarkan saat `EVENT_OBJECT_SHOW/HIDE/DESTROY/NAMECHANGE` (hook WinEvent) dengan debounce 200 ms, dan setiap 2 detik sebagai cadangan.
  - Pin pertama kali: jika `dock.json` tidak ada → `import_taskbar_pins()`, lalu simpan.
- **Gambar:**
  - rak `rounded` dengan warna dan border dari Global Constraints, lebar mengikuti `layout`,
  - ikon setinggi `ikon × skala`, tumbuh ke atas dari dasar ikon,
  - titik 4 DIP di bawah ikon untuk aplikasi berjalan, dengan posisi tetap: tidak ikut membesar atau memantul,
  - aplikasi yang sedang di depan memakai titik putih dengan alpha 0,95, aplikasi lain alpha 0,5.
- **Magnifikasi:**
  - Aktif saat kursor di dalam rak (termasuk bagian atas ikon yang membesar) ± 2 DIP.
  - `magnify` → `follow` per frame. Timer 16 ms hanya hidup selama ada nilai yang belum diam.
- **Auto-hide** (mode `mouseAway`, L8764-8784, L9324-9409):
  - **Muncul:** kursor berada di 2 DIP terbawah monitor dan horizontal di dalam lebar rak ± 34 DIP. Polling kursor 15 ms dalam 300 px dari bawah, selain itu 100 ms.
  - **Gerak muncul:** geser naik dengan `SpringOut` (damping 0,78, ω = 5,2/0,78 per detik), 208 ms.
  - **Sembunyi:** kursor keluar rak selama 400 ms, lalu geser turun dengan `EaseInOutCubic` selama 176 ms.
  - **Tetap tampil** selama menu klik kanan terbuka, dan selama aplikasi yang baru diklik belum punya jendela (maksimal 6 s), ditambah 1,5 s setelah jendelanya muncul (`keepOpenOnLaunch`).
  - **Fullscreen guard:** tidak muncul jika `scene::read(..).fullscreen`.
- **Klik kiri:** `on_click` → `launch` / `focus` / `minimize`.
  - `Launch` memulai pantulan 4 grup. Pantulan berhenti di akhir grup yang sedang berjalan begitu aplikasinya punya jendela.
  - Sebelum `focus`: `AllowSetForegroundWindow(ASFW_ANY)`. Jika diminimize, `ShowWindow(SW_RESTORE)`, lalu `SetForegroundWindow`.
- **Klik tengah:** jalankan instance baru (`launch`).
- **Klik kanan:** menu Win32 berisi:
  - daftar judul jendela (klik → focus),
  - submenu "Terbaru" berisi maksimal 10 item `recent_documents`. Inilah "jump list" fase awal di spec bagian 8; tugas khusus aplikasi tidak bisa dibaca lewat API publik,
  - "Pin ke dock" atau "Lepas dari dock", yang langsung menyimpan `dock.json`,
  - "Tutup jendela" (WM_CLOSE ke semua jendela grup).
- **Fokus kembali:** setelah klik meminimize aplikasi, fokus diberikan ke jendela teratas berikutnya (L10925-10959).

- [ ] **Step 1:** Test core tetap hijau. Run: `& .\tools\cargo.ps1 test`.
- [ ] **Step 2: Commit:** `feat: dock window (pins, running apps, magnification, bounce, auto-hide, menu)`

Verifikasi manual dilakukan di Task 6, bersama tray dan taskbar.

---

### Task 5: Tray di bar, Quick Settings, taskbar disembunyikan

**Files:**
- Modify: `win/src/bar_window.rs`, `win/src/tray_host.rs`, `win/src/taskbar.rs`, `c-rust/crates/island-dock/src/main.rs`

**Interfaces:**
- Consumes: `tray_host::{start, send_click}`, `TrayStore`, `Icons::for_hicon`, `taskbar::{hide, is_any_visible, recover_if_needed}`
- Produces: tidak ada API baru. Perilaku saja.

**Perilaku:**
- **Tray host:**
  - `tray_host::start` dipanggil di `bar_window::run` setelah bar dibuat, di thread yang sama.
  - `on_change` menyimpan salinan ikon dan memposting `MSG_TRAY` ke bar. Tidak ada gambar di dalam callback.
  - Message loop bar sudah melayani jendela tray host karena keduanya satu thread.
- **Ikon tray di bar**, di kiri jam:
  - slot 26×scale, ikon 16×scale,
  - urutan sesuai kemunculan, ikon dengan state `NIS_HIDDEN` dilewati,
  - klik kiri → `send_click(icon, false)`, klik kanan → `send_click(icon, true)`.
- **Tombol Quick Settings** (glyph Segoe Fluent `U+E713`, sudah dicek ada di font saat implementasi) di antara tray dan jam. Klik → `SendInput` Win+A.
- **Taskbar:**
  - `taskbar::main_taskbar` dan `all_taskbars` melewati jendela milik proses sendiri (`GetWindowThreadProcessId` == pid sendiri). Ini minor tertunda dari Tahap 1A.
  - `main.rs`: `recover_if_needed`, lalu `taskbar::hide`. `on_end_session` dan akhir `main` memanggil `taskbar::restore`.
  - Timer 1 s `keep_taskbar_hidden` dari Tahap 0 dihidupkan lagi di bar: `if is_any_visible() { hide }`.
- **Watchdog:** tetap memanggil `recover_if_needed`. Ini cukup, karena `hide` menyimpan `hidden_by_us: true` sebelum menyembunyikan. Catat ini sebagai ruling untuk minor tertunda #7 Tahap 1A.

- [ ] **Step 1:** Run: `& .\tools\cargo.ps1 test`. Expected: hijau.
- [ ] **Step 2: Commit:** `feat: tray icons and quick settings in the bar; hide the Windows taskbar`

---

### Task 6: Verifikasi bersama pengguna, RAM, ringkasan

**Files:**
- Create: `docs/spikes/2026-11-stage-1b-results.md`

- [ ] **Step 1:** Minta pengguna mematikan mod Windhawk, lalu jalankan `island-watchdog.exe` versi release. Cek bersama pengguna:
  - **Taskbar Windows** hilang. Dock muncul saat mouse ke tepi bawah dan hilang 0,4 s setelah mouse menjauh.
  - **Pin:** Chrome, File Explorer, dan Word ada. Aplikasi yang berjalan punya titik, dan aplikasi yang aktif titiknya lebih terang.
  - **Magnifikasi** halus. Ikon yang membesar keluar ke atas rak, dan rak melebar.
  - **Klik Word** (tertutup) → ikon memantul sampai Word terbuka.
  - **Klik Chrome** (terbuka di depan) → diminimize. Klik lagi → muncul.
  - **Klik kanan:** daftar jendela, "Terbaru", pin/lepas pin, tutup.
  - **Ikon tray di bar** lengkap (sama dengan tray Windows sebelumnya). Klik kiri dan kanan bekerja.
  - **Tombol Quick Settings** membuka panel Wi-Fi dan volume.
  - **Video F11:** dock tidak muncul.
  - **`Stop-Process explorer`:** taskbar tetap tersembunyi, tray terisi ulang, dock dan bar tetap jalan (Review Focus 1).
  - **`Stop-Process island-dock -Force`:** watchdog mengembalikan taskbar, lalu menjalankan island lagi (Review Focus 3).
- [ ] **Step 2:** RAM selama 10 menit pemakaian biasa, sampel per menit. Expected: island ≤ 60 MB dan datar.
- [ ] **Step 3:** Tulis ringkasan. Hentikan island, jalankan `tools\restore-taskbar.ps1` bila perlu, dan ingatkan pengguna untuk menyalakan mod lagi **atau** memakai Island Dock setiap hari:
  - jalankan `tools\install-autostart.ps1`,
  - matikan mod (spec bagian 8 "Transisi").
  Pilihannya diserahkan ke pengguna.
- [ ] **Step 4: Commit:** `docs: stage 1b results`
