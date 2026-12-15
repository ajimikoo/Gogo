# GogoIsland · Prototipe v0.0.1 (M0)

**Status:** Prototipe awal (**M0 · `v0.0.1`**) — bukan produk final `v1.0.0`.

GogoIsland adalah overlay desktop native Windows 10/11 (x64) yang dibangun dengan Rust murni, Win32, D3D11/DXGI, Direct2D, DirectWrite, dan DirectComposition untuk mengontrol musik, membaca status perangkat ringkas, dan mengatur waktu tanpa berpindah aplikasi. Repositori ini independen dan tidak bergantung pada GogoJarvis.

## Arah Visual (Konsep)

Gambar di bawah adalah **acuan konsep desain (Concept 02)** dari paket desain awal, bukan tangkapan layar fitur v1.0 yang sudah lengkap:

- Perbandingan bentuk **Notch** (bawaan) dan **Capsule**: [`references/forms.png`](references/forms.png) *(Konsep)*
- Panel **Musik** Concept 02: [`references/music.png`](references/music.png) *(Konsep)*
- Pengaturan & identitas merek: [`references/settings.png`](references/settings.png) · [`references/identity.png`](references/identity.png) *(Konsep)*

## Data Simulasi vs Integrasi Nyata pada v0.0.1

| Komponen | Status di v0.0.1 (M0) | Keterangan |
|---|---|---|
| Jendela overlay Win32 + D3D11/D2D/DComp | **Nyata** | Render GPU BGRA premultiplied, Per-Monitor DPI V2, zero-frame saat statis |
| Bentuk Notch cekung & Capsule + Ukuran + Sembunyikan saat diam | **Nyata** | Pergantian lewat menu tray; pusat horizontal & tambatan atas terjaga |
| Klik tembus area transparan (`SetWindowRgn`) | **Nyata** | Bahu cekung luar & margin transparan meneruskan klik ke aplikasi di bawahnya |
| Kontrol tanpa fokus, hover 180 ms, pegas & pembalikan animasi, Escape | **Nyata** | Tombol jeda tidak merebut fokus mengetik; Escape mengembalikan fokus sebelumnya |
| Ikon tray, deteksi fullscreen, pencegahan proses ganda | **Nyata** | Pemulihan otomatis saat `TaskbarCreated` (Explorer restart) |
| Lagu lokal (`Pasang` — `Ranu`), sampul & aksen adaptif | **Simulasi lokal** | Data tiruan lokal tanpa GSMTC (`Windows.Media.Control`) |
| Tab `Waktu` (Timer/Stopwatch) & `Perangkat` (Audio/Baterai/Kecerahan) | **Belum aktif (M2–M3)** | Menampilkan status kesiapan milestone; tidak ada metrik atau kontrol palsu |
| GUI Settings native & simpan JSON lokal | **Belum aktif (M1)** | Untuk M0 pengaturan bentuk, ukuran, sembunyi saat diam diakses dari tray |
| Installer & pembaruan bertanda tangan | **Belum aktif (M4)** | v0.0.1 tersedia sebagai paket portable pre-release saja |

## Unduhan Pra-Rilis

Seluruh rilis `v0.x.y` diterbitkan di halaman **GitHub Releases** dengan status **Pre-release** (tanpa label `Latest`) bersama `SHA256SUMS.txt`. Lihat [`PROTOTYPE_LIMITATIONS.md`](PROTOTYPE_LIMITATIONS.md) untuk daftar batasan prototipe.

## Build dari Sumber

Lihat [`BUILD_FROM_SOURCE.md`](BUILD_FROM_SOURCE.md) untuk prasyarat lengkap dan perintah untuk target `x86_64-pc-windows-msvc` maupun `x86_64-pc-windows-gnu`.

Ringkas (CI / Windows dengan MSVC Build Tools):

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --locked --target x86_64-pc-windows-msvc
```

## Roadmap Singkat

- **M0 (`v0.0.1`):** Bukti overlay native, Notch & Capsule, klik tembus transparan, animasi pegas, 0 frame statis, CI/rilis.
- **M1:** Model keadaan penuh, GUI Settings native, `settings.json` lokal, pemilihan monitor, pintasan keyboard.
- **M2:** Integrasi media nyata (GSMTC), kontrol transport, Core Audio, baterai, dan kecerahan yang didukung.
- **M3:** Timer, stopwatch, dwibahasa penuh, gerakan minimal, UI Automation / Narrator.
- **M4:** Installer per pengguna, pembaruan opsional bertanda tangan, verifikasi paket & uji instalasi bersih.
- **M5 (`v1.0.0`):** Audit ulang GI-01 sampai GI-15, tolok ukur akhir, dan keputusan rilis stabil.

Lihat [`ROADMAP.md`](ROADMAP.md), [`PRD.md`](PRD.md), [`DESIGN_SYSTEM.md`](DESIGN_SYSTEM.md), [`TECHNICAL_DESIGN.md`](TECHNICAL_DESIGN.md), dan [`GITHUB_RELEASES.md`](GITHUB_RELEASES.md).

## Privasi dan Lisensi

- **Tanpa izin mikrofon, tanpa telemetri, tanpa akun, tanpa koneksi jaringan bawaan, tanpa WebView/Tauri.**
- Kode sumber berlisensi **GNU GPL-3.0-only** ([`LICENSE`](LICENSE)). Pemberitahuan pihak ketiga ada di [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md).
- Nama **GogoIsland** dan aset logo memiliki kebijakan merek terpisah di [`TRADEMARKS.md`](TRADEMARKS.md) beserta aset pengganti untuk fork di [`assets/fork-placeholder/`](assets/fork-placeholder/logo-placeholder.svg).
