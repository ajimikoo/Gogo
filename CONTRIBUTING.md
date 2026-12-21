# Contributing to Gogo

Thank you for helping improve Gogo.

## Architecture Principles

All contributions must align with the accepted Rust Native architecture documented in [ADR-001](docs/architecture/ADR-001-renderer.md) and [AGENTS.md](AGENTS.md):

1. **Pure Native Windows Stack**: Rust (Edition 2021) + `windows-rs` + Win32 + `Windows.UI.Composition` + D3D11/D2D/DirectWrite.
2. **Zero Idle CPU**: Never add background polling loops when the island is idle. Schedule work through `DeadlineScheduler<TaskKey>`.
3. **Retained Compositor Motion**: Shell and layer animations must be driven by `Windows.UI.Composition`, not per-frame CPU rasterization.
4. **Strict Dependency Hygiene**: Avoid unnecessary crates. No WebView, Electron, Slint, Qt, .NET, telemetry, or microphone permissions.

## Development Workflow

```powershell
# Format check
cargo fmt --all -- --check

# Type-check and lint (zero warnings policy)
cargo check --locked
cargo clippy --all-targets --locked -- -D warnings

# Run deterministic unit and integration tests
cargo test --locked

# Build Release binary and portable ZIP
.\build.ps1 -Config Release -Package
```

### Hardware-Backed & Desktop Probes (Local Windows Desktop)
```powershell
# Device-loss recovery via real Win32 WM_TIMER + DeadlineScheduler
cargo test --locked --lib -- --ignored --test-threads=1

# Cross-process click-through & moving-island probe
cargo run --example click_receiver -- .\build\GogoIsland.exe
cargo run --example click_receiver -- .\build\GogoIsland.exe --motion
```

## Pull Requests & Versioning

- Keep commits focused and use [Conventional Commits](https://www.conventionalcommits.org/) prefixes for PR titles and squash commits:
  - `feat:` — new feature (minor bump pre-1.0, listed under **Added**)
  - `fix:` — bug fix (patch bump, listed under **Fixed**)
  - `perf:` — performance improvement (patch bump, listed under **Changed**)
  - `revert:` — revert previous change (listed under **Removed**)
  - `docs:`, `chore:`, `ci:`, `test:`, `refactor:` — internal changes (hidden from user-facing changelog)
- Do not manually edit `VERSION`, `Cargo.toml` version, `Cargo.lock` version, or create Git tags in feature PRs.
- Versions and `CHANGELOG.md` are maintained automatically via **Release Please** (`.github/workflows/release-please.yml`), which accumulates merged changes into a single living Release PR on `main` (and keeps `VERSION` synchronized with `Cargo.toml`).
- Merging the living Release PR updates `VERSION` on `main`, which triggers `.github/workflows/release.yml` to create the `vX.Y.Z` tag, build release artifacts, and publish the GitHub Release.
