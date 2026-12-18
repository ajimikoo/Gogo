# GogoIsland — Renderer Benchmark Methodology (Sprint R04)

## 1. Objective

Establish a fair, repeatable, evidence-based comparison across all three GogoIsland implementations before the project owner decides the permanent rendering architecture:

1. **C++ Baseline (`a9818f1`)**: `build/GogoIsland.exe` (`759,808 bytes`, SHA-256 `55957AA6...03631`) — untouched original production binary.
2. **Rust Slint Software Renderer (R04, `f0a1a3d`)**: `build/rust-slint/GogoIsland.exe` (`6,209,536 bytes`, SHA-256 `8554C311...09694B`, `--renderer slint`).
3. **Rust Native Windows Composition (R04, `f0a1a3d`)**: `build/rust-native/GogoIsland.exe` (`6,209,536 bytes`, SHA-256 `8554C311...09694B`, `--renderer native`).
4. **Rust Native Baseline (R03.1, `5847efc`)**: `build/audit-r04/baseline-r031/GogoIsland-r031-native.exe` (`6,193,152 bytes`, SHA-256 `688FBB15...2D3DB83`, `--renderer native`) — preserved prior-sprint control to isolate R04 optimization deltas.

## 2. Test Hardware & Environment

- **Processor**: AMD Ryzen 5 7430U with Radeon Graphics (12 logical processors)
- **OS**: Windows Build `26300.10251` (`26H2`)
- **Display Timing**: `99.997–99.998 Hz` (`10.0002–10.0003 ms` period via `DwmGetCompositionTimingInfo`), `100%` DPI scale (`1.00`)
- **Build Configuration**: Optimized `--release` (`cargo build --release --locked`), verified with `--click-test`

## 3. Counterbalanced Multi-Batch Protocol

To control for CPU frequency scaling, thermal state, and background OS jitter, the 16-scenario motion benchmark (`--motion-benchmark --runs 30 --warmup-secs 1`, `480` transitions, `10,440` frames per run) was executed in **3 counterbalanced batches**:

- **Batch 1**: Slint → Native R04 → Native R03.1
- **Batch 2**: Native R04 → Native R03.1 → Slint
- **Batch 3**: Native R03.1 → Slint → Native R04

### Independent Outcome Validation (R04-A5)

Every transition in `M01`–`M16` is validated against `RenderedOutcome` reported independently by the renderer after submission:

- Submitted shell bounds (`body_dip`) within `<= 1.0 DIP` of target
- Rendered `visual_state`, `active_tab`, `lyrics_open`, `mode_grid_open`, `position_sec`, `cover_hash`, `title_hash`, and `layer_count > 0`
- Post-interruption submissions (`post_interrupt_submissions > 0`) on `M09`, `M10`, and `M11`

Negative unit tests in `rust/src/app/audit.rs` confirm that stale geometry, missing post-interrupt submissions, stale content after `M09`/`M11`/`M12`, or zero layers are rejected.

## 4. Additional Verification Harnesses

- **Opt-In Native Micro-Profiler (`GOGOISLAND_NATIVE_PROFILE`)**: Instruments `shell_paint`, `content_clip`, `region_apply`, `scene_build`, `surface_create`, `layer_draw`, `anim_create`, and `layer_sync_total` with zero hot-path synchronous I/O (flushed once at exit).
- **Deterministic Perf Audit (`--perf-audit`)**: Measures static idle extra renders/presents, artwork cache hits, 20 hover cycles, and process memory (`WorkingSet`, `PrivateWorkingSet`, `PrivateCommit`).
- **30-Second Native Win32 Idle Timer Test (`--idle-timer-test 30`)**: Verifies zero `WM_TIMER` deliveries, zero empty wakeups, and zero renders/presents over 30 seconds of settled idle after expand/collapse and rapid hover reversals.
- **External Three-Way Process Harness (`build/audit-r04/measure_three_way.ps1`)**: Measures C++, Rust Slint, and Rust Native R04 startup-to-input-idle, 10-second static idle CPU, Working Set, Private Commit, Handles, GDI objects, and USER objects.
- **512-Transition Stress Test (`--runs 32`, `11,136` frames)**: Polls Working Set, Private Commit, Handles, GDI, and USER objects across 512 continuous transitions and verifies `512/512` valid transitions.

## 5. Honest Measurement Boundaries (`N/A`)

- **Real Displayed FPS**: Synthetic QPC frame-step benchmarks measure CPU and submission time only; they do **not** measure real on-screen DWM presentation cadence. Displayed FPS is reported as `N/A`.
- **GPU Utilization & Battery Drain (mW)**: Not reliably measurable inside the current sandboxed environment; reported as `N/A` and explicitly modeled in the decision matrix sensitivity analysis.
- **Fresh Native WGC Screenshots**: `Windows.Graphics.Capture` returns `0x80070005 (E_ACCESSDENIED)` in this non-interactive session. Slint DIB snapshots (12 PNGs) were freshly captured; Native visual inspection references the project lead's R03.1 captures in `build/review-r031/`.
