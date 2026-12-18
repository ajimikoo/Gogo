# ADR-001: Permanent Rendering Architecture Selection

- **Status**: `Proposed — pending project owner approval`
- **Date**: 2026-12-17
- **Branch / PR**: `feat/rust-rewrite` / PR `#24` (Draft, `release:skip`)
- **Evaluated Candidates**:
  1. C++ Win32/Direct2D Baseline (`a9818f1`)
  2. Rust + Slint Software Renderer (`f0a1a3d`, `--renderer slint`)
  3. Rust + Native Windows Composition (`f0a1a3d`, `--renderer native`)

## Context

GogoIsland is a lightweight Windows Dynamic Island productivity utility targeting students on entry-level laptops (4–8 GB RAM, integrated graphics, 60 Hz+ displays, battery-powered operation). Over Sprints R01–R04, we built and hardened both a Rust Slint software renderer and a Rust native `Windows.UI.Composition` + Direct2D/DirectWrite renderer, instrumented native hot paths, and ran counterbalanced three-batch benchmarks plus three-way idle/startup and 512-transition stress tests.

## Evidence Summary

1. **Frame Pacing & Tail Latency**: Across 3 counterbalanced batches (`31,320` synthetic frames per renderer, 100 Hz / 10.00 ms period), **Rust Slint** achieved `0.965 ms` mean, `1.795 ms` P95, `2.056 ms` P99, and `10.805 ms` max with zero GPU/DWM stalls. **Rust Native R04** achieved `1.130 ms` mean, `2.940 ms` P95, `4.599 ms` P99, and an isolated `232.104 ms` spike in Batch 1.
2. **Input-to-First-Submit Latency**: **Rust Slint** achieved `0.599 ms` P50 and `1.943 ms` P95 — **3.7x faster at P50** and **2.6x faster at P95** than **Rust Native R04** (`2.246 ms` P50, `5.028 ms` P95, even after R04's `-19.1%` P95 improvement over R03.1's `6.212 ms`).
3. **Why Native Remains Slower on CPU**: Opt-in profiling (`GOGOISLAND_NATIVE_PROFILE`) proved that two structural Windows costs dominate `82.6%` of native frame time:
   - `region_apply` (`SetWindowRgn` for cross-process click-through on `WS_EX_NOREDIRECTIONBITMAP`): **43.4%** (`0.845 ms` mean, `1.459 ms` P95) — remains synchronous in the Windows kernel/DWM even after pruning 80% of polygon vertices and setting `bRedraw = false`.
   - `shell_paint` (`ICompositionDrawingSurfaceInterop::BeginDraw`/`EndDraw`): **39.2%** (`0.697 ms` mean, `1.227 ms` P95, `208.041 ms` max stall).
4. **Memory & Resource Footprint (Critical for 4–8 GB Student Laptops)**:
   - Idle Private Commit: **Rust Slint `4.26 MiB`** vs **Rust Native `12.86 MiB`** vs **C++ `19.16 MiB`**.
   - `--perf-audit` Private Working Set: **Rust Slint `2.86 MiB`** vs **Rust Native `12.23 MiB`**.
   - 512-Transition Stress Test: **Rust Slint `7.83 MiB` peak Private Commit / `173` peak handles** vs **Rust Native `136.79 MiB` peak (`99.78 MiB` end) / `3,597` peak handles (`646` end)** due to DirectComposition deferred resource reclamation under rapid burst updates.
5. **Idle Power Discipline**: All three implementations recorded `0.00 ms` CPU over 10s idle; both Rust renderers passed `--idle-timer-test 30` with `0` idle `WM_TIMER` deliveries and `0` idle renders/presents.
6. **Maintainability & Widget Velocity**: Slint's declarative `.slint` architecture allows adding student productivity widgets (Calendar, Pomodoro, Quick Notes, Todo) with dramatically lower code complexity and zero COM/D3D11/D2D/Composition lifecycle risk.

## Proposed Decision

Select **Rust + Slint Software Renderer** as the default permanent rendering architecture for GogoIsland (weighted score **8.99 / 10** vs **6.82** C++ and **6.63** Rust Native; robust across sensitivity analysis for unverified `N/A` GPU/battery/displayed-FPS metrics).

## Consequences & Approval Gate

- **No implementation is deleted yet**: C++ (`src/`), Rust Slint, and Rust Native remain intact until the project owner formally accepts or amends this ADR.
- **Optional Pre-Acceptance Verification**: Before marking `ADR-001` Accepted, the project owner may optionally run an interactive visual smoothness and battery-drain check on a physical 60 Hz battery-powered laptop (and capture interactive Native WGC screenshots outside the non-interactive sandbox).
- **If Accepted in Sprint R05**: Slint becomes the single supported Rust UI renderer; Native experimental code can be archived or removed to reduce binary/maintenance surface; C++ retirement follows separate owner sign-off.
