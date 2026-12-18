# Final Renderer Evaluation — Rust Slint vs Rust Native Compositor (R04.3B)

## 1. Frozen Build Inventory (`build\audit-r04-3b\binaries.txt`)

| Binary | Role | Size (bytes) | SHA-256 (first 16 hex) |
|---|---|---:|---|
| `build\GogoIsland.exe` | C++ Historical Reference (`a9818f1`) | 759,808 | `55957AA684277563` |
| `build\rust-native\GogoIsland.exe` | Rust Native R04 Historical Reference | 6,307,840 | `3B5427E3DAE1DA67` |
| `build\rust-slint\GogoIsland.exe` | Active Candidate A (R04.3B Frozen) | 6,346,752 | `ED8EDFA86445AF5F` |
| `build\rust-compositor\GogoIsland.exe` | Active Candidate B (R04.3B Frozen) | 6,346,752 | `ED8EDFA86445AF5F` |

## 2. Counterbalanced Synthetic Motion Benchmarks (60 Hz, 125% DPI)

| Batch & Order | Metric | Rust Slint | Rust Compositor | Comparison |
|---|---|---:|---:|---|
| **B1 (`30x16 = 480` tx, S->C)** | Mean CPU/frame | `0.717 ms` | `0.082 ms` | Compositor **8.74x** lower |
| | CPU P95 / P99 / Max | `1.128 / 1.415 / 10.215 ms` | `0.571 / 1.858 / 16.710 ms` | Slint tighter P99/max |
| | First-submit P50 / P95 / P99 | `0.464 / 1.241 / 1.475 ms` | `0.747 / 2.502 / 4.700 ms` | Slint **2.02x** lower P95 |
| **B2 (`64x16 = 1,024` tx, C->S)** | Mean CPU/frame | `0.718 ms` | `0.095 ms` | Compositor **7.56x** lower |
| | CPU P95 / P99 / Max | `1.314 / 1.772 / 19.116 ms` | `0.688 / 2.433 / 11.039 ms` | Compositor lower P95/max |
| | First-submit P50 / P95 / P99 | `0.473 / 1.366 / 1.776 ms` | `0.894 / 3.462 / 4.166 ms` | Slint **2.53x** lower P95 |
| **B3 (`128x16 = 2,048` tx, S->C)** | Mean CPU/frame | `0.600 ms` | `0.181 ms` | Compositor **3.31x** lower |
| | CPU P95 / P99 / Max | `1.107 / 1.442 / 39.352 ms` | `0.886 / 5.666 / 61.160 ms` | Slint **3.93x** lower P99 |
| | First-submit P50 / P95 / P99 | `0.388 / 1.156 / 1.506 ms` | `1.474 / 8.009 / 10.113 ms` | Slint **6.93x** lower P95 |
| **CPU Load (`30x16`, 2 threads)** | Mean CPU/frame | `0.848 ms` (+18.3%) | `0.103 ms` (+25.6%) | Compositor **8.23x** lower |
| | CPU P95 / P99 / Max | `1.617 / 1.917 / 20.260 ms` | `0.560 / 2.700 / 39.173 ms` | Slint lower P99/max |
| | First-submit P50 / P95 / P99 | `0.539 / 1.733 / 2.065 ms` | `0.825 / 3.773 / 5.852 ms` | Slint **2.18x** lower P95 |

## 3. Resource, Idle, Visual & Architectural Summary

| Dimension | Rust Slint | Rust Compositor | Winner / Notes |
|---|---|---|---|
| `--perf-audit` Working Set | `18.86 MiB` | `31.75 MiB` | **Slint** (`-12.89 MiB`) |
| `--perf-audit` Private Commit | `3.85 MiB` | `17.14 MiB` | **Slint** (`4.45x` lower) |
| 18-Checkpoint Prolonged Idle Commit | N/A (R04.3A 15-min idle: `3.80 MiB`) | `19.76 MiB` (`9.18 MiB` DXGI VRAM) | **Slint** (`~5.1x` lower) |
| 60s `--idle-timer-test` | `PASS` (`0` idle deliveries/renders; `111` pre-idle arms) | `PASS` (`0` idle deliveries/renders; `24` pre-idle arms) | **Tie at idle** (Compositor fewer active-transition timer arms) |
| Visual Parity (13 scenarios, 125% DPI) | Reference | Mean RGB MAE `4.752/255` (`1.863%`), 13/13 dims match | **Parity achieved** (D2D offscreen fallback in sandbox) |
| 20–30 Widget Scalability | Declarative `.slint` + shared Rust core (`widget_runtime_scales_to_3_10_20_and_50_widgets` PASS) | Manual `ElementId` + layer pool + surface cache + reveal channel per widget | **Slint** (significantly lower maintenance & bug surface) |
| GPU Driver / Device-Loss Risk | None (CPU software renderer) | Mitigated via `rebuild()` + verified `WM_TIMER` backoff recovery (`recover_via_production_event_loop` PASS) | **Slint** (zero GPU fault surface) |

## 4. Explicit Unverified / `N/A` Items
- Live WGC displayed motion recording (`--record-native`) and live WGC visual capture (`GOGO_VISIBLE_SNAPSHOTS=1`): blocked in sandbox (`E_ACCESSDENIED 0x80070005`).
- Cross-process `SendInput`/`SetCursorPos` click injection (`receiver.exe`): blocked by UIPI in sandbox (`WindowFromPoint` verified).
- Direct GPU utilization %, battery discharge (mW), hardware scanout FPS, and 4–8 GB physical laptop 15-min soak: `N/A`.
