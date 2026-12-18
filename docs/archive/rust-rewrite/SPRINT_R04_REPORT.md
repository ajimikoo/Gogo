# GogoIsland — Sprint R04 Report

**Sprint**: R04 — Renderer Optimization, Comparative Benchmark & Architecture Decision  
**Branch**: `feat/rust-rewrite` (PR `#24`, Draft, `release:skip`)  
**Head Commit**: `f0a1a3d` (prior to docs commit)  
**R03.1 Audited Baseline**: `5847efc6fa9b2ef33268217ddca1a5e030c22379`  
**Original C++ Baseline**: `a9818f1` (preserved untouched)

## 1. Completed Engineering Workstreams

### R04-A: P0 Reliability, Motion & Validation Fixes
- **A1 — Autonomous Graphics Recovery (`edb97b8`)**: Added `ShellTaskId::Recovery` to the shared `DeadlineScheduler` with bounded exponential backoff (`RecoveryController::next_retry_delay_ms`), automatically scheduled after failed rebuilds in `app.rs`/`app/input.rs` and cleared on recovery or shutdown. Verified with deterministic idle-recovery unit test.
- **A2 — Transactional Shell State (`edb97b8`)**: `last_shell_contour` in `native.rs` is committed only after `paint_shell_contour` and all four `content_clip` insets succeed.
- **A3 — Mid-Flight Reversal Continuity (`ccc1d7d`)**: Added `eval_ease_out`, `Track2`/`Track3` cubic-bezier sampling, and `motion_gen` ownership in `animation.rs`/`paint.rs`, preserving intermediate positions on mid-flight reversal without snapping to stale targets.
- **A4 — Geometry-Aware Content Reveal (`65858fb`)**: Added `RevealMask::from_ui` in `paint.rs` (checked in `native.rs::apply_morph_geometry`) to gate header, artist, controls, and lyrics cleanly, clamping lyrics strictly above `seek_track.y - 6.0 * f`.
- **A5 — Independent Renderer Outcome Validation (`d126af6`)**: Added `RenderedOutcome` (body bounds + `visual_state`, `active_tab`, `lyrics_open`, `mode_grid_open`, `position_sec`, `cover_hash`, `title_hash`, `layer_count`) reported independently by both Slint and Native renderers, plus negative unit tests rejecting stale geometry, missing post-interrupt submissions, stale content after `M09`/`M11`/`M12`, or zero layers.

### R04-B & R04-C: Profiling & Data-Driven Native Optimization
- **Opt-In Micro-Profiler (`44b8dae`)**: `rust/src/render/native/profile.rs` (`GOGOISLAND_NATIVE_PROFILE`) measures per-operation counts, total/mean/P50/P95/P99/max/% cost with zero hot-path synchronous I/O.
- **Hot-Path Optimizations (`6f56abc`, `f0a1a3d`)**:
  - Dirty-rect union `BeginDraw(Some(&union))` + `0.25 px` contour dedupe in `shell_geom.rs`/`native.rs`.
  - Retained `Layer::surface: Option<CompositionDrawingSurface>` reuse in `paint.rs`.
  - Eliminated `UiState::clone()` in `Host::update()` via `self.state.take()`.
  - Pruned collinear vertical-edge vertices in `fill_input_region_points`, used `CreateRoundRectRgn` for Capsule, and switched `SetWindowRgn` to `bRedraw = false`.
- **Measured Profiler Findings (`build/audit-r04/profiling/native_r04_profile_after.csv`)**:
  - `region_apply` (`SetWindowRgn`): **43.4%** (`0.845 ms` mean, `1.459 ms` P95) — synchronous kernel/DWM region commit remains the #1 bottleneck even with pruned polygons.
  - `shell_paint` (D2D `BeginDraw`/`EndDraw`): **39.2%** (`0.697 ms` mean, `1.227 ms` P95, `208.041 ms` max stall) — confirmed root cause of the isolated ~186–232 ms spike.
  - `layer_draw`: **14.6%** (`0.151 ms` mean). `surface_create` (`1.5%`), `anim_create` (`1.1%`), `scene_build` (`0.1%`), `content_clip` (`0.1%`).

## 2. Comparative Benchmark Highlights

Full tables and inline charts are in `build/audit-r04/reports/index.html`, `RENDERER_BENCHMARK_METHOD.md`, and `RENDERER_DECISION_MATRIX.md`.

- **3-Batch Synthetic Motion Benchmark (10,440 frames/batch, 100 Hz, 480/480 valid)**:
  - **Rust Slint**: CPU mean `0.965 ms`, P95 `1.795 ms`, P99 `2.056 ms`, max `10.805 ms`; First-submit P50 `0.599 ms`, P95 `1.943 ms`.
  - **Rust Native R04**: CPU mean `1.130 ms`, P95 `2.940 ms`, P99 `4.599 ms`, max `232.104 ms` (B1 stall; `13.95` / `9.83 ms` in B2/B3); First-submit P50 `2.246 ms`, P95 `5.028 ms` (**-19.1% vs R03.1 `6.212 ms`**).
  - **Rust Native R03.1**: CPU mean `1.153 ms`, P95 `2.785 ms`, P99 `4.856 ms`, max `18.236 ms`; First-submit P50 `2.335 ms`, P95 `6.212 ms`.
- **Three-Way Idle & Startup**:
  - **C++ (`a9818f1`)**: startup `587.6 ms`, 10s idle CPU `0.00 ms`, WS `45.80 MiB`, Private Commit `19.16 MiB`, `381` handles, `13` GDI, `22` USER.
  - **Rust Slint**: startup `152.3 ms`, 10s idle CPU `0.00 ms`, WS `21.19 MiB`, Private Commit `4.26 MiB`, `281` handles, `9` GDI, `10` USER.
  - **Rust Native R04**: startup `158.9 ms`, 10s idle CPU `0.00 ms`, WS `32.08 MiB`, Private Commit `12.86 MiB`, `351` handles, `7` GDI, `15` USER.
- **512-Transition Stress Test (`512/512` valid for both)**:
  - **Rust Slint**: peak Private Commit `7.83 MiB` (end `7.83 MiB`), peak handles `173` (end `173`).
  - **Rust Native R04**: peak Private Commit `136.79 MiB` (end `99.78 MiB`), peak handles `3,597` (end `646`).
- **Verification**: 147 Rust tests (`96` unit + `48` `core_tests` + `3` `overlay`), ignored `desktop_rebuild_and_input`, `cargo clippy --all-targets --locked -- -D warnings` (0 warnings), `--click-test` (both release binaries), `--idle-timer-test 30` (`PASS`, `0` idle deliveries on both), and 12 Slint snapshots.

## 3. Proposed Architecture Decision

`ADR-001-RENDERER-SELECTION.md` (`Status: Proposed — pending project owner approval`) recommends **Rust Slint Software Renderer** (`8.99 / 10` weighted score vs `6.82` C++ and `6.63` Rust Native). No renderer has been removed and no final decision has been executed.

## 4. Honest Gaps & Unverified Items

- **WGC Capture Blocked (`0x80070005 E_ACCESSDENIED`)**: Fresh Native screenshots could not be captured in this non-interactive session; Native visual evidence references the project lead's R03.1 captures in `build/review-r031/`.
- **Real Displayed FPS, GPU %, and Battery mW**: `N/A` in this session; evaluated via sensitivity analysis in `RENDERER_DECISION_MATRIX.md`.
- **C++ `ctest`**: `ctest` is not installed on PATH in this environment; C++ binary (`build/GogoIsland.exe`) was verified untouched (`SHA-256` match) and benchmarked directly for idle/startup/memory/handles.
- **Git Push & Remote CI**: Sandbox disables network access; push and PR `#24` body update commands are handed off to the project owner.
