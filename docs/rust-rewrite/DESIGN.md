# GogoIsland Rust Rewrite — Design

Status: Sprint R01 complete on branch `feat/rust-rewrite` (draft PR targeting `main` with `release:skip`; migration is not final and C++ sources remain untouched).

## Run locally (Windows)

```powershell
cd rust
cargo test --locked
cargo build --release --locked
.\target\release\GogoIsland.exe --simulate
```

Omit `--simulate` to use real Windows media sessions (GSMTC) and audio/power endpoints (WASAPI / Win32 power notifications). Hover over the island to expand the panel; select **Music**, **Focus (Timer / Stopwatch)**, or **Device** via the Mode Grid, tabs, scroll wheel, or keyboard (`Tab` / `Enter` / `Space`). Use the tray menu to open Settings or quit. Optional global shortcut: `Alt+Shift+I`.

### Built-in Verification & Audit Flags

- `--click-test`: exercises a hidden native layered overlay using simulated media and reduced motion without spawning worker threads or writing user settings. Prints `overlay clicks passed` and exits `0`.
- `--snapshot-dir <dir>`: renders deterministic native PNG snapshots for all 10 audit scenarios (plus `extra_mode_grid.png`) via the Slint software renderer into `<dir>`.
- `--perf-audit <file>`: runs a deterministic render/cache audit with metrics enabled (`static_extra_renders`, `static_extra_presents`, `artwork_conversions`, `artwork_cache_hits`, `total_render_requests`, `total_actual_renders`, `total_present_calls`) and writes results to `<file>`.

## Goals

- Preserve the C++ product goals: **lightweight runtime** (low idle RAM/CPU, zero extra renders/presents while static, small single executable) and **macOS-like Dynamic Island polish** (spring morph, symmetric notch & floating capsule, click-through transparency, crisp typography, Selat-05 dark surface aesthetic).
- Use **Rust + `windows-rs` (0.101) + Slint (1.19.1)** with strict modular separation and **no** Tokio, WebView, telemetry, microphone, thread-per-widget, or DLL plugins:
  1. **Core (`src/core/`)**: pure Rust state machine, layout SSoT (`OverlayGeometry`), spring motion (`ShellMotionModel`), i18n, lyrics parser, and artwork accent color extraction.
  2. **Runtime (`src/runtime/`)**: `WidgetLifecycle`, `PRODUCTION_WIDGETS` registry, unified `DeadlineScheduler`, opt-in atomic `metrics`, and event types.
  3. **Widgets (`src/widgets/`)**: `IslandWidget` trait + `BuiltInWidgets` (`music/`, `time/`, `device/`), each owning its lifecycle, layout spec, and schedule requests.
  4. **Shell (`src/shell/`)**: geometry re-exports & helpers, unified focus/slider/zone interaction (`interaction.rs`), navigation, and motion re-exports.
  5. **Services (`src/services/`) & Platform (`src/platform/`)**: `ServiceBundle` owning graceful shutdown/Drop of event-driven Windows bridges (GSMTC, WASAPI `IMMNotificationClient` + `IAudioEndpointVolumeCallback`, `RegisterPowerSettingNotification`, local `.lrc` + opt-in `lrclib.net` lyrics, versioned settings store, tray, single instance, fullscreen detection).
  6. **UI (`src/ui/` & `ui/`)**: Slint software renderer (`MinimalSoftwareWindow` with `ReusedBuffer`) drawing directly into a Win32 DIBSection (`BgraPremultipliedPixel: TargetPixel`), plus modular `.slint` foundations, components, shell chrome, and widget panels.

## Non-goals (Sprint R01)

- No installer, code signing, auto-update, full UIA screen-reader suite, or external plugin ABI.
- No network activity unless the user explicitly opts into online lyrics (`lrclib.net`).
- No renderer rewrite (retains Slint software renderer + Win32 `UpdateLayeredWindow`).
- Existing C++ sources (`src/`, `tests/`, `CMakeLists.txt`, `build.ps1`, `VERSION`) remain untouched for side-by-side comparison.

## Rendering Strategy

- Slint 1.19.1 compiled to native Rust using `MinimalSoftwareWindow` with `RepaintBufferType::ReusedBuffer`.
- Direct premultiplied BGRA rendering into the Win32 `DIBSection` via `BgraPremultipliedPixel: TargetPixel` (eliminates intermediate RGBA `Vec`, per-frame full-buffer `fill`, and RGBA→BGRA swizzle).
- Split `UiState` diffing (geometry, content, labels, mode grid, artwork) with a 4-entry LRU `slint::Image` artwork cache.
- When Slint reports an empty damaged region, `UpdateLayeredWindow` is skipped (`0` extra renders and `0` extra presents while static). When pixels do change, `UpdateLayeredWindow` presents the full fixed-canvas layered surface (no partial OS presentation is claimed).
- Single Win32 `SCHEDULER_TIMER` driven by `DeadlineScheduler::next_deadline()` replaces ad-hoc multi-timer polling; when settled and idle, no frame timer runs.

## Crate Layout

```text
rust/
  Cargo.toml
  build.rs                slint-build compilation of ui/*.slint
  ui/
    island.slint          root overlay composition
    settings.slint        settings window UI
    foundations/          tokens.slint (Selat-05 colors, spacing, radii)
    components/           icons.slint, wave_bars.slint, surface.slint
    shell/                header.slint, mode_grid.slint, idle.slint, hud.slint
    widgets/              music/{cover,compact,expanded}.slint,
                          time/expanded.slint, device/expanded.slint
  src/
    lib.rs / main.rs      crate exports & Windows GUI entry point
    core/                 pure Rust: model, layout (SSoT), motion, state_machine, i18n, lyrics, color
    runtime/              lifecycle, registry, scheduler, metrics, events
    widgets/              IslandWidget trait, BuiltInWidgets, music/, time/, device/
    shell/                geometry, interaction, navigation, motion
    services/             ServiceBundle lifecycle wrapper + media/audio_power/lyrics/storage aliases
    platform/             windows-rs bridges: gsmtc, device, lyrics_bridge, settings_store,
                          win_util, tray, single_instance
    ui/                   slint_platform, overlay, view_model, settings_window, snapshot
    app.rs                AppController orchestration
    app/                  input.rs, widgets.rs, audit.rs
  tests/
    core_tests.rs         pure-Rust unit & integration tests (43 tests)
    overlay.rs            native hidden overlay click-test
```

See also: [ARCHITECTURE.md](ARCHITECTURE.md), [WIDGET_DEVELOPMENT.md](WIDGET_DEVELOPMENT.md), [PERFORMANCE.md](PERFORMANCE.md), [VISUAL_PARITY.md](VISUAL_PARITY.md), and [SPRINT_R01_REPORT.md](SPRINT_R01_REPORT.md).
