# GogoIsland · Status Fitur & Batasan (M0 + M1 + M2 · C++20 Native)

Status kode saat ini menggabungkan **M0 (overlay GPU native), M1 (Settings & persistensi lokal), dan M2 (musik GSMTC & perangkat nyata)** dalam arsitektur **100% Native Windows C++20**.

## Fitur nyata yang berjalan

- **Overlay iOS Dynamic Island Native (`Windows.UI.Composition` + `Direct2D` / `DirectWrite`):**
  - Bentuk bawaan **Notch** hitam (`#000000`) tanpa border putih & tanpa glow, serta pilihan **Capsule**, skala **90% / 100% / 115%**, dan sakelar **Sembunyikan saat diam** terpisah.
  - Area transparan (bahu cekung Notch, sudut membulat Capsule, dan margin luar) meneruskan klik ke aplikasi di belakangnya, dilengkapi hover guard 40 ms agar penutupan selalu konsisten saat kursor meninggalkan panel.
  - Gelombang equalizer diam saat tidak berinteraksi (tanpa loop animasi `Forever`), animasi dekoratif berhenti total saat `Hidden`, sesi terkunci (`WTS_SESSION_LOCK`), layar mati (`GUID_CONSOLE_DISPLAY_STATE`), tidur (`PBT_APMSUSPEND`), atau layar penuh, dan media yang dijeda kembali ke keadaan `Idle` / `Hidden` setelah panel atau HUD selesai (`PRD.md`).
- **M1 — Kerangka, Pengaturan & Aksesibilitas:**
  - Jendela **Pengaturan native** (`Settings...` di tray) dengan kartu pratinjau Notch vs Capsule, pilihan monitor nyata (`EnumDisplayMonitors`), bahasa (`id`/`en`), widget HUD, gerakan minimal (termasuk sinkronisasi `SPI_GETCLIENTAREAANIMATION` sistem), pintasan global opsional (`Alt+Shift+I`, mati secara bawaan), serta tombol **Reset**.
  - Penyimpanan otomatis ke `%LOCALAPPDATA%\GogoIsland\settings.json` secara asynchronous non-blocking (debounced `250 ms`, penulisan temp + `MoveFileExW` atomik, flush saat keluar).
  - Dukungan jam lokal 12/24 jam Windows (`WM_TIMECHANGE`), mode kontras tinggi + ikon tray monokrom, deteksi fullscreen, pencegahan proses ganda, dan pemulihan tray `TaskbarCreated`.
- **M2 — Musik GSMTC, Perangkat & HUD Nyata:**
  - **WinRT GSMTC (`Windows.Media.Control`)**: mendeteksi pemutar media Windows nyata beserta judul, artis, proyeksi posisi monotonik berbasis `LastUpdatedTime` (tanpa polling `1s` di keadaan Compact), kemampuan kontrol (mematikan seekbar untuk stream tanpa durasi), tombol panah `<` / `>` kiri-kanan tengah untuk berganti sesi jika `>= 2` pemutar aktif, tombol **Lirik** kiri bawah (opt-in, mati secara bawaan; membaca berkas `.lrc` lokal di `%USERPROFILE%\Music` lalu fallback opsional ke `lrclib.net` hanya saat diaktifkan), LRU cache sampul RAM maks 3 entri (`<= 96×96`, nol cache disk) + aksen adaptif, dan penanganan pembaruan metadata dua tahap (`cover_hash`).
  - **WASAPI Output (`eRender` saja, nol akses mikrofon) + Baterai + Kecerahan**: berjalan di worker thread terpisah agar pembacaan monitor fisik tidak memblokir UI thread, tombol **Volume** kanan bawah di panel Musik (klik untuk membuka slider volume inline pengganti sementara seekbar, atau gulir roda mouse `±2%` langsung di ikon speaker), status baterai laptop nyata (tanpa angka palsu pada PC desktop), serta **HUD `1.400 ms`** tanpa mengganggu panel yang sedang dibuka.

## Fitur yang masih menunggu milestone lanjutan

- **Tab `Waktu` (M3):** Timer hitung mundur dan stopwatch offline lengkap dengan penanganan sleep/resume masih berstatus pratinjau.
- **Installer & pembaruan bertanda tangan (M4–M5):** Paket saat ini berstatus pre-release portabel x64 (`v0.x.y`).
- **GogoJarvis:** Tidak disertakan dan tidak terhubung pada v0.x/v1.0.
