# Changelog

Seluruh perubahan penting pada proyek GogoIsland dicatat di berkas ini. Nomor versi disinkronkan dari berkas `VERSION` (`CMakeLists.txt` & `VS_VERSION_INFO`).

## [Unreleased]

- Rombak penuh ke arsitektur **100% Native Windows C++20** (`C++/WinRT` + `Windows.UI.Composition` + `Direct3D 11` / `Direct2D` / `DirectWrite` + `Win32`), menghapus seluruh crate Rust/Cargo dan pustaka eksternal.
- GI-01, GI-11, GI-13 · Animasi pegas teredam iOS Dynamic Island berbasis `Windows.UI.Composition` (lebar mendahului tinggi, pembalikan mulus mid-flight, 5-bar pill equalizer kontinu Compact <-> Expanded, hover pills, bounce klik, scrub seekbar langsung).
- GI-01, GI-13 · Tata letak panel Expanded minimalis (`380 × 164 DIP` Notch, `360 × 158 DIP` Capsule), tanpa border garis di tepi Notch/Capsule, tanpa efek glow, dan perbaikan layout tab `Musik` / `Waktu` / `Perangkat`.
- GI-01, GI-11, GI-12 · Perbaikan tepi anti-alias tanpa pinggiran putih (`+1.5 DIP` padding `HRGN`), guard hover leave 40 ms + pembersihan `TrackMouseEvent` pasca-drag/klik kanan, serta konsumsi memori ~15.7–17.6 MB.
- Pembaruan workflow GitHub Actions (`ci.yml`, `prepare-version.yml`, `release.yml`, `maintenance.yml`) ke MSVC C++20 x64 serta pembaruan SHA action (`checkout v7.0.1`, `upload-artifact v7.0.2`, `download-artifact v8.0.2`).

## [0.0.1] - 2026-12-15

### Ditambahkan (Prototipe M0 · Pre-release)

- Arsitektur workspace Rust native x64 (`gogoisland-core`, `gogoisland-graphics`, `gogoisland`, `release-tool`).
- Overlay Win32 + D3D11/DXGI + Direct2D + DirectWrite + DirectComposition tanpa WebView, tanpa Tauri, tanpa mikrofon, dan tanpa jaringan.
- Bentuk bawaan **Notch** hitam (`#000000`) dengan bahu cekung `10 DIP` dan opsi **Capsule**, sakelar terpisah **Sembunyikan saat diam**, serta ukuran **Kecil / Standar / Besar**.
- Region input non-persegi (`SetWindowRgn`) yang meneruskan klik pada bahu transparan dan margin ke aplikasi di belakangnya.
- Animasi pegas teredam dengan pembalikan halus dari posisi berjalan, penghentian permintaan frame saat statis (`0` frame ekstra), dan dukungan Per-Monitor DPI V2.
- Simulasi satu lagu lokal (`Pasang` — `Ranu`) dengan sampul lokal dan aksen adaptif terkontrol kontras, hover `Peek`, buka/tutup panel, `Escape`, dan menu tray dengan pemulihan `TaskbarCreated`.
- Master SVG logo dua kapsul miring (`#ADBEFF` & `#006CFF`), varian monokrom bercelah diagonal, dan ICO multiresolusi (`16, 20, 24, 32, 48, 64, 128, 256` px).
- Otomatisasi GitHub (`ci.yml`, `prepare-version.yml`, `release.yml`, `maintenance.yml`, Dependabot, template issue/PR) dengan gerbang penolakan rilis stabil v1.0.0 sebelum M4/M5 lulus.
