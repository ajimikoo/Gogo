# Build, Packaging & Release Automation

## Build Script (`build.ps1`)

`build.ps1` is the single entry point for local builds and CI packaging:

```powershell
.\build.ps1 -Config Release -Package
```

- Runs `cargo test --locked` (unless `-SkipTests` is passed).
- Compiles `GogoIsland.exe` with `opt-level = "z"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`, `strip = true`, and embedded Win32 icon/version resources (`build.rs` -> `resources/app.rc` via Windows SDK `rc.exe`).
- Outputs only:
  - `build\GogoIsland.exe`
  - `build\GogoIsland.zip` (when `-Package` is passed)

## Release Tooling (`tools/release.ps1`)

Replaces the retired C++ `release_tool.exe`:
- `.\tools\release.ps1 -Action version` — verifies `VERSION` matches `Cargo.toml`.
- `.\tools\release.ps1 -Action prepare-version -Version <X.Y.Z> [-DryRun]` — synchronizes `VERSION`, `Cargo.toml`, `Cargo.lock`, and `CHANGELOG.md`.
- `.\tools\release.ps1 -Action package-portable -ExePath .\build\GogoIsland.exe -OutDir .\dist` — creates `GogoIsland-v<ver>-win-x64.zip` and `SHA256SUMS.txt`.
- `.\tools\release.ps1 -Action validate-release -DistDir .\dist` — verifies checksums and archive integrity.

## GitHub Actions Workflows

- `.github/workflows/ci.yml`: Validates workflows (`actionlint`), checks `VERSION`/`Cargo.toml` sync, runs `cargo fmt --all -- --check`, `cargo check --locked`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked`, builds Release + portable package, verifies `--renderer` rejection, and uploads `GogoIsland.exe`, `GogoIsland.zip`, and `SHA256SUMS.txt`.
- `.github/workflows/release-please.yml`: Automated Release Please workflow on `main` that reads Conventional Commits (`feat:`, `fix:`, `perf:`, `revert:`), maintains a single living Release PR updating `Cargo.toml`, `Cargo.lock`, `CHANGELOG.md`, and `.release-please-manifest.json`, and synchronizes `VERSION` onto the Release PR branch.
- `.github/workflows/release.yml`: Automated `0.x` pre-release (triggered when `VERSION` updates on `main` via merging the Release PR) and manual stable publishing with draft-upload-verify-publish checksum gates.
