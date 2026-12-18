# Renderer Decision Matrix (Sprint R04.2 — Provisional)

## R04.3A evidence gate

ADR-001 remains Proposed. The default and candidate set are unchanged. The historical scores below predate the dispatcher control, measured window captures and matched mandatory samples. Do not use those weights or the old flattened alpha comparison to settle renderer selection. Review [R04.3A open checks](SPRINT_R04_3A_REPORT.md) before scheduling independent evaluation.

> **Status**: **Provisional** until Sprint R04.3. No winner is declared in R04.2. `ADR-001` remains `Proposed`. Default renderer unchanged.

## Provisional R04.2 Weights

| Criterion | Weight | Rust Slint | Rust Native R04 | Rust Compositor R04.2 | Evidence Basis |
| --- | ---: | --- | --- | --- | --- |
| Smoothness & frame pacing | `30%` | Very consistent CPU pacing (P99 `1.30 ms`, max `3.30 ms`) | High tail spike (`162.16 ms` max in R04) | GPU-driven in-flight (`0 ms` P50, `1.12` sub/tx), but first-submit spikes (`9.18 ms` P99, `23.53 ms` max) | Pooled 3-batch benchmark |
| Input responsiveness | `15%` | **Strongest** (`0.393 ms` P50 / `1.163 ms` P95 first-submit) | `1.519 / 3.334 ms` (R04 ref) | Weakest first-submit (`5.839 / 12.350 ms`, WinRT anim overhead) | Pooled 3-batch benchmark |
| CPU / GPU / battery efficiency | `15%` | Low idle (`0.0938 s` CPU / 5 s); higher transition CPU (`12.33 ms`/tx) | Higher idle & transition CPU (`15.88 ms`/tx) | Low idle (`0.0938 s` CPU / 5 s); **43.6% lower** transition CPU (`6.95 ms`/tx); GPU/battery `N/A` | Benchmark + 5 s idle probe |
| RAM & graphics memory | `15%` | **Best** (`21.13 MiB` WS / `4.18 MiB` commit idle; `2.84 MiB` private WS audit) | `32.04 / 12.50 MiB` idle | Improved (`31.82 / 12.01 MiB` idle; `5.82 MiB` private WS audit; `20.85 MiB` stress peak) | 5 s probe + `--perf-audit` + stress |
| Visual fidelity & animation quality | `10%` | Reference Slint parity | Native Direct2D parity | 100% alpha parity, all 13 modes implemented; RGB diffs from DirectWrite vs Slint glyph rasterization | `visual_parity_diff.csv` |
| Maintainability & widget scalability | `10%` | High (declarative `.slint`) | Medium (manual D2D paint) | Good (declarative `SceneBuilder` + `ElementId` pool; WinRT anim lifecycle complexity) | Architecture review |
| Reliability (also mandatory gate) | `5%` | PASS (all tests, 0 invalid, idle timer 0) | PASS (0 invalid, idle timer 0) | PASS (all tests, 0 invalid, deferred region, RAII D2D, device rebuild, flat stress handles) | Test & stress suites |

## Open Questions for R04.3 (Before Final Decision)

1. Can replacing per-layer `Create*KeyFrameAnimation` calls with shared `CompositionPropertySet` expressions bring Compositor first-submit P50 under `1.5 ms`?
2. Live hardware measurements on a target 4–8 GB integrated-GPU laptop: real GPU %, battery mW/hr, and real-desktop visual smoothness comparison (`N/A` here).
3. Final owner review of `07_device` / `extra_mode_grid` glyph/contrast parity between DirectWrite and Slint.
