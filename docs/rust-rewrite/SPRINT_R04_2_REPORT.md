# Sprint R04.2 Report — Native Compositor Optimization & Full Visual Parity

- **Branch**: `feat/rust-rewrite`
- **Pull Request**: `#24` (`Draft`, label `release:skip`) — https://github.com/ajimikoo/GogoIsland/pull/24
- **Baseline commit (R04.1)**: `8622c02`
- **R04.2 implementation commit**: `8bfbe2c`
- **Status**: Complete (no winner declared; `ADR-001` remains `Proposed`; final decision deferred to R04.3)

## Executive Summary

Sprint R04.2 upgraded the experimental Windows Compositor renderer (`--renderer compositor`) from a partial proof-of-concept into a feature-complete candidate with pooled layers, bounded caches, RAII Direct2D draw guards, deferred collapse region shrinking, live mid-flight reversal continuity, real WGC-with-explicit-fallback visual capture, and full visual/functional parity across all 13 Slint modes.

Key measured outcomes against R04.1:
- **D2D & surface churn collapsed**: `d2d_begin_draw` dropped from `4,560` to **`125` (-97.3%)**, `surface_creations` from `4,260` to **`125` (-97.1%)**, `surface_reuses` rose from `300` to **`1,777` (5.9x)**, and `set_window_rgn_calls` fell from `721` to **`62` (-91.4%)** across 480 transitions.
- **Memory improved substantially**: `--perf-audit` Private WS dropped from `8.79 MiB` to **`5.82 MiB` (-33.8%)**, Private Commit from `17.26 MiB` to **`10.98 MiB` (-36.4%)**; 5 s idle probe WS dropped from `34.97 MiB` to **`31.82 MiB`** and Private Commit from `13.81 MiB` to **`12.01 MiB`**.
- **Lifecycle proven leak-free under message pumping**: `1,000` expand/collapse + `500` rapid reversals + `20` artwork/mode switches stayed flat at **`321` handles** (cycles 500–1000, peak `340`), peak WS **`35.28 MiB`**, `surface_cache` capped at **`72`**, `cover_lru` capped at **`4`**, `d2d_begin == d2d_end == 618`, `rebuilds = 0`.
- **Stage profiling exposed the new primary bottleneck**: Achieving full visual parity increased `animation_creations` from `12,213` to **`25,378`**, driving `stage_anim_submit_us` to **`3,208.2 ms`** of `3,305.0 ms` `content_sync` (while `scene_build` was only `4.2 ms` and `d2d_draw` was only `21.7 ms`). This regressed first-submit latency (P50 `2.811 -> 5.839 ms`, P95 `4.271 -> 12.350 ms`) and total transition CPU (`2.750 -> 6.953 ms`), though total CPU per transition remains **43.6% lower** than Slint (`12.326 ms`).

## Deliverables & Artifacts

- Implementation: `rust/src/render/compositor/{capture,components,content,counters,d2d,mod,region,shell,widgets}.rs`, `rust/src/app/audit.rs`, `rust/src/app.rs`, `rust/src/app/input.rs`, `rust/src/widgets/mod.rs`, `rust/src/render/mod.rs`
- Docs: `COMPOSITOR_OPTIMIZATION.md`, `COMPOSITOR_VISUAL_PARITY.md`, `COMPOSITOR_RESOURCE_LIFECYCLE.md`, `COMPOSITOR_MOTION_VALIDATION.md`, `COMPOSITOR_BENCHMARK_RESULTS.md`, `RENDERER_DECISION_MATRIX.md`
- Raw audit outputs: `D:\GogoIsland\build\audit-r04-2\`

## Verification Gates

| Check | Result | Notes |
| --- | --- | --- |
| `cargo fmt --check` | PASS | Clean |
| `cargo clippy --all-targets --locked -- -D warnings` | PASS | 0 warnings |
| `cargo test --locked` | PASS | `lib`: 105 passed, 1 ignored; `core_tests`: 48 passed; `overlay`: 5 passed |
| `build-comparison.ps1` (`--click-test`) | PASS | Slint, Native, Compositor all pass |
| C++ `build\GogoIsland.exe --click-test` | PASS | C++ baseline untouched (`759,808 B`, `SHA256=55957AA6...`) |
| `--compositor-proof` | PASS | Deferred region shrink, reversal retarget, reduced-motion snap, device rebuild, `d2d_begin==d2d_end` |
| `--compositor-stress` (pumped) | PASS | 1,000 cycles + 500 reversals + 20 switches, flat handles & bounded caches |
| `--idle-timer-test 5` (Slint & Compositor) | PASS | `idle_deliveries=0`, `idle_renders=0`, `idle_presents=0` |
| `--perf-audit` (Slint & Compositor) | PASS | Zero extra static renders/presents |
| `--snapshot-dir` (Slint & Compositor) | PASS | 13 PNG scenarios each; `AlphaMatchPct=100%` |
| 3-batch counterbalanced `--motion-benchmark` | PASS | 1,440/1,440 valid each, 0 invalid |
| C++ `ctest` | UNAVAILABLE | `ctest` not present in shell `PATH` |

## Aspirational Targets Scorecard

| Metric | Target | R04.1 | R04.2 | Status |
| --- | --- | --- | --- | --- |
| Idle Working Set | `<= 28 MiB` | `34.97 MiB` | `31.82 MiB` | MISS (+3.82 MiB) |
| Idle Private Commit | `<= 9 MiB` | `13.81 MiB` | `12.01 MiB` | MISS (+3.01 MiB) |
| Stress Peak Private Commit | `<= 16 MiB` | N/A | `20.85 MiB` | MISS (+4.85 MiB) |
| First-Submit P50 | `<= 0.8 ms` | `2.811 ms` | `5.839 ms` | MISS (WinRT anim COM cost) |
| First-Submit P95 | `<= 1.5 ms` | `4.271 ms` | `12.350 ms` | MISS (WinRT anim COM cost) |
| Mean Music Transition CPU | `<= 2.5 ms` | `3.021 ms` | `8.603 ms` | MISS (WinRT anim COM cost) |
| Recurring shell raster ops | `0` | `0` | `0` | PASS |
| Idle timer deliveries | `0` | `0` | `0` | PASS |
| Invalid transitions | `0` | `0` | `0` | PASS |
| D2D Begin/End pairing | `Begin == End` | Unaudited | `125==125` / `618==618` / `27==27` | PASS |
