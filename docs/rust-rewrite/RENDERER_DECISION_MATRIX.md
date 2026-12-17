# GogoIsland — Renderer Decision Matrix (Sprint R04)

> **Status**: Input to `ADR-001` (`Proposed — pending project owner approval`). All three implementations (C++, Rust Slint, Rust Native) remain preserved.

## 1. Summary of Measured Evidence

| Metric | C++ Baseline (`a9818f1`) | Rust Slint (R04) | Rust Native Baseline (R03.1) | Rust Native (R04) |
|---|---:|---:|---:|---:|
| Binary Size | **742 KiB** | 5.92 MiB | 5.91 MiB | 5.92 MiB |
| Startup to Input-Idle | 587.6 ms | **152.3 ms** | N/A | 158.9 ms |
| 10s Static Idle CPU | **0.00 ms** | **0.00 ms** | N/A | **0.00 ms** |
| 30s Idle Win32 Timer Deliveries | N/A | **0 (PASS)** | N/A | **0 (PASS)** |
| Idle Working Set | 45.80 MiB | **21.19 MiB** | N/A | 32.08 MiB |
| Idle Private Commit | 19.16 MiB | **4.26 MiB** | N/A | 12.86 MiB |
| `--perf-audit` Private WS / Commit | N/A | **2.86 / 3.56 MiB** | N/A | 12.23 / 22.20 MiB |
| Idle Handles / GDI / USER | 381 / 13 / 22 | **281 / 9 / 10** | N/A | 351 / 7 / 15 |
| Synthetic CPU Mean (3-Batch Avg) | N/A | **0.965 ms** | 1.153 ms | 1.130 ms |
| Synthetic CPU P50 (3-Batch Avg) | N/A | 0.970 ms | 1.053 ms | **0.966 ms** |
| Synthetic CPU P95 (3-Batch Avg) | N/A | **1.795 ms** | 2.785 ms | 2.940 ms |
| Synthetic CPU P99 (3-Batch Avg) | N/A | **2.056 ms** | 4.856 ms | 4.599 ms |
| Synthetic CPU Max (Across 3 Batches) | N/A | **10.805 ms** | 18.236 ms | 232.104 ms (1 DWM stall) |
| First-Submit P50 (3-Batch Avg) | N/A | **0.599 ms** | 2.335 ms | 2.246 ms |
| First-Submit P95 (3-Batch Avg) | N/A | **1.943 ms** | 6.212 ms | 5.028 ms (-19.1% vs R03.1) |
| First-Submit P99 (3-Batch Avg) | N/A | **2.221 ms** | 8.000 ms | 6.044 ms (-24.5% vs R03.1) |
| 512-Transition Peak Private Commit | N/A | **7.83 MiB** | N/A | 136.79 MiB (99.78 MiB end) |
| 512-Transition Peak Handles | N/A | **173** | N/A | 3,597 (646 end) |
| Real Displayed FPS / GPU % / Battery mW | N/A | N/A | N/A | N/A |

## 2. Weighted Scoring Matrix (1–10 Scale)

Weights reflect GogoIsland's product mandate: lightweight student productivity on entry-level 4–8 GB RAM, integrated-graphics, battery-powered Windows laptops.

| Criterion | Weight | C++ Baseline | Rust Slint | Rust Native (R04) | Rationale |
|---|---:|---:|---:|---:|---|
| Smoothness & Frame Pacing | 25% | 6.5 | **8.8** | 6.8 | Slint has 1.80 ms P95 / 2.06 ms P99 and zero DWM/GPU stalls; Native has 2.94 ms P95 and an isolated 232 ms `shell_paint` stall (displayed FPS N/A). |
| Input Responsiveness | 15% | 6.5 | **9.2** | 6.5 | Slint first-submit P50 0.60 ms / P95 1.94 ms is 3.7x / 2.6x faster than Native (2.25 / 5.03 ms). |
| CPU & Battery Efficiency | 20% | 7.5 | **8.8** | 7.2 | Both hit 0.00 ms idle CPU & 0 idle timers; Slint uses less active CPU with no D3D11/DWM GPU driver wakeups (battery mW N/A). |
| RAM & Graphics Memory | 15% | 5.8 | **9.5** | 4.8 | Slint uses 4.26 MiB idle / 7.83 MiB stress peak vs Native 12.86 MiB idle / 136.79 MiB stress peak & 3,597 peak handles. |
| Visual Fidelity & Motion Continuity | 10% | 8.5 | 8.0 | **8.5** | Native provides D2D antialiased notch contour and compositor shared-element glide (`Track2`/`Track3` + `RevealMask`); Slint passes 12/12 deterministic Selat-05 snapshots. |
| Maintainability & Widget Scalability | 10% | 5.5 | **9.2** | 5.0 | Slint declarative `.slint` layouts scale cleanly to future student widgets; Native requires hand-coded D2D/DWrite/Composition layout and COM resource management per widget. |
| Reliability Gate | 5% | 7.5 | **9.5** | 7.0 | Both pass all 147 Rust tests, 30s idle test, and 512/512 stress; Slint avoids D3D11 device-loss recovery and DWM handle spikes. |
| **Weighted Total** | **100%** | **6.82** | **8.99** | **6.63** | **Rust Slint leads by +2.17 over C++ and +2.36 over Rust Native.** |

## 3. Sensitivity Analysis for Unverified Metrics (`N/A`)

Because real displayed FPS, GPU %, and battery mW are `N/A` in this session, we test extreme favorable assumptions for Rust Native:

- **Scenario A (Pro-Native Visual + Smoothness)**: Suppose live 60/100 Hz visual inspection awards Native `10.0` on Visual Fidelity (+1.5) and `9.0` on Smoothness (+2.2), while docking Slint to `7.5` on Smoothness (-1.3) and `7.5` on Visual Fidelity (-0.5).
  - Result: **Slint `8.62`** vs **Native `7.33`** — Slint still leads by **+1.29**.
- **Scenario B (Pro-Native Battery + Smoothness + Visual)**: Add Native `9.5` on CPU/Battery (+2.3) on top of Scenario A.
  - Result: **Slint `8.62`** vs **Native `7.79`** — Slint still leads by **+0.83**.
- **What would be required for Native to overtake Slint?** Native would need to simultaneously eliminate its per-frame `SetWindowRgn` bottleneck (`43.4%` of CPU), eliminate `shell_paint` 200 ms DWM/GPU stalls (`39.2%` of CPU), cut its 512-cycle stress memory/handle spike (`136.79 MiB` / `3,597` handles), **and** prove measurably superior live battery efficiency on physical hardware.
