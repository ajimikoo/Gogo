# R04.3A native compositor audit

Code revisions 3c72984 → f117550 on feat/rust-rewrite. ADR-001 remains Proposed. Slint remains the default. Native Compositor here means the experimental compositor selection. The older native selection received a launch and click smoke test only.

## Findings

The accelerated harness outran message processing. Draining messages before fixtures and frames substantially reduced the slope even with the old animation factories. Retained progress, reusable templates and fewer restarts cut the remaining cost of repeated Windows calls. The precise Windows queue and allocation costs remain unknown. See the [diagnosis, scenario percentiles and controls](COMPOSITOR_LATENCY_INVESTIGATION.md) and [ownership and animation lifetimes](COMPOSITOR_ANIMATION_ARCHITECTURE.md).

The independent R04.2 audit reported 10.664/22.463 ms P50/P95 for Compositor vs 0.381/1.058 for Slint over 1,024 attempted transitions. Local comparisons below use the archived binary and matched required submissions at 125%, 60 Hz. Avoid comparing independent and local timings as if they were paired.

| Metric | Goal | Observed |
|---|---|---|
| Required P50/P95, 64 runs × 16, three batches | ≤1/2 ms | 0.478/1.980 vs archived 8.094/18.322 and current Slint 0.418/1.301 |
| Longer accelerated P95 | ≤2 ms | Missed at 3.819 over 2,048 attempts. M08 has a 19.293 ms outlier in the primary series |
| Mean work, Music M01/M02/M03 | ≤4 ms | 1.624/0.763/1.663 ms. M10 reversals 2.043 ms |
| Animation creation reduction | ≥80% | 53,405 independent and 53,904 local baseline to zero measured after warmup. 21 at initialization |
| Shell raster during benchmark | 0 | 0. Startup and rebuild still rasterize |
| Invalid primary transitions | 0 | 0 across 9,024 attempts |
| Idle working set / private commit | ≤28/9 MiB | Missed at 48.20/17.88 MiB median |
| Stress private commit | ≤16 MiB | Missed at 24.11 MiB sampled and 24.12 MiB terminal |

### Memory and idle

At stable 125% and 60 Hz both 900 s tests exited 0 with zero timer deliveries, empty deliveries, renders and presents during observation. The two processes ran concurrently. Across 178 samples each from about 5 to 899 seconds, Compositor median/peak working set was 48.20/49.19 MiB and private commit 17.88/18.03 MiB. Slint recorded 23.75/24.42 and 3.80/3.90 MiB. Handles ranged from 307 to 311 vs 192. Process CPU deltas were 171.875 vs 250 ms. Reproduce with `node resources.cjs steady/idle.csv` under delivery. The desktop also ran benchmark processes during portions of the sample.

During an earlier 900 s observation the desktop changed from 100%/100 Hz to 125%/60 Hz. Both commands exited 1. Compositor counted one render and one present, Slint two renders and zero presents. Both counted zero timer deliveries. The assertion includes any repaint. The display change is a plausible explanation, without event-level attribution. An intermediate build in final/ also failed with one and two renders respectively. Graphics sampling during the delivery run recorded GDI/USER peaks of 2/12 for Compositor and 3/6 for Slint. These counts omit GPU allocations.

At 100% the stress sequence started at 30.73 MiB working set and 10.53 MiB private commit, 290 handles and three surfaces. After 1,000 cycles, 500 reversals and 20 artwork changes, settlement measured 43.25/24.12 MiB, 343 handles, seven active layers, 56 pooled layers, 72 cached surfaces and four covers. All 606 BeginDraw calls had matching EndDraw calls. No rebuilds occurred. Retaining resources avoids uploads on reuse at the cost of resident memory. The initial device footprint already exceeded the commit target. Total process measurements cannot apportion the excess between drivers, surfaces and the allocator. No working set trim was used. Test duration cannot rule out longer-term growth.

### Correctness

* [Visual inspection](COMPOSITOR_VISUAL_VERIFICATION.md) covers all 13 scenes at two scales with actual WGC capture, independent offscreen images and pre-flattening masks. Remaining differences include lyric typography, icon contours and fractional DPI edges. No equality claim.
* The normal WGC sequence first shows a larger shell about 40.8 and 30.5 ms after two injected enters. Corresponding dispatch and draw times were 2.955 and 0.816 ms. Neither metric measures physical input-to-photon latency. [Reversals](COMPOSITOR_MOTION_VALIDATION.md) settle but do not establish derivative continuity.
* [Separate receiver](COMPOSITOR_INPUT_ARCHITECTURE.md) at 100% and 125% received only the outside click. The inside pause control changed application state. The moving input boundary still has a conservative interval.
* [Recovery](COMPOSITOR_RESOURCE_LIFECYCLE.md) exercises injected initialization, draw, update, upload, idle and DPI errors, including reversal into collapse. Isolated forward expansion failure, sustained physical device loss and verified visible recovery without further input remain open.

## Verification and evidence

Windows 11 Pro build 26300, Ryzen 5 7430U, integrated Radeon 31.0.21925.1001, about 16 GB RAM, 1920 × 1080. Hardware exceeds the intended 4–8 GB budget. Metrics exclude compositor service CPU, energy, GPU time and physical display latency.

All commands below exited 0 except the idle observations explicitly listed above.

* In rust run `cargo fmt --all -- --check`, `cargo check --locked`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked` (107 library, 48 core and five overlay passed, two ignored), `cargo test --locked -- --ignored` (both passed, subprocess output counted once), `cargo build --release --locked`.
* C++ in a clean archive under the audit root to preserve installed builds ran `powershell -ExecutionPolicy Bypass -File .\build.ps1 -Config Release -Package`, `ctest --test-dir build --output-on-failure` (2/2 via CMAKE_CTEST_COMMAND), `.\build\GogoIsland.exe --click-test`.
* All three Rust selections ran `--click-test`. Slint and Compositor ran `--snapshot-dir <dir>`, `--motion-benchmark --runs 64 --warmup-secs 1 --report-dir <dir>` and variants, `--perf-audit <file>` and `--idle-timer-test 900`. Compositor ran `--compositor-proof`, `--compositor-stress <csv>`, `--record-native <dir>` and the MSVC receiver. Inspect capture provenance even on exit 0.
* [Windows Rust CI on f117550](https://github.com/ajimikoo/GogoIsland/actions/runs/50197278474) passed.

Local evidence lives under `build/audit-r04-3a/` outside Git. Use package.log, ctest.log and initial-hashes.txt at the root. Under delivery/ use environment.txt, hashes.csv, results.log, stress.csv, graphics.csv, steady/, matched.csv, metrics.csv, stages-grouped.csv and each run's transitions.csv, frames.csv and compositor_stats.json where available. Run `node matched125.cjs` inside delivery to combine scale125/b*-30-* with b*-64-*. See scale125/hashes.csv and click-*.err for verified selections. All three scale125 binaries share SHA-256 `EED19890CD510ED63E9CCB1BD370A23B336F3AF901F530A8B2BA82F699FBDBC8` with build/rust-compositor/GogoIsland.exe. Each has a local renderer.txt. Original C++, rust-slint and rust-native binaries are preserved.

For a fresh local series, invoke the audit root's reproduce.ps1 and idle.ps1 separately from the repository root with separate new absolute paths via -Destination. Use a VS developer shell, Node, an unlocked test desktop, stable display settings and no concurrent input. The receiver sends real clicks. The scripts and raw captures stay local.

## R04.3B readiness

Hold independent sign-off. R04.3B has not started.

- [x] Retain accelerated reproduction alongside pumped, paced and settled controls.
- [x] Verify independent shell motion, raw mask provenance and settled cross-process input.
- [ ] Explain residual long-run growth and M08 spikes with dispatcher/ETW traces on target hardware.
- [ ] Recheck idle and stress budgets on 4–8 GB systems and profile device allocations.
- [ ] Resolve remaining text, fractional-scale and collapse differences. Inspect real covers and localized content.
- [ ] Verify in-motion click-through, velocity and isolated device faults during expansion and collapse.
- [ ] Repeat on a second GPU and mixed-DPI monitors before any renderer decision.
