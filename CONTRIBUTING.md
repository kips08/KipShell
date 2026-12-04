# Berkontribusi ke KipShell

Terima kasih sudah mampir! KipShell tumbuh dari pemakaian sehari-hari, jadi laporan bug, ide, dan
perbaikan kecil dari Anda benar-benar berpengaruh.

Sebelum mulai, satu hal penting: KipShell **source-available, bukan open source**. Kodenya boleh
dibaca, tetapi tidak boleh disalin ke proyek lain, disebarkan, atau dirilis ulang (lihat
[LICENSE](LICENSE)). Perubahan diterima lewat **pull request** ke repo resmi.

## Kontribusi yang disambut

- **Laporan bug**, terutama yang bisa diulang.
- **Perbaikan bug** dan peningkatan stabilitas.
- **Penghalusan tampilan dan gerak** yang tetap terasa seperti macOS dan ringan di CPU dan RAM.
- **Perbaikan teks antarmuka** (bahasa Indonesia) yang membuatnya lebih jelas.
- **Tes** untuk logika yang belum tercakup.
- **Ide fitur:** buka issue dulu sebelum menulis kode besar, supaya kita sepakat arahnya.

## Melaporkan bug

Buka issue dan sertakan:

- **Build Windows** (Settings → System → About, mis. `26200`), serta skala tampilan dan resolusi bila soal tampilan.
- **Versi KipShell** (dari Settings → Apps, atau nama file installer).
- **Langkah untuk mengulang**, apa yang Anda harapkan, dan apa yang terjadi.
- **Log** bila ada: `%LOCALAPPDATA%\KipShell\kipshell.log` (dan `kipshell.log.1`). Log hanya berisi
  pesan KipShell sendiri, bukan isi notifikasi, catatan, to-do, atau lirik, tapi tetap baca dulu
  sebelum menempelkannya.
- Screenshot atau rekaman layar bila membantu.

**Jangan pernah** menempelkan kata sandi, token, kunci API, atau data pribadi (nama, alamat,
isi catatan atau to-do) di issue maupun PR.

## Menyiapkan lingkungan

Butuh [rustup](https://rustup.rs). Toolchain Rust stable dengan target `x86_64-pc-windows-gnu`
dipasang otomatis lewat `c-rust/rust-toolchain.toml`.

```powershell
tools/cargo.ps1 test
tools/cargo.ps1 build --release
```

`tools/cargo.ps1` menjalankan cargo di dalam `c-rust/` dan menyiapkan SQLite dari
`winsqlite3.dll` milik Windows, jadi selalu pakai skrip itu, bukan `cargo` langsung.

Kalau taskbar Windows hilang saat mencoba build Anda, jalankan
`powershell -NoProfile -ExecutionPolicy Bypass -File tools\restore-taskbar.ps1` dari root repo.

## Alur pull request

1. Fork repo ini di GitHub. Fork hanya untuk menyiapkan PR; jangan dipublikasikan di tempat lain.
2. Buat branch dari `main`, ubah, lalu pastikan `tools/cargo.ps1 test` dan
   `tools/cargo.ps1 build --release` lolos.
3. Kirim pull request ke `main` dengan penjelasan singkat: apa yang berubah dan kenapa. Sertakan
   screenshot untuk perubahan tampilan.

## Gaya kode

- **Ikuti konvensi yang sudah ada** di file yang Anda ubah: penamaan, struktur, dan gaya komentar.
- **PR kecil dan fokus:** satu perbaikan atau fitur per PR lebih cepat ditinjau.
- **Logika masuk `c-rust/crates/core`** dan diberi tes di sana; kode Windows (`crates/win`) dibuat
  setipis mungkin.
- Komentar menjelaskan *kenapa*, bukan *apa*.
- Teks antarmuka berbahasa Indonesia, singkat dan jelas.
- Jangan menambah dependensi baru tanpa alasan kuat.

## Lisensi kontribusi

Dikutip dari bagian 3 [LICENSE](LICENSE):

> By submitting a pull request, issue, patch or other contribution you confirm that you wrote it
> or have the right to submit it, and you grant the copyright holder a perpetual, worldwide,
> non-exclusive, royalty-free, irrevocable licence to use, copy, change, relicense and distribute
> your contribution as part of KipShell or otherwise. Contributions are unpaid, and there is no
> obligation to accept them.

## Rilis

Rilis hanya dibuat oleh pemilik repo: naikkan `version` di `c-rust/Cargo.toml`, commit, lalu buat
paket dengan `tools/package.ps1 -Version X.Y.Z` dan unggah ke halaman Releases.
