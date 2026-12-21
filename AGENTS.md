# AGENTS.md — GogoIsland Engineering & Architecture Rules

## 1. Accepted Production Architecture (ADR-001)

GogoIsland is a **single-implementation Rust Native Windows desktop application**.

- **Language**: Rust (Edition 2021)
- **Platform**: Native Windows 10 / 11 (x64)
- **Windowing**: Win32 (`WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP`)
- **Renderer**: `Windows.UI.Composition` (retained visual tree, compositor-driven animations)
- **Graphics**: Direct3D 11 + Direct2D + DirectWrite (`windows-rs`)
- **Settings UI**: Pure Win32 dark-mode native dialog (`src/ui/settings_window.rs`)
- **Visual Identity**: **Laguna** — Apple macOS / iOS inspired Dynamic Island
- **UI/UX reference**: Always start with Apple's Human Interface Guidelines (https://developer.apple.com/design/human-interface-guidelines) and native Apple controls when designing or revising UI. Use macOS for desktop controls and interactions, and iOS for Dynamic Island layouts and motion. Adapt spacing, typography, feedback, and accessibility to native Windows input and display scaling. Avoid AI-slop styling: no colored 1px outlines around tinted pills/badges, no redundant progress indicators competing for the same metric, no decorative emoji/gamification gimmicks, and keep at most one prominent button per view.
- **Mockup-first workflow (Widgets & Settings)**: Keep **all** widget and Settings mockups in the single canonical FigCraft file `C:\Users\ajimiko\Documents\ArtCraft\Agents\FigCraft\Gogo.figcraft` (one page per area: `Music`, `Focus`, `Today`, `Notes & Clipboard`, `Settings`, `System & HUDs`, `Brand Guidelines` — do not scatter extra `.figcraft` files). Whenever changing UI/UX on any widget **or** the Settings window (`src/ui/settings_window.rs`, `src/ui/settings_window/paint.rs`), **always update the mockup in `Gogo.figcraft` first, present it, and wait for the project owner's confirmation before editing application code.**

### Prohibited Dependencies & Patterns
Do **not** introduce:
- Slint, WebView2, Electron, Qt, .NET, or any browser-based UI runtime
- Multi-renderer abstractions, `--renderer` flags, or `renderer.txt` sidecars
- Per-frame CPU shell rasterization during island morphs
- Telemetry, analytics, or microphone permissions
- Polling timers during idle (Win32 timer must disarm completely when no deadline is active)

## 2. Repository Layout

- `Cargo.toml` / `Cargo.lock` / `build.rs` — Root Rust workspace & Windows resource compilation (`rc.exe` -> `resources/app.rc`)
- `src/core/` — Pure deterministic state machine, geometry, layout, spring motion, i18n, lyrics parser
- `src/shell/` — Shell geometry, contour hit-testing, motion model, interaction mapping
- `src/runtime/` — `DeadlineScheduler<TaskKey>`, `NativeTimerState`, `FrameClock`, runtime metrics
- `src/render/` — `Windows.UI.Composition` backend (`compositor/`), D3D11/D2D/DirectWrite caches, WGC capture
- `src/ui/` — View model projection and native Win32 Settings window
- `src/platform/` — GSMTC media bridge, WASAPI/DXVA2 device monitor, tray icon, settings persistence, local/online lyrics
- `src/widgets/` — Widget registry (`music`, `time`, `device`)
- `tests/` — Deterministic core & overlay integration tests
- `examples/click_receiver.rs` — Cross-process Win32 click-through & moving-island input probe
- `build.ps1` — Unified build and portable ZIP packaging (`build/GogoIsland.exe`, `build/GogoIsland.zip`)
- `tools/release.ps1` — Version sync, portable release packaging, and SHA-256 verification
- `docs/architecture/` — Active architecture, motion, resource lifecycle, migration, and sprint reports

## 3. Mandatory Verification Commands (From Repo Root)

```powershell
cargo fmt --all -- --check
cargo check --locked
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
.\build.ps1 -Config Release -Package
```

Hardware-backed GPU/composition recovery tests (run on interactive Windows desktop):
```powershell
cargo test --locked --lib -- --ignored --test-threads=1
```

## 4. Release & Versioning Rules

- `VERSION`, `Cargo.toml` (`package.version`), and `Cargo.lock` must stay strictly synchronized.
- Never manually bump versions or create tags/releases unless explicitly instructed by the project owner.
- Versions are bumped via **Release Please** (`.github/workflows/release-please.yml`, maintaining a living Release PR synced with `VERSION`, `Cargo.toml`, `Cargo.lock`, and `CHANGELOG.md`) or `tools/release.ps1` for local/manual preparation (major releases `>= 1.0.0` remain manual). Publishing tags & GitHub Releases stays owned solely by `.github/workflows/release.yml` when `VERSION` updates on `main`.
