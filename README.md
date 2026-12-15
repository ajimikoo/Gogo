# GogoIsland · Native Windows C++20 (M0)

**Status:** Prototipe awal (**M0 · `0.0.1`**, rombakan arsitektur **100% Native Windows C++20**) — bukan produk final `v1.0.0`.

GogoIsland adalah overlay desktop **100% native Windows 10/11 (x64)** yang dibangun memakai **C++20, `C++/WinRT`, `Windows.UI.Composition`, Direct3D 11/DXGI, Direct2D, DirectWrite, dan Win32** (tanpa WebView, Tauri, runtime pihak ketiga, akses mikrofon, telemetri, atau koneksi jaringan bawaan). Repositori ini independen dan tidak bergantung pada GogoJarvis.

## Arah Visual (Concept 02)

- **Notch** hitam (`#000000`) dengan bahu cekung `10 DIP` menempel di atas area kerja (bawaan). Arahkan kursor ke overlay untuk membuka panel tanpa merebut fokus mengetik. Geser kursor keluar selama `80 ms` untuk menutup dengan pegas DWM yang halus dan dapat dibalik di tengah arah.
- Panel yang dipanggil dari tray atau pintasan (`Space`/`Enter` saat terbuka) mempertahankan fokus sampai ditutup dengan **Escape** atau klik di luar.
- **Capsule** dapat diaktifkan dari menu tray atau tombol `S` untuk membandingkan bentuk.

Gambar acuan konsep (bukan tangkapan layar aplikasi jadi):
- Perbandingan bentuk **Notch** dan **Capsule**: [`references/forms.png`](references/forms.png) *(Konsep)*
- Panel **Musik**: [`references/music.png`](references/music.png) *(Konsep)*
- Pengaturan & identitas merek: [`references/settings.png`](references/settings.png) · [`references/identity.png`](references/identity.png) *(Konsep)*

## Data Simulasi vs Integrasi Nyata

| Komponen | Status saat ini (M0) | Keterangan |
|---|---|---|
| Jendela overlay Win32 + `Windows.UI.Composition` + D2D/DWrite | **Nyata** | Animasi pegas GPU di DWM, permukaan teks/sampul di-cache 1:1 DPI, `0` commit statis |
| Bentuk Notch cekung (`10 DIP`) & Capsule (`8 DIP`) + Ukuran (`90%/100%/115%`) + Sembunyikan saat diam | **Nyata** | Sakelar terpisah dari menu tray; `S` untuk ganti bentuk, `M` untuk uji gerak lambat `0,35x` |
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
