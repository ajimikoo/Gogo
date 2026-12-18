# Build, Packaging & Release Automation

## Build Script (`build.ps1`)

`build.ps1` is the single entry point for local builds and CI packaging:

```powershell
.\build.ps1 -Config Release -Package
```

- Runs `cargo test --locked` (unless `-SkipTests` is passed).
- Compiles `GogoIsland.exe` with `opt-level = "z"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`, `strip = true`, and embedded Win32 icon/version resources (`build.rs` -> `resources/app.rc` via Windows SDK `rc.exe`).
- Outputs only:
  - `build\GogoIsland.exe` (~0.77 MiB)
  - `build\GogoIsland.zip` (~0.44 MiB, when `-Package` is passed)

## Release Tooling (`tools/release.ps1`)

Replaces the retired C++ `release_tool.exe`:
- `.\tools\release.ps1 -Action version` — verifies `VERSION` matches `Cargo.toml`.
- `.\tools\release.ps1 -Action prepare-version -Version <X.Y.Z> [-DryRun]` — synchronizes `VERSION`, `Cargo.toml`, `Cargo.lock`, and `CHANGELOG.md`.
- `.\tools\release.ps1 -Action package-portable -ExePath .\build\GogoIsland.exe -OutDir .\dist` — creates `GogoIsland-v<ver>-win-x64.zip` and `SHA256SUMS.txt`.
- `.\tools\release.ps1 -Action validate-release -DistDir .\dist` — verifies checksums and archive integrity.

## GitHub Actions Workflows

- `.github/workflows/ci.yml`: Validates workflows (`actionlint`), tests `.github/scripts/pr-version.test.mjs`, checks `VERSION`/`Cargo.toml` sync, runs `cargo fmt --all -- --check`, `cargo check --locked`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked`, builds Release + portable package, verifies `--renderer` rejection, and uploads `GogoIsland.exe`, `GogoIsland.zip`, and `SHA256SUMS.txt`.
- `.github/workflows/pr-version.yml` + `.github/scripts/pr-version.mjs`: Preserves `release:patch`, `release:minor`, `release:skip`, and manual major policy, synchronizing `VERSION`, `Cargo.toml`, `Cargo.lock`, and `CHANGELOG.md`.
- `.github/workflows/prepare-version.yml`: Manual `main`-only version preparation PR workflow.
- `.github/workflows/release.yml`: Automated `0.x` pre-release and manual stable publishing with draft-upload-verify-publish checksum gates.
