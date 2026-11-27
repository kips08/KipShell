# Tahap 2 — Quick Control, Sistem, dan Animasi Bar: Rencana Implementasi

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Bar atas menampilkan status sistem dan membuka Pusat Kontrol sendiri, dengan animasi halus:
- **Di bar:** cuaca, CPU/RAM, Wi-Fi, volume, baterai.
- **Hover dan tekan:** setiap item bar punya pill hover yang memudar dengan spring, dan glyph mengecil sedikit saat ditekan.
- **Pusat Kontrol:** panel yang "tumbuh" dari item yang diklik. Isinya:
  - tile Wi-Fi dan Bluetooth (klik lingkaran = on/off),
  - slider brightness dan volume,
  - pilihan output audio,
  - baterai, grafik CPU/RAM, cuaca,
  - footer ke pengaturan Windows.

**Architecture:**
- `island-core` mendapat logika murni yang diuji:
  - `status`: glyph Wi-Fi/volume/baterai dan format teks,
  - `usage`: hitung CPU dari `GetSystemTimes` dan riwayat 60 sampel,
  - `weather`: parse JSON Open-Meteo, kode cuaca → glyph dan label Indonesia,
  - `motion`: spring kritis (hover, panel), animasi tekan, easing,
  - `control_layout`: rect setiap bagian panel, hit test, nilai slider dari x.
- `island-win` mendapat:
  - `system`: **satu thread pekerja** (COM MTA) yang membaca semua status dan menjalankan perintah (set volume/brightness, radio on/off, output default). Hasilnya dikirim sebagai snapshot nilai biasa lewat channel + `PostMessage` ke bar (spec bagian 7, thread dan isolasi).
  - `control_panel`: jendela berlapis Pusat Kontrol.
  - Item bar baru, pill hover, dan animasi tekan di `bar_window`.

**Tech Stack:**
- Rust stable GNU, `windows` 0.58.
- Feature tambahan:
  - `Win32_NetworkManagement_WiFi` (WlanAPI),
  - `Devices_Radios` dan `Foundation` (WinRT Radio),
  - `Win32_Media_Audio`, `Win32_Media_Audio_Endpoints`, `Win32_Devices_FunctionDiscovery` (PKEY nama perangkat),
  - `Win32_System_Wmi` (brightness),
  - `Win32_Networking_WinHttp` (cuaca),
  - `Devices_Geolocation` (lokasi bila kota kosong).
- Tanpa crate baru.

**Spec:** `docs/superpowers/specs/2026-11-26-island-dock-design.md` (bagian 2 "Bar atas", 4, 5 "Privasi", 7 "Thread dan isolasi", 8 interval, 9 tahap 2).

**Acuan perilaku:** `C:\ProgramData\Windhawk\ModsSource\local@macbook-menubar-dock.wh.cpp` (M). Nilai di bawah sudah dibaca dari sana.

## Global Constraints

- Semua constraint Tahap 1A/1B tetap berlaku:
  - `unsafe` hanya di `island-win`, setiap blok dengan `// SAFETY:`,
  - tidak ada borrow RefCell saat memanggil kode yang bisa memompa pesan,
  - wndproc dibungkus `catch_unwind`,
  - RAM ≤ 60 MB,
  - mod Windhawk tetap off.
- **Kecepatan animasi 125%:** semua durasi mod dikali 0,8. Nilai di rencana ini sudah dikali.
- **Thread UI tidak pernah menunggu sistem.** WLAN, WinRT Radio, WMI, Core Audio, WinHTTP, dan Geolocator hanya dipanggil di thread `system`. Thread itu dibungkus `catch_unwind` dan dibuat ulang bila mati.
- **Bahasa UI Indonesia:** "Terhubung", "Tidak terhubung", "Mati", "Nyala", "Mengisi daya", "Baterai", "Bisu", "Suara", "Layar", "Pengaturan Windows lainnya".
- **Privasi (spec bagian 5):** hanya nama kota atau koordinat yang dikirim ke Open-Meteo. Cuaca bisa dimatikan dengan `"bar.weather": false`.
- **Nilai bar (M 14743-14851):**
  - tinggi bar 28, slot ikon 26, glyph 15 px Segoe Fluent Icons, jarak antar-slot 6, teks 13 SemiBold;
  - teks samping (misalnya "39%") menempel sekitar 3 px dari glyph.
- **Glyph:**
  - Wi-Fi `E872,E873,E874,E701` dengan indeks `signal/25` (dibatasi 0..3); Wi-Fi mati/putus `EB5E`; Ethernet `E839`.
  - Volume: bisu `E74F`, lalu `E992..E995` (indeks 0 bila level ≤ 0,001, selain itu `clamp(level*3+1, 1, 3)`).
  - Baterai: `tenth = clamp((p+5)/10, 0, 10)`. Penuh: `E83F`, atau `EA93` bila mengisi. Selain itu `E850+tenth`, atau `E85A+tenth` bila mengisi. Digambar ×1,2.
  - Cuaca: glyph Segoe Fluent dari kode WMO (`E706` cerah, `E708` cerah malam, `E9BD` berawan sebagian, `E753` berawan, `E9CB` hujan, `E9C8` badai, `E9C9` kabut, `E9CA` salju).
- **Hover (M 108475):**
  - pill setinggi (tinggi bar − 2×4) = 20 pada bar 28, radius = tinggi/2, warna foreground alpha 0,16;
  - fade memakai spring kritis ω = 8/(0,2×0,8) = 50.
- **Tekan (M 27253):** turun 0,072 s ease-out cubic, kembali 0,336 s spring (ζ 0,78) dengan sedikit overshoot. Skala glyph = 1 − 0,24 × clamp(amount, −0,3, 1).
- **Panel (M 30219, 77916):**
  - lebar 340, padding 12, gap 10, radius 16, jarak 8 di bawah bar, dijepit 8 px dari tepi monitor;
  - latar RGB(32,32,38) opak (sama dengan grid tray), garis tepi putih alpha 0,10.
- **Animasi buka panel:** bentuk berpindah dari rect slot yang diklik ke rect panel:
  - x: spring kritis 0,396 s; y: spring kritis 0,468 s;
  - radius berpindah dari tinggi slot/2 ke 16;
  - isi muncul saat progress > 0,45 dan turun dari −10 px.
  - Tutup: y ke 0 dalam 0,336 s; x baru bergerak setelah y ≤ 0,45.
- **Isi panel:**
  - Tile: tinggi 62, radius 14, isi alpha 0,08 (+0,06 saat hover), lingkaran ikon r 17 (aksen RGB(10,133,255) saat nyala, alpha 0,18 saat mati).
  - Slider: tinggi 26, track alpha 0,16, isi alpha 0,92, knob putih.
  - Bagian Layar 72, Suara 92 (slider di +34, nama perangkat dan "›" di bawahnya), Baterai 50.
  - Grafik CPU/RAM: tinggi 62, garis RGB(89,158,255), area alpha 0,18, riwayat 60 sampel.
  - Footer 30.
- **Interval:**
  - CPU/RAM setiap 2 s, atau 1 s saat panel terbuka;
  - volume dan baterai 1 s (cepat, tanpa I/O jaringan);
  - Wi-Fi setiap 10 s, atau saat panel dibuka;
  - radio dan brightness saat panel dibuka, lalu setiap 5 s selama terbuka;
  - cuaca setiap 30 menit (spec bagian 8).

## Review Focus

1. **Perangkat hilang atau API gagal** (tanpa Bluetooth, tanpa baterai, WMI brightness gagal, Wi-Fi mati, tanpa perangkat audio): item disembunyikan atau tile tampil "Tidak tersedia". Tidak ada panic, dan thread `system` tidak mati.
2. **Thread `system` hang** (misalnya WMI atau WinRT tidak kembali): bar dan panel tetap responsif, dan nilai lama tetap ditampilkan.
3. **Drag slider cepat:** perintah ke thread `system` dirapatkan menjadi yang terakhir saja, sehingga antrean tidak menumpuk dan volume mengikuti jari tanpa jeda.
4. **Offline atau kota tidak ditemukan:** cuaca disembunyikan di bar, dan panel menampilkan alasannya. Request diulang di siklus berikutnya, bukan dalam loop cepat.
5. **Island ditutup saat panel terbuka atau thread `system` sibuk:** island keluar bersih (jendela panel dihancurkan sebelum exit, thread pekerja diberi sinyal berhenti dan tidak ditunggu tanpa batas).

---

### Task 1: Logika murni di core

**Files:** Create `c-rust/crates/core/src/{status,usage,weather,motion,control_layout}.rs`; Modify `core/src/lib.rs`.

**Interfaces (Produces):**
- `status::{wifi_glyph(connected: bool, signal: u32) -> char, volume_glyph(level: f32, muted: bool) -> char, battery_glyph(percent: u8, charging: bool) -> char, percent_text(v: f32) -> String}`
- `usage::{cpu_percent(prev: CpuTimes, now: CpuTimes) -> Option<f32>, CpuTimes { idle, kernel, user }, History { push(f32), values() } (cap 60)}`
- `weather::{Weather { temp_c: f32, code: u8, is_day: bool, place: String }, parse_forecast(json, place) -> Option<Weather>, parse_geocode(json) -> Option<(f64, f64, String)>, glyph(code, is_day) -> char, label(code) -> &'static str, forecast_url(lat, lon) -> String, geocode_url(city) -> String}`
- `motion::{Spring { value, velocity }, Spring::critical(target, seconds, dt) -> bool (masih bergerak), press_scale(t_since_down, t_since_up: Option) -> f32, ease_out_cubic}`
- `control_layout::{Layout::new(width, has_battery) -> Layout` dengan rect `wifi, bluetooth, display_slider, sound_slider, device_row, battery, usage_graph, weather, footer, height`; `slider_value(rect, x) -> f32`}`

- [ ] Tulis tes dulu, lalu implementasi sampai hijau. Tes minimal:
  - `wifi_glyph(true, 88) == '\u{E701}'`, `wifi_glyph(true, 10) == '\u{E872}'`, `wifi_glyph(false, 0) == '\u{EB5E}'`;
  - `volume_glyph(0.0, false) == '\u{E992}'`, `volume_glyph(0.5, false) == '\u{E994}'`, `volume_glyph(0.9, true) == '\u{E74F}'`;
  - `battery_glyph(39, false) == '\u{E854}'`, `battery_glyph(100, true) == '\u{EA93}'`, `battery_glyph(100, false) == '\u{E83F}'`;
  - `cpu_percent` dari dua sampel: 25% sibuk; selisih nol memberi None;
  - `History` membuang sampel lama setelah 60;
  - `parse_forecast` pada contoh JSON Open-Meteo `current` memberi suhu dan kode; JSON rusak memberi None;
  - `label(63) == "Hujan"`, `glyph(0, false) == '\u{E708}'`;
  - `geocode_url("Jakarta Selatan")` meng-encode spasi;
  - spring kritis mencapai target dalam ~waktunya tanpa overshoot;
  - `press_scale` turun ke 0,76 lalu kembali ke 1 dengan overshoot kecil;
  - `slider_value` dijepit 0..1; rect layout tidak bertumpuk dan `height` sama dengan jumlah bagian.
- [ ] Commit `feat(core): status glyphs, cpu usage, weather parsing, motion and control panel layout`.

### Task 2: Thread `system`

**Files:** Create `c-rust/crates/win/src/system/{mod.rs,audio.rs,wifi.rs,radios.rs,brightness.rs,weather.rs}`; Modify `win/Cargo.toml`, `win/src/lib.rs`.

**Interfaces:**
- Consumes: Task 1 (`usage`, `weather`).
- Produces:
  - `system::Snapshot { battery: Option<(u8, bool)>, cpu: Option<f32>, ram: Option<f32>, cpu_history: Vec<f32>, ram_history: Vec<f32>, volume: Option<(f32, bool)>, outputs: Vec<(String /*id*/, String /*nama*/, bool /*default*/)>, wifi: Option<Wifi { on, connected, ssid, signal }>, bluetooth: Option<bool>, brightness: Option<u8>, weather: WeatherState }`
  - `WeatherState { Off, Waiting, Ready(Weather), Failed(String) }`
  - `system::Command { SetVolume(f32), ToggleMute, SetBrightness(u8), SetWifi(bool), SetBluetooth(bool), SetOutput(String), PanelOpen(bool), Refresh }`
  - `system::start(notify: HWND, msg: u32, settings) -> System`, `System::send(Command)`, `System::latest() -> Option<Snapshot>` (diambil thread UI saat menerima `msg`), `System::stop()` (sinyal, tunggu maksimal 500 ms).

- [ ] Thread memakai `recv_timeout` sebagai jam. Setiap siklus ia menguras semua perintah yang menunggu (hanya `SetVolume`/`SetBrightness` terakhir yang dipakai), membaca nilai yang jatuh tempo, lalu mengirim snapshot bila ada yang berubah.
- [ ] `audio`: `IMMDeviceEnumerator` → endpoint default eRender (eConsole), `IAudioEndpointVolume` get/set level dan mute. Daftar output aktif dengan nama dari `PKEY_Device_FriendlyName`. Ganti default lewat `IPolicyConfig::SetDefaultEndpoint` untuk tiga role (CLSID `870af99c-171d-4f9e-af0d-e63df40c2bc9`, IID `f8679f50-850a-41cf-9c72-430f290290c8`).
- [ ] `wifi`: `WlanOpenHandle(2)`, `WlanEnumInterfaces`, lalu `WlanQueryInterface(current_connection)` untuk SSID dan kualitas sinyal.
- [ ] `radios`: `Radio::RequestAccessAsync`, lalu `GetRadiosAsync` untuk membaca dan mengubah state radio Wi-Fi dan Bluetooth.
- [ ] `brightness`: WMI `root\wmi`, `WmiMonitorBrightness.CurrentBrightness`. Set lewat `WmiMonitorBrightnessMethods.WmiSetBrightness(Timeout=0, Brightness)`.
- [ ] `weather`: kota dari `settings.json` `weather.city`. Bila kosong, pakai `Geolocator` sekali (tempat = "Lokasi saat ini"). Ambil JSON dengan WinHTTP (timeout 10 s), lalu parse dengan core. Bila gagal, coba lagi 5 menit kemudian.
- [ ] Baterai `GetSystemPowerStatus`; CPU `GetSystemTimes`; RAM `GlobalMemoryStatusEx.dwMemoryLoad`.
- [ ] Contoh `examples/system_probe.rs` mencetak satu snapshot. Cocokkan dengan Windows (SSID "Kips Iphone", baterai 39%, brightness 100).
- [ ] Commit `feat(system): worker thread for battery, usage, audio, wifi, radios, brightness and weather`.

### Task 3: Item bar, pill hover, dan animasi tekan

**Files:** Modify `win/src/bar_window.rs`, `core/src/settings.rs` (kunci `bar.weather`, `bar.usage`, `bar.batteryPercent`, `weather.city`, default nyala kecuali persen baterai = nyala).

- [ ] Urutan kanan bar dari kiri ke kanan: `[panah][tray pin] [cuaca] [CPU/RAM] [Wi-Fi · volume · baterai %] [jam]`. Grup status adalah satu pill, dan kliknya membuka Pusat Kontrol. Klik cuaca dan CPU/RAM juga membuka Pusat Kontrol. Glyph Quick Settings lama dihapus; "Pengaturan Windows lainnya" pindah ke footer panel (Win+A).
- [ ] CPU/RAM: dua baris (label 7,5 SemiBold di atas nilai 11 SemiBold), lebar slot ≥ 34.
- [ ] Pill hover untuk logo, panah, tiap ikon tray, cuaca, CPU/RAM, grup status, dan jam:
  - `WM_MOUSEMOVE` + `TrackMouseEvent(TME_LEAVE)` menentukan target hover;
  - setiap pill punya `Spring` sendiri;
  - timer animasi 16 ms berjalan hanya selama ada spring yang bergerak.
- [ ] Animasi tekan pada glyph item yang diklik (`WM_LBUTTONDOWN` menyimpan waktu turun).
- [ ] Commit `feat(bar): weather, usage and status items with hover pills and press animation`.

### Task 4: Pusat Kontrol

**Files:** Create `win/src/control_panel.rs`; Modify `win/src/bar_window.rs` (buka/tutup, kirim snapshot), `win/src/lib.rs`.

- [ ] Jendela berlapis seperti `tray_overflow`, tetapi rect-nya mencakup slot asal dan panel, supaya bentuknya bisa tumbuh dari slot. Piksel transparan tembus klik.
- [ ] Animasi buka/tutup sesuai Global Constraints. Panel menutup saat kehilangan fokus, Esc, atau klik item asal lagi.
- [ ] Isi panel sesuai `control_layout`:
  - **Tile:** lingkaran = toggle radio. Optimistis: tampil berubah dulu, lalu dikoreksi oleh snapshot.
  - **Slider:** drag memakai `SetCapture`; setiap gerakan mengirim `SetVolume`/`SetBrightness`. Ikon kiri slider volume = toggle bisu.
  - **Baris perangkat:** membuka daftar output di dalam panel (tinggi baris 40, centang pada yang default). Klik = `SetOutput`.
  - **Grafik CPU/RAM**, **cuaca** (glyph, suhu, label, tempat, atau alasan gagal), dan **footer** "Pengaturan Windows lainnya" (Win+A).
- [ ] Hover tile dan baris memudar dengan spring yang sama.
- [ ] `destroy()` dipanggil di `bar_window::run` sebelum keluar.
- [ ] Commit `feat(control): control center panel with radios, sliders, outputs, usage and weather`.

### Task 5: Verifikasi, deploy, ringkasan

- [ ] `cargo test --workspace`, lalu build release. Deploy ke folder autostart (satu UAC).
- [ ] Cek dengan screenshot: bar (item baru, pill hover saat kursor di atasnya), panel terbuka (tangkapan di tengah animasi dan setelah selesai), slider, daftar output, grafik.
- [ ] Cek fungsi lewat `system_probe` dan klik yang disimulasikan sebelum deploy, saat island masih berjalan non-elevated:
  - volume berubah sesuai slider,
  - brightness berubah,
  - toggle Bluetooth mati lalu nyala lagi.
  - Wi-Fi tidak dimatikan saat uji, karena koneksi sesi ini lewat Wi-Fi.
- [ ] RAM 10 menit ≤ 60 MB.
- [ ] Review akhir oleh subagent, perbaikan Critical/Important, ringkasan `docs/spikes/2026-11-stage-2-results.md`, commit `docs: stage 2 results`.
