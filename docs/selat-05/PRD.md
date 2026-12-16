# GogoIsland · Selat 05

Spesifikasi pengembangan UI untuk Windows x64. [Audit](AUDIT.md) mencatat baseline. [Mockup offline](Selat-05.html) menggambarkan tujuan visual. [Rencana](IMPLEMENTATION_PLAN.md) membatasi pekerjaan tiap sprint. Ketentuan privasi, aksesibilitas, GI dan distribusi pada [PRD produk](../../PRD.md) tetap berlaku. Ukuran Selat menggantikan metrik visual lama hanya untuk permukaan yang telah dimigrasi.

## Hasil yang dituju

Pengguna melihat aktivitas di tepi layar, membuka detail tanpa klik, mengendalikan sumber yang tepat dan kembali bekerja tanpa kehilangan fokus. Ukur keberhasilan lewat skenario berikut.

| ID | Kondisi dan tindakan | Hasil yang diterima |
|---|---|---|
| S05-01 | Tidak ada aktivitas, lalu musik mulai | Mata Laguna saat diam. Ringkas menampilkan sampul, judul dan waveform. Tanpa transport, X atau dropdown. Hormati sembunyi saat diam. |
| S05-02 | Pointer masuk, keluar dan kembali | Buka langsung, balik dari posisi berjalan, pertahankan fokus aplikasi. Sematan, tray dan keyboard mempertahankan panel. Esc menutup lapisan teratas dahulu. |
| S05-03 | Buka nama mode di kiri atas | Grid 4 × 2 dengan nama, ikon, ringkasan dan tanda aktif. Pilih dalam dua klik dari panel. Tanpa delapan titik. Ingat mode terakhir selama sesi jika tersedia. |
| S05-04 | Satu sesi GSMTC, lalu dua atau lebih | Satu sesi tanpa panah maupun hit zone kosong. Panah samping tersedia saat hover atau fokus keyboard jika ada ≥2 sesi yang dapat dikontrol, termasuk sesi jeda. Putar pilihan secara siklis. Badge sumber di sampul, fallback ikon generik. |
| S05-05 | Pilih B saat A berjalan lalu kembali | Pilihan saja tidak mengirim transport. Posisi, status, sampul dan lirik mengikuti ID sesi. Sebelumnya/berikutnya di bawah mengganti trek sesi terpilih. Jika B hilang, pilih sesi valid, kosongkan data B dan abaikan respons lama. |
| S05-06 | Aktifkan lirik, seek, ganti volume | Lirik di kanan, baris aktif jelas. Volume memakai baris waktu dan kembali tanpa seek tak sengaja. Nonaktifkan aksi yang tidak didukung. Saat offline, tampilkan status lokal dan tetap izinkan transport. |
| S05-07 | Layar terkunci, fullscreen, DPI berubah, perangkat hilang | Pertahankan kebijakan suppression, pemulihan, tray, HUD, pengaturan, bahasa ID/EN dan navigasi keyboard yang ada. Tanpa data simulasi pada build pengguna. |

## Batas implementasi

- Demo dimulai terbuka dan disematkan agar mudah ditinjau. Toolbar bawah, wallpaper, pilihan jumlah media, jam statis dan data contoh hanya untuk studi. Aplikasi mengikuti keadaan Windows. HTML tidak dimuat, dikemas atau dieksekusi oleh EXE.
- Di panel yang memiliki fokus, M membuka grid, panah menavigasi, Enter memilih, angka 1–8 mengakses mode. Scroll mengganti mode kecuali di slider atau konten yang bisa digulir. Jangan merekam keyboard global. Saat migrasi, tampilkan hanya tujuan yang berfungsi dan pertahankan akses fitur lama.
- Modul tambahan di rencana adalah usulan. Kalender, clipboard, notifikasi, cuaca dan integrasi eksternal memerlukan keputusan sumber data dan izin per fitur. Default mati untuk pembacaan data sensitif dan jaringan. Jangan tampilkan isi pesan atau OTP tanpa tindakan eksplisit. Jangan simpan OTP. Tidak ada telemetri, mikrofon, layanan email atau toko plugin dalam cakupan ini.
- [Desain](DESIGN_SYSTEM.md) dan [gerak](MOTION_SPEC.md) berlaku pada seluruh skenario. Rilis tertahan bila ada kebocoran data, input salah sasaran, kehilangan fokus atau kegagalan paket.
