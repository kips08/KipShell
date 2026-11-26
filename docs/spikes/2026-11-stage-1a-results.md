# Hasil Tahap 1A — Bar atas (26 Nov 2026)

Semua uji dijalankan dengan mod Windhawk "Mac Island & Dock - Fork" dimatikan.

| Butir | Hasil |
|---|---|
| Desktop: bar transparan, logo, "Desktop", jam | Lulus (dicek pengguna) |
| Jendela di-maximize | Lulus. **Perilaku diubah atas permintaan pengguna:** bar tetap tampil dengan warna jendela itu dan menyisakan strip 35 px, supaya tombol minimize/maximize/close tidak tertutup. Mode sembunyi + muncul saat mouse ke tepi atas tetap ada lewat `"bar.hideWhenMaximized": true` di `settings.json`, dan juga sudah dicek. |
| Video layar penuh (F11) | Lulus, bar tidak tampil (dicek pengguna) |
| Klik kiri logo → menu; klik kanan → Start | Lulus (dicek pengguna) |
| Jam sama dengan jam Windows ("Kam 26 Nov 15.40") | Lulus |
| Explorer restart | Lulus. Island yang sama tetap jalan, dan strip kembali (work area top 35). |
| Island dimatikan paksa | Lulus. Watchdog menjalankan ulang dalam < 1 s, dan strip milik jendela mati dilepas Explorer dalam 1 s. |

Screenshot: `img/stage-1a-canvas-*.png` (kanvas).

## RAM (build release, 10 menit, sampel per menit)

| Proses | Working set | Private | Target |
|---|---|---|---|
| island-dock | 22,1–26,1 MB | 6,9–8,9 MB | ≤ 60 MB ✅ |
| island-watchdog | 8,1–8,2 MB | 1,3–1,4 MB | < 5 MB (private) ✅ |

Semula Direct2D memakai GPU, dan island memakai 48 MB, karena driver Intel (igd*, d3d11) memakan sekitar 30 MB. Setelah render target diganti ke software, angkanya turun menjadi 22 MB tanpa perbedaan tampilan. Untuk strip setinggi 28 px dan animasi fade, CPU sudah cukup.

Island naik sekali di menit ke-5 (22 → 26 MB), lalu datar sampai menit ke-10. Kemungkinan besar itu cache nama aplikasi saat aplikasi baru difokuskan. Uji 24 jam ada di Tahap 7.

## Temuan lain

- Glyph `U+E782` yang di mod disebut "Windows logo" tidak ada di Segoe Fluent Icons maupun Segoe MDL2. Karena itu logo digambar sebagai empat kotak.
- Kanvas yang dilepas oleh destructor thread-local saat proses keluar membuat exit code menjadi 2170. Sekarang kanvas dilepas di akhir `bar_window::run`.

## Keputusan

Tahap 1A selesai. Berikutnya rencana 1B: dock, tray di bar, dan menyembunyikan taskbar.
