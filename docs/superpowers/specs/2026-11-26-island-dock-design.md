# Island Dock — Dokumen Desain

Tanggal: 2026-11-26 · Status: draf, menunggu persetujuan

## 1. Maksud dan alasan

Pengguna saat ini memakai mod Windhawk **Mac Island & Dock - Fork** (v3.1.0) beserta modifikasinya sendiri, **MacBook MenuBar & Dock with Live Lyrics** (`local@macbook-menubar-dock`). Sumber keduanya ada di `C:\ProgramData\Windhawk\ModsSource\`.

Masalahnya: proses island (`windhawk.exe -tool-mod`) crash berkali-kali. Antara 11–20 November 2026 tercatat 8 crash: 6 berupa heap corruption atau access violation di thread media (`MediaThreadProc`), saat objek GlobalSystemMediaTransportControls dilepas. Setelah crash, island tidak muncul lagi sampai aplikasi Windhawk dibuka ulang. Mod-nya juga sangat besar (~120 ribu baris) dan bergantung pada Windhawk.

Yang diinginkan: **aplikasi sendiri tanpa Windhawk**, yang
- **stabil**: tidak hilang, dan kalaupun crash langsung pulih sendiri,
- **sama kerennya** dengan yang sekarang,
- **hemat RAM**,
- dilengkapi notes dan to-do yang jauh lebih lengkap, plus integrasi Google.

Implementasinya **satu saja: Rust, ditulis dari nol**, di folder `c-rust/` dalam repo ini. Rencana awal membuat versi C++ (A) lebih dulu dibatalkan. Ternyata dock dan tray mod tidak bisa dipakai ulang tanpa injeksi (bagian 5), sehingga A tidak jauh lebih cepat dan dock serta tray akan ditulis dua kali. Kode mod tetap dipakai sebagai **acuan perilaku dan tampilan**, bukan disalin.

## 2. Sasaran

### Dock (bawah)
Dock adalah **jendela baru buatan aplikasi ini** (lihat bagian 5), jadi tampilannya dibuat semirip mungkin dengan dock sekarang, tapi belum tentu identik sampai ke piksel. Perilakunya mengikuti pengaturan pengguna saat ini, yang sekaligus menjadi nilai default:
- Ikon 32 px, jarak 8, jarak bawah 2, sudut 22.
- Background menyala dengan opasitas 50%.
- Titik indikator untuk aplikasi yang terbuka, tanpa pemisah.
- Magnifikasi 170% dengan jangkauan 150.
- Animasi pantul saat membuka aplikasi.
- Auto-hide saat mouse menjauh: muncul dengan jeda 0 ms selama 260 ms, sembunyi dengan jeda 400 ms selama 220 ms.
- Tidak tampil di atas aplikasi layar penuh (fullscreen guard).
- Aplikasi bisa di-pin, klik untuk membuka atau memindah fokus, klik kanan untuk menu jendela.
- Taskbar Windows disembunyikan selama aplikasi berjalan.

### Bar atas
- **Warna mengikuti jendela yang di-maximize**, yaitu warna aplikasi di depan, seperti opsi mod "The island takes the color of the app in front".
- **Transparan saat di desktop** (seperti `islandBarClearDesktop`).
- Saat ada jendela yang di-maximize, bar **tetap tampil** dengan warna jendela itu dan menyisakan stripnya, supaya tombol minimize/maximize/close jendela tidak tertutup (keputusan pengguna 26 Nov 2026 setelah mencoba Tahap 1A). Perilaku mod (`islandHideWhen == 1`: sembunyi, muncul lagi saat mouse ke tepi atas, saat ada panel terbuka, atau saat ada banner notifikasi) tersedia sebagai opsi `bar.hideWhenMaximized` di `settings.json`.
- Paling kiri ada ikon aplikasi yang sedang aktif (logo Windows di desktop). Klik kiri atau kanan membuka menu KipShell (popover kaca); Start ada di dock.
- Ada judul aplikasi yang sedang aktif.
- Isi bar:
  - **Jam**. Klik untuk membuka panel kalender dan agenda.
  - **Agenda berikutnya** dari Google Calendar, misalnya "Rapat 14.00 · 25 menit lagi".
  - **Media player**: judul, artis, cover, tombol prev/play/next, seek.
  - **Lirik live** dari LRCLIB: baris yang sedang dinyanyikan tampil di bar, lirik lengkap di panel.
  - **Notifikasi**: banner di bar dan riwayat di panel.
  - **Tray Windows**: ikon tray aplikasi, dengan klik kiri dan klik kanan diteruskan ke aplikasinya.
  - **Quick control**: Wi-Fi, Bluetooth, brightness, volume dan output audio, baterai, cuaca (Open-Meteo).
  - **CPU dan RAM**: persentase, dengan grafik kecil di panel.
  - **Notes dan to-do**: ikon di bar yang membuka panel.
  - **Pencarian cepat** ala Spotlight lewat shortcut global, untuk mencari aplikasi, file, note, dan to-do.

### Notes dan to-do (lokal)
- **Notes**: dikelompokkan dalam grup (bisa bertingkat), judul, isi Markdown, pin, pencarian.
- **To-do**:
  - dikelompokkan dalam grup,
  - judul dan deskripsi,
  - **deadline lengkap dengan tanggal dan jam**,
  - **prioritas** (tinggi, sedang, rendah, tidak ada),
  - status selesai,
  - subtask,
  - **pengingat** (pada saat deadline atau X menit/jam sebelumnya), tampil sebagai notifikasi dari aplikasi ini,
  - tampilan "Hari ini", "Terlambat", "Akan datang", dan per grup.
- Data disimpan **lokal** dan **dicadangkan ke Google Drive** pribadi pengguna.

### Google
- **Google Calendar**: **hanya baca**, untuk agenda berikutnya dan tampilan agenda di panel jam.
- **Google Drive**: backup otomatis database lokal dan pengaturan, ditambah restore manual.
- Google Tasks dan Keep **tidak dipakai**:
  - Keep API tidak tersedia untuk akun Gmail pribadi.
  - Tasks tidak mendukung jam deadline dan prioritas.

## 3. Bukan sasaran
- Membuat ulang seluruh fitur mod 120 ribu baris (notch counter, Dynamic Island ala iPhone, tema per aplikasi, dan seterusnya). Yang dibuat hanya daftar di bagian 2.
- Sinkronisasi dua arah dengan Google Tasks atau Keep.
- Membuat atau mengedit event Google Calendar dari aplikasi. Mungkin ditambahkan nanti.
- Dukungan banyak bahasa. Bahasa UI adalah Indonesia.
- Dukungan Windows 10. Target hanya Windows 11 24H2 ke atas.
- Multi-monitor yang rumit. Fase awal hanya monitor utama, monitor lain belakangan.

## 4. Anti-sasaran (gagal walaupun secara teknis jalan)
- **Pengguna kehilangan taskbar** karena aplikasi crash atau ditutup paksa, sehingga taskbar Windows tetap tersembunyi. Taskbar **harus selalu dikembalikan**.
- **Island hilang dan tidak kembali** sampai pengguna bertindak manual. Ini persis masalah yang sekarang.
- **RAM membengkak**, yaitu working set di atas target (bagian 5) atau naik terus seiring waktu.
- **Notes atau to-do hilang** karena crash, korup, atau restore yang salah.
- Terasa lambat atau patah-patah dibanding mod sekarang (animasi harus mulus di refresh rate layar).

## 5. Batasan
- **RAM**: target working set saat diam **≤ 60 MB**, tidak termasuk proses watchdog yang harus < 5 MB. Tidak boleh naik terus selama 24 jam pemakaian.
- **Tanpa Windhawk**: tidak ada injeksi ke Explorer. Semua dilakukan dari proses sendiri.
- **Dock dan tray tidak bisa diambil dari mod.** Di mod, dock adalah taskbar Windows yang didandani lewat injeksi ke `explorer.exe` (XAML taskbar, `ExplorerModInit`/`HookTaskbarDllSymbols`). Ikon tray juga dibaca dari dalam Explorer. Tanpa injeksi, **dock adalah jendela baru** yang harus mengurus sendiri:
  - daftar aplikasi (enumerasi jendela, pengelompokan per AppUserModelID, ikon aplikasi packaged),
  - pin, pantulan, magnifikasi, dan titik indikator.

  Yang bisa dipakai ulang dari mod hanya bagian **bar atas dan panel**, karena keduanya memang digambar oleh proses island sendiri.
- **Notifikasi Windows**: dibaca seperti cara mod, yaitu SQLite read-only ke `%LOCALAPPDATA%\Microsoft\Windows\Notifications\wpndatabase.db`. Notifikasi dihapus lewat `ToastNotificationManager::History`. Dengan cara ini **tidak perlu MSIX, sertifikat, maupun izin khusus**. Pengingat to-do tampil sebagai banner di bar sekaligus toast Windows, memakai AppUserModelID dari shortcut Start Menu aplikasi.
- **Tray**: tanpa injeksi, ikon tray diperoleh dengan teknik ala ManagedShell/RetroBar. Aplikasi membuat jendela `Shell_TrayWnd` sendiri untuk menerima pesan `Shell_NotifyIcon` dan meneruskannya ke Explorer. **Ini risiko teknis terbesar** dan harus di-spike lebih dulu (bagian 9).
  - **Lulus** jika semua ikon tray aplikasi muncul dalam 2 detik, klik kiri dan klik kanan bekerja, dan flyout Windows (volume, jaringan, Action Center) tetap berfungsi.
  - **Gagal** jika ada ikon yang hilang atau flyout Windows rusak. Kalau gagal, fallback-nya adalah bar menampilkan satu tombol yang membuka overflow tray Windows asli, bukan ikon satu per satu.
- **Hak akses**: island-dock.exe berjalan **elevated** lewat Task Scheduler ("run with highest privileges"), sama seperti windhawk.exe sekarang. Dengan begitu fokus, klik tray, hotkey, dan pembacaan warna/judul tetap bekerja untuk aplikasi yang berjalan sebagai admin. Watchdog berjalan dengan level yang sama.
- **OAuth Google**: aplikasi pribadi memakai OAuth client "Desktop app" milik pengguna di Google Cloud Console, dengan status "testing" dan email pengguna sebagai test user. Scope yang dipakai: `calendar.readonly` dan `drive.file`. Token disimpan terenkripsi DPAPI. Pengguna perlu membuat client ID sekali, dan aplikasi menyediakan panduan langkahnya.
- **Lisensi**: semula GPL-3.0; sejak 2026-12-04 lisensi source-available milik sendiri (lihat `LICENSE`). Aplikasi ini ditulis dari nol dalam Rust. Dari mod Windhawk (GPL-3.0, karya pihak lain) hanya diacu perilaku, nilai tata letak/animasi, dan format kunci registry untuk migrasi, bukan kodenya.
- **Privasi**: judul dan artis lagu dikirim ke lrclib.net, lokasi kota ke Open-Meteo. Keduanya bisa dimatikan di pengaturan.

## 6. Pendekatan yang dipertimbangkan

| | A. C++ native + kode mod | B. C# .NET + WPF | C. Rust + UI native |
|---|---|---|---|
| RAM | ~25–50 MB | ~80–150 MB | ~30–60 MB |
| Waktu sampai bisa dipakai | Paling cepat (banyak kode siap pakai) | Cepat | Paling lambat |
| Risiko bug memori | Ada | Rendah | Praktis tidak ada |
| Catatan | Kode bar atas (media, lirik, quick control, warna, panel, cuaca, notes) bisa dipakai ulang. Dock dan tray tetap ditulis baru | Melanggar target RAM | Integrasi Windows dibangun dari nol |

Electron/Tauri dicoret karena RAM 150 MB ke atas. Tetap di Windhawk dicoret karena pengguna ingin lepas darinya.

**Dipilih pengguna: C (Rust) saja.** Awalnya pengguna memilih A lebih dulu lalu C. Setelah reviewer menemukan bahwa dock dan tray harus ditulis baru di kedua versi, pengguna memilih langsung C. Alasannya: semua bagian cukup ditulis sekali, dan bug memori jenis crash yang sekarang praktis tertutup oleh bahasanya.

## 7. Arsitektur

### Proses
```
island-dock-watchdog.exe   (kecil, < 5 MB)
   ├─ menjalankan island-dock.exe
   ├─ jika crash/hang (heartbeat > 10 s): kembalikan taskbar Windows, jalankan ulang
   └─ jika crash > 3× dalam 5 menit: berhenti mencoba, tampilkan taskbar, beri notifikasi
island-dock.exe            (bar + dock + panel)
```
- Taskbar Windows disembunyikan oleh island-dock.exe dan **dikembalikan oleh siapa pun yang tahu island berhenti**: island sendiri saat keluar normal, watchdog saat island crash, atau skrip `tools/restore-taskbar.ps1` untuk darurat.
- Aplikasi berjalan otomatis saat login lewat Task Scheduler dengan trigger saat logon.

### Thread dan isolasi
- Thread UI tunggal untuk semua gambar (Direct2D + DirectComposition untuk transparansi dan animasi).
- **Semua pemanggilan API media, Google, cuaca, dan lirik berjalan di thread pekerja.** Thread pekerja mengirim snapshot data (tipe nilai biasa, bukan objek COM/WinRT) ke thread UI.
- **Media (pelajaran dari crash)**:
  - Objek GSMTC hanya disentuh oleh **satu thread khusus**.
  - Callback event hanya memberi sinyal, tidak memanggil API.
  - Pemanggilan `GetPlaybackInfo`, `TryGetMediaPropertiesAsync`, dan thumbnail dibatasi (debounce 150 ms, cache per sesi, thumbnail hanya dibaca ulang saat lagu berganti, maksimal 3× retry).
  - Jika thread media mati atau hang, thread itu dibuang dan dibuat ulang tanpa menjatuhkan seluruh aplikasi.
- Setiap thread pekerja dibungkus `catch_unwind`, dan error WinRT ditangani sebagai `Result`. Kegagalan dicatat di log dan thread dibuat ulang, bukan menjatuhkan proses. `unsafe` hanya dipakai di lapisan tipis pemanggilan Win32, dan setiap blok diberi komentar alasannya.

### Data
Lokasi: `%APPDATA%\IslandDock\`
- `data.db`: SQLite, mode WAL. Skema awal:
  - `groups(id, kind['note'|'task'], parent_id, name, color, sort, created_at, updated_at, deleted_at)`
  - `notes(id, group_id, title, body_md, pinned, created_at, updated_at, deleted_at)`
  - `tasks(id, group_id, parent_task_id, title, description, due_at, priority[0..3], done_at, sort, created_at, updated_at, deleted_at)`
  - `reminders(id, task_id, remind_at, fired_at)`
  - `schema_version(version)`
  - ID berupa UUID teks dan waktu dalam UTC ISO-8601. Penghapusan bersifat lunak (`deleted_at`), dan item benar-benar dihapus setelah 30 hari.
- `settings.json`: semua pengaturan bar, dock, dan integrasi. Kuncinya diberi nama mengikuti kunci mod (`dock.iconSize`, `hiding.hideDelay`, dan seterusnya) agar mudah dipetakan.
- `cache/`: cover album, lirik, dan cuaca. Boleh dihapus kapan saja.
- `logs/`: log berputar, maksimal 5 × 1 MB.
- `tokens.bin`: token OAuth, terenkripsi DPAPI.

### Backup Google Drive
- Folder `IslandDock Backup/` di Drive pengguna (scope `drive.file`, hanya file milik aplikasi).
- Saat ada perubahan, setelah aplikasi diam 5 menit, dibuat snapshot `data.db` dengan SQLite backup API, lalu `settings.json` ikut diunggah. Disimpan 30 snapshot harian terakhir plus `latest`.
- **Restore** dilakukan manual dari panel pengaturan: pilih snapshot, database lokal yang sekarang dicadangkan dulu, lalu diganti.
- Jika offline, backup diantrekan.

## 8. Yang diputuskan oleh saya (bisa dikoreksi pengguna)
- **Migrasi**: notes dari fitur Notes di mod diimpor sekali saat pertama jalan. Pengaturan dock/hiding diimpor dari registry Windhawk (`HKLM\SOFTWARE\Windhawk\Engine\Mods\local@mac-island-dock-fork\Settings`). Pin dock diimpor dari taskbar Windows.
- **Transisi**: saat aplikasi ini dipakai, mod Windhawk **dimatikan**. Keduanya tidak dijalankan bersamaan karena akan berebut auto-hide taskbar dan tray. Windhawk boleh di-uninstall setelah aplikasi ini stabil 7 hari.
- **Dock, fase awal**: klik kanan membuka **jump list** aplikasi (via `IApplicationDocumentLists`/shell), plus daftar jendela dan "Tutup". Badge belum dibaca **belum** ada di fase awal.
- Shortcut pencarian cepat **Alt+Space** (bisa diubah). Kalau bentrok dengan PowerToys Run, otomatis jatuh ke Win+Shift+Space.
- Lokasi cuaca diisi manual dengan nama kota di pengaturan. Lokasi Windows opsional.
- Interval: CPU/RAM setiap 1 s (hanya saat bar terlihat), cuaca setiap 30 menit, kalender setiap 5 menit.
- Pengingat to-do default: saat deadline dan 15 menit sebelumnya.
- Ikon menggunakan font Segoe Fluent Icons bawaan Windows 11.
- Dibangun dengan toolchain Rust stable `x86_64-pc-windows-gnu` (sudah termasuk linker MinGW sendiri, jadi tidak perlu Visual Studio) dan crate `windows` resmi Microsoft. Kalau ternyata merepotkan, beralih ke `x86_64-pc-windows-msvc` + MSVC Build Tools.
- Gambar dengan Direct2D + DirectWrite + DirectComposition lewat crate `windows`, bukan framework UI, supaya RAM kecil dan tampilan bisa disamakan dengan mod.
- SQLite via `rusqlite` (bundled), HTTP via `ureq` atau WinHTTP, JSON via `serde_json`.

## 9. Tahapan

Setiap tahap harus bisa dipakai sendiri sebelum lanjut ke tahap berikutnya.

0. **Spike risiko**: tray host tanpa injeksi, menyembunyikan dan mengembalikan taskbar, dan watchdog. Kalau tray host gagal, kembali ke pengguna sebelum lanjut.
1. **Dock + bar dasar**: warna mengikuti jendela, transparan di desktop, sembunyi saat maximize, logo Windows, judul aplikasi, jam.
2. **Quick control + sistem**: Wi-Fi, Bluetooth, brightness, volume, baterai, CPU/RAM, cuaca.
3. **Media + lirik**, dengan desain thread di bagian 7.
4. **Notes + to-do + pengingat**, termasuk skema data bersama.
5. **Google**: OAuth, agenda Calendar, backup dan restore Drive.
6. **Tray + notifikasi Windows + pencarian cepat**: tray paling awal ikut di tahap 1 jika spike berhasil. Notifikasi dibaca dari `wpndatabase.db`.
7. **Pengerasan**: uji 24 jam untuk RAM dan kebocoran, uji crash watchdog, page heap (`tools/enable-pageheap.ps1`).

Definisi selesai: semua sasaran di bagian 2 jalan, island tidak pernah hilang tanpa pulih sendiri selama 7 hari pemakaian, dan RAM di bawah target.

## 10. Yang diserahkan ke pembangun
- Struktur kode di dalam `c-rust/` (workspace Cargo, pembagian crate dan modul).
- Detail visual (ukuran font, padding, kurva animasi), dengan acuan: sama dengan mod saat ini. Nilai-nilainya dibaca dari sumber mod.
- Pilihan crate kecil di luar yang disebut di bagian 8.
