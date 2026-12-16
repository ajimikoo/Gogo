<img src="assets/logo.svg" width="72" height="72" alt="Gogo">

# GogoIsland

**Windows x64 · v0.1.0 · Pre-release**

[**Unduh GogoIsland.exe**](https://github.com/ajimikoo/GogoIsland/releases/download/v0.1.0/GogoIsland.exe) · [**ZIP portable**](https://github.com/ajimikoo/GogoIsland/releases/download/v0.1.0/GogoIsland-v0.1.0-windows-x64-portable.zip) · [SHA-256](https://github.com/ajimikoo/GogoIsland/releases/download/v0.1.0/SHA256SUMS.txt) · [Semua rilis](https://github.com/ajimikoo/GogoIsland/releases)

Jalankan EXE langsung atau ekstrak ZIP portable. Jika diperlukan, pasang Microsoft Visual C++ Redistributable x64. Build pre-release ini belum ditandatangani secara digital.

GogoIsland adalah overlay desktop **100% native Windows 10/11 (x64)** yang dibangun dengan **C++20, `C++/WinRT`, `Windows.UI.Composition`, Direct3D 11/DXGI, Direct2D, DirectWrite, dan Win32**—tanpa WebView, telemetri, akses mikrofon, atau koneksi jaringan otomatis. Satu-satunya koneksi keluar adalah pencarian lirik **opt-in** ke `lrclib.net`, yang mati secara bawaan (lihat [Privasi](#privasi--lisensi)).

## Maskot & Interaksi

- **Gogo** tampil di overlay saat diam. Matikan opsi **Gogo saat diam** di Pengaturan untuk menampilkan jam dan indikator baterai.
- **Notch** hitam (`#000000`) menempel di bagian atas layar sebagai bentuk bawaan, dengan opsi **Capsule** yang dapat diganti lewat menu tray atau tombol `S`.
- Arahkan kursor ke overlay untuk membuka panel tanpa merebut fokus mengetik, dan geser keluar untuk menutup. Panel yang dibuka lewat tray atau keyboard (`Space`/`Enter`) tetap terbuka sampai ditutup dengan `Escape` atau klik di luar.

[Lihat identitas Gogo dan palet warnanya](DESIGN_SYSTEM.md#7-identitas).

## Status Saat Ini (Pre-release)

| Fitur | Status | Keterangan |
|---|---|---|
| Overlay native, Notch & Capsule, ukuran (`90%/100%/115%`), sembunyi saat diam | **Aktif** | Klik tembus di area transparan, ikon tray, deteksi fullscreen, dan dukungan multi-DPI |
| Pemutar musik (GSMTC) | **Aktif** | Terhubung ke `Windows.Media.Control` (pemilih sesi, sampul, aksen adaptif, mode simulasi opsional) |
| Lirik tersinkron | **Aktif (opt-in)** | `.lrc` lokal di `%USERPROFILE%\Music` lebih dulu, lalu `lrclib.net` via HTTPS hanya saat tombol **Lirik** dinyalakan |
| Tab `Perangkat` & HUD | **Aktif** | Kontrol volume/mute WASAPI (`eRender`, tanpa mikrofon), status baterai, kecerahan monitor, dan HUD |
| GUI Settings & `settings.json` | **Aktif** | Jendela pengaturan native dan penyimpanan lokal di `%LOCALAPPDATA%\GogoIsland\settings.json` |
| Tab `Waktu` (Timer & Stopwatch) | **Belum aktif** | Masih pratinjau; direncanakan untuk milestone berikutnya |
| Installer & tanda tangan digital | **Belum aktif** | Tersedia sebagai paket portable pre-release saja |

## Build dari Sumber (Windows x64)

Lihat [`BUILD_FROM_SOURCE.md`](BUILD_FROM_SOURCE.md) untuk prasyarat lengkap. Ringkas (PowerShell dengan Visual Studio Build Tools 2022 + Windows 11 SDK + CMake/Ninja):

```powershell
powershell -ExecutionPolicy Bypass -File .\build.ps1 -Config Release -Package
```

## Privasi & Lisensi

- **Tanpa izin mikrofon, tanpa telemetri, tanpa akun, tanpa dependensi pihak ketiga, dan tanpa koneksi jaringan otomatis.** Saat dijalankan, GogoIsland tidak menghubungi jaringan sampai Anda menyalakan tombol **Lirik**; hanya ketika itu aktif, judul, artis, dan durasi lagu yang sedang diputar dikirim ke `lrclib.net` (HTTPS) untuk mencari lirik, setelah berkas `.lrc` lokal di `%USERPROFILE%\Music` tidak ditemukan. Data lain, termasuk riwayat mendengarkan dan sampul, tidak disimpan ke disk atau dikirim.
- Kode sumber berlisensi **GNU GPL-3.0-only** ([`LICENSE`](LICENSE)). Pemberitahuan pihak ketiga ada di [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md).
- Nama **GogoIsland**, maskot **Gogo**, dan aset logo memiliki kebijakan merek terpisah di [`TRADEMARKS.md`](TRADEMARKS.md) beserta aset pengganti fork di [`assets/fork-placeholder/logo-placeholder.svg`](assets/fork-placeholder/logo-placeholder.svg).
