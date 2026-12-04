<p align="center">
  <img src="assets/logo/kipshell-icon.svg" alt="KipShell" width="96">
</p>

<h1 align="center">KipShell</h1>

<p align="center">
  <strong>Bar atas dan dock ala macOS untuk Windows 11, ringan, native, dan pulih sendiri.</strong>
</p>

<p align="center">
  <img alt="Platform: Windows 11 x64" src="https://img.shields.io/badge/platform-Windows%2011%20x64-0078D4">
  <img alt="Ditulis dengan Rust" src="https://img.shields.io/badge/ditulis%20dengan-Rust-B7410E">
  <img alt="Lisensi: source-available" src="https://img.shields.io/badge/lisensi-source--available-555">
</p>

KipShell mengganti taskbar Windows dengan bar atas yang rapi dan dock yang hidup: jam, kalender,
Wi-Fi, volume, baterai, cuaca, pemutar musik dengan lirik tersinkron, catatan, to-do, dan Pusat
Kontrol, semuanya satu klik dari mana saja. Dibangun langsung di atas Windows dengan Rust, tanpa
browser tersembunyi dan tanpa mod pihak ketiga, jadi tetap cepat dan hemat RAM sepanjang hari.

<!-- Screenshot: bar atas + dock dalam mode Kaca blur (mis. assets/screenshot.png) -->

## Sorotan

### Bar
- **Status sekilas pandang:** Wi-Fi, volume, baterai (dengan persen bila mau), serta pemakaian CPU dan RAM.
- **Cuaca** dari Open-Meteo, memakai lokasi Windows atau kota pilihan Anda.
- **Pusat Kontrol** dengan grid toggle dan slider, seperti di Mac.
- **Pemutar musik + lirik langsung:** kontrol media di bar, lirik tersinkron dari LRCLIB berjalan mengikuti lagu.
- **Jam dan kalender** bergaya Notification Center, minggu dimulai hari Senin.
- **Notifikasi**, dengan tautan ke pusat notifikasi Windows.
- **Catatan:** popover yang menampilkan catatan yang disematkan, plus satu klik untuk membuka aplikasi Catatan.
- **To-do dan tenggat berikutnya** langsung di bar, lengkap dengan pengingat.
- **Ikon tray** tetap bisa dijangkau.
- **Pencarian cepat** dengan Alt+Spasi dari mana saja (atau pintasan cadangan bila Alt+Spasi sudah dipakai aplikasi lain).
- Urutan item bar bisa diatur sendiri, kiri ke kanan.

### Dock
- **Perbesaran** ikon di bawah kursor (Mati, Kecil, Sedang, Besar) dan tiga ukuran ikon.
- **Di bawah, kiri, atau kanan** layar.
- **Sembunyi cerdas:** pilih *Selalu*, atau *Saat ada jendela* sehingga dock hanya menyingkir saat jendela menutupinya.
- **Pratinjau jendela** dengan tombol tutup di tiap jendela, jadi jendela yang tidak dipakai bisa langsung ditutup dari dock.
- **Pemisah** dan **Tong Sampah** (Recycle Bin) di ujung dock.
- Ikon yang **memantul** saat aplikasi dibuka.

### Tampilan
- Dua gaya: **Solid** (panel gelap) atau **Kaca blur**, kaca hidup yang mengaburkan latar di belakangnya dengan sudut membulat.
- Memakai font **SF Pro** (termasuk glyph SF Symbols di dalamnya) bila Anda memasangnya sendiri; tanpa itu, otomatis jatuh ke Segoe UI Variable dan Segoe Fluent Icons.
- Bar otomatis menyingkir saat aplikasi layar penuh (video, game). Opsional: sembunyikan bar saat jendela dimaksimalkan, lalu muncul lagi saat kursor di tepi atas.

### Ringan & tangguh
- **Native Rust**, digambar dengan Direct2D: pemakaian RAM dan CPU tetap rendah.
- **Watchdog** menjalankan ulang KipShell bila crash atau macet, dan selalu mengembalikan taskbar Windows lebih dulu.
- **Taskbar Windows dikembalikan** saat KipShell dihentikan atau di-uninstall.
- Pengaturan tersimpan di `%APPDATA%\KipShell` dan tetap ada setelah uninstall.

## Unduh & pasang

1. Unduh `KipShell-Setup-x.y.z.exe` dari [rilis terbaru](https://github.com/kips08/KipShell/releases/latest).
2. Jalankan, lalu klik **Yes** di UAC.

Installer menaruh KipShell di `Program Files\KipShell`, mendaftarkan autostart saat login (task
`KipShell`, berjalan sebagai admin), lalu langsung menjalankannya.

> **SmartScreen:** installer belum ditandatangani, jadi Windows mungkin menampilkan "Windows
> protected your PC". Klik **More info → Run anyway**. Cocokkan dulu hash file dengan
> `SHA256SUMS.txt` di halaman rilis bila ingin memastikan.

**Uninstall:** Settings → Apps → KipShell. Taskbar Windows dikembalikan, pengaturan Anda di
`%APPDATA%\KipShell` tetap disimpan.

**Portabel (tanpa installer):** ekstrak `KipShell-x.y.z-portable.zip` ke sebuah folder, lalu dari
PowerShell admin jalankan:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File "<folder>\tools\install-autostart.ps1" -ExePath "<folder>\kipshell-watchdog.exe"
```

**Darurat:** jika taskbar Windows hilang dan tidak kembali, buka pintasan **Kembalikan taskbar
Windows** di Start menu, atau jalankan:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File "C:\Program Files\KipShell\tools\restore-taskbar.ps1"
```

## Persyaratan

- Windows 11, 64-bit (x64).
- Hak administrator untuk memasang (autostart berjalan sebagai admin).
- Opsional: font SF Pro yang Anda pasang sendiri. KipShell tidak menyertakannya.

## Build dari source

Membutuhkan Rust stable dengan target `x86_64-pc-windows-gnu` (dipasang otomatis oleh `rustup`
lewat `c-rust/rust-toolchain.toml`).

```powershell
tools/cargo.ps1 test
tools/cargo.ps1 build --release
```

Hasil build: `c-rust/target/release/kipshell.exe` dan `kipshell-watchdog.exe`.

Paket rilis (installer, zip portabel, `SHA256SUMS.txt`) dibuat di `dist\` dengan
`tools/package.ps1 -Version X.Y.Z`. Versinya harus sama dengan `version` di `c-rust/Cargo.toml`.
Installer butuh [Inno Setup](https://jrsoftware.org/isinfo.php) 6 atau 7; tanpa itu hanya zip
portabel yang dibuat.

## Lisensi

**Source-available, bukan open source.** Anda boleh membaca kodenya serta memasang dan memakai rilis
resmi di perangkat sendiri. Kode tidak boleh disalin ke proyek lain, disebarkan, atau dirilis ulang,
baik diubah maupun tidak. Teks lengkap: [LICENSE](LICENSE).

## Berkontribusi

Ide, laporan bug, dan pull request sangat disambut. Baca [CONTRIBUTING.md](CONTRIBUTING.md) untuk
caranya.
