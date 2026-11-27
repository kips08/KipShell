# Bar: gerakan, hover, dan popover gaya macOS — Dokumen Desain

Tanggal: 2026-11-28. Melanjutkan spec utama `docs/superpowers/specs/2026-11-26-island-dock-design.md` (bagian "Bar atas") setelah tahap 2 dan 3.

## 1. Maksud dan alasan

Setelah memakai tahap 2–3, pengguna kurang sreg dengan empat hal:

1. **Kecepatan animasi** tidak terasa seperti Windows 11 di laptopnya. Panel tumbuh dengan pegas ±0,45 dtk dan memantul; item mengecil ke 0,76× lalu memantul saat diklik. Flyout Windows 11 cepat di awal, melambat di akhir, dan tidak memantul.
2. **Wi-Fi/suara/baterai, CPU/RAM, dan cuaca** tampil sebagai tombol terpisah, tetapi semuanya membuka panel yang sama. Terasa "kureng".
3. **Efek hover** jelek. Pengguna ingin seperti macOS.
4. **Urutan item** di bar belum bisa diatur.

Arah yang dipilih pengguna: **gaya macOS, tapi enteng**. Rujukan yang dilihat adalah MacShell (menu bar macOS untuk Hyprland). Dari kodenya: popup muncul dengan fade 0,22 dtk plus membesar 0,94→1 dalam 0,32 dtk dan menutup dalam 0,18 dtk; hover berupa perubahan warna 0,09–0,16 dtk; urutan item diatur dengan daftar `barWidgets` di `settings.json`.

## 2. Sasaran

### Hover dan klik (dipilih pengguna: "hover A" di mockup)
- Hover berupa kotak membulat halus: radius 5 px, tinggi 22 px, warna teks bar pada alpha 0,18. Ia muncul dan hilang dengan fade linear 0,09 dtk, tanpa gerakan apa pun.
- Item yang popover-nya terbuka tetap menyala.
- Saat ditekan, kotak itu menjadi alpha 0,26. *(Usulan saya, belum dikoreksi pengguna.)* Efek mengecil-memantul (press squish) dihapus dari bar.

### Popover (dipilih pengguna: "popup 2" di mockup)
- **Muncul:** opacity 0→1 dalam 0,22 dtk (ease-out cubic), sekaligus membesar 0,94→1 dalam 0,32 dtk (ease-out quint). Titik asalnya tepi atas tengah popover, tepat di bawah itemnya.
- **Menutup:** opacity →0 dan skala →0,97 dalam 0,18 dtk (ease-out cubic).
- Kurva berbasis waktu, bukan pegas, dan tidak ada pantulan. Ini juga berlaku di dalam popover: tombol dan pil hover di panel kontrol dan panel media kehilangan efek pegas/mengecil dan memakai hover A yang sama.
- Popover menutup saat: fokus hilang (klik di luar), Esc, klik kedua pada item yang sama, atau itemnya hilang dari bar (misalnya media berhenti).
- **Pindah antar item:** klik item lain saat popover terbuka langsung pindah ke popover item itu. Hover ke item lain saat popover terbuka juga pindah, seperti menu bar macOS. Saat pindah, posisi dan ukuran bergeser dalam 0,2 dtk (ease-out cubic) sementara isinya berganti dengan crossfade 0,12 dtk. *(Usulan saya.)*
- **Hover ke item tanpa popover** (ikon tray, jam, logo, nama aplikasi, ruang kosong) saat popover terbuka: popover tetap terbuka. Klik di item itu menutup popover lalu menjalankan aksi item seperti biasa. Panah tray tetap membuka jendela tray overflow tersendiri (tidak dilebur), dan membukanya menutup popover.
- **Media dan lirik** berbagi satu halaman popover. Item `media` membuka tampilan player, item `lyrics` membuka tampilan lirik. Pindah di antara keduanya hanya mengganti tampilan di dalam halaman (crossfade 0,12 dtk), tanpa geser/ubah ukuran.

### Animasi lain dipercepat, tanpa pantulan *(usulan saya)*
- Ganti judul lagu di bar: 0,3 dtk ease-out cubic, menggantikan pegas 0,55 dtk.
- Ganti baris lirik di bar: tetap 0,3 dtk, tetapi dengan ease-out cubic.
- Bar muncul dan hilang (di atas jendela maximized dan sejenisnya): 0,25 dtk masuk dan 0,2 dtk keluar, ease-out, menggantikan pegas 1,25 / 0,95 dtk.
- Panel media (player/lirik) ikut memakai gerakan popover di atas, bukan efek "tumbuh dari item" yang sekarang.

### Tiap item punya popover sendiri (dipilih pengguna: gaya macOS)
Status yang sekarang satu pil dipecah menjadi tiga item: Wi-Fi, suara, dan baterai. Masing-masing punya hover dan popover sendiri. Ditambah satu item baru, **Control Center**.

| Item | Popover | Lebar (usulan) |
|------|---------|----------------|
| Wi-Fi | Lihat bagian Wi-Fi di bawah | 300 |
| Suara | Slider volume dengan tombol mute, daftar output dengan tanda centang, tautan "Pengaturan suara…" (`ms-settings:sound`) | 300 |
| Baterai | Persen besar, status (mengisi / sisa waktu bila Windows tahu), tautan "Pengaturan baterai…" (`ms-settings:batterysaver`) | 260 |
| CPU/RAM | Grafik CPU dan RAM 1 menit dengan nilai sekarang, tautan "Buka Task Manager" | 300 |
| Cuaca | Kondisi sekarang (emoji, suhu, teks kondisi, nama tempat), suhu terasa, kelembapan, angin, tertinggi/terendah hari ini, waktu pembaruan | 300 |
| Control Center | Isi panel kontrol lengkap yang sekarang (tile Wi-Fi dan Bluetooth, slider, output, baterai, grafik, cuaca, "Pengaturan Windows lainnya") | 340 |
| Media | Panel player dan lirik tahap 3 | 400 |
| Jam | Tetap membuka kalender dan notifikasi Windows (Win+N), tanpa popover | — |

Cuaca perlu beberapa nilai tambahan dari Open-Meteo dalam permintaan yang sama: suhu terasa, kelembapan, angin, dan tertinggi/terendah harian.

### Wi-Fi (dipilih pengguna: bisa memilih dan menyambung dari popover)
- **Kepala:** "Wi-Fi" dan sakelar on/off radio.
- **Jaringan sekarang:** nama, ikon sinyal, ikon gembok bila berpassword, tanda tersambung.
- **"Jaringan lain":** jaringan di sekitar, diurutkan menurut sinyal. Jaringan yang sama dari beberapa access point digabung menjadi satu baris. Kira-kira 8 baris terlihat, sisanya bisa di-scroll.
- **Pemindaian:** dimulai saat popover dibuka (`WlanScan`), lalu daftarnya diperbarui tiap ±4 dtk selama popover terbuka. Tidak ada pemindaian saat popover tertutup.
- **Menyambung:**
  - Jaringan yang pernah dipakai (sudah ada profil Windows) langsung tersambung dengan satu klik. Bila gagal karena password lama sudah tidak cocok, baris itu menampilkan kolom password. Profil lama disalin dulu; profil hanya diganti bila password baru berhasil tersambung, dan bila gagal salinan lama dipulihkan apa adanya.
  - Jaringan terbuka langsung tersambung.
  - Jaringan baru berpassword WPA2/WPA3-Personal: baris itu melebar dan menampilkan **kolom password di dalam popover** dengan tombol lihat/sembunyikan dan tombol "Sambung". Enter menyambung, Esc membatalkan, Ctrl+V menempel. Windows tidak punya dialog password yang bisa dipanggil aplikasi lain, jadi kolom ini kita buat sendiri.
  - Password disimpan sebagai profil Wi-Fi Windows per pengguna (flag `WLAN_PROFILE_USER`, tidak terlihat akun Windows lain) dengan sambung otomatis aktif, lalu `WlanConnect`.
  - Jaringan Enterprise (802.1X) dan jaringan tersembunyi membuka daftar jaringan Windows (`ms-availablenetworks:`). Keduanya tidak ditangani sendiri.
- **Status:** saat menyambung, baris menampilkan "Menyambung…". Bila gagal dalam ±15 dtk atau password ditolak, muncul "Password salah" atau "Tidak bisa tersambung", dan profil yang baru dibuat untuk percobaan itu dihapus lagi. Profil lama milik pengguna tidak pernah dihapus, dan hanya diganti dalam kasus password lama di atas setelah sambungan baru berhasil.
- **Izin lokasi:** bila Windows menolak daftar jaringan karena izin lokasi mati (Windows 11 24H2+), daftar diganti satu baris "Nyalakan akses lokasi untuk melihat jaringan" yang membuka `ms-settings:privacy-location`.
- **Tautan:** "Pengaturan Wi-Fi…" (`ms-settings:network-wifi`).

### Dock (diminta pengguna: hover seperti dock macOS Tahoe)
- Pembesaran ikon di bawah kursor sudah ada dan tetap (maks 1,7×, jangkauan 150 px, mengikuti kursor tanpa pantulan).
- **Baru: label nama aplikasi saat hover.** Pil kecil berisi nama aplikasi muncul di atas ikon yang sedang dibesarkan. Latarnya gelap semi-transparan seperti popover, dengan font teks bar. Label muncul dengan fade 0,09 dtk linear dan ikut bergeser bersama ikonnya. Saat kursor pindah ke ikon lain, label langsung berganti tanpa fade ulang. Label hilang dengan fade 0,09 dtk saat kursor keluar dari dock, saat ikon diklik, atau saat menu klik kanan terbuka.
- Dock muncul dan hilang memakai ease-out cubic (0,25 dtk masuk, 0,2 dtk keluar), menggantikan pegas yang sedikit memantul.
- Lompatan ikon saat aplikasi dibuka atau minta perhatian tetap ada, karena dock macOS juga melakukannya.

### Urutan item bisa diatur
- Kiri tetap: logo Windows, lalu nama aplikasi aktif.
- Kanan diatur dengan kunci baru `bar.items` di `settings.json`: daftar id dari kiri ke kanan. Item yang tidak dicantumkan disembunyikan.
- Id yang tersedia: `tray` (ikon tray yang dipin beserta panahnya), `lyrics`, `media`, `weather`, `usage`, `wifi`, `volume`, `battery`, `controlCenter`, `clock`.
- Bawaan bila kunci tidak ada:
  `["tray", "lyrics", "media", "weather", "usage", "wifi", "volume", "battery", "controlCenter", "clock"]`
- Id yang tidak dikenal diabaikan. Id yang muncul dua kali hanya dipakai yang pertama. Daftar kosong berarti hanya sisi kiri yang tampil.
- Kunci lama tetap berlaku: `bar.weather: false` dan `bar.usage: false` tetap menyembunyikan itemnya, dan `bar.batteryPercent` tetap mengatur teks persen baterai.
- Seperti kunci lain, pengaturan dibaca saat island mulai. Mengubahnya perlu restart island.

## 3. Bukan sasaran

- Mengubah ukuran pembesaran dock atau menambah pengaturan dock baru.
- Efek kaca/blur sungguhan (liquid glass). Popover memakai latar gelap semi-transparan seperti panel sekarang.
- Pemindaian Wi-Fi di latar belakang, jaringan Enterprise, dan jaringan tersembunyi.
- Mengubah urutan item lewat seret-lepas atau lewat layar pengaturan. Pengaturan hanya lewat `settings.json`.
- Membaca ulang `settings.json` saat sedang berjalan.

## 4. Anti-sasaran (gagal walaupun secara teknis jalan)

- Password Wi-Fi tercatat di log, file, atau pesan kesalahan, atau tertinggal di memori lebih lama dari yang perlu.
- Profil Wi-Fi milik pengguna terhapus, atau berubah tanpa sambungan baru yang berhasil.
- Popover terasa lambat, memantul, atau patah-patah.
- RAM atau CPU saat diam naik terasa. Batas: RAM maksimal +5 MB dibanding sekarang; tidak ada timer yang berjalan saat semua popover tertutup.
- Fungsi yang sudah ada hilang: tile, slider, daftar output, grafik, panel media, seek, lirik.
- UI thread menunggu Wi-Fi (scan atau connect).

## 5. Batasan

- Semua batasan spec utama tetap berlaku:
  - island berjalan elevated;
  - `unsafe` hanya di crate `win`, masing-masing dengan `// SAFETY:`;
  - wndproc dibungkus `catch_unwind`;
  - tidak ada borrow `RefCell` yang ditahan melewati pemanggilan yang bisa memompa pesan;
  - pekerjaan sistem dilakukan di worker thread.
- Pemindaian dan penyambungan Wi-Fi berjalan di worker `slow`, lewat perintah baru. Hasilnya masuk ke `Snapshot` (daftar jaringan dan status penyambungan).
- Satu jendela popover dengan satu kanvas, digambar hanya saat terbuka atau sedang beranimasi.
- Teks antarmuka berbahasa Indonesia.

## 6. Pendekatan yang dipertimbangkan

1. **Satu jendela popover bersama — dipilih pengguna.** Semua popover menjadi halaman di satu jendela: suara, baterai, CPU/RAM, cuaca, Wi-Fi, Control Center, dan media. Panel kontrol dan panel media yang sekarang dilebur ke situ.
   - Paling ringan: satu kanvas, satu jendela.
   - Gerakannya seragam, dan pindah antar item terasa seperti menu bar macOS.
   - Biayanya: kode panel lama perlu dirapikan.
2. **Satu jendela per popover.** Kode per popover lebih sederhana, tetapi tiap jendela membawa kanvasnya sendiri, sehingga RAM bertambah, dan perilaku buka-tutup bisa beda-beda. Bertentangan dengan "enteng".
3. **Menambah halaman ke panel kontrol yang ada.** Paling sedikit kode baru, tetapi lebarnya tetap 340 px dan gerakan lamanya terbawa. Kurang terasa macOS.

## 7. Yang diputuskan pengguna

- Gaya macOS, tetapi enteng.
- Hover A: kotak membulat halus, fade cepat, tanpa gerakan.
- Popup 2: popover macOS (fade dan membesar dari 94 %).
- Tiap item punya popover sendiri, ditambah satu tombol Control Center.
- Wi-Fi bisa memilih dan menyambung jaringan dari popover.
- Satu jendela popover bersama (pendekatan 1).
- Urutan item diatur sendiri lewat pengaturan.

## 8. Yang diputuskan oleh saya (bisa dikoreksi pengguna)

- Saat ditekan, hover menjadi alpha 0,26, tanpa efek mengecil-memantul.
- Hover ke item lain saat popover terbuka langsung pindah popover. Pindah memakai geser dan ubah ukuran 0,2 dtk dengan crossfade isi 0,12 dtk.
- Judul lagu dan lirik 0,3 dtk ease-out; bar muncul 0,25 dtk dan hilang 0,2 dtk.
- Isi dan lebar tiap popover sesuai tabel di atas, termasuk nilai cuaca tambahan.
- Kolom password Wi-Fi ada di dalam popover; profil percobaan yang gagal dihapus lagi.
- Format `bar.items`, daftar id, dan urutan bawaannya.
- Dock: label nama saat hover, muncul/hilang tanpa pegas; pembesaran dan lompatan tetap.
- Tanpa pantulan juga di dalam popover; hover ke item tanpa popover membiarkan popover terbuka; tray overflow tetap jendela sendiri.
- Media dan lirik satu halaman; pindah di antaranya hanya crossfade.
- Password lama tidak cocok: minta password baru, ganti profil hanya bila berhasil.
- Profil baru per pengguna dengan sambung otomatis; izin lokasi mati ditampilkan sebagai baris tautan.
- Kunci lama `bar.weather` dan `bar.usage` tetap dihormati.

## 9. Yang diserahkan ke pembangun

- Glyph Segoe Fluent untuk Control Center, gembok, dan sinyal Wi-Fi.
- Ukuran piksel di dalam tiap popover, selama mengikuti gaya panel yang ada (padding, kartu, font).
- Cara memecah dan merapikan kode `control_panel.rs` dan `media_panel.rs` ke dalam jendela popover bersama.
- Struktur data jaringan Wi-Fi di `Snapshot` dan nama perintah worker-nya.
- Format XML profil WLAN (WPA2-Personal AES, WPA3-SAE) dan cara mendeteksi password ditolak (notifikasi WLAN atau polling status).
