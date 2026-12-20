<div align="center">

<img src="assets/logo.svg" alt="GogoIsland Logo" width="84" height="84" />

# GogoIsland

**Beautiful when noticed. Quiet when forgotten.**

A lightweight, pure-native **Windows 10/11 Dynamic Island** utility built in **Rust** with **Win32** and **Windows.UI.Composition**.

<p>
  <a href="https://github.com/ajimikoo/GogoIsland/releases/latest">
    <img src="https://img.shields.io/github/v/release/ajimikoo/GogoIsland?style=for-the-badge&logo=github&label=Release&color=0A84FF" alt="Latest Release" />
  </a>
  <a href="https://github.com/ajimikoo/GogoIsland/actions/workflows/ci.yml">
    <img src="https://img.shields.io/github/actions/workflow/status/ajimikoo/GogoIsland/ci.yml?branch=main&style=for-the-badge&logo=githubactions&logoColor=white&label=CI" alt="CI Status" />
  </a>
  <img src="https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-0078D6?style=for-the-badge&logo=windows11&logoColor=white" alt="Windows 10/11 x64" />
  <img src="https://img.shields.io/badge/Rust-Pure%20Native-DEA584?style=for-the-badge&logo=rust&logoColor=black" alt="Pure Native Rust" />
  <img src="https://img.shields.io/badge/Binary-~1.0%20MiB-30D158?style=for-the-badge" alt="Binary Size ~1.0 MiB" />
  <a href="LICENSE">
    <img src="https://img.shields.io/github/license/ajimikoo/GogoIsland?style=for-the-badge&color=5E5CE6" alt="GPL-3.0 License" />
  </a>
</p>

<p>
  <a href="#download--install">Download</a> •
  <a href="#highlights">Highlights</a> •
  <a href="#built-in-widgets">Widgets</a> •
  <a href="#quick-start-build-from-source">Build from Source</a> •
  <a href="#diagnostic--verification-cli-flags">CLI Flags</a> •
  <a href="#documentation">Docs</a>
</p>

</div>

---

## At a Glance

| Metric | Value |
| --- | --- |
| **Standalone Binary** | `~0.99 MiB` (`GogoIsland.exe`) · `~0.55 MiB` portable ZIP |
| **Idle Overhead** | **0 idle timer wakeups** · 0 per-frame CPU shell rasterization |
| **Rendering Stack** | Rust + `windows-rs` + `Windows.UI.Composition` + D3D11 + Direct2D + DirectWrite |
| **External Runtimes** | None (zero Electron, zero WebView2, zero .NET, zero Slint) |
| **Privacy** | Offline-first, zero telemetry, zero microphone access, opt-in online lyrics |

---

## Download & Install

Grab the latest build from the **Releases** page on GitHub:

- **Per-User Installer** (`GogoIsland-v*-Setup.exe`) — recommended for new installs; installs under `%LOCALAPPDATA%\GogoIsland` with no administrator/UAC prompt required.
- **Portable Archive** (`GogoIsland-v*-win-x64.zip`) — extract and run `GogoIsland.exe` directly from any folder.

New installations start with Windows by default. You can clear the startup option in the installer or turn it off under **Settings → Behavior**. The standalone app registers its current executable on first launch, so extract it to its intended location first. The global shortcut (`Alt + Shift + I`) is off by default.

Choose **Settings → Appearance → Scale** to switch between 70%, 80%, 90% (default), 100%, and 120%. Existing saved scale and shortcut preferences are preserved.

Hover opens the island after 60 ms by default. Under **Settings → Behavior**, choose 60, 100, 200, or 290 ms, or switch to Click to disable hover opening.

GogoIsland includes an optional, passive update check once every 24 hours on startup (toggleable anytime in **Settings → About**).

---

## Highlights

- **Retained Compositor Motion**: Interruptible spring/easing morphs driven natively by `Windows.UI.Composition` with smooth mid-flight reversals and zero per-frame shell rasterization.
- **Apple HIG–Inspired Visual Polish**: Dynamic content-tinted key line on dark surfaces (`AppleOled`, `FrostedGlass`), concentric corner geometry across Compact and Expanded states, Medium-weight glanceable typography, and light skins (`FrostLight`, `WarmPaper`).
- **Non-Intrusive Input & Smart Peek**: Pixel-accurate `SetWindowRgn` + `WM_NCHITTEST` click-through around rounded corners and concave notch shoulders without stealing window focus, plus unobtrusive Smart Peek behavior in fullscreen apps.
- **Zero-Bloat System Tray**: Streamlined Windows Light/Dark–aware tray menu with Settings, Check for Updates, and Quit.

---

## Built-in Widgets

| Widget | Capabilities |
| --- | --- |
| **Music & Media** | Windows GSMTC integration, multi-session switching, album art accent extraction, playback controls, inline volume slider, and local `.lrc` / opt-in synced lyrics (including Spotify & YouTube). |
| **Focus / Time** | Pomodoro countdown timer and stopwatch that stay accurate across background and system sleep states without polling ticks. |
| **Device & HUDs** | Live system volume, mute, brightness, battery status, peripheral indicators, and transient HUD notifications. |

---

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

---

## Diagnostic & Verification CLI Flags

<details>
<summary>View built-in verification, stress-test, and benchmark flags</summary>

| Flag | Purpose |
| --- | --- |
| `--click-test` | Automated overlay hover, widget click, and state verification |
| `--compositor-proof` | Verifies zero per-frame shell rasterization, mid-flight reversals, and device-loss recovery |
| `--compositor-stress <csv>` | 1,000-cycle + 500-reversal + 20-artwork-switch leak & handle stability test |
| `--idle-timer-test [secs]` | Verifies zero Win32 timer deliveries and zero renders while idle |
| `--perf-audit <file>` | Captures static render count, artwork cache hits, and working set / private commit |
| `--motion-benchmark --runs <N> --report-dir <dir>` | 16-scenario motion latency & CPU benchmark suite |
| `--snapshot-dir <dir>` | Captures PNG visual snapshots across shell & widget states |

</details>

---

## Documentation

| Area | Guides |
| --- | --- |
| **Architecture** | [Overview](docs/architecture/ARCHITECTURE.md) · [ADR-001 Renderer](docs/architecture/ADR-001-renderer.md) · [Motion](docs/architecture/MOTION.md) · [Resource Lifecycle](docs/architecture/RESOURCE_LIFECYCLE.md) · [Build & Release](docs/architecture/BUILD_AND_RELEASE.md) · [Migration Guide](docs/architecture/MIGRATION.md) · [Sprint R05 Report](docs/architecture/SPRINT_R05_REPORT.md) |
| **Product & Design** | [Roadmap](docs/product/ROADMAP.md) · [Features](docs/product/FEATURES.md) · [Design System](docs/design/DESIGN_SYSTEM.md) · [Motion Guidelines](docs/design/MOTION_GUIDELINES.md) |
| **Development** | [Build from Source](BUILD_FROM_SOURCE.md) · [Contributing](CONTRIBUTING.md) |

---

## License

Licensed under **GPL-3.0-only**. See [LICENSE](LICENSE) for details.
