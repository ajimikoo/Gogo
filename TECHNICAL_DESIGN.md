# GogoIsland · Rancangan teknis · Concept 02

Produk pertama direncanakan pada **v0.0.1**. Target kelengkapan produk adalah **v1.0.0**. Lihat [aturan rilis](GITHUB_RELEASES.md).

15 Desember 2026 · Rancangan untuk dibuktikan lewat prototipe · [Persyaratan](PRD.md) · [Interaksi](DESIGN_SYSTEM.md)

## 1. Batas sistem

Satu aplikasi C++20 x64 native Windows 10/11 (MSVC, tanpa dependensi eksternal selain Windows SDK / `C++/WinRT`). Pemisahan modul meliputi `core` (C++20 murni tanpa HWND/DirectX, teruji lewat `ctest`), `platform` (Win32, DPI, fullscreen hook, tray recovery), dan `ui` (`Windows.UI.Composition`, cached `Direct2D`/`DirectWrite` `CompositionDrawingSurface`, dan host jendela `WS_EX_NOREDIRECTIONBITMAP`). Build utama tidak menyertakan Tauri, WebView2, engine suara, atau komponen Jarvis. Cegah proses ganda per sesi pengguna. Peluncuran kedua memanggil panel yang sudah ada.

| Modul aktual | Tanggung jawab | Batas |
|---|---|---|
| `src/core` | Model keadaan, tata letak DIP, kontur hit-test, kontras WCAG, i18n, priority state machine | C++20 murni tanpa HWND/GPU, teruji di `core_tests` |
| `src/platform` | Monitor DPI V2, deteksi fullscreen foreground, kontras tinggi sistem, metrik proses | Wrapper Win32 murni |
| `src/ui` | Tree visual `Windows.UI.Composition`, surface cache D2D/DWrite, tray icon, host HWND | Tidak ada pengulangan rasterisasi teks/poligon saat animasi berjalan |
| `tools/release_tool` | Validasi semver, gerbang stabilitas M4/M5, paket portable ZIP & `SHA256SUMS.txt` | Teruji di `release_tool_tests`, menolak `1.0.0` tanpa laporan M5 |

Aliran data dimulai dari event provider, masuk ke antrean UI, diproses oleh satu fungsi pembaruan keadaan, lalu menghasilkan tampilan baru dan daftar efek. Callback tidak menggambar. Gunakan worker terbatas untuk decode sampul dan I/O. Kelompokkan event volume beruntun ke nilai terakhir. Jangan hilangkan event timer selesai atau perintah pengguna. Batasi unsafe di wrapper Windows, jelaskan masa hidup handle dan kepemilikan COM.

## 2. Model keadaan dan konflik

Simpan shape (notch atau capsule, default notch) dan hide_when_idle (default false) secara mandiri. Aktivitas meliputi pemutaran aktif, timer atau stopwatch berjalan, interaksi dan HUD. Pisahkan mode pengguna, status visibilitas, panel, sesi media, timer, stopwatch dan HUD sementara. Hitung tampilan dari data terbaru sesudah setiap event. Jangan memulihkan salinan layar lama. Terapkan aturan berikut dari atas ke bawah.

| Urutan | Kondisi | Hasil |
|---|---|---|
| 1 | Jeda dari tray, sesi terkunci, layar mati atau fullscreen pada monitor target | Hidden, area input kosong, hentikan frame. Simpan timer selesai |
| 2 | Panel aktif | Hover langsung membuka Expanded tanpa aktivasi. Tutup 80 ms setelah pointer keluar kecuali dipanggil dari tray atau keyboard. Pertahankan tab dan nilai input selama panel terbuka |
| 3 | Timer selesai belum diakui | Tampilkan ringkasan sampai pengguna memilih Selesai atau Ulangi |
| 4 | HUD belum kedaluwarsa | Tampilkan jenis terbaru. Perpanjang tenggat saat nilai berubah |
| 5 | Sembunyikan saat diam aktif dan tanpa aktivitas | Hidden |
| 6 | Media aktif, timer atau stopwatch berjalan | Compact. Musik diutamakan, sertakan indikator timer jika ruang cukup |
| 7 | Tidak ada aktivitas | Idle |

Contoh uji deterministik. Musik A aktif di t=0. Volume berubah pada 100 ms dan 400 ms. Lagu B mulai pada 700 ms. Pada 1.800 ms HUD selesai dan B tampil. Hasil decode sampul A yang terlambat wajib diabaikan. Jika fullscreen dimulai pada 800 ms, batalkan HUD dan jangan menayangkannya kembali.

## 3. Windows dan grafis

Event masuk pointer segera mengubah tujuan pegas. Jika DXGI menyediakan sinyal kesiapan, handler input menggabungkan perubahan untuk digambar pada frame berikutnya. Saat sinyal frame dan pesan mouse sama-sama tersedia, proses frame lebih dahulu. Uji latensi perubahan region jendela terpisah dari interval presentasi DXGI.

Implementasi Sprint 01 menunggu sinyal frame latency DXGI atau pesan jendela melalui `MsgWaitForMultipleObjectsEx` selama animasi. Saat statis, gunakan `GetMessageW` dan timer untuk tenggat interaksi, jam atau posisi lagu. Swap chain tanpa handle menggunakan timer cadangan. DirectComposition menerima commit saat pohon visual dibuat. Konten berikutnya diperbarui lewat Present.

Jalankan `--benchmark --static-secs 30 --report-file target/frames.txt` per strategi. Tambahkan `--resize-strategy per-state` untuk strategi kedua. Tiap proses menjalankan 50 siklus, separuh berbalik di tengah. Interval submit mengukur jarak antar sampel setelah Present. Interval DXGI memakai selisih PresentRefreshCount untuk PresentCount berurutan di dalam siklus yang sama. Sampel yang terlewat tidak dihitung sebagai bukti frame tampil. Uji statis ini memakai musik ringkas dan terpisah dari protokol idle 10 menit.

- Buat overlay Win32 tanpa bingkai, selalu di atas saat diizinkan, tanpa aktivasi untuk HUD. Panel menerima fokus saat dipanggil lewat keyboard. Gunakan region input sesuai bentuk dan uji klik lintas proses di area transparan. Jangan mengandalkan kotak pembatas persegi untuk hit testing.
- Prototipe memakai D3D11 dengan dukungan BGRA, DXGI, Direct2D untuk bentuk dan gambar, DirectWrite untuk teks, DirectComposition untuk visual, opacity dan transform. Gunakan alpha premultiplied. Uji surface komposisi dengan latar terang dan gelap sebelum mengunci strategi.
- Bandingkan resize jendela per frame dengan permukaan sebesar panel maksimum selama transisi. Ukur biaya memori GPU, kelancaran, dan klik yang tertahan. Untuk perubahan kontur, gambar ulang mask saat bentuk berubah. Hindari skala nonuniform pada teks. Jangan gunakan loop render permanen.
- Saat perangkat grafis hilang, hentikan presentasi, bangun ulang target dan cache dari keadaan logis. Jika gagal, sediakan tray dan jalur pemulihan, kurangi efek dan jangan masuk loop retry tanpa batas.
- Terapkan DPI Per Monitor V2. Simpan ukuran dalam DIP, konversi di batas render, tangani perubahan DPI dan area kerja. Simpan identitas monitor, gunakan primer saat hilang dan kembali saat tersedia kecuali pengguna memilih layar lain.
- Evaluasi fullscreen saat foreground atau geometri berubah. Bandingkan batas frame dengan monitor, pertimbangkan status maximized dan area kerja, abaikan jendela sendiri. Uji taskbar auto-hide. Sediakan pengecualian manual ketika aplikasi borderless sulit dibedakan.
- Lepaskan permintaan frame ketika layar mati. Saat resume, baca ulang sesi, perangkat audio, daya dan tenggat. Daftarkan ulang tray setelah Explorer restart.

## 4. Data dan widget

| Sumber | Strategi | Kondisi gagal |
|---|---|---|
| Media | GSMTC, sesi sistem sebagai default, periksa kemampuan tiap perintah | Tanpa sesi, tampilkan keadaan kosong. Abaikan metadata dari generasi lama |
| Album art | Decode lokal sesuai ukuran tampil, cache maksimal 3 sampul kecil, batasi byte input dan dimensi | Tolak gambar rusak atau terlalu besar, gunakan ikon musik |
| Audio | Core Audio endpoint render default dan notifikasi perubahan | Lepas callback saat berganti perangkat. Tidak membuka endpoint capture |
| Brightness | Uji event perubahan kecerahan WMI pada panel internal | Matikan provider jika tidak didukung. Hindari polling monitor eksternal |
| Daya dan jam | Notifikasi sistem dan satu jadwal pada batas menit saat terlihat | Baca ulang setelah resume dan perubahan zona waktu |
| Timer | Tenggat berdasarkan waktu monoton yang menghitung sleep, sisa waktu saat jeda | Hitung ulang saat bangun. Satu ID penyelesaian mencegah notifikasi ganda |
| Stopwatch | Akumulasi interval aktif, jangan menambah nilai per frame | Saat panel tertutup, simpan titik mulai tanpa pembaruan visual berkala |

Menonaktifkan widget menghentikan provider jika tidak ada konsumen lain. Jika timer berjalan, minta pengguna menghentikannya sebelum menonaktifkan widget. Tidak ada pemuatan plugin eksternal. Implementasikan aksesibilitas kontrol kustom dengan UI Automation, termasuk nama, nilai, fokus dan aksi.

## 5. Konfigurasi, privasi dan pembaruan

Simpan JSON berversi di %LOCALAPPDATA%/GogoIsland/settings.json untuk instalasi biasa dan folder data di samping executable untuk portable. Jika folder tidak dapat ditulis, beri pilihan lokasi atau mode sementara. Gunakan file sementara lalu ganti secara atomik. Validasi versi dan rentang. Cadangkan file rusak sebelum memakai nilai awal. Jangan simpan judul lagu, sampul, atau riwayat aktivitas ke disk.

Tidak ada koneksi pada startup default. Jika diaktifkan, cek GitHub Releases maksimal sekali per 24 jam. Tampilkan versi dan catatan rilis. Untuk pemasangan otomatis, minta pilihan terpisah. Verifikasi manifest bertanda tangan dengan kunci publik tertanam, lalu cocokkan versi, arsitektur, kanal dan hash paket sebelum menjalankan installer. Tolak penurunan versi dan kegagalan verifikasi. Kunci penandatanganan tidak disimpan di repo. Portable memakai penggantian manual dengan paket terverifikasi. Jangan mengganggu timer aktif. Pisahkan tanda tangan pembaruan dari status penandatanganan executable Windows.

Integrasi Jarvis ditunda ke v1.x. Rancangan awal memakai named pipe lokal terbatas untuk pengguna yang sama, opt-in di kedua aplikasi, protokol berversi dan status terbatas pada idle, listening, thinking, speaking. Tidak mengirim audio atau transkrip. Jika koneksi putus, hapus status Jarvis dan pulihkan overlay mini Jarvis di sisi Jarvis.

## 6. Protokol pengukuran

Uji build release tanpa debugger. Catat commit, OS, CPU, GPU, driver, resolusi, refresh rate, DPI, mode daya dan status baterai. Jalankan tiga kali per skenario. Simpan setiap hasil, median dan nilai terburuk. Gunakan Performance Monitor atau WPR/WPA dan catatan presentasi frame yang sesuai. Pisahkan memori privat proses, shared memory, GPU dan biaya DWM. Jangan mengosongkan working set secara paksa.

| Skenario | Cara ukur | Sasaran awal |
|---|---|---|
| Idle | Setelah pemanasan 2 menit, ukur 10 menit setiap detik, Settings tertutup, tanpa media | Rata-rata private working set gabungan ≤20 MB dan CPU proses dibagi kapasitas logis mesin ≤0,1% |
| Statis | Hitung permintaan frame aplikasi selama 30 detik tanpa event, di antara pergantian menit | 0 permintaan frame tambahan |
| Musik | Putar lokal 10 menit, ganti 30 lagu, buka dan tutup panel | Catat puncak, kondisi stabil dan cache yang tersisa |
| Gerakan | 50 siklus pada layar 60 dan 144 Hz bila tersedia | Sasaran 16,67 dan 6,94 ms per frame. Catat p95 dan frame terlewat. Batasi ke refresh layar atau 144 Hz |
| Ketahanan | 2 jam musik dan timer, 500 buka-tutup, sleep dan resume | Tidak crash, jumlah handle dan memori stabil setelah cache penuh |
| Gangguan | Cabut monitor, ganti headset, restart Explorer, matikan jaringan | Satu tray dan overlay, fungsi lokal pulih, tidak ada fokus tercuri |

Jika 144 Hz belum diuji, tulis “belum diuji”. Hindari menyimpulkan konsumsi daya hanya dari CPU. Bandingkan daya laptop dengan dan tanpa aplikasi pada kecerahan serta beban yang sama.

## 7. Identitas Windows

Gunakan sumber vektor yang sama untuk header, resource executable dan tray. Buat ICO multiresolusi dengan frame khusus ukuran kecil. Perbarui ikon ketika DPI berubah dan setelah Explorer restart. Lihat [acuan logo](DESIGN_SYSTEM.md#7-identitas). Versi Cargo, metadata EXE dan paket wajib sesuai [alur GitHub](GITHUB_RELEASES.md).
