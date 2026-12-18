# GogoIsland

**GogoIsland** is a lightweight, native Windows 10/11 Dynamic Island utility built in **Rust** with **Win32** and **Windows.UI.Composition**, designed for students and university students with an Apple macOS/iOS-inspired **Laguna** visual language.

> **Beautiful when noticed. Quiet when forgotten.**

## Highlights

- **Pure Native Windows Architecture**: Rust + `windows-rs` + `Windows.UI.Composition` + Direct3D 11 + Direct2D + DirectWrite. Zero WebView, zero Electron, zero Slint, zero .NET runtime.
- **Tiny Footprint**: ~0.77 MiB standalone `GogoIsland.exe` (~0.44 MiB portable ZIP), ~31.6 MiB working set (~17.5 MiB private commit), and **0 idle timer wakeups**.
- **Retained Compositor Motion**: Smooth, interruptible Apple-inspired spring/easing morphs driven by `Windows.UI.Composition` with zero per-frame CPU shell rasterization.
- **Non-Intrusive Input**: Accurate `SetWindowRgn` + `WM_NCHITTEST` click-through around rounded corners, concave notch shoulders, and vacated collapse regions without stealing window focus.
- **Built-in Widgets**:
  - **Music & Media**: Windows GSMTC integration, multi-session switching, cover art accent extraction, playback controls, inline volume, and local/opt-in synced lyrics.
  - **Focus / Time**: Pomodoro/countdown timer and stopwatch that stay accurate across background/sleep states.
  - **Device**: Live system audio volume, mute, brightness, battery, and transient HUD overlays.
- **Privacy First**: Offline-first, zero telemetry, zero microphone access, and explicit opt-in for online lyrics.

## Quick Start (Build from Source)

### Prerequisites
- Windows 10 (1903+) or Windows 11 (x64)
- Rust toolchain (`rustup`, MSVC x64 target)
- Windows 10/11 SDK (`rc.exe` for embedding application icon and version metadata)

### Build & Run
```powershell
# Run tests and build Release binary + portable ZIP
.\build.ps1 -Config Release -Package

# Launch standalone executable
.\build\GogoIsland.exe
```

Or using Cargo directly from the repository root:
```powershell
cargo test --locked
cargo run --release
```

## Diagnostic & Verification CLI Flags

| Flag | Purpose |
| --- | --- |
| `--click-test` | Automated overlay hover, widget click, and state verification |
| `--compositor-proof` | Verifies zero per-frame shell rasterization, mid-flight reversals, and device-loss recovery |
| `--compositor-stress <csv>` | 1,000-cycle + 500-reversal + 20-artwork-switch leak & handle stability test |
| `--idle-timer-test [secs]` | Verifies zero Win32 timer deliveries and zero renders while idle |
| `--perf-audit <file>` | Captures static render count, artwork cache hits, and working set / private commit |
| `--motion-benchmark --runs <N> --report-dir <dir>` | 16-scenario motion latency & CPU benchmark suite |
| `--snapshot-dir <dir>` | Captures PNG visual snapshots across shell & widget states |

## Documentation

- [Architecture Overview](docs/architecture/ARCHITECTURE.md)
- [ADR-001: Renderer Selection](docs/architecture/ADR-001-renderer.md)
- [Motion Architecture](docs/architecture/MOTION.md)
- [Resource Lifecycle](docs/architecture/RESOURCE_LIFECYCLE.md)
- [Build & Release Guide](docs/architecture/BUILD_AND_RELEASE.md)
- [Migration Guide (C++20 / Slint → Rust Native)](docs/architecture/MIGRATION.md)
- [Sprint R05 Report](docs/architecture/SPRINT_R05_REPORT.md)
- [Product Roadmap](docs/product/ROADMAP.md) & [Features](docs/product/FEATURES.md)
- [Design System](docs/design/DESIGN_SYSTEM.md) & [Motion Guidelines](docs/design/MOTION_GUIDELINES.md)
- [Build from Source](BUILD_FROM_SOURCE.md) & [Contributing](CONTRIBUTING.md)

## License

Licensed under **GPL-3.0-only**. See [LICENSE](LICENSE).
