## Ringkasan Perubahan

<!-- Jelaskan perubahan singkat dan alasan teknisnya -->

## ID GI dan Milestone Terkait

- Milestone: `M0` / `M1` / `M2` / `M3` / `M4` / `M5`
- ID GI: <!-- contoh: GI-01, GI-11, GI-12 -->

## Bukti Pengujian

- [ ] `powershell -ExecutionPolicy Bypass -File .\build.ps1 -Config Release -Package` lulus tanpa warning (`/W4 /WX`)
- [ ] `ctest --test-dir build --output-on-failure` lulus
- [ ] Uji desktop Windows nyata (sebutkan versi Windows, DPI, dan monitor, atau catat bagian yang belum diuji)

## Dampak Performa dan Privasi

- Permintaan frame saat statis / idle: <!-- 0 frame ekstra / diukur dengan ... -->
- Memori dan CPU idle: <!-- hasil atau "belum diukur" -->
- Memastikan tidak ada WebView, Tauri, izin mikrofon, telemetri, atau koneksi jaringan otomatis.
- Memastikan label simulasi vs integrasi nyata jelas bila menyentuh data mock.
