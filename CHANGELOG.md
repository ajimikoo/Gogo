# Changelog

Seluruh perubahan penting pada proyek Gogo dicatat di berkas ini. Nomor versi disinkronkan dari berkas `VERSION` (`Cargo.toml`, `Cargo.lock`, dan `VS_VERSION_INFO`).

<!-- release-pr:36 -->
## [0.7.0](https://github.com/ajimikoo/Gogo/compare/v0.6.0...v0.7.0) (2026-12-30)


### Added

* **island:** redesign v2 Music & Focus widgets, Mac-style Notch, and GPU motion ([#51](https://github.com/ajimikoo/Gogo/issues/51)) ([8d75925](https://github.com/ajimikoo/Gogo/commit/8d7592541d38bfadfa21ba8075b03f6fca8c3350))

## [0.6.0](https://github.com/ajimikoo/Gogo/compare/v0.5.0...v0.6.0) (2026-12-22)


### Added

* **control-center:** add native Control Center, adaptive widget heights, and default Notes off ([#48](https://github.com/ajimikoo/Gogo/issues/48)) ([708f0ad](https://github.com/ajimikoo/Gogo/commit/708f0adb36d99bb5c0078e70744cd216f7f764d9))


### Fixed

* **ci:** mark merged Release Please PR as autorelease: tagged ([#50](https://github.com/ajimikoo/Gogo/issues/50)) ([43348f5](https://github.com/ajimikoo/Gogo/commit/43348f59b48d4cc4ce7fb8152aed72253f1a8b9e))

## [0.5.0](https://github.com/ajimikoo/Gogo/compare/v0.4.0...v0.5.0) (2026-12-21)


### Added

* **brand:** apply Gogo identity, C1.5 wordmark, and repo cleanup ([#39](https://github.com/ajimikoo/Gogo/issues/39)) ([de60695](https://github.com/ajimikoo/Gogo/commit/de60695bb9a3015dfbfb065be7d3f7573551f2d1))
* **today:** Today V2 (Agenda + dated Tasks), inline composers, SmartPeek fixes, and mockup-first workflow ([#41](https://github.com/ajimikoo/Gogo/issues/41)) ([e28adbb](https://github.com/ajimikoo/Gogo/commit/e28adbbd9e15f6a51b441c401c220d7760be5156))
* **widgets:** add Quick Tasks, Scratchpad and opt-in Clipboard history ([#38](https://github.com/ajimikoo/Gogo/issues/38)) ([7c2a79d](https://github.com/ajimikoo/Gogo/commit/7c2a79da7b09a8e06a859411fc098351f7f9b3d2))


### Fixed

* **ci:** checkout repo before syncing VERSION on release PR ([#44](https://github.com/ajimikoo/Gogo/issues/44)) ([7726a2c](https://github.com/ajimikoo/Gogo/commit/7726a2c0f7835ebaac1f5f0466944ca9b30e1c01))

## [v0.4.0] (Pre-release · Prototipe)

- feat(ui): Laguna Settings 2.0, Click open mode, Hide when maximized, editorial changelog, and YouTube pause fix (#36)
<!-- /release-pr -->

<!-- release-pr:35 -->
## [v0.3.7] (Pre-release · Prototipe)

- feat(time): paired Focus/Break presets, daily progress, wellness cues, Quiet Focus, and compact polish (#35)
<!-- /release-pr -->

<!-- release-pr:34 -->
## [v0.3.6] (Pre-release · Prototipe)

- feat(compositor): smooth hover motion, real frosted glass blur, seamless notch rim, and refreshed roadmap (#34)
<!-- /release-pr -->

<!-- release-pr:32 -->
## [v0.3.5] (Pre-release · Prototipe)

- fix(ui): stabilize Compact Music, center the header and align 12 Laguna HUDs (#32)
<!-- /release-pr -->

<!-- release-pr:30 -->
## [v0.3.4] (Pre-release · Prototipe)

- fix: tray cleanup, 24h update check, Spotify lyrics, and HIG UI polish (#30)
<!-- /release-pr -->

<!-- release-pr:29 -->
## [v0.3.3] (Pre-release · Prototipe)

- codex/laguna native patch (#29)
<!-- /release-pr -->

<!-- release-pr:28 -->
## [v0.3.2] (Pre-release · Prototipe)

- fix(native): polish Laguna UI, Spotify lyrics, smooth compact wave & self-updater (#28)
<!-- /release-pr -->

<!-- release-pr:27 -->
## [v0.3.1] (Pre-release · Prototipe)

- fix(ui): align Laguna layout, motion and notifications for v0.3.1 (#27)
<!-- /release-pr -->

## [Unreleased]

## [v0.3.0] - 2026-12-18

- **Pure Rust Native Foundation (`Windows.UI.Composition` + D3D11 + Direct2D + DirectWrite + Win32)**:
  - Biner tunggal portabel (~0.9 MiB), zero idle timer wakeup, `WS_EX_NOACTIVATE` click-through penuh, tanpa WebView2/Electron/Slint, tanpa telemetri, dan tanpa perekaman mikrofon.
- **Tampilan & Identitas 1:1 Apple Dynamic Island**:
  - Maskot Laguna adaptif (Idle, Hover, Music, Focus, Break, Sleepy), pil header `⚙` / `🔒` / indikator widget, 3 permukaan material (**Apple OLED**, **Frosted Glass**, **Warm Paper**), serta **Widget Picker** 3 aplikasi dengan drag-to-reorder.
- **Widget Music (Frameless) & Lirik Tersinkronisasi**:
  - Prioritas sesi GSMTC `Playing > Paused`, artwork adaptif, kontrol transport + seekbar + volume inline, serta lirik `.lrc` lokal dan opt-in `lrclib.net`.
- **Widget Pomodoro + SFX Lonceng Lembut**:
  - Tata letak 2 kolom dengan cincin progres menyusut dari `100% → 0%`, preset `15m / 25m / 45m`, indikator `Sesi 1/4`, HUD `PomodoroDone`, dan SFX lonceng dua nada in-memory yang berulang lembut setiap 3,5 detik hingga ditutup.
- **Widget Device & 5 HUD Kontekstual**:
  - Strip baterai laptop (read-only) + perangkat Bluetooth, slider pil kapsul Volume & Kecerahan, tombol cepat **Wi-Fi / BT / DND / Mic** (endpoint mute WASAPI saja), serta 5 HUD kontekstual (Charging, Bluetooth Connected, Mic Mute, Caps Lock, Low Battery).
- **Fullscreen Smart Peek & Total Hide**:
  - Mode **Smart Peek** (garis tipis `48×3.5 DIP`, zona trigger `180×14 DIP` anti-flicker, hover-to-peek lalu hover-to-expand, tarik otomatis 500 ms, dan tembus HUD penting) serta **Total Hide** dengan pintasan global `Alt + G`.
- **Pengaturan Win32 Dark-Mode 4 Tab**:
  - Layout sidebar modern (`Tampilan`, `Widget`, `Perilaku`, `Tentang`) lengkap dengan urutan widget tersinkron 2 arah, pemilih monitor, kecepatan hover (`100 / 170 / 280 ms`), dan opsi Mulai saat Windows Menyala.

## [v0.2.0] (Pre-release · Prototipe)

- Basis commit: `a8ad5ea`
- Selat 05 Sprint 01.1 menyamakan tinggi Idle dan Music menjadi 30 DIP dengan lebar dinamis, memperhalus animasi hover dan lengkungan Notch, serta memperbaiki simetri Capsule dan posisi di monitor.
- Perubahan VERSION seri 0.x di main otomatis menerbitkan Pre-release dengan EXE, ZIP, dan SHA256SUMS.txt.

- Dokumentasi privasi diselaraskan dengan perilaku sebenarnya: README, `SECURITY.md`, dan `BUILD_FROM_SOURCE.md` kini menyatakan bahwa tidak ada koneksi jaringan otomatis, dan menyebut secara eksplisit pencarian lirik opt-in ke `lrclib.net` (judul, artis, durasi) yang hanya berjalan saat tombol **Lirik** dinyalakan.

- Pembaruan antarmuka panel Musik Expanded:
  - Tombol **Lirik** di kiri bawah (opt-in, tersimpan ke `lyrics_enabled`): mengekspansi tinggi panel `+26 DIP` dengan strip lirik tersinkronisasi di tengah bawah sampul, memindai `.lrc` lokal (`%USERPROFILE%\Music`) terlebih dahulu serta mengambil `lrclib.net` via `WinHTTP` asinkron hanya ketika diaktifkan.
  - Tombol **Volume** di kanan bawah: klik untuk menukar baris seekbar menjadi kontrol volume WASAPI inline (`Mute`, slider interaktif, persentase) atau gulir roda mouse langsung pada ikon speaker (`±2%`).
  - Tombol panah ganti sesi `<` / `>` di kiri-kanan tengah panel Musik (muncul otomatis saat `>= 2` sesi GSMTC aktif bersamaan).

## [0.1.0] - 2026-12-16

- Unduhan EXE langsung dan ZIP portable untuk Windows x64 dengan SHA-256.

- Rombak penuh ke arsitektur **100% Native Windows C++20** (`C++/WinRT` + `Windows.UI.Composition` + `Direct3D 11` / `Direct2D` / `DirectWrite` + `Win32`), menghapus seluruh crate Rust/Cargo dan pustaka eksternal.
- GI-01, GI-11, GI-13 · Animasi pegas teredam iOS Dynamic Island berbasis `Windows.UI.Composition` (lebar mendahului tinggi, pembalikan mulus mid-flight, 5-bar pill equalizer kontinu Compact <-> Expanded, hover pills, bounce klik, scrub seekbar langsung).
- GI-01, GI-13 · Tata letak panel Expanded minimalis (`380 × 164 DIP` Notch, `360 × 158 DIP` Capsule), tanpa border garis di tepi Notch/Capsule, tanpa efek glow, dan perbaikan layout tab `Musik` / `Waktu` / `Perangkat`.
- GI-01, GI-11, GI-12 · Perbaikan tepi anti-alias tanpa pinggiran putih (`+1.5 DIP` padding `HRGN`), guard hover leave 40 ms + pembersihan `TrackMouseEvent` pasca-drag/klik kanan, serta konsumsi memori ~15.7–17.6 MB.
- **M1 · Kerangka & Pengaturan:** Jendela Pengaturan native dark mode (kartu pratinjau Notch vs Capsule, pilihan monitor nyata, skala, bahasa, widget HUD, pintasan global opsional `Alt+Shift+I`, reset bawaan) + persistensi atomik `%LOCALAPPDATA%\GogoIsland\settings.json`.
- **M2 · Musik & Perangkat Nyata:** Integrasi WinRT GSMTC (`Windows.Media.Control`) untuk sesi musik Windows asli, dekode sampul lokal + aksen adaptif, pemilih sesi, gating kemampuan transport (`can_seek` / live stream), WASAPI endpoint output (`eRender` tanpa mikrofon), status baterai/kecerahan nyata, serta HUD `1.400 ms` (`Volume`, `Bisu`, `Kecerahan`) dengan kontrol gulir `±2%` pada tab Perangkat.
- Pembaruan workflow GitHub Actions (`ci.yml`, `prepare-version.yml`, `release.yml`, `maintenance.yml`) ke MSVC C++20 x64 serta pembaruan SHA action (`checkout v7.0.1`, `upload-artifact v7.0.2`, `download-artifact v8.0.2`).
- **Sprint Performance & Motion Polish (`P0`–`P2`):**
  - Instrumentasi metrik akurat (`perf_metrics.{hpp,cpp}` & `benchmark_runner.{hpp,cpp}`): memisahkan Private Working Set (`QueryWorkingSet` `Shared==0`), Private Commit (`PrivateUsage`), Total Working Set, handle/thread, GPU Engine PDH (`unavailable` bila tak ada counter), `DwmFlush` cadence, `DWM_TIMING_INFO`, probe piksel latensi input-ke-piksel & visual settle (`280–360 ms` expand / `220–290 ms` collapse, overshoot `≤ 3%`), serta `ScopedBatch::Completed`.
  - Kalibrasi motion Apple (`Width` mendahului `Height`, pembalikan mulus mid-flight, pelepasan animasi properti tak berubah, transisi isi `140–210 ms`, tombol `90 ms` skala `96%`) & penghapusan `AnimationIterationBehavior::Forever` pada gelombang (diam saat tidak berinteraksi per `DESIGN_SYSTEM.md`).
  - Manajemen siklus hidup & daya (`WM_WTSSESSION_CHANGE` lock/unlock, `GUID_CONSOLE_DISPLAY_STATE` display off/on, sleep/resume, `SPI_GETCLIENTAREAANIMATION` reduced motion sistem termasuk penghentian animasi mid-flight).
  - Non-blocking UI thread: `AsyncSettingsWriter` (debounce `250 ms`, flush atomik saat keluar), pemindahan `DeviceBridge` (DDC/CI monitor, endpoint audio, volume coalesced & mute) ke worker thread terpisah.
  - Efisiensi playback & idle: proyeksi timeline GSMTC monotonik (`LastUpdatedTime`), penghapusan timer `1s` saat Compact/Idle/Paused, aturan idle saat media dijeda (`PRD.md`), serta LRU cache maks 3 sampul RAM di `GsmtcBridge`.
  - Pembersihan arsitektur (`gogoisland_core` C++20 murni tanpa pustaka Win32, pemisahan `settings_store` dan `benchmark_runner` dari `win_host.cpp`).
  - Laporan hasil lengkap ada di [`docs/PERFORMANCE_POLISH.md`](docs/PERFORMANCE_POLISH.md).

## [0.0.1] - 2026-12-15

### Ditambahkan (Prototipe M0 · Pre-release)

- Arsitektur workspace Rust native x64 (`gogoisland-core`, `gogoisland-graphics`, `gogoisland`, `release-tool`).
- Overlay Win32 + D3D11/DXGI + Direct2D + DirectWrite + DirectComposition tanpa WebView, tanpa Tauri, tanpa mikrofon, dan tanpa jaringan.
- Bentuk bawaan **Notch** hitam (`#000000`) dengan bahu cekung yang mengikuti ukuran panel dan opsi **Capsule**, sakelar terpisah **Sembunyikan saat diam**, serta ukuran **Kecil / Standar / Besar**.
- Region input non-persegi (`SetWindowRgn`) yang meneruskan klik pada bahu transparan dan margin ke aplikasi di belakangnya.
- Animasi pegas teredam dengan pembalikan halus dari posisi berjalan, penghentian permintaan frame saat statis (`0` frame ekstra), dan dukungan Per-Monitor DPI V2.
- Simulasi satu lagu lokal (`Pasang` — `Ranu`) dengan sampul lokal dan aksen adaptif terkontrol kontras, hover `Peek`, buka/tutup panel, `Escape`, dan menu tray dengan pemulihan `TaskbarCreated`.
- Logo Gogo gradasi untuk aplikasi, solid untuk tray dan monokrom untuk kontras tinggi. Notch idle 120 × 19 DIP menampilkan mata Gogo. Pengaturan menyediakan pilihan jam.
- Otomatisasi GitHub (`ci.yml`, `prepare-version.yml`, `release.yml`, `maintenance.yml`, Dependabot, template issue/PR) dengan gerbang penolakan rilis stabil v1.0.0 sebelum M4/M5 lulus.
