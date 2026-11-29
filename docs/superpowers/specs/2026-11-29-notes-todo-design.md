# Notes + To-do + Pengingat — Dokumen Desain

Tanggal: 2026-11-29. Tahap 4 dari spec utama `docs/superpowers/specs/2026-11-26-island-dock-design.md` (bagian 2 "Notes dan to-do", bagian 7 "Data"). Yang sudah diputuskan di sana tidak dibuka ulang; dokumen ini menambahkan bentuk UI dan cara membangunnya.

## 1. Maksud dan alasan

Pengguna dulu memakai notes dan to-do di mod Windhawk dan ingin versi yang **jauh lebih lengkap**: deadline dengan jam, prioritas, subtask, pengingat. Ini satu-satunya fitur inti dari daftar awal yang belum ada di KipShell. Tahap berikutnya (pencarian cepat, backup Google Drive) bergantung pada data ini.

Tidak ada data notes/to-do lama untuk diimpor: fitur notes mod mati secara default (`islandNotes = 0`) dan tidak ditemukan data tersimpan. Impor dari mod (spec utama bagian 8) **dicoret**.

## 2. Sasaran

### Bentuk (dipilih pengguna: "Jendela + popup bar")
- **Jendela Notes & To-do**: jendela biasa bergaya macOS Notes/Reminders, dibuka dari popup bar dan dari menu logo Windows (di samping "Pengaturan KipShell").
- **Popup bar**: item bar baru untuk melihat dan mencentang to-do hari ini, menambah to-do cepat, dan membuka jendela.

### Jendela (usulan saya)
```
┌──────────────┬────────────────────────┬──────────────────────────────┐
│ 🔍 Cari       │ Hari ini          + │ Judul ______________________ │
│              │ ○ Kirim laporan  14.00 │ ◷ Kam 4 Des 14.00   ! Tinggi │
│ TO-DO        │   ! Tinggi · Kantor    │ Grup: Kantor                 │
│  Hari ini  3 │ ○ Bayar listrik        │ ─ Subtask ─                  │
│  Terlambat 1 │ ● Beli kopi  (selesai) │ ○ draft   ○ kirim   + tambah │
│  Akan datang │                        │ ─ Catatan ─                  │
│  Semua       │                        │ [kotak teks banyak baris]    │
│  ▸ Kantor    │                        │                              │
│  ▸ Rumah     │                        │                              │
│ NOTES        │                        │                              │
│  📌 Semua     │                        │                              │
│  ▸ Ide       │                        │                              │
│    ▸ Proyek  │                        │                              │
│ + Grup       │                        │                              │
└──────────────┴────────────────────────┴──────────────────────────────┘
```
- **Kiri (sidebar)**: kolom cari, bagian TO-DO (Hari ini, Terlambat, Akan datang, Semua, lalu grup to-do), bagian NOTES (Semua, lalu grup note bertingkat), tombol "+ Grup". Angka di samping tampilan = jumlah to-do belum selesai. Klik kanan grup: Ganti nama, Hapus, Grup baru di dalamnya (notes saja).
- **Tengah (daftar)**: judul tampilan + tombol "+".
  - To-do: lingkaran centang, judul, deadline (merah kalau terlambat), prioritas, grup. Yang selesai turun ke bawah, redup, dan bisa disembunyikan.
  - Notes: yang di-pin di atas, lalu urut terakhir diubah. Tiap baris: judul dan baris pertama isi.
  - Cari menyaring note dan to-do di semua tampilan berdasarkan judul dan isi.
- **Kanan (detail)**:
  - To-do: judul, deadline (tanggal + jam, bisa dikosongkan), prioritas (Tidak ada/Rendah/Sedang/Tinggi), grup, pengingat, subtask (satu tingkat: centang, judul, tambah, hapus), deskripsi.
  - Note: judul, pin, grup, isi.
- Simpan otomatis: perubahan disimpan 0,5 dtk setelah berhenti mengetik dan saat pindah item atau jendela ditutup. Tidak ada tombol Simpan.
- Hapus (tombol atau Del di daftar) memindahkan item ke "Baru dihapus" (tampilan di bawah sidebar, muncul hanya kalau ada isi). Dari sana bisa dipulihkan. Hilang permanen setelah 30 hari (spec utama).
- Ukuran dan posisi jendela diingat.

### Markdown (usulan saya)
Isi note **disimpan sebagai Markdown dan diedit sebagai teks biasa**, seperti di editor Markdown polos. Tampilan Markdown yang dirender (judul tebal, daftar berpoin) **tidak** dibuat di tahap ini. Alasannya: kotak teks bawaan Windows tidak bisa merender, dan renderer sendiri butuh editor sendiri.

### Popup bar
- Item bar baru `todo` (ikon centang Segoe Fluent), di antara Control Center dan jam pada urutan default. Bisa diatur seperti item lain lewat `bar.items`. Pengguna yang sudah punya daftar `bar.items` tersimpan mendapat `todo` disisipkan sekali sebelum `clock` *(usulan saya)*. Badge kecil berisi jumlah to-do terlambat + hari ini yang belum selesai (kosong kalau 0).
- Isi popup (lebar seperti popover lain):
  - Judul "To-do hari ini".
  - Kotak satu baris "Tambah to-do…": Enter menambah to-do tanpa deadline di grup default ("Tugas"). Kalau teksnya diawali `#`, masuk ke Notes sebagai note baru.
  - Bagian "Terlambat" (merah), "Hari ini", lalu "Tanpa tanggal" (to-do tanpa deadline yang belum selesai, terbaru dulu): maksimal 8 baris total, dengan centang dan jam. Dengan begitu to-do yang baru ditambah lewat kotak cepat langsung terlihat *(usulan saya)*. Badge hanya menghitung Terlambat + Hari ini. Klik centang = selesai (dengan animasi singkat). Klik baris = buka jendela pada to-do itu.
  - Tombol "Buka Notes & To-do".

### Pengingat
- Per to-do: Tidak ada / Saat deadline / 5 / 15 / 30 menit / 1 jam / 1 hari sebelum. Boleh lebih dari satu. To-do baru yang diberi deadline otomatis mendapat "Saat deadline" + "15 menit sebelum" (spec utama bagian 8).
- Pengingat tampil sebagai **notifikasi Windows dari "KipShell"** saja. Spec utama menyebut banner di bar sekaligus toast; banner di bar untuk semua notifikasi adalah bagian tahap 6, jadi ditunda ke sana *(usulan saya)*. Toast Windows sendiri sudah muncul sebagai banner di layar: judul to-do, jam deadline, dan tombol "Selesai" serta "Tunda 10 menit". Klik notifikasi membuka jendela pada to-do itu.
- Kalau KipShell tidak berjalan saat waktunya, pengingat yang terlewat (kurang dari 24 jam) muncul begitu KipShell jalan lagi, maksimal 3 sekaligus. Yang lebih lama ditandai terlewat tanpa notifikasi.
- Mengubah deadline mengatur ulang pengingat yang belum berbunyi. To-do yang selesai tidak memunculkan pengingat.
- Jangan Ganggu Windows dihormati oleh Windows sendiri (notifikasi masuk ke panel jam).

## 3. Bukan sasaran
- Markdown yang dirender, gambar atau lampiran di note.
- To-do berulang (harian/mingguan). Mungkin nanti.
- Subtask bertingkat lebih dari satu.
- Drag-and-drop untuk mengurutkan. Urutan to-do: terlambat dulu, lalu deadline terdekat, lalu prioritas, lalu waktu dibuat. Notes: pin lalu terakhir diubah.
- Sinkronisasi atau backup Google (tahap 5) dan pencarian cepat global (tahap 6), tapi skema dan API data harus siap untuk keduanya.
- Impor dari mod (tidak ada datanya).

## 4. Anti-sasaran
- **Note atau to-do hilang**: crash di tengah mengetik, file rusak, atau hapus tak sengaja tanpa jalan pulih.
- Teks yang diketik pengguna masuk ke log. Isi note/to-do tidak boleh dicatat di log, sama seperti teks notifikasi.
- RAM saat diam naik jelas. Jendela tertutup = kontrol dan render target-nya dibuang. Target total ≤ 60 MB tetap berlaku.
- Pengingat tidak muncul atau muncul dua kali.
- Mengetik terasa lambat (setiap ketikan menulis ke disk).

## 5. Batasan
- Rust, crate `win` untuk semua `unsafe` (dengan komentar `// SAFETY:`), logika murni di crate `core` dengan test. Wndproc dibungkus `catch_unwind`. Tidak memegang borrow RefCell melewati pemanggilan yang memompa pesan (kontrol bawaan Windows memompa pesan di banyak tempat: `SetWindowText`, DateTimePicker).
- Bahasa UI Indonesia. Font Segoe UI Variable, ikon Segoe Fluent Icons.
- Windows 11 24H2+.
- Penyimpanan: SQLite (`rusqlite` bundled), mode WAL, file `%APPDATA%\KipShell\data.db`, skema dari spec utama bagian 7.

## 6. Pendekatan yang dipertimbangkan

| | Isi jendela | Hasil |
|---|---|---|
| **A. Jendela biasa: kontrol teks bawaan Windows + gambar Direct2D sendiri** *(dipilih)* | Sidebar, daftar, chip prioritas, tombol digambar Direct2D seperti jendela Pengaturan. Judul, isi note, deskripsi, kolom cari, dan subtask baru memakai kontrol EDIT bawaan (dark). Deadline memakai DateTimePicker bawaan. | Seleksi, copy-paste, undo, IME, scroll gratis. Pekerjaan wajar. |
| B. Semua digambar sendiri, termasuk editor | Editor teks banyak baris buatan sendiri | Berbulan-bulan untuk menyamai kotak teks bawaan (seleksi, IME, undo). Ditolak. |
| C. WebView2 | UI HTML | RAM 100 MB+, melanggar target. Ditolak. |

Penyimpanan: SQLite sudah diputuskan di spec utama (tahan crash, siap backup Drive dengan backup API, siap pencarian). File JSON dipertimbangkan dan ditolak karena backup dan pencarian di tahap berikutnya.

Pengguna menyerahkan cara membangun ke saya; A dipilih oleh saya.

## 7. Desain teknis (usulan saya)

### Data (`core::notes` untuk model dan aturan, `win::store` atau modul baru untuk SQLite)
- Skema spec utama bagian 7 apa adanya, plus kolom `reminders.offset_min` (menit sebelum deadline) supaya pengingat bisa dihitung ulang saat deadline berubah, dan `reminders.snoozed_until`.
- Grup default dibuat saat database pertama kali dibuat: "Tugas" (to-do) dan "Catatan" (notes). Grup default tidak bisa dihapus.
- Menghapus grup: isinya pindah ke grup default (tidak ikut terhapus).
- Penulisan dari satu thread: semua akses database lewat satu thread pekerja `store` dengan perintah (`Command`) dan snapshot, seperti pola `system/mod.rs`. Thread UI tidak pernah menunggu disk.
- `PRAGMA journal_mode=WAL; synchronous=NORMAL;` dan cek `PRAGMA integrity_check` saat start. Kalau rusak: file disalin ke `data.corrupt-<waktu>.db`, pengguna diberi tahu, dan data dipulihkan seperti di bawah.
- Salinan lewat backup API SQLite ke `%APPDATA%\KipShell\backup\`: tiap jam bila ada perubahan (24 terakhir disimpan) dan satu per hari (7 terakhir). Kehilangan terburuk saat file rusak: perubahan ≤ 1 jam *(usulan saya)*.
- Saat rusak, sebelum memulihkan dari salinan: baris yang masih terbaca dari file rusak disalin per tabel ke database baru (baris yang gagal dibaca dilewati), lalu baris dari salinan terakhir yang tidak ada di sana ditambahkan (berdasarkan `id`, ambil `updated_at` terbaru). Kalau file rusak tak bisa dibuka sama sekali: pulih dari salinan terakhir. Pengguna diberi tahu sekali lewat notifikasi *(usulan saya)*.
- Subtask adalah baris `tasks` dengan `parent_task_id`, tetapi **hanya tampil di dalam induknya**: tidak dihitung di angka sidebar dan badge, tidak muncul sendiri di Hari ini/cari/Baru dihapus, tidak punya deadline atau pengingat sendiri. Menghapus induk ikut menghapus (lunak) subtasknya *(usulan saya)*.
- Aturan murni yang dites di `core`: tampilan Hari ini/Terlambat/Akan datang dari waktu sekarang (zona waktu lokal), urutan to-do dan notes, waktu pengingat dari deadline + offset, pengingat terlewat (< 24 jam, maks 3), penyaringan cari, penghapusan setelah 30 hari, parse input cepat (`#` = note).

### Jendela (`win::notes_window`)
- Jendela top-level biasa (bukan layered) dengan backdrop Mica (`DwmSetWindowAttribute(DWMWA_SYSTEMBACKDROP_TYPE)`, mode gelap). Direct2D HWND render target untuk area yang digambar sendiri.
- Kontrol anak: EDIT (judul, cari, subtask baru: satu baris; isi/deskripsi: `ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN` + scroll), DateTimePicker (tanggal dan jam, `DTS_SHOWNONE` untuk tanpa deadline). Warna dark lewat `WM_CTLCOLOREDIT` dan tema `DarkMode_Explorer`/`DarkMode_CFD` (`SetWindowTheme`, terdokumentasi). Kontrol dibuat saat jendela dibuka dan dihancurkan saat ditutup.
- Batas panjang: judul 300 karakter, isi note 1 MB (EM_SETLIMITTEXT).
- Pola kode: seperti `settings_window.rs` (thread UI yang sama, satu instance, dibuka lagi = dibawa ke depan).

### Popup bar (`win::popover::todo`)
- Halaman popover baru `PageId::Todo`, item `ItemId::Todo`, membaca snapshot dari thread `store`. Kotak satu baris memakai input teks popover yang ada (seperti kolom password Wi-Fi), tanpa logging.

### Pengingat (`win::reminders`)
- Thread `store` menghitung pengingat berikutnya dan memeriksa tiap 30 dtk (atau tepat saat waktunya, mana yang lebih dulu).
- Notifikasi lewat `ToastNotificationManager::CreateToastNotifierWithId(AUMID)` dengan AUMID `KipShell`. Windows mewajibkan aplikasi tanpa paket punya shortcut Start Menu dengan AUMID itu: KipShell membuat/memperbarui `%APPDATA%\Microsoft\Windows\Start Menu\Programs\KipShell.lnk` (IShellLink + `PKEY_AppUserModel_ID`) saat start bila belum ada. **Ini risiko pertama: di-spike lebih dulu** (toast muncul dari exe di `%LOCALAPPDATA%\Programs\KipShell` yang dijalankan elevated oleh Task Scheduler).
- Tombol "Selesai"/"Tunda" dan klik: aktivasi toast lewat argumen di XML dan event `Activated` pada `ToastNotification` yang masih hidup di proses. Kalau proses sudah tidak memegang objeknya (setelah restart), klik cukup membuka jendela lewat argumen baris perintah `kipshell.exe --open-todo <id>` yang diteruskan ke instance berjalan. *(Detail diserahkan ke pembangun setelah spike.)*
- **Spike lulus** bila, dari exe yang dijalankan elevated oleh Task Scheduler: (1) toast muncul dengan nama KipShell, (2) saat KipShell masih berjalan, klik toast membuka jendela pada to-do itu dan tombol Selesai/Tunda bekerja. Klik pada toast lama setelah KipShell di-restart boleh hanya membuka jendela Notes & To-do (atau tidak melakukan apa-apa kalau penerusan ke instance elevated diblokir Windows); itu tidak menggagalkan spike. Penerusan dari salinan non-elevated ke instance berjalan memakai `WM_COPYDATA` yang diizinkan lewat `ChangeWindowMessageFilterEx` *(usulan saya)*.
- Rencana cadangan kalau toast gagal: banner KipShell sendiri di bawah bar (layered window kecil, 6 dtk) — lebih banyak pekerjaan, hanya kalau spike gagal.

## 8. Yang diserahkan ke pembangun
- Pembagian modul dan nama tipe, susunan thread `store` vs. thread pengingat (satu thread cukup).
- Ukuran, jarak, dan warna persis; mengikuti jendela Pengaturan dan PRODUCT.md.
- Animasi kecil (centang, pindah item) mengikuti aturan gerak yang ada (ease-out, tanpa pantulan).
- Urutan pekerjaan, dengan syarat spike toast dikerjakan pertama.
