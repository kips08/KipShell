# Berkontribusi ke KipShell

KipShell **bukan** open source. Kodenya boleh dibaca, tetapi tidak boleh disalin ke proyek lain,
disebarkan, atau dirilis ulang (lihat [LICENSE](LICENSE)). Perubahan diterima lewat **pull request**.

## Alur

1. Fork repo ini di GitHub (fork hanya untuk menyiapkan PR, jangan dipublikasikan di tempat lain).
2. Buat branch, ubah, lalu pastikan tes lolos:
   ```powershell
   tools/cargo.ps1 test
   tools/cargo.ps1 build --release
   ```
3. Kirim pull request ke `main` dengan penjelasan singkat: apa yang berubah dan kenapa.

Dengan mengirim PR, Anda menyatakan kode itu tulisan Anda sendiri (atau Anda berhak mengirimnya)
dan memberi pemilik KipShell izin memakainya sesuai bagian 3 di [LICENSE](LICENSE).

## Rilis

Rilis hanya dibuat oleh pemilik repo: naikkan `version` di `c-rust/Cargo.toml`, commit, lalu push
tag `vX.Y.Z`. GitHub Actions membangun installer dan zip portabel lalu membuat Release.
