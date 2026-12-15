## Ringkasan Perubahan

<!-- Jelaskan perubahan singkat dan alasan teknisnya -->

## ID GI dan Milestone Terkait

- Milestone: `M0` / `M1` / `M2` / `M3` / `M4` / `M5`
- ID GI: <!-- contoh: GI-01, GI-11, GI-12 -->

## Bukti Pengujian

- [ ] `cargo fmt --all -- --check` lulus
- [ ] `cargo clippy --workspace --all-targets --locked -- -D warnings` lulus
- [ ] `cargo test --workspace --locked` lulus
- [ ] Uji desktop Windows nyata (sebutkan versi Windows, DPI, dan monitor, atau catat bagian yang belum diuji)

## Dampak Performa dan Privasi

- Permintaan frame saat statis / idle: <!-- 0 frame ekstra / diukur dengan ... -->
- Memori dan CPU idle: <!-- hasil atau "belum diukur" -->
- Memastikan tidak ada WebView, Tauri, izin mikrofon, telemetri, atau koneksi jaringan otomatis.
- Memastikan label simulasi vs integrasi nyata jelas bila menyentuh data mock.
