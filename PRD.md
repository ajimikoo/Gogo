# GogoIsland · Spesifikasi produk · Concept 02

Produk pertama direncanakan pada **v0.0.1**. Target kelengkapan produk adalah **v1.0.0**. Lihat [aturan rilis](GITHUB_RELEASES.md).

15 Desember 2026 · Acuan pengembangan · Belum diuji di perangkat Windows

GogoIsland memberi pengguna Windows cara cepat untuk mengontrol musik, membaca status perangkat, dan mengatur waktu tanpa berpindah aplikasi. Seseorang yang hanya ingin mengontrol musik harus bisa memasangnya, menolak seluruh koneksi jaringan, dan langsung menggunakannya tanpa memasang Jarvis atau membuka mikrofon.

Dokumen ini menentukan perilaku produk. [Desain](DESIGN_SYSTEM.md) mengatur tampilan dan interaksi, [rancangan teknis](TECHNICAL_DESIGN.md) menjelaskan implementasi dan pengukuran, dan [roadmap](ROADMAP.md) menentukan urutan pengerjaan. Angka desain dan ambang uji adalah nilai awal untuk prototipe.

## 1. Pengguna dan pembeda

| Pengguna | Kebutuhan | Bukti keberhasilan |
|---|---|---|
| Pendengar musik sambil bekerja | Jeda lagu tanpa mencari jendela pemutar | Maksimal dua klik dari overlay aktif, fokus mengetik tetap di aplikasi sebelumnya |
| Pengguna laptop | Lihat baterai dan perubahan volume tanpa memboroskan daya | Saat tampilan diam, aplikasi tidak meminta frame baru |
| Pengguna game atau presentasi | Layar penuh bebas gangguan | Overlay hilang di monitor terkait dan tidak menangkap klik |
| Pengguna yang peduli privasi | Bisa meninjau kode dan memakai fitur inti secara offline | Build publik dapat direproduksi dari petunjuk build, tanpa akses mikrofon, akun, atau telemetri |

**Acuan kompetitor.** [ReyLand](https://techreyy.github.io/ReyLand/) menawarkan musik, lirik, timer, shelf, dan dock. [Repositori resminya](https://github.com/techreyy/ReyLand#lisensi) menyebut kode sumber aplikasi tertutup. [NusaLabs](https://nusalabs.app/) menjadi pembanding kedua. Fitur, performa, dan lisensinya belum terverifikasi. Bandingkan waktu untuk menjeda musik, gangguan saat membuka tab browser, serta konsumsi memori pada mesin yang sama. Jangan mengklaim lebih ringan sebelum ada hasil.

## 2. Pengalaman pertama

1. Buka aplikasi. Satu Notch hitam muncul di tengah atas monitor utama. Ikon tray menyediakan panel, pengaturan, jeda tampilan, dan keluar.
2. Bahasa mengikuti Windows untuk Indonesia atau Inggris, dengan Inggris sebagai cadangan. Tampilkan petunjuk satu kali tentang hover dan menu tray. Tidak ada permintaan izin mikrofon.
3. Jika tidak ada media, tampilkan jam dan baterai bila tersedia. Saat musik diputar, tampilkan sampul, judul dan gelombang. Arahkan pointer ke overlay untuk membuka panel dan mengakses tombol putar/jeda.
4. Pengguna dapat menutup panel dengan Escape. Menutup Settings tidak menghentikan timer. Keluar dari tray menghentikan proses dan semua langganan sistem.

## 3. Persyaratan dan uji penerimaan v1.0

Semua baris wajib diuji. Fitur yang bergantung pada perangkat harus lulus juga dalam kondisi perangkat tidak mendukung.

| ID | Perilaku | Uji lulus |
|---|---|---|
| GI-01 | Notch bawaan menempel di atas. Capsule mengambang. Opsi Sembunyikan saat diam berlaku untuk keduanya | Pada instalasi baru periksa Notch dan opsi sembunyi mati. Uji 4 kombinasi, buka ulang, panggil melalui tray atau pintasan, lalu mulai musik |
| GI-02 | Pemutar menampilkan judul, artis, sampul, dan sesi yang dipilih | Jalankan dua pemutar. Pilih salah satu, ganti lagu cepat, lalu tutup sesi itu. Tidak ada sampul lama dan aplikasi kembali ke sesi sistem |
| GI-03 | Putar, jeda, sebelumnya, berikutnya dan seek mengikuti kemampuan sesi | Tombol yang tak didukung nonaktif. Stream tanpa durasi tidak menampilkan slider palsu. Perintah hanya memengaruhi sesi terpilih |
| GI-04 | Warna aksen mengikuti sampul secara lokal | Ganti antara sampul putih, hitam dan kosong. Teks tetap terbaca dan sampul kosong memakai warna bawaan |
| GI-05 | HUD volume dan mute mengikuti keluaran audio default | Ubah volume, mute, lalu pindah ke headset. Hanya satu HUD diperbarui. Tidak mengakses input audio |
| GI-06 | HUD kecerahan mengikuti perubahan pada layar yang didukung | Uji layar laptop dan monitor tanpa dukungan. Sembunyikan kontrol yang tidak tersedia. Jangan tampilkan angka rekaan |
| GI-07 | Ringkasan baterai dan perubahan pengisian daya | Cabut dan pasang pengisi daya. Status sesuai sistem. PC tanpa baterai tidak menunjukkan 0% |
| GI-08 | Jam mengikuti format lokal dan zona waktu | Ubah format 12/24 jam dan zona waktu. Teks diperbarui tanpa animasi per detik saat ringkas |
| GI-09 | Satu timer hitung mundur dan satu stopwatch dapat berjalan bersamaan | Mulai, jeda, lanjutkan, reset. Setelah sleep melewati tenggat, timer selesai sekali. Stopwatch berjalan menghitung waktu tidur kecuali dijeda |
| GI-10 | Settings native mengatur mode, ukuran, monitor, bahasa, widget, gerakan, pintasan, startup dan pembaruan | Ubah pengaturan tanpa restart. Matikan satu widget, pastikan tidak lagi memicu tampilan. Reset mengembalikan nilai awal |
| GI-11 | Satu overlay di monitor pilihan, dengan DPI mengikuti monitor | Pindah dari 100% ke 150%, cabut monitor, lalu sambungkan lagi. Tidak ada duplikasi, teks terpotong, atau area klik yang tertinggal |
| GI-12 | Sembunyikan overlay saat fullscreen termasuk borderless di layar terkait | Klik lokasi lama diterima game. Jendela biasa yang dimaksimalkan tetap bisa mengakses tab. Sesudah fullscreen, tampilkan keadaan terbaru |
| GI-13 | Kendali lewat mouse, keyboard dan pembaca layar | Buka panel tanpa mouse, jeda lagu, jalankan timer lalu Escape. Fokus kembali, nama kontrol terbaca dan gerakan minimal dihormati |
| GI-14 | Berjalan mandiri tanpa Jarvis, akun, mikrofon, telemetri, atau internet wajib | Pada instalasi bersih, blokir jaringan, putar media lokal dan jalankan timer. Tidak ada proses Jarvis, perekaman input, atau pengiriman data |
| GI-15 | Installer dan portable memiliki jalur pembaruan yang jelas | Instal, perbarui dan hapus. Paket dengan tanda tangan salah ditolak. Versi lama tetap dapat dibuka jika unduhan gagal |

## 4. Aturan yang mengikat lintas fitur

- Pengguna yang sedang menyetel timer tidak boleh kehilangan input ketika volume berubah. Jika timer selesai saat itu, tampilkan indikator selesai di panel tanpa mengganti halaman.
- Saat fullscreen, simpan status timer selesai untuk ditampilkan setelah keluar. Buang HUD lama. Jam dan media selalu berasal dari keadaan terbaru.
- Sembunyikan saat diam hanya menyembunyikan keadaan idle. Saat musik diputar, timer aktif atau HUD muncul, tampilkan bentuk pilihan. Saat musik dijeda tanpa aktivitas lain, kembali ke idle setelah HUD selesai. Tombol tray dan pintasan selalu dapat memanggil panel jika tidak ada penekanan visual karena fullscreen atau jeda tampilan.
- v1.0 tidak mengganti atau menonaktifkan HUD Windows. Pengguna dapat menonaktifkan masing-masing HUD GogoIsland jika tampilan ganda mengganggu.
- Timer dan stopwatch berlaku selama proses hidup. Saat keluar dengan timer aktif, beri pilihan tetap berjalan atau keluar dan batalkan. Pemulihan setelah reboot belum termasuk.

## 5. Batas versi dan distribusi

v1.0 berjalan di Windows 10 dan 11. Target awal tim adalah x64. Build minimum ditetapkan setelah uji kompatibilitas. Settings juga native. Aplikasi gratis, donasi sukarela melalui halaman proyek, repositori independen, kode GPL-3.0-only. Sertakan teks lisensi, petunjuk build, pemberitahuan pihak ketiga, dan tautan sumber sesuai versi untuk setiap rilis. Pisahkan ketentuan logo dan maskot, sediakan aset pengganti yang bisa dipakai fork.

Tidak ada pemrosesan suara, AI, pembacaan notifikasi, clipboard, plugin eksternal, atau ketergantungan Jarvis dalam v1.0. Fitur lanjutan tercantum di [roadmap](ROADMAP.md). Pembaruan otomatis memerlukan persetujuan pengguna. Tidak ada pelacakan penggunaan untuk mengukur keberhasilan.

## 6. Keputusan rilis

Uji minimal satu laptop dengan grafis terintegrasi serta satu konfigurasi dua monitor. Catat konfigurasi, hasil GI-01 sampai GI-15, masalah tersisa, dan data performa. Target awal idle adalah private working set ≤20 MB dan CPU rata-rata ≤0,1% dari kapasitas mesin. Keduanya belum terbukti. Jika meleset, catat penyebab dan putuskan optimasi atau perubahan target secara eksplisit sebelum rilis. Pelanggaran privasi, hilangnya input, dan kegagalan verifikasi paket menghentikan rilis.
