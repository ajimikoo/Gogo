# GogoIsland Sprint R01 Report — Rust Architecture Foundation & Visual Parity

**Date**: 2026-12-17
**Branch**: `feat/rust-rewrite` (branched from `a9818f1`, head of PR #22 `feat/selat-05-sprint-02`; `main` at `659c5fe`)
**Status**: Complete for Sprint R01 scope (draft PR targeting `main` with `release:skip`). Migration is not final; C++ sources remain untouched.

## 1. Completed Milestones (R01-A through R01-G)

- **R01-A / R01-B (Modular Architecture & Event-Driven Services)**:
  - Introduced `runtime/` (`lifecycle`, `registry`, `scheduler`, `metrics`, `events`), `widgets/` (`IslandWidget`, `BuiltInWidgets`, `music/`, `time/`, `device/`), `shell/` (`geometry`, `interaction`, `navigation`, `motion`), and `services/` (`ServiceBundle` with clean `shutdown()` / `Drop`).
  - Consolidated timer dispatch onto a single `SCHEDULER_TIMER` backed by `DeadlineScheduler`.
  - Upgraded `platform/device.rs` to event-driven WASAPI (`IMMNotificationClient`, `IAudioEndpointVolumeCallback`) + `RegisterPowerSettingNotification` (3 GUIDs), and `platform/gsmtc.rs` to adaptive fallback polling with clean handler unhooking.
- **R01-C (Zero-Idle Rendering Optimization)**:
  - Switched Slint software renderer to `ReusedBuffer` rendering directly into Win32 `DIBSection` via `BgraPremultipliedPixel: TargetPixel` (eliminating intermediate RGBA buffer, full-buffer clear, and swizzle).
  - Added split `UiState` diffing, 4-entry LRU `slint::Image` artwork cache, and skip-present on empty damaged regions (`static_extra_renders=0`, `static_extra_presents=0`).
- **R01-D (Geometry SSoT)**:
  - Removed hardcoded coordinate tables from `app/input.rs`; hit-testing, sliders, keyboard `Tab` focus, and `--click-test` all derive directly from `OverlayGeometry`.
- **R01-E (Visual Parity & Modular Slint UI)**:
  - Split `ui/island.slint` into `foundations/`, `components/`, `shell/`, and `widgets/{music,time,device}/`.
  - Audited all 10 scenarios + Mode Grid against C++ `a9818f1` references; fixed header truncation on the Device card (`Battery 84% ↑ · Brightness 65%`).
- **R01-G (Reliability, Testing & Audit Tooling)**:
  - Documented `unsafe impl Send for SendHandle` invariants (`platform/lyrics_bridge.rs`).
  - Added `--snapshot-dir` and `--perf-audit` CLI audit flags.
  - Expanded test suite to **107 passing tests** (63 lib + 43 `core_tests` + 1 native `overlay` click test).

## 2. Verification Summary

| Check | Result |
| --- | --- |
| `cargo fmt --all -- --check` | PASS (exit 0) |
| `cargo check --locked` | PASS (exit 0) |
| `cargo clippy --all-targets --locked` | PASS (0 errors; pre-existing/minor warnings noted below) |
| `cargo test --locked` | PASS (107 passed, 0 failed: 63 lib + 43 `core_tests` + 1 `overlay`) |
| `cargo build --release --locked` | PASS (5.77 MiB / 6,050,816 B) |
| `GogoIsland.exe --click-test` | PASS (`overlay clicks passed`, exit 0) |
| `GogoIsland.exe --snapshot-dir` | PASS (11 PNGs generated and visually audited) |
| `GogoIsland.exe --perf-audit` | PASS (`static_extra_renders=0`, `static_extra_presents=0`, `artwork_cache_hits=1`) |

## 3. Known Issues & Technical Debt

1. **Normal Idle CPU slightly above 0.10% target**: Measured `0.1084%` total system CPU over 61.25 s (`0.0130%` in `--simulate`), pointing to live GSMTC / DDC/CI brightness worker wakeups rather than UI rendering.
2. **Clippy warnings**: Pre-existing warnings remain in `core/`, `platform/tray.rs`, plus minor warnings in new test/helper code (`field_reassign_with_default`, `needless_lifetimes`, `useless_conversion`). Zero errors.
3. **Private Working Set CIM restriction**: PowerShell sandbox blocked `Win32_PerfRawData_PerfProc_Process`; reported `WorkingSet64` (22.77 MB) and `PrivateMemorySize64` (5.07 MB) instead, and did not separately automate Expanded / Timer-background RAM sampling.
4. **OS Thread Count**: 14–15 total OS threads due to Windows WinRT/COM MTA threadpool threads spawned by GSMTC/WASAPI (only 3 app worker threads).
5. **Settings Window & Accessibility**: Settings UI parity and UIA/screen-reader accessibility remain out of R01 scope.

## 4. Recommendations for Sprint R02

1. **Idle CPU Tuning**: Profile `platform/device.rs` (DDC/CI brightness polling) and `platform/gsmtc.rs` fallback interval to push Normal Idle CPU consistently below 0.05%.
2. **In-Process Memory Telemetry**: Use Win32 `GetProcessMemoryInfo` / `QueryWorkingSetEx` inside `--perf-audit` to record exact Private Working Set across Idle, Compact, Expanded, and Timer Background states without WMI/CIM dependencies.
3. **Clippy Zero-Warning Cleanup**: Resolve remaining clippy warnings across `rust/src/` and `rust/tests/` and enforce `-D warnings` in CI for `rust/`.
4. **Multi-Monitor & Live Desktop Soak Test**: Run interactive multi-monitor / mixed-DPI (100% / 125% / 150% / 200%) desktop verification and Settings window parity audit.
5. **Student Widgets Expansion (R02/R03)**: Add next student-focused widgets (e.g., Pomodoro presets / Quick Notes / Calendar countdown) following `WIDGET_DEVELOPMENT.md`.
