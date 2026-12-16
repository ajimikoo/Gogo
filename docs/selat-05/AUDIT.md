# Audit perubahan musik · 16 Desember 2026

Baseline 61ebd40 → b3483a4, digabung lewat [PR #11](https://github.com/ajimikoo/GogoIsland/pull/11) di 4e867cb. Pohon sumber branch developer identik dengan hasil merge. Audit statis difokuskan pada 21 file perubahan. Perubahan lokal references/ di luar cakupan.

## Standards

1. **Tinggi · izin jaringan.** [Aturan kontribusi](../../CONTRIBUTING.md) mengutamakan offline. Lirik default mati, tetapi pilihan tersimpan di settings_store.cpp:145,176. Jika aktif dan berkas lokal tidak ada, [lyrics_bridge.cpp](../../src/platform/lyrics_bridge.cpp#L320) mengirim judul, artis dan durasi bila tersedia ke LRCLIB. Tidak tampak persetujuan daring terpisah. Usulan sebelum rilis berikutnya adalah mode lokal sebagai default dan izin daring terpisah yang menjelaskan data keluar. Jangan migrasikan izin tampilan menjadi izin jaringan.
2. **Sedang · area klik.** [Layout](../../src/core/layout.cpp#L151) mengalikan target panah 32 dan tombol sekunder 34 dengan 0,9. Hasil 28,8 dan 30,6 DIP melanggar minimum [32 DIP](../../DESIGN_SYSTEM.md#L62). Tinggi hit seek bahkan 22 DIP pada skala normal. S01 harus mengatur ulang jarak bersamaan dengan memperbesar target. Uji pusat, tepi dan irisan setiap pasangan.
3. **Pertimbangan pemeliharaan.** Kunci lagu berseparator | dibuat di state_machine.cpp:59 dan lyrics_bridge.cpp:260. Uji metadata yang mengandung separator dan gunakan satu pembentuk kunci terstruktur. Daftar aksi sesi di state_machine.cpp:405 dan win_host.cpp:245 perlu tetap konsisten. Pisahkan antrean, cache dan parsing dari loop pekerja saat memperbaiki pembatalan.

## Spec

Risiko berikut berasal dari penelusuran kode. Reproduksi runtime masih diperlukan.

1. **Tinggi · pekerjaan setelah opt-out.** Persyaratan [lirik hanya saat aktif](../../PROTOTYPE_LIMITATIONS.md#L16). [Toggle](../../src/core/state_machine.cpp#L426) membersihkan UI tanpa terlihat membatalkan generasi pekerja. GET pertama dan pencarian lanjutan setelah GET gagal masih mungkin berjalan. Gunakan transport palsu, tahan antrean atau respons pertama, matikan lirik, lepas penahan. Harapkan nol permintaan baru dan nol hasil lama diterapkan. Batalkan pekerjaan tertunda dan periksa izin sebelum setiap permintaan.
2. **Sedang · jumlah sesi berubah.** [Changelog](../../CHANGELOG.md#L10) menjanjikan panah mulai dua sesi. [RealMediaUpdated](../../src/core/state_machine.cpp#L466) dapat hanya menandai playback_ticked saat trek sama. [Sinkronisasi kontrol](../../src/ui/island_compositor.cpp#L930) bergantung pada track_changed atau lyrics_changed di jalur parsial. Uji 1 → 2 → 1 sambil menjaga metadata A tetap. Perbarui visibilitas dan hit zone bersama tanpa membangun ulang sampul.
3. **Sedang · seek eksternal saat jeda.** Jalur yang sama menghitung indeks lirik tanpa selalu menandai perubahan surface. Jeda di pemutar lain lalu lompat melewati dua baris. Harapkan lirik segera mengikuti tanpa menunggu play. Bandingkan indeks lama dan baru. Seek internal sudah memiliki jalur tersendiri di state_machine.cpp:638.

Tiga kelompok temuan Standards dengan prioritas izin jaringan. Tiga temuan Spec dengan prioritas pembatalan setelah opt-out.

## Bukti baseline

- Release -Package berhasil dengan Ninja incremental. core_tests dan release_tool_tests lulus 2/2, termasuk saat CTest diulang terpisah.
- GogoIsland.exe --click-test lulus untuk bentuk solid, tepi transparan dan margin pada Notch serta Capsule. Tes ini tidak membuktikan ukuran setiap tombol.
- Belum diuji langsung dengan dua pemutar, permintaan jaringan, pembaca layar, multi-monitor atau pengukuran frame. Tidak ada perubahan C++ dalam audit ini.
