# Building GogoIsland from Source

## Requirements

- **OS**: Windows 10 (version 1903 or newer) or Windows 11 (x64)
- **Rust**: Stable Rust toolchain (`rustup`, MSVC x64 target `x86_64-pc-windows-msvc`)
- **Build Tools**: Visual Studio Build Tools (MSVC linker) + Windows 10/11 SDK (`rc.exe` for compiling `resources/app.rc`)
- **PowerShell**: Windows PowerShell 5.1 or PowerShell 7 (`pwsh`)

## Standard Build & Package

From the repository root (`D:\GogoIsland`):

```powershell
# Run tests, build Release binary, and create portable ZIP
.\build.ps1 -Config Release -Package
```

Outputs:
- `build\GogoIsland.exe` — Standalone native x64 executable (~0.77 MiB)
- `build\GogoIsland.zip` — Portable archive (`GogoIsland.exe`, `README.md`, `LICENSE`)

### Build Options
```powershell
.\build.ps1 -Config Debug -SkipTests     # Fast debug build
.\build.ps1 -Config Release -SkipTests   # Release build without re-running tests
.\build.ps1 -Config Release -Offline     # Offline build using local Cargo cache
```

## Direct Cargo Commands

```powershell
cargo fmt --all -- --check
cargo check --locked
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo build --release --locked
```

## Release Packaging & Checksum Verification

```powershell
.\tools\release.ps1 -Action version
.\tools\release.ps1 -Action package-portable -ExePath .\build\GogoIsland.exe -OutDir .\dist
.\tools\release.ps1 -Action validate-release -DistDir .\dist
```
