# Selat 05 · Sistem visual

Buka [mockup](Selat-05.html) pada zoom 100%. Fragmen #bentuk membandingkan sesi musik, #koleksi menampilkan delapan mode, #menu membuka pemilih. Angka berikut adalah target standar dalam DIP. Lihat [layout saat ini](../../src/core/layout.cpp) untuk baseline.

| Keadaan | Notch saat ini | Target lebar × tinggi | Radius bawah | Bahu Notch |
|---|---|---|---|---|
| Diam | 120 × 19 | 120 × 22 | 7 | 7 |
| Musik ringkas | 176 × 34 | 192 × 34 | 12 | 10 |
| Panel umum | 380 × 164 | 480 × 218 | 34 | 20 |
| Musik | 380 × 164 | 480 × 232 | 34 | 20 |
| Musik dengan lirik | 380 × 190 | 568 × 232 | 34 | 20 |
| Grid | belum ada | 480 atau 568 × 244 | 34 | 20 |

Grid mempertahankan lebar asal. Capsule memakai dimensi target yang sama tanpa bahu, jarak atas 10, radius separuh tinggi saat kecil dan 34 di semua sudut panel. HUD tetap 244 × 48. Pertahankan skala native 90/100/115%. Opsi 135% dan docking samping pada demo menunggu validasi. Jangan mengubah format preferensi pada S01.

## Geometri dan keterbacaan

- Satu titik tengah untuk semua keadaan. Cerminkan kurva bahu cekung dengan sambungan tangen. Hitung tepi dalam DIP, bulatkan tepi akhir ke piksel fisik sekali. Selisih kiri/kanan maksimum satu piksel. Area transparan meneruskan klik.
- Hitung batas host dari keadaan terlebar dan tertinggi termasuk bahu, bayangan dan overshoot. Jangan alokasikan ulang surface setiap frame. Jaga margin samping 12 DIP. Bila sempit, kurangi dekorasi, pindahkan lirik ke satu baris, lalu elipsis judul. Jangan potong kontrol. Pertahankan target ≥32 × 32 DIP di semua skala dengan jarak pusat cukup dan tanpa irisan.
- Gunakan Segoe UI Variable dengan fallback Segoe UI melalui DirectWrite. Judul lagu 22 semibold, lirik aktif 17 semibold, label 13, metadata 12, waktu tabular. Ikuti skala teks sistem. Padding horizontal 23, atas 11, bawah 17. Header visual 31 dengan target minimal 32. Sampul 78 radius 16, badge 23, ikon sekunder 16–21, play 41.
- Dasar #030305, teks #FFFFFF, sekunder #ACAAB5, kontrol putih 10%. Mata Laguna 4 × 9 per mata, jarak 6, biru #146EFF hingga sian #51FCFF. Logo tray mengikuti [identitas proyek](../../DESIGN_SYSTEM.md). Pertahankan fokus terlihat, nama UI Automation, kontras tinggi sistem dan tanda aktif nonwarna. Tema Kaca, Mutiara dan Laguna opsional setelah tema hitam lolos uji.

## Ciri tiap mode

Header tetap menempatkan pemilih kiri, mata di tengah dan waktu, pin serta pengaturan kanan. Ikon menggunakan aset sendiri atau glyph Windows yang tersedia.

| Mode | Aksen dan elemen utama | Detail interaksi |
|---|---|---|
| Musik | Sampul, aksen adaptif dengan fallback #FF9585 | Sisakan ruang panah simetris untuk ≥2 sesi. Panel lirik kanan sekitar setengah lebar. |
| Fokus | #FFAC42, dial 60 tanda | 5/15/25/45 menit, mulai, jeda, reset |
| Hari Ini | #FF645E, lembar tanggal dan jadwal | Beralih ke tugas, centang dan coret selesai |
| Baki | #6AC9FF, pratinjau berkas | Pilih berkas untuk ukuran, pisahkan papan klip |
| Pesan | #54E487, daftar ringkas | Badge belum dibaca dan konten privat |
| Cuaca | #73CAFF, langit dan prakiraan per jam | Beralih ke lintasan matahari, tampilkan waktu pembaruan |
| Perangkat | #5BEFB1, ilustrasi dan baterai | Tampilkan hanya bagian yang dilaporkan perangkat. Pertahankan akses kontrol Windows lama. |
| Sistem | #BA9DFF, grafik 60 detik | Pilih CPU/GPU/RAM, tandai satuan dan data tak tersedia |
