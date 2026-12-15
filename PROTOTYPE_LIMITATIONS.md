# GogoIsland · Batasan Prototipe M0 (C++20 Native)

Status kode saat ini adalah **prototipe M0 (arsitektur 100% Native Windows C++20, basis versi `0.0.1`)** untuk membuktikan overlay native dengan animasi GPU `Windows.UI.Composition` dan perenderan `Direct2D`/`DirectWrite`.

## Fitur nyata yang berjalan pada M0

- Overlay **Notch** hitam (`#000000`) bawaan dengan bahu cekung (`10 DIP`), menempel di tengah atas area kerja (menghormati taskbar atas).
- Pergantian ke bentuk **Capsule**, ukuran **Kecil (90%) / Standar (100%) / Besar (115%)**, dan sakelar terpisah **Sembunyikan saat diam** melalui menu tray (atau `S` untuk ganti bentuk, `M` untuk uji animasi lambat `0,35x`).
- Animasi pegas teredam dijalankan langsung di thread compositor GPU (`Windows.UI.Composition`) dengan kurva lebar mendahului tinggi, pembalikan mulus saat kursor kembali masuk, dan sinkronisasi region klik melalui `CompositionScopedBatch::Completed` agar penutupan panel tidak terpotong.
- Klik area transparan (termasuk bahu cekung Notch dan margin sekitar) meneruskan klik ke jendela di belakangnya; teks DirectWrite di-cache pada DPI akhir sehingga tidak melar; dan `0` commit/wakeup grafis saat statis.
- Penanganan Per-Monitor DPI V2, mode kontras tinggi sistem (beserta ikon tray monokrom), deteksi fullscreen, pencegahan proses ganda, dan pemulihan ikon tray saat Explorer restart.

## Data simulasi (belum terhubung ke layanan sistem)

- **Musik lokal (`Pasang` — `Ranu` & `Senja di Pelabuhan` — `Nusa`)**: playlist simulasi lokal beserta sampul prosedural dan aksen adaptif. Belum terhubung ke GSMTC (`Windows.Media.Control`).
- **Tab `Waktu` dan `Perangkat`**: menampilkan kartu status kesiapan milestone saja. Timer, stopwatch, Core Audio volume/mute, status baterai nyata, dan kecerahan WMI masuk pada **M2–M3**.
- **GUI Settings lengkap** dan penyimpanan `settings.json` masuk pada **M1**.
- **Installer per pengguna dan pembaruan bertanda tangan** masuk pada **M4**.
- **GogoJarvis**: tidak disertakan dan tidak terhubung pada M0 (direncanakan pasca-1.0 secara opsional).
