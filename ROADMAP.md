# GogoIsland · Roadmap pengembangan · Concept 02

Produk pertama direncanakan pada **v0.0.1**. Target kelengkapan produk adalah **v1.0.0**. Lihat [aturan rilis](GITHUB_RELEASES.md).

15 Desember 2026 · Urutan berdasarkan ketergantungan teknis. Belum ada milestone yang dinyatakan lulus.

Baca [PRD](PRD.md) untuk ruang lingkup, [sistem desain](DESIGN_SYSTEM.md) untuk perilaku visual dan [rancangan teknis](TECHNICAL_DESIGN.md) untuk pengukuran. Gunakan ID GI pada issue, pull request dan hasil uji. Selesaikan satu tahap dengan bukti sebelum memperluas fitur.

## M0 · Buktikan overlay native

**Target v0.0.1 · prototipe.** Siapkan [CI dan rilis](GITHUB_RELEASES.md) sejak commit awal. Sertakan logo Gogo Laguna pada tray dan executable, beri label data simulasi di catatan rilis.  Buat prototipe Rust x64 dengan satu Notch hitam, satu sampul lokal, tombol jeda simulasi, dua ukuran panel, tray dan Escape. Uji area transparan di atas tab browser. Tambahkan penghitungan frame saat idle. Gunakan data simulasi sebelum menghubungkan media asli.

- Bandingkan dua strategi resize dalam rancangan teknis. Rekam 50 transisi dan balik arah saat animasi belum selesai.
- Pindah monitor 100% ke 150%, buka game borderless, lalu kembali ke desktop.
- Ukur memori dan CPU sesuai protokol. Uji Windows 10/11 dan catat build terendah yang berhasil. Periksa dukungan kecerahan dan peristiwa media pada perangkat uji.

**Lulus awal GI-01, GI-11, GI-12** jika Notch tidak berkedip, area kosong meneruskan klik, fokus aplikasi lain terjaga, dan tidak ada redraw saat statis. Jika biaya dasar sudah melampaui target idle, ukur alokasi surface dan cache sebelum menambah widget. Simpan keputusan renderer, hasil mentah dan batas kompatibilitas.

## M1 · Kerangka dan interaksi

Setelah M0, implementasikan model keadaan, bentuk Notch dan Capsule serta opsi sembunyi saat diam, menu tray, pilihan monitor, penanganan fullscreen, keyboard, fokus dan pengaturan lokal. Tambahkan pengujian urutan event dengan jam simulasi.

**Lulus GI-01, GI-10, GI-11, GI-12, GI-13 tahap dasar** jika pengaturan bertahan setelah restart, tray pulih setelah Explorer restart, area klik mengikuti animasi dan panel dapat dibuka serta ditutup tanpa mouse. Ulangi tes aksesibilitas setiap kali menambah kontrol.

## M2 · Musik dan perangkat

Setelah M1, hubungkan sesi media asli, kontrol transport, sampul, aksen dan perubahan endpoint. Tambahkan HUD volume, kecerahan yang didukung, jam dan baterai. Uji offline dengan dua pemutar dan perangkat tanpa baterai.

**Lulus GI-02, GI-03, GI-04, GI-05, GI-06, GI-07, GI-08** jika status dan perintah selalu mengarah ke sesi yang tepat, memori sampul stabil, dan tidak ada indikator palsu. Simpan rekaman pergantian pemutar dan hasil uji perangkat.

## M3 · Waktu dan penyelesaian pengalaman pengguna

Setelah M2, tambahkan timer, stopwatch, penanganan sleep dan resume, dua bahasa, gerakan minimal, pembaca layar, reset dan migrasi pengaturan. Jalankan skenario bersamaan dengan musik, HUD, panel dan fullscreen.

**Lulus GI-09, GI-10, GI-13** jika timer selesai sekali, input tidak hilang, semua tab bisa dioperasikan melalui keyboard dan bahasa bisa diganti. Uji dengan pengguna tanpa memberi petunjuk tambahan. Catat jika mereka kesulitan menemukan tombol jeda, memanggil overlay tersembunyi atau mematikan HUD. Gunakan catatan sukarela tanpa telemetri.

## M4 · Beta, privasi dan distribusi

Setelah M3, siapkan installer per pengguna, portable, pemeriksaan pembaruan opsional, verifikasi paket dan pemulihan saat gagal. Uji instalasi bersih tanpa Jarvis, tanpa jaringan, tanpa hak administrator dan dengan akses mikrofon ditolak. Periksa dependensi dan aktivitas proses. Uji paket valid, rusak dan bertanda tangan salah.

**Lulus GI-14 dan GI-15** jika semua fitur lokal berfungsi, tidak ada akses mikrofon atau koneksi otomatis pada konfigurasi awal, dan pembaruan gagal tidak merusak versi terpasang. Siapkan sumber sesuai tag, instruksi build bersih, LICENSE GPL-3.0-only, pemberitahuan pihak ketiga, kebijakan merek, privasi dan panduan kontribusi.

## M5 · Keputusan rilis v1.0.0

- Jalankan kembali GI-01 hingga GI-15 pada kandidat rilis yang sama. Laporkan setiap kombinasi OS dan perangkat yang belum diuji.
- Lampirkan hasil idle, musik, frame pacing, ketahanan, aksesibilitas, perpindahan monitor dan pemulihan. Jelaskan setiap penyimpangan dari target awal.
- Tunda rilis jika ada crash berulang, klik tertahan di area transparan, akses mikrofon, pengiriman data tanpa persetujuan, timer selesai ganda, atau paket tak valid bisa dipasang.
- Siapkan halaman unduhan, catatan perubahan, daftar keterbatasan, sumber sesuai versi dan jalur pelaporan bug. Publikasi dilakukan terpisah setelah kandidat disetujui.

### Format bukti per pengujian

| ID | Commit dan OS | Kondisi awal | Langkah | Harapan | Hasil aktual | Status dan bukti |
|---|---|---|---|---|---|---|
| GI-12 | Isi saat tes | Musik aktif | Masuk dan keluar fullscreen | Tidak menangkap klik, musik terbaru kembali | Belum diukur | Belum diuji |

## Sesudah 1.0

| Versi | Cakupan yang disepakati | Syarat sebelum implementasi |
|---|---|---|
| 1.x | Lirik sinkron, file shelf, notifikasi Windows | Tentukan penyedia lirik dan data yang dikirim. Tetapkan masa simpan file dan izin notifikasi |
| 1.x | Kalender, Pomodoro, jadwal sholat, maskot Gogo | Utamakan data lokal dan kota yang dipilih manual. Batasi animasi maskot saat idle |
| 1.x | Integrasi opsional GogoJarvis | Uji dua aplikasi secara mandiri, versi tidak cocok, penghentian mendadak dan pencegahan dua overlay |
| 2.0 | Clipboard manager, hardware monitoring, cuaca | Tinjau data sensitif, penghapusan riwayat, izin lokasi dan biaya polling |
| 2.0 | Integrasi HP, plugin widget, marketplace tema | Rancang persetujuan perangkat, batas izin plugin dan peninjauan aset sebelum membuka distribusi |

Liquid Glass tetap eksperimen pasca-MVP. Bandingkan dampak pada GPU, ketajaman teks dan baterai dengan tema hitam. Jangan menjadikannya dependensi untuk v1.0.
