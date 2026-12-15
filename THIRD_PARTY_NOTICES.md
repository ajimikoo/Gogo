# Pemberitahuan Pihak Ketiga · GogoIsland

Kode sumber GogoIsland dilisensikan di bawah **GPL-3.0-only** (lihat [`LICENSE`](LICENSE)). Ringkasan pustaka pihak ketiga yang dikompilasi ke dalam biner atau perkakas rilis tercantum di bawah; rincian versi tepat terkunci di [`Cargo.lock`](Cargo.lock).

| Komponen | Peran | Lisensi |
|---|---|---|
| `windows` (`windows-core`, `windows-targets`, `windows-result`, `windows-strings`, `windows-interface`, `windows-implement`, `windows_x86_64_*`) | Binding Win32, COM, D3D11, DXGI, Direct2D, DirectWrite, DirectComposition | MIT OR Apache-2.0 |
| `png` (`flate2`, `miniz_oxide`, `fdeflate`, `crc32fast`, `simd-adler32`, `adler2`) | Encode ikon PNG 256px dan verifikasi tangkapan layar QA | MIT OR Apache-2.0 |
| `serde`, `serde_json` (`release-tool`) | Validasi laporan gerbang M5 | MIT OR Apache-2.0 |
| `sha2`, `hex`, `digest`, `crypto-common`, `block-buffer` (`release-tool`) | Pembuatan dan verifikasi `SHA256SUMS.txt` | MIT OR Apache-2.0 |
| `cargo_metadata`, `toml_edit`, `semver`, `camino` (`release-tool`) | Sinkronisasi versi manifest Cargo dan changelog | MIT OR Apache-2.0 |
| Font sistem Windows (`Segoe UI`) | Tipografi sistem operasi Windows bawaan (tidak dibundel ulang di repositori) | Hak cipta Microsoft Windows |
| Ikon dan aset merek GogoIsland | Lihat [`TRADEMARKS.md`](TRADEMARKS.md) | Hak cipta terpisah dari GPL-3.0-only |
