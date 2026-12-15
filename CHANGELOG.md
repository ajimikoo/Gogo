# Changelog

Seluruh perubahan penting pada proyek GogoIsland dicatat di berkas ini. Nomor versi disinkronkan dari metadata paket Cargo (`Cargo.toml` / `Cargo.lock`).

## [Unreleased]

- Persiapan milestone M1 (GUI Settings native, penyimpanan `settings.json`, UI Automation).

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
