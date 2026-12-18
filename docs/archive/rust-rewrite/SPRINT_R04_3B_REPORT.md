# Sprint R04.3B Report — Final Motion, Memory & Renderer Validation

- **Branch**: `feat/rust-rewrite`
- **Pull Request**: `#24` (Draft, `release:skip`)
- **Baseline Commit**: `0d51bd5` (end of Sprint R04.3A)
- **Frozen Release Binary**: `D:\GogoIsland\rust\target\release\GogoIsland.exe` (`6,346,752` bytes, SHA-256 `ED8EDFA86445AF5FC201DC18A1081DB765C7B4B00CCC20D9ADAADA2CAB996C59`)
- **Audit Artifact Root**: `D:\GogoIsland\build\audit-r04-3b\`
- **Host Display**: `1920x1080` @ `60 Hz` (`125%` DPI, `1536x864` logical)
- **Default Renderer**: Unchanged (no candidate eliminated; `ADR-001` remains `Proposed`)

## Executive Summary

Sprint R04.3B executed the final planned head-to-head validation between **Rust Slint Software Renderer** (`--renderer slint`) and **Rust Native Windows Compositor** (`--renderer compositor`) across memory, motion, typography/DPI, input click-through, device-loss recovery, and counterbalanced synthetic benchmarks.

1. **Principled Compositor Memory Win (-31.8% Private Commit)**:
   - Replacing `ID2D1DeviceContext::PushLayer` + `CreateRoundedRectangleGeometry` in `paint_cover_bitmap_dc` (`capture.rs`) with `CreateBitmapBrush` + `FillRoundedRectangle`, adding a `1.5 MiB` / `40`-entry byte-budgeted `SurfaceCache`, capping `CoverLru` at `3` entries, and repainting volatile ticking text in-place cut Compositor prolonged-idle private commit from **`28.988 MiB` -> `19.758 MiB` (-9.23 MiB / -31.8%)**, peak commit from **`30.023 MiB` -> `19.758 MiB` (-34.2%)**, working set from **`50.664 MiB` -> `42.418 MiB` (-16.3%)**, and DXGI local VRAM from **`11.859 MiB` -> `9.176 MiB` (-22.6%)**.
   - Under `--compositor-stress` (1,000 cycles, 500 reversals, 20 artwork switches), peak private commit dropped from **`24.12 MiB` (R04.3A) -> `20.06 MiB` (-16.8%)** with `peak_ws=35.02 MiB` and `rebuilds=0`.
   - Despite this win, 18-checkpoint profiling proved that **~86% of Compositor's private commit is structural Windows D3D11/D2D/DWrite/Composition stack overhead** (`04_d3d11_device` + `09_first_idle` + `10_first_compact_music` = `17.375 MiB` commit / `40.219 MiB` WS before any expanded widget is built). Thus, Compositor remains **4.5x–5.1x higher in private commit** than Slint (`3.85 MiB` in `--perf-audit`).

2. **Motion & Responsiveness Trade-off**:
   - Added a 5th persistent `ExpressionAnimation` channel (`Exit`) in `content.rs` for coordinated collapse fade-out + `finish_exiting` on settle, and a pre-created `reversal_tween` (`CubicBezier(0.28, 0.05, 0.25, 1.0)`) in `shell.rs` (`0` animation creations after warmup, `0` shell raster ops after init).
   - Across 3 counterbalanced synthetic batches (`30x16`, `64x16`, `128x16`) plus 2-thread CPU pressure, Compositor used **3.31x–8.74x less mean CPU/frame** (`0.082–0.181 ms` vs Slint `0.600–0.848 ms`), while Slint delivered **consistently lower input-to-first-submit latency** (`P50 0.388–0.539 ms`, `P95 1.156–1.733 ms` vs Compositor `P50 0.747–1.474 ms`, `P95 2.502–8.009 ms`) and zero deferred-collapse hit-region lag.

3. **Typography, Input, Recovery & Verification Gates**:
   - Snapped settled `Ink::Text`/`Ink::Glyph` layers and shell targets to integer physical pixels at `125%` DPI. 13-scenario offscreen comparison vs Slint yielded **mean RGB MAE `4.752 / 255` (`1.863%`)** and exact canvas dimensions on `13/13` scenarios.
   - Added real Win32 `SetTimer`/`WM_TIMER` production event-loop recovery test (`recover_via_production_event_loop`) and `--motion` mode in `rust/tests/receiver.cpp`.
   - All automated gates passed: `cargo fmt --all -- --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked` (`162 passed, 0 failed`), `cargo test --locked -- --ignored` (`3 passed, 0 failed`), C++ `ctest` (`2/2 passed`), C++ `--click-test` (`exit=0`), `--compositor-proof` (`PASS`), `--compositor-stress` (`PASS`), and 60s `--idle-timer-test` (`PASS`, `0` idle wakeups/renders for both renderers).

4. **Honest Sandbox Limitations (`N/A`)**:
   - Live WGC window capture (`--record-native` and `GOGO_VISIBLE_SNAPSHOTS=1`) returned `E_ACCESSDENIED (0x80070005)` in the sandboxed runner; snapshots transparently fell back to `D2dOffscreenSceneFallback`.
   - Cross-process `SendInput`/`SetCursorPos` injection in `receiver.exe` was blocked by UIPI in the sandbox (`WindowFromPoint` and `no_focus_steal=1` succeeded; `clicks=0`).
   - GPU %, battery mW, physical display scanout FPS, and 4–8 GB physical laptop soak remain `N/A`.

5. **Evidence-Based Recommendation**: **`OUTCOME A`** — Recommend **Rust + Slint Software Renderer** (`8.645` vs `7.755` on owner baseline weights; wins all 4 sensitivity analyses) as the primary production renderer for Sprint R05+, pending owner review and formal `ADR-001` acceptance.
