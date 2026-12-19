## Ringkasan Perubahan

<!-- Jelaskan perubahan singkat, alasan teknis, dan batasan scope (1 PR = 1 fokus) -->

## Issue & Label Rilis

- Issue terkait: `Closes #`
- Label rilis: pilih salah satu (`release:patch` / `release:minor` / `release:skip`)

## Bukti Pengujian (Rust Native Windows)

- [ ] `cargo fmt --all -- --check` lolos
- [ ] `cargo check --locked` lolos
- [ ] `cargo clippy --all-targets --locked -- -D warnings` lolos (0 warning)
- [ ] `cargo test --locked` lolos
- [ ] `.\build.ps1 -Config Release -Package -SkipTests` membangun `build\GogoIsland.exe` & `build\GogoIsland.zip`
- [ ] Uji desktop Windows nyata (sebutkan versi Windows, DPI, dan monitor, atau catat bagian yang belum diuji)

## Dampak Performa & Privasi

- Permintaan frame saat statis / idle: <!-- 0 timer wakeup & 0 frame ekstra saat idle -->
- Memori dan CPU idle: <!-- hasil atau "belum diukur" -->
- Tidak menambah runtime UI eksternal (WebView2/Tauri/Electron/Slint/Qt/.NET), telemetri, atau izin mikrofon.
- Koneksi jaringan hanya terjadi atas permintaan / persetujuan user (mis. lirik `lrclib.net`, cek update GitHub Releases).
