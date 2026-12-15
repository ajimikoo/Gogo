# GogoIsland · Batasan Prototipe v0.0.1 (M0)

Status rilis ini adalah **prototipe M0 (`v0.0.1`, Pre-release)** untuk membuktikan overlay native Windows x64 (Win32, D3D11/DXGI, Direct2D, DirectWrite, dan DirectComposition).

## Fitur nyata yang berjalan pada M0

- Overlay **Notch** hitam (`#000000`) bawaan dengan bahu cekung (`10 DIP`), menempel di tengah atas area kerja (menghormati taskbar atas).
- Pergantian ke bentuk **Capsule**, ukuran **Kecil (90%) / Standar (100%) / Besar (115%)**, dan sakelar terpisah **Sembunyikan saat diam** melalui menu tray.
- Klik area transparan (termasuk sudut luar bahu Notch dan margin sekitar) meneruskan klik ke jendela di belakangnya via region bentuk (`SetWindowRgn`).
- Klik tombol jeda/putar langsung tanpa merebut fokus mengetik dari aplikasi lain; klik badan untuk membuka panel penuh, **Escape** atau klik di luar untuk menutup dan mengembalikan fokus sebelumnya.
- Transisi pegas teredam dengan pembalikan animasi dari posisi dan kecepatan berjalan, tanpa peregangan glyph teks, dan `0` permintaan frame saat statis.
- Penanganan Per-Monitor DPI V2, mode kontras tinggi sistem, deteksi fullscreen, pencegahan proses ganda, dan pemulihan ikon tray saat Explorer restart.

## Data simulasi (belum terhubung ke layanan sistem)

- **Musik lokal (`Pasang` — `Ranu`)**: satu lagu simulasi lokal beserta sampul prosedural dan warna aksen adaptif. Belum terhubung ke GSMTC (`Windows.Media.Control`).
- **Tab `Waktu` dan `Perangkat`**: menampilkan status kesiapan milestone saja. Timer, stopwatch, Core Audio volume/mute, status baterai nyata, dan kecerahan WMI masuk pada **M2–M3**.
- **GUI Settings lengkap** dan penyimpanan `settings.json` masuk pada **M1**.
- **Installer per pengguna dan pembaruan bertanda tangan** masuk pada **M4**.
- **GogoJarvis**: tidak disertakan dan tidak terhubung pada v0.0.1 (direncanakan pasca-1.0 secara opsional).
