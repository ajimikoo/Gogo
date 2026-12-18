# Contributing to GogoIsland

Thank you for helping improve GogoIsland.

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

- Keep commits focused and logical.
- Do not manually edit `VERSION` or create Git tags in feature PRs.
- Apply one release label (`release:patch`, `release:minor`, or `release:skip`) when ready for review; CI automatically synchronizes `VERSION`, `Cargo.toml`, `Cargo.lock`, and `CHANGELOG.md` for `0.x` pre-releases.
