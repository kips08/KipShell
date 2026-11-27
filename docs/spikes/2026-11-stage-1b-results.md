# Hasil Tahap 1B — Dock, tray di bar, taskbar disembunyikan (27 Nov 2026)

Semua uji dijalankan dengan mod Windhawk "Mac Island & Dock - Fork" dimatikan, memakai build release lewat `island-watchdog.exe`. Island belum berjalan elevated (shell tidak admin), jadi ikon tray dari aplikasi elevated bisa belum tertangkap sampai autostart elevated dipakai.

| Butir | Hasil |
|---|---|
| Taskbar Windows hilang; dock muncul di tepi bawah, hilang 0,4 s setelah mouse menjauh | Lulus |
| Pin dari taskbar (Chrome, Explorer, Word), titik untuk aplikasi berjalan | Lulus. Word dan WhatsApp sempat muncul dobel / ikon generik; diperbaiki lewat pencocokan target shortcut dan AUMID paket. |
| Magnifikasi | Lulus (screenshot) |
| Klik kiri: buka / fokus / minimize; klik tengah: jendela baru; klik kanan: menu | Lulus (dicek pengguna) |
| **Masukan pengguna:** urutan dock berubah saat minimize | Diperbaiki: aplikasi tanpa pin menyimpan urutan pertama kali terlihat. |
| **Masukan pengguna:** tombol Start selalu ada di dock | Ditambahkan sebagai ikon pertama (kiri: Start, kanan: Win+X). |
| **Masukan pengguna:** aplikasi dengan beberapa jendela | Klik memunculkan panel preview live (thumbnail DWM + judul, jendela aktif bergaris biru) seperti taskbar Windows. Disetujui pengguna. |
| Tray di bar | **Diubah atas permintaan pengguna:** hanya ikon yang di-pin tampil di bar; panah membuka grid semua ikon, titik biru untuk pin/lepas. Pin awal diambil dari `trayPinned` mod. |
| Tombol Quick Settings | Lulus (membuka panel Wi-Fi/volume) |
| Jendela fullscreen (F11) | Lulus: dock tidak muncul walau mouse di tepi bawah; tanpa fullscreen dock muncul. Diuji dengan jendela borderless seukuran layar. |
| Explorer di-restart | Lulus. Island yang sama tetap jalan, taskbar baru disembunyikan lagi dalam ~2 s, tray terisi ulang (14+ ikon). |
| Island dimatikan paksa | Lulus. Watchdog mengembalikan taskbar dalam 0,7 s dan menjalankan island lagi dalam 1,4 s. Taskbar sempat tampil sekejap sekali sebelum disembunyikan lagi. |

Screenshot: `img/stage-1b-icons.png`.

## RAM (build release, 10 menit, sampel per menit)

| Proses | Working set | Private | Handle | Target |
|---|---|---|---|---|
| island-dock | 47,5–53,7 MB | 17,2–22,3 MB | 514–565 | ≤ 60 MB ✅ |
| island-watchdog | 8,0–8,3 MB | — | — | — |

Naik sekali di menit ke-2 (47,5 → 52,9 MB, handle 514 → 565). Itu bertepatan dengan uji restart Explorer, saat semua ikon tray didaftarkan ulang. Setelah itu datar sampai menit ke-10. Dibanding Tahap 1A (22–26 MB), tambahan sekitar 27 MB datang dari dock, cache ikon (maks 64), dan COM shell untuk pin dan AUMID.

## Temuan lain

- `TaskbarCreated` juga datang tanpa Explorer restart. Menghapus semua ikon tray setiap kali pesan itu datang membuat tray turun dari 7 ke 2 ikon; sekarang ikon hanya dihapus bila handle `Shell_TrayWnd` Explorer berganti.
- Di PowerShell, `$null` untuk parameter string P/Invoke dikirim sebagai `""`. Ini sempat terlihat seperti island hang saat ditutup. Satu hang asli (WM_CLOSE setelah memakai grid) terjadi sekali dan tidak bisa diulang dalam 5 percobaan; dicatat untuk review akhir.
- Klik pertama pada ikon dengan beberapa jendela, tepat setelah island di-restart, sekali tidak memunculkan panel preview. Belum diketahui penyebabnya.

## Belum dibuat

- Tombol tutup dan menu klik kanan di tiap preview jendela.
- Preview jendela yang di-minimize bisa kosong, tergantung aplikasinya.

## Keputusan

Tahap 1B selesai setelah review akhir seluruh branch.

## Review akhir

Reviewer terpisah: tidak ada temuan kritis. Dua temuan penting sudah diperbaiki (6dcd2b4):

- Jendela grid tray dan panel preview sekarang ditutup sebelum island keluar. Sebelumnya kanvas Direct2D-nya dilepas di dalam ExitProcess; ini kemungkinan besar penyebab hang saat ditutup yang pernah terjadi sekali. Dicek: 4 kali keluar bersih setelah grid/preview dipakai.
- `ShowWindowAsync` untuk jendela aplikasi lain dan taskbar Explorer, supaya aplikasi yang hang tidak membekukan bar dan dock.

Gejala "klik pertama tidak memunculkan preview" ternyata karena skrip uji mengklik sedikit di luar ikon yang membesar.

Minor yang ditunda:

1. Klik ikon multi-jendela kedua saat preview terbuka membuat dock bisa tersembunyi di bawah panel; klik ikon yang sama membuka ulang, bukan menutup.
2. `dock.json` / `tray.json` yang rusak diganti diam-diam dengan pin hasil impor.
3. Borrow RefCell ditahan saat `ShowWindow(SW_HIDE)` grid/preview dan saat ekstraksi ikon shell di render dock (event bisa terlewat, tidak panic).
4. Grid/preview hanya tertutup saat kehilangan fokus; bila `SetForegroundWindow` ditolak, keduanya tetap terbuka dan menahan dock.
5. Hook NAMECHANGE ikut terpicu oleh kontrol anak dan menjalankan ulang pemindaian jendela; perlu filter `GA_ROOT`.
6. Daftar di panel preview tidak diperbarui bila jendela ditutup; `icon_sources` mengalokasi per frame.
