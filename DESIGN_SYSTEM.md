# GogoIsland · Sistem desain · Concept 02

Produk pertama direncanakan pada **v0.0.1**. Target kelengkapan produk adalah **v1.0.0**. Lihat [aturan rilis](GITHUB_RELEASES.md).

15 Desember 2026 · Spesifikasi prototipe untuk [GI-01 sampai GI-13](PRD.md)

## 1. Bentuk dan hierarki

**Notch adalah bawaan.** Capsule adalah pilihan kedua. Tampilkan dua kartu pratinjau pada Settings. Sembunyikan saat diam merupakan sakelar terpisah, mati saat instalasi baru. Pertahankan pusat horizontal dan titik tambat atas saat bentuk berubah. Semua ukuran berikut dalam DIP dan perlu diuji pada layar nyata.

| Keadaan | Notch | Capsule | Komposisi |
|---|---|---|---|
| Idle | 120 × 30 | 108 × 28 | Jam dan baterai jika ada |
| Compact Music | 176 × 34 | 164 × 32 | Sampul 24 DIP, judul satu baris dan gelombang |
| Expanded | 380 × 228 | 360 × 212 | Musik, Waktu, Perangkat. Tinggi fleksibel |
| HUD | 244 × 48 | 232 × 44 | Ikon, indikator, nilai |
| Hidden | — | — | Tidak ada area input |

Notch menempel pada bagian atas area kerja. Gunakan bahu cekung 10 DIP per sisi di luar lebar badan dan radius bawah 11 DIP saat diam, 12 saat ringkas, 32 saat panel terbuka. Cerminkan kedua sisi terhadap pusat badan dalam piksel fisik. Capsule berjarak 8 DIP dari atas. Radius ujung setengah tinggi dalam keadaan ringkas, 32 DIP saat terbuka. Hormati taskbar di atas. Bayangan dan bahu transparan tidak menyerap klik.

Gunakan spasi 4, 8, 12, 16 dan 20 DIP. Ukuran kecil, standar dan besar memakai 90%, 100%, 115%. Jaga margin layar 12 DIP. Jika ruang sempit, hilangkan gelombang dekoratif dahulu lalu potong judul dengan elipsis. Pertahankan target tombol dan pembesaran teks. Jangan mengorbankan area klik agar mirip gambar.

[Perbandingan bentuk](references/forms.png) · [Pengaturan](references/settings.png) · [Panel musik](references/music.png). Gambar menunjukkan arah visual. Gunakan ukuran tabel untuk prototipe. Musik memakai tombol jeda bulat dengan glyph gelap dan warna aksen dari sampul. Gelombang dekoratif diam saat tidak berinteraksi. Tidak ada pengambilan audio untuk visualisasi.

## 2. Warna dan teks

| Peran | Nilai awal | Aturan |
|---|---|---|
| Permukaan | #000000 | Solid, tetap hitam ketika sampul berubah |
| Kontrol sekunder | #202024 | Bedakan hover dan fokus |
| Teks utama | #F5F5F7 | Segoe UI Semibold 14 DIP |
| Teks sekunder | #B3B3BB | Segoe UI Regular 12 DIP |
| Angka waktu | #FFFFFF | 28 DIP, angka berlebar tetap |
| Aksen cadangan | #80C7FF | Progress, garis fokus, status aktif |
| Peringatan | #FFB45C | Selalu sertakan ikon dan label |

Hitung aksen dari versi kecil sampul. Hindari pergantian warna saat metadata lagu yang sama diperbarui. Jika kontras gagal, pakai aksen cadangan. Target kontras teks biasa 4,5 banding 1 dan kontrol 3 banding 1. Saat Windows memakai kontras tinggi, gunakan warna sistem. Judul panjang memakai elipsis, nama lengkap tersedia melalui fokus dan pembaca layar. Tidak ada marquee terus-menerus.

## 3. Isi panel

Header memakai tiga tab sama lebar dengan jarak 6 DIP dan margin sisi 16 DIP. Tidak ada tombol tutup. Saat membuka dan menutup Musik, pertahankan satu baris sampul, judul dan gelombang yang bergerak mengikuti tinggi aktual. Tampilkan kontrol setelah ruangnya cukup.

- **Musik** — pemilih sesi, sampul 56 DIP, judul dan artis, posisi dan durasi bila diketahui, lalu kontrol transport. Tanpa sesi tampilkan “Putar musik dari aplikasi favoritmu” atau “Play music in your favorite app”. Jangan otomatis membuka pemutar.
- **Waktu** — pemilih Timer dan Stopwatch, waktu besar, mulai/jeda dan reset. Timer menerima 1 detik sampai 23 jam 59 menit 59 detik. Tolak nol. Jika timer selesai, tampilkan “Waktu habis” dengan tombol Selesai dan Ulangi. Default visual saja.
- **Perangkat** — volume keluaran, mute, status baterai dan kecerahan bila tersedia. Kecerahan v1.0 hanya indikator. Gunakan label “Tidak tersedia” jika status perangkat sementara hilang.
- **Pengaturan** — kelompok Tampilan, Perilaku, Widget, Privasi dan Pembaruan. Tampilkan pratinjau lokal, tombol reset dengan konfirmasi dan tautan lisensi. Startup dan pemeriksaan pembaruan otomatis mati saat pemasangan pertama.

## 4. Interaksi

| Masukan | Respons |
|---|---|
| Pointer masuk | Buka Expanded langsung tanpa merebut fokus. Tampilkan tab Musik bila ada sesi |
| Pointer keluar selama 80 ms | Tutup panel hover. Batalkan penutupan bila pointer kembali sebelum tenggat |
| Klik badan overlay | Tidak membuka atau menutup panel dan tidak mengubah pemutaran |
| Klik kontrol musik | Putar/jeda hanya tersedia di tab Musik pada panel Expanded |
| Klik kanan | Menu ringkas untuk pengaturan, jeda tampilan dan keluar |
| Scroll pada kontrol volume | Ubah 2 poin per takik. Jangan tangkap scroll di luar kontrol |
| Klik di luar atau Escape | Tutup panel dan pertahankan timer. Klik di luar tetap mencapai aplikasi tujuan |
| Pintasan pilihan atau menu tray | Buka dengan fokus keyboard. Pintasan belum ditetapkan saat pemasangan awal |
| Tab, Shift+Tab, panah, Enter, Spasi | Navigasi kontrol, ubah nilai, aktifkan pilihan. Escape menutup menu terdalam dahulu |

Berikan target klik minimal 32 × 32 DIP. Area transparan dan bayangan tidak menangkap pointer. Jika browser dimaksimalkan, sediakan pilihan sembunyi otomatis agar tab tengah terjangkau. Default tetap tampil. Panel yang dipanggil dari tray atau keyboard tetap terbuka saat pointer keluar.

## 5. Gerakan dan perpindahan keadaan

| Transisi | Durasi sasaran | Perilaku |
|---|---:|---|
| Idle atau Compact ke Expanded | 360 ms | Lebar mendahului tinggi dari tengah atas. Sampul bergerak menyambung, lalu tab, detail lagu dan kontrol muncul bertahap. Overshoot maksimal 3% |
| Expanded ke ringkasan | 260 ms | Redupkan kontrol dan detail saat panel mengecil. Pertahankan sampul dalam kontur hingga kembali ringkas |
| Pergantian lagu | 160 ms | Crossfade sampul dan metadata bersama |
| HUD masuk dan keluar | 160 dan 200 ms | Tahan 1.400 ms sejak pembaruan terakhir |
| Tekan tombol | 90 ms | Skala ikon 96%, area klik tetap |

Saat animasi dibalik, mulai dari posisi dan kecepatan saat ini. Jangan memulai ulang dari ukuran baku. Teks selalu dirender tajam pada ukuran akhir, hindari meregangkan glyph. Saat gerakan minimal aktif, matikan pegas, zoom dan perpindahan posisi. Gunakan perubahan langsung. Hentikan permintaan frame saat transisi selesai.

## 6. Pemeriksaan visual

1. Uji judul lagu 120 karakter, emoji, aksen, metadata hilang, foto putih polos dan mode kontras tinggi.
2. Lakukan buka-tutup cepat sepuluh kali lalu pindah monitor. Periksa flicker, garis transparan, fokus dan kesesuaian area klik.
3. Uji bahasa Indonesia dan Inggris pada skala Windows 100%, 125%, 150%, 200% dengan teks diperbesar. Tidak ada tombol utama terpotong.
4. Pastikan Narrator mengumumkan tombol, status mute dan timer selesai sekali. Jangan membacakan setiap perubahan detik.

## 7. Identitas

[Mockup khusus logo](references/identity.png) memperbesar tanda di kiri atas [Settings](references/settings.png). Pertahankan dua kapsul pendek sejajar yang naik ke kanan. Kapsul lavender di kiri belakang, kapsul biru di kanan depan. Warna awal untuk pengujian #ADBEFF dan #006CFF. Pertahankan warna merek saat aksen musik berubah. Tulis GogoIsland dengan G dan I kapital. Gunakan simbol saja untuk tray dan ikon aplikasi. Beri ruang kosong minimal setengah tinggi simbol di samping nama.

Buat master SVG transparan dan varian monokrom dengan celah diagonal. Untuk tray, uji ukuran aktual 16, 20, 24 dan 32 px pada permukaan terang, gelap serta kontras tinggi. Jika dua kapsul menyatu, sesuaikan jarak dan ketebalan pada varian kecil. Uji celah monokrom setidaknya satu piksel fisik. Sertakan frame 48, 64, 128 dan 256 px untuk Explorer dan installer. Jangan memakai potongan gambar mockup sebagai ikon rilis.

Master 256 × 256 menggunakan kapsul 170 × 86 berpusat di (81, 120) dan (175, 136), keduanya diputar −36°. Pertahankan tumpang tindih saat mengecilkan ikon berwarna. Hanya versi monokrom yang memerlukan celah. Kriteria lulus mencakup dua bentuk yang tetap terbaca, tidak ada pinggiran putih, ikon tray kembali setelah Explorer restart dan logo tidak dikira sakelar. Nilai hasil dari tangkapan layar Windows pada ukuran asli.
