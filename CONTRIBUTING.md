# Panduan Kontribusi · GogoIsland

Terima kasih ingin berkontribusi ke GogoIsland. Proyek ini merupakan aplikasi native Windows C++20 x64 (`Win32`, `C++/WinRT`, `Windows.UI.Composition`, `Direct2D`, `DirectWrite`).

## Prinsip Inti

1. **Privasi dan offline dulu:** jangan menambah WebView, Tauri, izin mikrofon, pembacaan input global, telemetri, atau koneksi jaringan otomatis.
2. **Satu tahap satu bukti:** ikuti urutan milestone di [`ROADMAP.md`](ROADMAP.md) dan cantumkan ID persyaratan (`GI-01` sampai `GI-15`) pada issue dan PR.
3. **Jujur terhadap data simulasi:** bedakan fitur simulasi dari integrasi Windows nyata di kode, UI, dan dokumentasi.

## Alur Kerja Lokal

1. Pastikan build CMake (`/W4 /WX` tanpa warning) dan seluruh unit test lulus:
   - `powershell -ExecutionPolicy Bypass -File .\build.ps1 -Config Release -Package`
   - `ctest --test-dir build --output-on-failure`
2. Untuk pengujian desktop interaktif (klik tembus area transparan, perpindahan DPI/monitor, tray menu, performa idle), jalankan skenario manual atau flag uji (`--snapshot-dir`, `--click-test`, `--benchmark`) dan laporkan konfigurasi perangkat serta bagian yang belum dapat diuji.
3. Gunakan PR template untuk mencatat bukti tes, dampak memori/CPU/frame idle, dan ID GI terkait.

## Kebijakan Rilis dan Merek

- Versi `0.x.y` selalu berstatus **Pre-release**. Jangan menaikkan ke `1.0.0` atau mengaktifkan jalur rilis stabil sebelum seluruh gerbang M4 dan M5 terpenuhi.
- Fork yang didistribusikan ulang wajib mematuhi [`LICENSE`](LICENSE) (GPL-3.0-only) dan [`TRADEMARKS.md`](TRADEMARKS.md).
