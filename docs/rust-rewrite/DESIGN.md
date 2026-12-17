# GogoIsland Rust Rewrite — Design

Status: local rewrite on branch `feat/rust-rewrite` (not pushed yet).

## Run locally (Windows)

```powershell
cd rust
cargo test --locked
cargo build --release --locked
.\target\release\GogoIsland.exe --simulate
```

Omit `--simulate` to use Windows media sessions. Hover over the island to open
the panel. Select Music, Time, or Device with the tabs or scroll wheel. Use
the tray menu to open Settings or quit. The optional shortcut is Alt+Shift+I.
`--click-test` exercises a hidden native overlay using simulated media and
reduced motion without starting workers or writing user settings.

## Goals

- Keep the product goals identical to the C++ implementation: **lightweight at
  runtime** (low idle RAM/CPU, zero redraw while static, small binary) and
  **macOS-like Dynamic Island polish** (spring morph, notch/capsule, click-through,
  crisp typography, dark pill aesthetic).
- Use **Rust + `windows-rs` + Slint** with the four-layer architecture:
  1. Fixed-canvas overlay window (Win32 layered window, constant max size).
  2. Core state machine + spring physics engine (`src/core`, pure Rust, unit tested).
  3. System bridge worker threads (`src/platform`): GSMTC media, WASAPI volume,
     battery/power, lyrics (local `.lrc` + opt-in lrclib.net), settings store,
     tray icon, single instance, fullscreen detection.
  4. Modular widget system for students: every feature is a module that defines a
     **Compact View** (one-line pill) and an **Expanded View** (full card).
     Implemented: Music, Time (Timer + Stopwatch), Device.

## Non-goals (for this first Rust milestone)

- No installer, code signing, auto-update, screen reader/UIA suite, or plugin
  marketplace yet.
- No network activity unless the user opts into online lyrics.
- Existing C++ sources stay in the repo untouched while the Rust crate lives in
  `rust/` for reference and side-by-side comparison.

## Rendering strategy

- Slint 1.19 compiled to native Rust with the **software renderer**
  (`MinimalSoftwareWindow`), drawn into a premultiplied BGRA buffer.
- Win32 `WS_EX_LAYERED` window updated with `UpdateLayeredWindow`:
  - fixed canvas sized to the maximum expanded panel (no OS window resize, no
    flicker, constant frame pacing);
  - per-pixel alpha hit-testing: transparent canvas pixels pass clicks through,
    pill pixels receive input;
  - `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST`, positioned centred at
    the top of the selected monitor's work area;
  - DPI-aware (Per-Monitor V2) and canvas converted with monitor DPI.
- Rust computes spring geometry (`ShellMotionModel`) and Slint renders a pure
  function of that view state. Slint controls are presentational; hit testing is
   done in `app/input.rs` using the `core::layout` contour and the Slint
   panel's 392-DIP reference coordinates.
- Animation timer runs only while springs are moving; when settled the timer stops
  and zero frames are presented.

## Crate layout

```
rust/
  Cargo.toml
  build.rs                slint-build compilation of ui/*.slint
  ui/
    island.slint          overlay surface (idle, compact, expanded, HUD)
    settings.slint        settings window UI
  src/
    lib.rs
    main.rs               Windows GUI entry point
    core/                 pure Rust: model, layout, motion, state machine, i18n, lyrics, color
    platform/             windows-rs bridges: gsmtc, device, lyrics_bridge, settings_store,
                          win_util (monitor/DPI/fullscreen), tray, single_instance
    ui/                   Slint software platform + layered overlay host + settings window host
    app.rs                AppController wiring events/effects, rendering loop, timers
  tests/                  core unit/integration tests (cargo test)
```

`src/app/input.rs` routes native events and `src/app/widgets.rs` projects
widget state into compact and expanded views. Media and device workers still
poll for changes even when the overlay frame timer stops.
