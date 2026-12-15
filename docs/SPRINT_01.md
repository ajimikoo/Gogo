# Sprint 01 · Hasil lokal

Windows build 26300.10251, 100 Hz, DPI 100%, Rust GNU x64 release. Basis `bb1ff3a` dengan perubahan lokal sebelumnya termasuk interaksi hover. SHA-256 executable yang diuji `B7AB8E9A4E9CAE54106D18A78EF9EC51D207BEABF08DEB23DA4CF872499CE3E5`.

## Pengukuran

Satu run per versi pada FixedMaxSurface, 50 siklus termasuk 25 pembalikan dini. Benchmark memakai jam nyata dan message loop, lalu 30 detik musik ringkas tanpa interaksi. Snapshot dan data mentah lokal di `target/` tidak masuk Git.

| Metrik | Sebelum | Sesudah |
|---|---:|---:|
| Interval submit median / p95 / p99 (ms) | 16,01 / 30,82 / 32,61 | 10,00 / 14,50 / 30,23 |
| Interval DXGI median / p95 / p99 (ms) | 20 / 30 / 40 | 10 / 10 / 20 |
| DXGI maksimum (ms) | 50 | 60 |
| Interval DXGI yang teramati | 1.032 | 1.912 |
| Refresh terlewat dalam sampel DXGI | 1.121 | 56 |
| CPU proses saat rangkaian animasi | 0,75% | 1,42% |
| Private working set akhir (MiB) | 11,18 | 11,04 |
| Frame tambahan / permintaan timer frame saat statis | 0 / 0 | 0 / 0 |

Perbandingan DXGI dihitung ulang dari baris CSV `target/sprint-before.txt` dan `target/sprint-final.txt`. Untuk tiap siklus, ambil pasangan PresentCount berurutan dengan ID awal lebih besar dari ID sampel pertama siklus. Kalikan delta PresentRefreshCount positif dengan 10 ms. Jumlahkan delta dikurangi satu untuk menghitung refresh yang terlewat pada pasangan ini. Cara ini menghindari jeda hover antarsiklus yang masuk ringkasan mentah versi awal. Versi akhir memakai GetLastPresentCount sebagai batas di ringkasan sehingga jumlah sampelnya sedikit berbeda. Ini sampel parsial, bukan rekaman seluruh frame. CPU saat animasi meningkat dan masih ada lonjakan. Belum ada jaminan 60 FPS stabil.

## Implementasi dan verifikasi

- GI-01 dan GI-11 · Penjadwal lama mengandalkan WM_TIMER 16 ms di layar dengan periode 10 ms. Jalur baru menunggu DXGI sambil menangani pesan. Timer resolusi tinggi tidak dipilih karena tidak menunjukkan kesiapan swap chain. Pembaruan posisi dan visibilitas jendela hanya dilakukan bila diperlukan. Direct2D mengelola layer. Geometri, brush dan text layout masih dibuat saat menggambar, biaya tiap komponen belum diisolasi.
- GI-03 · Satu baris sampul, judul dan gelombang mengikuti tinggi panel. Kontrol transport tersedia ketika panel cukup terbuka. Musik masih simulasi. Lihat [rancangan GSMTC](GSMTC.md).
- GI-12 · Tes state machine memeriksa fullscreen saat transisi. Game borderless nyata belum diuji.
- GI-13 · Uji kursor desktop menunjukkan tinggi Notch 34 → 228 → 34 dan Capsule 32 → 212 → 32 tanpa perubahan aplikasi foreground. Uji region Notch dengan WindowFromPoint lulus pada tiga ukuran. Belum ada pengukuran latensi input atau uji lengkap dengan pembaca layar.
- Snapshot kedua bentuk di `target/sprint01-small`, `target/sprint01-standard`, `target/sprint01-large`. Logo warna bertumpuk dan monokrom bercelah. Uji otomatis ukuran tray 16–32 px. Explorer restart belum diuji.
- 25 tes otomatis, fmt, Clippy dan build release lokal lulus. Skala DPI 100–200% diuji lewat geometri. Perpindahan monitor fisik, 60/144 Hz, Windows 10, daya, idle 10 menit, pengulangan tiga run dan ketahanan dua jam masih perlu bukti.

## Revisi hover langsung · GI-01 dan GI-13

Build lokal 877B93DB65C2527E51AD0189851A55A163CEE9CDF66E23E26E59A29B00B68918 menggantikan build di atas. Hover masuk tanpa timer, keluar menunggu 80 ms. Empat uji per bentuk menggunakan kursor desktop dan tinggi region Win32. Waktu sampai tinggi pertama berubah turun dari 199,6–220,1 ms menjadi 16,2–30,6 ms. Ini pengukuran region, bukan waktu piksel muncul di layar.

Satu run 50 siklus pada 100 Hz di target/sprint-instant.txt. Dari 2.007 pasangan DXGI berurutan yang teramati, median, p95, p99 dan maksimum 10 ms. Interval submit p99 10,682 ms, maksimum 11,595 ms. CPU animasi 1,3191%, private working set 11,16 MiB. Nol frame tambahan selama 30 detik statis. Benchmark sintetis kini langsung membuka panel tanpa waktu tunggu dan menggabungkan input sebelum presentasi. Beban antar-run dapat berbeda. Belum diuji pada 60 atau 144 Hz. Sebanyak 26 tes lulus bersama fmt dan Clippy.

## Sprint 01.5 · Gerak hover

Build lokal 3CCCA6C8AAEFB533ED8BBF5B6E6F425C5AF5BBD66B512F76BDDE4223B1C2933E. Pegas analitis mempertahankan kecepatan saat dibalik. Lebar mendahului tinggi. Kontur dan hit test memakai kurva yang sama. Saat mengecil, region Windows mengikuti geometri terakhir yang dilaporkan tampil oleh DXGI jika tersedia, agar sampul tidak terpotong.

Pemutar lokal di target/motion15/review.html memuat rekaman kedua bentuk dengan musik simulasi, termasuk pembalikan arah. Kecepatan tangkap bervariasi. Gunakan laporan performance*.txt di folder yang sama untuk memeriksa interval DXGI.

| Uji 100 Hz, 50 siklus per uji | Pasangan DXGI berurutan | p99 | Maksimum | Estimasi refresh terlewat |
|---|---:|---:|---:|---:|
| 1 | 1507 | 10 ms | 30 ms | 11 |
| 2 | 1633 | 10 ms | 20 ms | 4 |
| 3 | 1705 | 10 ms | 20 ms | 5 |

Setiap uji mencatat nol frame tambahan selama sekitar 30 detik statis. Sampel DXGI hanya mencakup pasangan presentasi berurutan yang teramati. Jeda sesekali masih terjadi dan penyebabnya belum terisolasi. Latensi pointer hingga piksel dan monitor fisik 60/144 Hz belum diuji pada build ini. Build release, 28 tes, fmt, Clippy dan uji klik transparan Notch lulus.

### Pengujian lanjutan pada 60 Hz

Windows dan aplikasi melaporkan 60 Hz pada build 3CCCA6C8 di atas. Tiga uji sintetis memakai FixedMaxSurface, masing-masing 50 siklus buka-tutup, bergantian antara pembalikan di tengah dan buka penuh. Laporan lokal di `target/motion15/60hz-1.txt` hingga `60hz-3.txt`.

| Uji | Pasangan DXGI berurutan | p99 | Maksimum | Estimasi refresh terlewat | CPU animasi |
|---|---:|---:|---:|---:|---:|
| 1 | 1.087 | 16,67 ms | 16,67 ms | 0 | 0,94% |
| 2 | 956 | 16,67 ms | 50 ms | 3 | 1,05% |
| 3 | 1.024 | 16,67 ms | 50 ms | 5 | 0,87% |

Dari 3.067 interval teramati, 3.061 berlangsung satu refresh, empat berlangsung dua refresh dan dua berlangsung tiga refresh. Uji kedua mengalami jeda pada siklus 21 dan 25, uji ketiga pada siklus 0, 1 dan 4 (indeks mulai nol). Jeda terjadi baik saat siklus penuh maupun saat arah dibalik. Tidak ada frame tambahan selama tiga periode statis sekitar 30 detik. Cakupan DXGI terbatas pada pasangan presentasi berurutan yang terbaca. Pengujian ini belum mengukur latensi dari gerak mouse sampai perubahan piksel.
