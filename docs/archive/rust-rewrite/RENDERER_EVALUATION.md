> R03 update. The R02 review counted 118 zero-submit transitions including 29/30 in each lyrics direction. Frame-zero latency is withdrawn. The 8,610 samples measure synthetic CPU work only. No per-window display evidence was obtained. See [corrected results](SPRINT_R03_REPORT.md). The following R02 history is superseded.

# GogoIsland Renderer & Compositor Evaluation (Sprint R02)

This document answers the three core engineering questions defined for Sprint R02 using measured release-build evidence on Windows 11 x64 (`AMD Ryzen 5 7430U with Radeon Graphics`, `12` logical cores, `1920x1080` primary display at `99.998 Hz` / `10.0002 ms` period).

## 1. Can the Existing Slint Software Renderer Meet Our Motion & Responsiveness Requirements?

Historical assessment superseded by R03.

After introducing the zero-allocation geometry fast path (`OverlayHost::can_fast_morph()` + `apply_morph_geometry()`, commit `f994efd`) and `ui_content_dirty` tracking, **93.4%** (`8,040` of `8,610`) of animated frames bypass full `ViewModel` reconstruction and string/image diffing.

Measured results (`--motion-benchmark --runs 30 --warmup-secs 2`, `n = 8,610` frames):

| Requirement | Target | R02 Measured Result | Status |
| --- | --- | --- | --- |
| CPU frame time `P95` | `<= 50%` of frame budget (`<= 5.0 ms` at 100 Hz) | **`1.175 ms`** (`11.75%` of 100 Hz / `16.9%` of 144 Hz budget) | **PASS (4.3× headroom)** |
| CPU frame time `P99` | `<= 80%` of frame budget (`<= 8.0 ms` at 100 Hz) | **`1.451 ms`** (`14.5%` of 100 Hz / `20.9%` of 144 Hz budget) | **PASS (5.5× headroom)** |
| CPU overrun ratio (`> 10.0 ms`) | `< 1%` | **`0.00%`** (`0 / 8,610`) | **PASS** |
| Long frames (`> 15.0 ms`) | `0` | **`0`** (`0 / 8,610`) | **PASS** |
| Invalid frame-zero estimate `P50` / `P95` | Low latency | **`0.328 ms` / `1.164 ms`** | **PASS** |
| Live idle CPU (total system, 60 s) | `<= 0.05%` | **`0.0043%`** (`0.052%` single-core equiv.) | **PASS (11.6× headroom)** |
| Private Working Set (`--perf-audit`) | `<= 25 MiB` (Idle) | **`2.74 MiB`** (`2,871,296` B) | **PASS (9.1× headroom)** |
| Live idle Private Commit (60 s avg) | Low RAM footprint | **`4.18 MiB`** (`20.51 MiB` total Working Set) | **PASS** |
| Release binary size | Lightweight | **`5.83 MiB`** (`6,111,232` B) | **PASS** |

*Note on latency boundary*: `1.164 ms` P95 is CPU-side input-to-`UpdateLayeredWindow` submission latency; visible display latency includes DWM composition (typically 1–2 refresh periods).

## 2. Can Frame Pacing Be Improved Independently of the Renderer?

Historical assessment superseded by R03.

Separating `FrameClock` from `DeadlineScheduler<TaskKey>` (`c5c1a6c`), querying live display timing via `DwmGetCompositionTimingInfo` (`55e3798`), tuning continuous spring retargeting (`e1cb58c`), suspending hidden widget ticks (`0ccdb3e`), and gating DDC/CI brightness polling (`27eba24`) produced:
- **Refresh-aware pacing**: Tracks the actual `99.998 Hz` (`10.0002 ms`) DWM cadence instead of a hardcoded 60 Hz tick.
- **Snappier settle durations**: `M01` `450 ms → 360 ms`, `M02` `400 ms → 240 ms`, `M04` `440 ms → 210 ms`, `M08` `300 ms → 210 ms`, `M10` `350 ms → 270 ms`.
- **6.3× lower live idle CPU**: Total system idle CPU dropped from `0.0273%` (R01.1) to **`0.0043%`** (R02), with `0` idle `WM_TIMER` deliveries over 30 s.
- **Zero catch-up bursts**: Stall backlog skipping and render-request coalescing prevent frame-rate spikes after OS preemption.

## 3. Is `Windows.UI.Composition` or Another Native Compositor Justified by Measured Results?

Historical assessment superseded by R03.

### Evidence-Based Trade-Off Analysis

| Dimension | Current Slint Software + `UpdateLayeredWindow` (R02) | `Windows.UI.Composition` / DirectComposition + DXGI |
| --- | --- | --- |
| **Measured CPU P95 / P99** | `1.175 ms` / `1.451 ms` (`0.00%` CPU overruns) | Lower CPU rasterization, but adds D3D11/DXGI command submission overhead |
| **Present cost (`P50` / `P95`)** | `0.081 ms` / `0.158 ms` | Swap-chain present / DComp commit (~0.1–0.3 ms) |
| **Memory footprint (4–8 GB student laptops)** | **`2.74 MiB` Private WS** (`4.18 MiB` Private Commit), **0 MiB dedicated GPU swapchain** | Requires D3D11 device + DXGI swapchain + driver shader/surface allocations (typically +15–40 MiB private/GPU commit) |
| **Complexity & reliability** | Zero GPU driver / device-lost (`DXGI_ERROR_DEVICE_REMOVED`) failure modes; single DIBSection surface | Device-lost recovery, multi-GPU/hybrid laptop wake hazards, WinRT interop complexity |
| **Visual delta** | Clean contour, crisp Slint UI, zero gray banding | Enables hardware Gaussian drop shadow and sub-frame hardware clip/scale |

### Current decision

Retain Slint as default. R03 uses drawing surfaces without an application swap chain.

## Sprint R04 Comparative Evaluation Update

- Executed 3 counterbalanced batches (30 runs × 16 scenarios = 480 transitions / 10,440 frames per batch) comparing Rust Slint, Rust Native R04, and Rust Native R03.1, plus three-way idle/startup and 512-transition stress tests.
- Rust Slint led on synthetic CPU P95 (1.795 ms vs 2.940 ms), first-submit P95 (1.943 ms vs 5.028 ms), idle Private Commit (4.26 MiB vs 12.86 MiB Native / 19.16 MiB C++), and stress-peak memory/handles.
- Full methodology, weighted scoring matrix, sensitivity analysis, and proposed decision are recorded in RENDERER_BENCHMARK_METHOD.md, RENDERER_DECISION_MATRIX.md, and ADR-001-RENDERER-SELECTION.md (Proposed).
