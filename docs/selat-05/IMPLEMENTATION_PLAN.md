# Migrasi Selat 05

Mulai dari origin/main terkini. [Audit](AUDIT.md) menggunakan 4e867cb. Verifikasi ulang jika sumber berubah. [PRD](PRD.md) menentukan perilaku, [desain](DESIGN_SYSTEM.md) menentukan ukuran dan [motion](MOTION_SPEC.md) menentukan uji. Sprint ini khusus Selat dan terpisah dari dokumen historis docs/SPRINT_01.md.

## Jalur perbaikan sebelum rilis

Pisahkan perbaikan izin dan pembatalan LRCLIB ke PR prioritas tinggi. Uji dengan transport palsu tanpa data pengguna. S01 dapat berjalan mandiri dengan lirik daring mati. Selesaikan sebelum mengaktifkan pencarian daring pada antarmuka baru. Jangan menunda pengujian regresi sesi dan lirik melewati S02.

## Sprint 01 · Fondasi native · M0/M1 · GI-01, GI-10–13

1. Ambil snapshot dan benchmark baseline sebelum mengubah sumber. Baca AGENTS.md dan standar root. Pertahankan C++20, Win32, D3D11, Direct2D, DirectWrite, C++/WinRT dan Windows.UI.Composition. HTML hanya referensi.
2. Tambahkan tes merah di tests/core_tests.cpp untuk metrik, simetri, batas host, target minimum dan transisi hover dengan jam tiruan. Liput Notch/Capsule × skala 90/100/115% × DPI 100/125/150/200%, origin monitor negatif dan area sempit. Uji hit kosong, antar tombol, bentuk di tengah transisi dan lirik aktif.
3. Satukan metrik di src/core/layout.hpp dan layout.cpp. Migrasikan kontur idle, compact dan shell panel. Sediakan metrik grid dan panel musik lebar untuk S02. Gunakan ruang tambahan untuk menata kontrol lama tanpa menambah fitur. Pertahankan presentasi lirik lama sampai S02. Periksa max_surface_bounds_dip, clipping dan ownership pointer di src/ui/win_host.cpp.
4. Tinjau src/core/state_machine.cpp, src/ui/island_compositor.cpp dan src/ui/d2d_surfaces.cpp. Pertahankan hover masuk langsung dan tenggat keluar. Retarget spring, sinkronkan hit test dan hentikan kerja statis. Hindari perubahan layanan platform, jaringan, format settings, menu mode dan jalur transport.
5. Jalankan pemeriksaan di bawah. Sertakan perbandingan snapshot, tabel p95/idle, hasil tes dan batas pengukuran. Lulus bila S05-01/02 dan regresi S05-07 relevan terpenuhi, tidak ada klik bocor, bentuk terpotong, lompatan atau hilangnya kontrol. Laporkan target yang belum terbukti sebelum lanjut S02.

## Sprint lanjutan

| Sprint | Lingkup | Bukti keluar |
|---|---|---|
| 02 · M1/M2 | Header, grid, S05-03–06, adaptasi GSMTC dan lirik | Dua pemutar, 1→2→1, sesi hilang, seek eksternal saat jeda, tanpa perintah ke sesi lain. Uji lokal dan izin dicabut. |
| 03 · M3 | Fokus, Hari Ini, Baki | Sleep/resume tanpa alarm ganda, agenda kosong, hapus referensi tanpa menghapus file, clipboard opt-in |
| 04 · ekstensi | Pesan, Cuaca, Perangkat, Sistem | Izin ditolak, sensor tak tersedia, offline, tidak polling saat modul tutup, data privat disamarkan |
| 05 · M3/M4 | Tema, posisi, aksesibilitas, performa, paket | Migrasi preferensi, keyboard, pembaca layar, dua bahasa dan monitor, ulangi seluruh matriks GI yang berlaku |

## Verifikasi per PR

Jalankan dari Developer PowerShell di root. Simpan keluaran lokal di build. Pisahkan snapshot sebelum dan sesudah.

~~~powershell
powershell -ExecutionPolicy Bypass -File .\build.ps1 -Config Release -Package
$ctest = (Select-String '^CMAKE_CTEST_COMMAND:INTERNAL=' build/CMakeCache.txt).Line.Split('=')[1]
& $ctest --test-dir build --output-on-failure
.\build\GogoIsland.exe --click-test
.\build\GogoIsland.exe --snapshot-dir build/selat05-after
.\build\GogoIsland.exe --benchmark --runs 30 --idle-secs 60 --report-file build/selat05-perf.txt
~~~

Tunggu tiap proses selesai. Periksa laporan, exit code dan warning. Gunakan branch terpisah, PR ke main sesuai template. Jangan merge atau terbitkan rilis otomatis.
