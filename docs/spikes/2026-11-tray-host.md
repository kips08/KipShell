# Spike: tray host tanpa injeksi (26 Nov 2026)

Cara kerja: jendela `Shell_TrayWnd` milik kita (topmost, 0×0) menerima `WM_COPYDATA`
dari `Shell_NotifyIcon` lebih dulu, mencatat ikonnya, lalu **selalu** meneruskan pesan
yang sama ke tray Explorer. Tidak ada DLL yang disuntikkan ke proses lain.

Dijalankan dengan: `cargo run -p island-win --example tray_spike` (+ `TRAY_SPIKE_LOG` untuk cek otomatis).

| Syarat lulus (spec bagian 5) | Hasil |
|---|---|
| Semua ikon tercetak dalam 2 detik | **Sebagian.** 13 ikon dalam 2 detik, 16 dalam 3,3 detik. Setiap aplikasi menambahkan ulang ikonnya dengan kecepatannya sendiri setelah TaskbarCreated, jadi batas 2 detik tidak bisa dijamin oleh kita. |
| `c`/`r` membuka jendela/menu yang benar | **Lulus** (klik kanan Windhawk membuka menunya; Explorer tetap merespons). |
| Flyout volume, jaringan, Action Center tetap jalan | **Belum dicek.** Perlu dilihat langsung oleh pengguna. |
| Membuka/menutup aplikasi tray mengubah daftar | **Lulus untuk ikon basi:** ikon yang jendelanya hilang tanpa NIM_DELETE dibuang tiap 5 detik. Pengecekan buka/tutup secara langsung belum dilakukan. |
| Explorer restart → daftar terisi ulang | **Lulus.** 15 ikon sebelum restart, 13 dalam 12 detik setelahnya. Sebelum perbaikan jumlahnya 22 karena ikon lama milik Explorer tetap tercatat. |

## Masalah yang ditemukan dan perbaikannya

- `uTimeout` dan `uVersion` memakai offset yang sama. Versi sekarang hanya dibaca dari `NIM_SETVERSION`. Sebelumnya IDM tercatat sebagai v4294967294.
- Ikon menumpuk setelah Explorer restart. Sekarang daftar dikosongkan saat TaskbarCreated, dan ikon yang jendelanya sudah mati dibuang (`TrayStore::clear` / `retain`).
- Ikon yang hanya punya GUID (misalnya WhatsApp, hwnd = 0) sengaja dipertahankan saat `retain`.
- Catatan untuk tahap berikutnya: `taskbar::hide` memakai `FindWindow("Shell_TrayWnd")`. Kalau dijalankan dalam satu proses dengan tray host, panggilan itu akan menemukan jendela kita, jadi harus memakai `explorer_tray`.

## Keputusan

Tray host layak dilanjutkan; fallback (satu tombol overflow) belum dibutuhkan.
Masih ada dua hal yang perlu dicek langsung oleh pengguna: flyout Windows dan
jumlah ikon dibanding tray Explorer yang terlihat.
