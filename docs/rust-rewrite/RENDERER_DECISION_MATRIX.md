# GogoIsland — Renderer Decision Matrix (Sprint R04 + R04.1 Corrected)

> **Status**: Input to `ADR-001` (`Proposed — pending project owner approval`). All four executables (`C++`, `rust-slint`, `rust-native`, `rust-compositor`) remain preserved under `D:\GogoIsland\build\`.
> **Arithmetic correction (R04.1)**: Previously recorded R04 totals (`6.82 / 8.99 / 6.63`) contained a rounding/addition error. Exact verified R04 totals are **C++ `6.745`**, **Slint `8.960`**, **Native `6.535`**.

## 1. Weighted Scoring Matrix (1–10 Scale, Provisional — Live FPS / GPU / Battery `N/A`)

| Criterion | Weight | C++ Baseline | Rust Slint (R04) | Rust Native (R04) | Rust Compositor (R04.1) | Rationale |
|---|---:|---:|---:|---:|---:|---|
| Smoothness & Frame Pacing | 25% | 6.5 | 8.8 | 6.8 | **9.0** | Compositor: `1.06` sub/tx, `0` shell raster, max `6.06 ms` (vs Native `162.16 ms`). Slint: `1.08 ms` P95, `3.60 ms` max. |
| Input Responsiveness | 15% | 6.5 | **9.2** | 6.5 | 7.2 | Slint first-submit P50 `0.40 ms` / P95 `1.15 ms` vs Compositor `2.81 / 4.27 ms`, Native `1.52 / 3.33 ms`. |
| CPU & Battery Efficiency | 20% | 7.5 | 8.8 | 7.2 | **9.1** | Compositor total CPU/music tx `3.02 ms` (5.4× lower than Slint `16.18 ms`, 6.1× lower than Native `18.42 ms`); 81% fewer timer arms. |
| RAM & Graphics Memory | 15% | 5.8 | **9.5** | 4.8 | 6.5 | Slint `4.25 MiB` idle commit (`3.50 MiB` perf-audit) vs Compositor `13.81 MiB` (`17.26 MiB`) and Native `14.65 MiB` (`24.29 MiB`). |
| Visual Fidelity & Motion Continuity | 10% | 8.5 | 8.0 | 8.5 | **8.6** | Compositor GPU rounded rect + DPI-cached concave shoulders + retained shared elements (partial mode parity disclosed). |
| Maintainability & Widget Scalability | 10% | 5.5 | **9.2** | 5.0 | 5.5 | Declarative `.slint` layouts scale cleanly to new student widgets; WinRT Composition/D2D requires per-widget COM code. |
| Reliability Gate | 5% | 7.5 | **9.5** | 7.0 | 7.8 | All pass `--click-test`, idle timer test (`0` idle deliveries), and `1,440/1,440` valid transitions; WGC non-interactive capture blocked. |
| **Weighted Total** | **100%** | **6.745** | **8.960** | **6.535** | **7.925** | **Slint leads by +1.035 over Compositor R04.1, +2.215 over C++, and +2.425 over Native R04.** |

## 2. Corrected Sensitivity Analysis

- **Scenario A (Pro-Native Visual + Smoothness)**: Native Visual `10.0`, Smoothness `9.0`; Slint Smoothness `7.5`, Visual `7.5`.
  - **Slint `8.585`** vs **Native `7.235`** (delta **`+1.350`**).
- **Scenario B (Scenario A + Pro-Native Battery)**: Native CPU/Battery `9.5`.
  - **Slint `8.585`** vs **Native `7.695`** (delta **`+0.890`**).
- **Scenario C (Battery/CPU-First Weights: 35% CPU/Battery, 25% Smoothness, 10% Input, 15% RAM, 5% Visual, 5% Maint, 5% Rel)**:
  - **Slint `8.960`** vs **Compositor R04.1 `8.225`** vs **Native R04 `6.615`**.
