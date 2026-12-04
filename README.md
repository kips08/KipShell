# KipShell

Bar atas ala macOS + dock untuk Windows 11, tanpa Windhawk. Ditulis dengan Rust, hemat RAM, dan diawasi watchdog supaya tidak pernah hilang tanpa pulih sendiri.

- Desain: [docs/superpowers/specs/2026-11-26-island-dock-design.md](docs/superpowers/specs/2026-11-26-island-dock-design.md)
- Rencana kerja: [docs/superpowers/plans/](docs/superpowers/plans/)

## Pasang

Unduh `KipShell-Setup-x.y.z.exe` dari halaman [Releases](https://github.com/kips08/KipShell/releases), jalankan, lalu klik **Yes** di UAC. Installer menaruh KipShell di `Program Files\KipShell`, mendaftarkan autostart saat login (task `KipShell`, berjalan sebagai admin), dan langsung menjalankannya. Uninstall lewat Settings → Apps; taskbar Windows dikembalikan, pengaturan Anda di `%APPDATA%\KipShell` tetap disimpan.

Tanpa installer: ekstrak `KipShell-x.y.z-portable.zip`, lalu dari PowerShell admin jalankan `tools/install-autostart.ps1 -ExePath <folder>\kipshell-watchdog.exe`.

## Build

Membutuhkan Rust stable dengan target `x86_64-pc-windows-gnu`, yang dipasang lewat `rustup`.

```powershell
tools/cargo.ps1 test
tools/cargo.ps1 build --release
```

Hasil build: `c-rust/target/release/kipshell.exe` dan `kipshell-watchdog.exe`.

## Darurat

Jika taskbar Windows hilang dan tidak kembali, jalankan `tools/restore-taskbar.ps1`.

## Rilis

Naikkan `version` di `c-rust/Cargo.toml`, commit, lalu push tag `vX.Y.Z`. GitHub Actions membangun installer + zip portabel (`tools/package.ps1`) dan membuat Release. Lokal: `tools/package.ps1 -Version X.Y.Z` (butuh [Inno Setup 6](https://jrsoftware.org/isinfo.php) untuk installernya).

## Lisensi

**Source-available, bukan open source.** Kode boleh dibaca, tetapi tidak boleh disalin, disebarkan, atau dirilis ulang. Perubahan diterima lewat pull request, lihat [CONTRIBUTING.md](CONTRIBUTING.md). Teks lengkap: [LICENSE](LICENSE).
