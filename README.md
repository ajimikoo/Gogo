<img src="assets/logo.svg" width="72" height="72" alt="Gogo Laguna">

# GogoIsland

**Windows x64 · v0.1.0 · Pre-release**

[**Unduh GogoIsland.exe**](https://github.com/ajimikoo/GogoIsland/releases/download/v0.1.0/GogoIsland.exe) · [**ZIP portable**](https://github.com/ajimikoo/GogoIsland/releases/download/v0.1.0/GogoIsland-v0.1.0-windows-x64-portable.zip) · [SHA-256](https://github.com/ajimikoo/GogoIsland/releases/download/v0.1.0/SHA256SUMS.txt) · [Semua rilis](https://github.com/ajimikoo/GogoIsland/releases)

Jalankan EXE langsung atau ekstrak ZIP yang berisi EXE yang sama beserta dokumentasi, aset dan lisensi. Jika diperlukan, pasang Microsoft Visual C++ Redistributable x64. Build ini belum ditandatangani secara digital.

GogoIsland adalah overlay desktop **100% native Windows 10/11 (x64)** yang dibangun memakai **C++20, `C++/WinRT`, `Windows.UI.Composition`, Direct3D 11/DXGI, Direct2D, DirectWrite, dan Win32** (tanpa WebView, Tauri, akses mikrofon, telemetri, atau koneksi jaringan bawaan). Repositori ini independen dan tidak bergantung pada GogoJarvis.

## Gogo Laguna

- **Gogo Laguna** tampil saat diam. Matikan **Gogo saat diam** di Pengaturan untuk kembali ke jam dan indikator baterai.
- **Notch** hitam (`#000000`) dengan bahu cekung yang melebar saat dibuka menempel di atas area kerja (bawaan). Arahkan kursor ke overlay untuk membuka panel tanpa merebut fokus mengetik. Geser kursor keluar selama `80 ms` untuk menutup dengan pegas DWM yang halus dan dapat dibalik di tengah arah.
- Panel yang dipanggil dari tray atau pintasan (`Space`/`Enter` saat terbuka) mempertahankan fokus sampai ditutup dengan **Escape** atau klik di luar.
- **Capsule** dapat diaktifkan dari menu tray atau tombol `S` untuk membandingkan bentuk.

Tangkapan aplikasi pada skala Windows 125% dengan sesi musik simulasi.

| Notch saat diam | Capsule saat diam |
|---|---|
| ![Notch](references/laguna/notch.png) | ![Capsule](references/laguna/capsule.png) |

![Panel musik](references/laguna/music.png)

[Lihat identitas Gogo Laguna dan palet warnanya](DESIGN_SYSTEM.md#7-identitas).

## Data Simulasi vs Integrasi Nyata

| Komponen | Status saat ini (M0) | Keterangan |
|---|---|---|
| Jendela overlay Win32 + `Windows.UI.Composition` + D2D/DWrite | **Nyata** | Animasi pegas GPU di DWM, permukaan teks/sampul di-cache 1:1 DPI, `0` commit statis |
| Bentuk Notch cekung & Capsule (`8 DIP`) + Ukuran (`90%/100%/115%`) + Sembunyikan saat diam | **Nyata** | Sakelar terpisah dari menu tray; `S` untuk ganti bentuk, `M` untuk uji gerak lambat `0,35x` |
| Klik tembus area transparan + pembalikan hover mulus | **Nyata** | Disinkronkan ke `CompositionScopedBatch::Completed` agar animasi menutup tidak terpotong |
| Ikon tray (termasuk monokrom kontras tinggi), deteksi fullscreen, pencegahan proses ganda | **Nyata** | Pemulihan otomatis saat `TaskbarCreated` (Explorer restart) |
| Lagu lokal (`Pasang` — `Ranu`, `Senja di Pelabuhan` — `Nusa`), sampul & aksen adaptif | **Simulasi lokal** | Data tiruan lokal tanpa GSMTC (`Windows.Media.Control`) |
| Tab `Waktu` (Timer/Stopwatch) & `Perangkat` (Audio/Baterai/Kecerahan) | **Belum aktif (M2–M3)** | Menampilkan kartu status kesiapan milestone; tanpa angka palsu |
| GUI Settings native & simpan JSON lokal (`settings.json`) | **Belum aktif (M1)** | Pengaturan M0 sementara diakses lewat menu tray |
| Installer & pembaruan bertanda tangan | **Belum aktif (M4)** | Tersedia sebagai paket portable pre-release (`0.x.y`) saja |

## Build dari Sumber (Windows x64)

Lihat [`BUILD_FROM_SOURCE.md`](BUILD_FROM_SOURCE.md) untuk prasyarat lengkap. Ringkas (PowerShell dengan Visual Studio Build Tools 2022 + Windows 11 SDK + CMake/Ninja):

```powershell
powershell -ExecutionPolicy Bypass -File .\build.ps1 -Config Release -Package
```

## Privasi dan Lisensi

- **Tanpa izin mikrofon, tanpa telemetri, tanpa akun, tanpa koneksi jaringan bawaan, tanpa dependensi pihak ketiga.**
- Kode sumber berlisensi **GNU GPL-3.0-only** ([`LICENSE`](LICENSE)). Pemberitahuan sistem & aset ada di [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md).
- Nama **GogoIsland** dan aset logo memiliki kebijakan merek terpisah di [`TRADEMARKS.md`](TRADEMARKS.md) beserta aset pengganti fork di [`assets/fork-placeholder/logo-placeholder.svg`](assets/fork-placeholder/logo-placeholder.svg).
