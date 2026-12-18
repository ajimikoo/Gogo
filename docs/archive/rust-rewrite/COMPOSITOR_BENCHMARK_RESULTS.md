# Compositor Benchmark Results (Sprint R04.2)

## R04.3A update

Use [the sprint report](SPRINT_R04_3A_REPORT.md) and [latency investigation](COMPOSITOR_LATENCY_INVESTIGATION.md) for current results. Only matched mandatory events contribute latency. Whole-process CPU and elapsed time are recorded separately from per-frame application work. The previous benchmark retained optional events and did not drain Windows messages. Its CPU-labelled frame timings are application wall time. The original numbers below remain historical.

- **Environment**: AMD Ryzen 5 7430U (12 logical CPUs), Windows Build `26300.10251`, `99.998 Hz` display (`10.000 ms` period via `DwmGetCompositionTimingInfo`), `100%` DPI (`1.00`).
- **Executables**:
  - C++ Baseline: `759,808 B` (`SHA256=55957AA684277563DBA2F2000631A308E5F987C877ECBC3B09BA6AFB1B703631`)
  - Rust (`slint`, `native`, `compositor`): `6,307,840 B` (`SHA256=3B5427E3DAE1DA67C6C71E62133A20F00E0C21B79549F9580E8B7AFED4D48F78`)
- **Methodology**: 3 counterbalanced batches (`S,C`, `C,S`, `S,C`), `30` runs × `16` scenarios = `480` transitions/batch (`1,440` pooled/renderer).

## Pooled 3-Batch Results (`1,440/1,440` valid each, `0` invalid)

| Metric | Slint R04.2 | Compositor R04.1 (ref) | Compositor R04.2 | R04.2 vs Slint |
| --- | ---: | ---: | ---: | --- |
| Submissions / tx | `21.38` | `1.06` | **`1.12`** | **-94.8%** |
| Frame CPU mean (`ms`) | `0.567` | `0.126` | **`0.320`** | **-43.6%** |
| Frame CPU P50 (`ms`) | `0.557` | `0.000` | **`0.000`** | — |
| Frame CPU P95 (`ms`) | `1.044` | `0.028` | **`0.484`** | **-53.6%** |
| Frame CPU P99 (`ms`) | `1.300` | `3.482` | `9.180` | +7.88 ms |
| Frame CPU max (`ms`) | **`3.295`** | `6.064` | `23.525` | +20.23 ms |
| Total CPU / tx mean (`ms`) | `12.326` | `2.750` | **`6.953`** | **-43.6%** |
| Total CPU / tx P95 (`ms`) | `30.867` | `6.233` | **`16.907`** | **-45.2%** |
| Music tx CPU mean (`ms`) | `15.735` | `3.021` | **`8.603`** | **-45.3%** |
| Music tx CPU P95 (`ms`) | `31.593` | `6.289` | **`17.387`** | **-45.0%** |
| First-Submit P50 (`ms`) | **`0.393`** | `2.811` | `5.839` | 14.9x slower |
| First-Submit P95 (`ms`) | **`1.163`** | `4.271` | `12.350` | 10.6x slower |
| First-Submit max (`ms`) | **`2.515`** | `5.993` | `23.539` | 9.4x slower |

## Compositor Internal Counters (Batch 1, `480` tx)

| Counter | R04.1 | R04.2 | Change |
| --- | ---: | ---: | --- |
| `shell_raster_ops` | `0` | `0` | = |
| `geometry_recreations` | `0` | `0` | = |
| `rebuilds` | `0` | `0` | = |
| `d2d_begin_draw_calls` | `4,560` | **`125`** | **-97.3%** |
| `surface_creations` | `4,260` | **`125`** | **-97.1%** |
| `surface_reuses` | `300` | **`1,777`** | **+492%** |
| `set_window_rgn_calls` | `721` | **`62`** | **-91.4%** |
| `animation_creations` | `12,213` | `25,378` | +108% |
| `layer_pool_reuses` | N/A | **`9,394`** | new |
| `layer_creations` | N/A | **`55`** | new |
| `region_clip_prevented` | N/A | **`869`** | new |
| `reversal_retargets` | N/A | **`2,246`** | new |

## Idle Resource Probe (5 s dwell, `--no-sim`)

| Renderer | WS (MiB) | Private Commit (MiB) | Handles | Threads | CPU (s) |
| --- | ---: | ---: | ---: | ---: | ---: |
| C++ Baseline | `41.18` | `20.50` | `389` | `27` | `0.2656` |
| **Rust Slint** | **`21.13`** | **`4.18`** | **`289`** | **`15`** | **`0.0938`** |
| Rust Native R04 | `32.04` | `12.50` | `356` | `17` | `0.2031` |
| Rust Compositor R04.2 | `31.82` | `12.01` | `357` | `18` | **`0.0938`** |

## `--perf-audit` Memory Footprint

| Renderer | WS (MiB) | Private WS (MiB) | Private Commit (MiB) |
| --- | ---: | ---: | ---: |
| Rust Slint | `18.27` | **`2.84`** | **`3.55`** |
| Rust Compositor R04.1 (ref) | N/A | `8.79` | `17.26` |
| Rust Compositor R04.2 | `27.96` | `5.82` | `10.98` |

## Unavailable / Unmeasured Evidence (`N/A`)

- Live GPU utilization %, battery discharge (mW/hr), live DWM frame presentation FPS, and 4–8 GB low-end laptop soak testing are **`N/A`** in this environment.
