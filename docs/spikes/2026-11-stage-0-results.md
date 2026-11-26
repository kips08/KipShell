# Hasil Tahap 0 (26 Nov 2026)

| Bagian | Hasil |
|---|---|
| Task 2: sembunyikan/kembalikan taskbar | Lulus. Taskbar disembunyikan, proses dibunuh, lalu dikembalikan oleh skrip darurat; status auto-hide asli ikut kembali. |
| Task 3: bar placeholder | Lulus. Instance kedua keluar, bar menyembunyikan ulang taskbar setelah Explorer restart, taskbar dikembalikan saat logoff (WM_ENDSESSION), WM_CLOSE keluar dengan kode 0. |
| Task 4: watchdog | Lulus. Setelah island dibunuh, island baru jalan dalam 2,2 s; island yang hang diganti dalam 11,9 s; watchdog menyerah setelah crash ke-4 dalam 5 menit dan taskbar terlihat lagi. |
| Task 5: tray host | Layak dilanjutkan (lihat `2026-11-tray-host.md`). Flyout Windows dan jumlah ikon masih harus dicek langsung oleh pengguna. |

## RAM (build release, 10 menit, diukur tiap menit)

| Proses | Working set | Private | Target |
|---|---|---|---|
| island-dock | 13,0–13,2 MB | 1,8–2,0 MB | ≤ 60 MB ✅ |
| island-watchdog | 8,1–8,2 MB | 1,3–1,4 MB | < 5 MB: ✅ private, ❌ working set |

Angkanya stabil selama 10 menit, jadi tidak ada tanda kebocoran memori. Working set
watchdog sebagian besar adalah halaman DLL sistem yang dipakai bersama
(user32/gdi32/ntdll). Memori milik watchdog sendiri hanya 1,4 MB. Ukuran exe:
island 422 KB, watchdog 489 KB.

## Keputusan

Lanjut ke Tahap 1. Fallback tray belum dibutuhkan.
