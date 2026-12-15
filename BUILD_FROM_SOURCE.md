# Build dari Sumber · GogoIsland

## Prasyarat

- Windows 10 atau Windows 11 x64
- Rust toolchain sesuai [`rust-toolchain.toml`](rust-toolchain.toml) (`1.100.1`, dengan komponen `rustfmt` dan `clippy`)
- Untuk target `x86_64-pc-windows-msvc` (bawaan CI dan rilis resmi): Visual Studio Build Tools dengan workload *Desktop development with C++* dan Windows 10/11 SDK
- Alternatif lokal tanpa MSVC Build Tools: target `x86_64-pc-windows-gnu` (memakai toolchain `stable-x86_64-pc-windows-gnu` beserta `rust-lld` bawaan)

## Perintah verifikasi dan build (MSVC / CI)

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --locked --target x86_64-pc-windows-msvc
```

## Perintah build lokal dengan GNU toolchain

Jika perangkat hanya memiliki `stable-x86_64-pc-windows-gnu`:

```powershell
cargo +stable-x86_64-pc-windows-gnu fmt --all -- --check
cargo +stable-x86_64-pc-windows-gnu clippy --workspace --all-targets --locked -- -D warnings
cargo +stable-x86_64-pc-windows-gnu test --workspace --locked
cargo +stable-x86_64-pc-windows-gnu build --release --locked --target x86_64-pc-windows-gnu
```

## Mengemas paket portable lokal

```powershell
cargo run --locked -p release-tool -- package-portable `
  --exe target\x86_64-pc-windows-msvc\release\gogoisland.exe `
  --repo-root . `
  --out-dir dist
```

GogoIsland tidak mengunduh dependensi jaringan saat aplikasi berjalan dan tidak menyertakan WebView2, Tauri, atau komponen audio/mikrofon.
