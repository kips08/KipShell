# Island Dock

Bar atas ala macOS + dock untuk Windows 11, tanpa Windhawk. Ditulis dengan Rust, hemat RAM, dan diawasi watchdog supaya tidak pernah hilang tanpa pulih sendiri.

- Desain: [docs/superpowers/specs/2026-11-26-island-dock-design.md](docs/superpowers/specs/2026-11-26-island-dock-design.md)
- Rencana kerja: [docs/superpowers/plans/](docs/superpowers/plans/)

## Build

Membutuhkan Rust stable dengan target `x86_64-pc-windows-gnu`, yang dipasang lewat `rustup`.

```powershell
cd c-rust
cargo test
cargo build --release
```

Hasil build: `c-rust/target/release/island-dock.exe` dan `island-watchdog.exe`.

## Darurat

Jika taskbar Windows hilang dan tidak kembali, jalankan `tools/restore-taskbar.ps1`.

## Lisensi

GPL-3.0, lihat [LICENSE](LICENSE).
