# GogoIsland — Compositor Benchmark Results (Sprint R04.1)

> **Environment**: AMD Ryzen 5 7430U (12 logical CPUs), Windows Build `26300.10251` (`26H2`), `99.997–99.999 Hz` display (`10.000 ms` period via `DwmGetCompositionTimingInfo`), `100%` DPI (`1.00`).  
> **Raw evidence**: `build/audit-r04-1/comparison/aggregated.json`, `build/audit-r04-1/compositor/compositor_proof.txt`, `build/audit-r04-1/reliability/idle_probe_4way.json`.

## 1. Three-Batch Counterbalanced Motion Benchmark (`1,440` valid transitions / renderer, `0` invalid)

Orders: Batch 1 (`slint → native → compositor`), Batch 2 (`native → compositor → slint`), Batch 3 (`compositor → slint → native`). 30 runs × 16 scenarios × 3 batches (`31,320` frame samples per backend).

| Metric | Rust Slint (R04) | Rust Native (R04) | Rust Compositor (R04.1) |
|---|---:|---:|---:|
| Valid / Invalid Transitions | `1,440 / 0` | `1,440 / 0` | `1,440 / 0` |
| Submissions / Transition | `21.38` | `17.00` | **`1.06`** (-95.0% vs Slint) |
| Frame CPU Mean (ms) | `0.582` | `0.730` | **`0.126`** |
| Frame CPU P50 / P95 / P99 (ms) | `0.573 / 1.082 / 1.343` | `0.552 / 1.890 / 3.059` | **`0.000 / 0.028 / 3.482`** |
| Frame CPU Max Spike (ms) | **`3.602`** | `162.156` | `6.064` (-96.3% vs Native) |
| **Total CPU / All Transitions Mean (ms)** | `12.655` | `15.882` | **`2.750`** (4.60× lower vs Slint) |
| **Total CPU / Music Transitions Mean (ms)** | `16.175` | `18.418` | **`3.021`** (5.35× lower vs Slint, 6.10× lower vs Native) |
| **Total CPU / Music Transitions P95 (ms)** | `33.356` | `29.748` | **`6.289`** |
| Input-to-First-Submit P50 / P95 (ms) | **`0.398 / 1.145`** | `1.519 / 3.334` | `2.811 / 4.271` |
| Input-to-First-Submit Max (ms) | **`2.694`** | `7.275` | `5.993` |

> **Parity disclosure**: On `M07_music_to_device`, `M08_music_to_focus`, and `M09_mode_grid_open_close`, Compositor R04.1 renders minimal fallback text/bars rather than full widget layouts. Therefore, the **9-scenario Music/Morph subset** (`M01–M06, M10–M12`) is the primary apples-to-apples comparison.

## 2. Per-Scenario Total CPU per Completed Transition (Mean, ms)

| Scenario | Slint R04 | Native R04 | Compositor R04.1 | Parity |
|---|---:|---:|---:|---|
| `M01_idle_notch_to_expanded_music` | `31.169` | `26.843` | **`3.093`** | Full |
| `M02_expanded_music_to_compact` | `6.566` | `17.263` | **`2.703`** | Full |
| `M03_idle_capsule_to_expanded_music` | `30.672` | `25.677` | **`3.058`** | Full |
| `M04_compact_width_adjustment` | `5.633` | `14.248` | **`2.385`** | Full |
| `M05_music_to_lyrics` | `19.250` | `19.862` | **`2.973`** | Full |
| `M06_lyrics_to_music` | `14.073` | `13.803` | **`2.425`** | Full |
| `M10_rapid_hover_reversals` | `7.545` | `21.918` | **`6.031`** | Full |
| `M11_playback_update_during_animation` | `30.392` | `25.827` | **`4.254`** | Full |
| `M12_album_cover_replacement` | `0.275` | `0.323` | **`0.263`** | Full |
| `M07_music_to_device` | `12.298` | `16.909` | `2.993` | Fallback |
| `M08_music_to_focus` | `13.268` | `16.803` | `3.108` | Fallback |
| `M09_mode_grid_open_close` | `15.920` | `25.073` | `5.543` | Fallback |

## 3. Compositor Operation Counters (Batch 1, 480 Transitions)

From `build/audit-r04-1/comparison/batch1_compositor/compositor_stats.json`:

- `shell_raster_ops`: **`0`**
- `geometry_recreations`: **`0`**
- `rebuilds`: **`0`**
- `set_window_pos_calls`: **`0`**
- `set_window_rgn_calls`: `721` (boundary-only, ~1.5 per transition including interrupted/reversal scenarios)
- `app_render_calls`: `871`
- `layer_sync_calls`: `871`
- `d2d_begin_draw_calls`: `4,560` (text/glyph/cover surface uploads on state creation/change — zero shell draws)
- `surface_reuses`: `300`
- `animation_creations`: `12,213`

## 4. Resource, Timer & Idle Comparison (4-Way)

| Metric | C++ (`a9818f1`) | Rust Slint (R04) | Rust Native (R04) | Rust Compositor (R04.1) |
|---|---:|---:|---:|---:|
| Executable Size | **`759,808 B`** | `6,256,640 B` | `6,256,640 B` | `6,256,640 B` |
| Idle Working Set (3s probe) | `46.04 MiB` | **`22.39 MiB`** | `35.45 MiB` | `34.97 MiB` |
| Idle Private Commit (3s probe) | `22.43 MiB` | **`4.25 MiB`** | `14.65 MiB` | `13.81 MiB` |
| Idle Handles / Threads | `378 / 27` | **`281 / 15`** | `365 / 28` | `352 / 17` |
| `--perf-audit` Private WS / Commit | N/A | **`2.80 / 3.50 MiB`** | `15.09 / 24.29 MiB` | `8.79 / 17.26 MiB` |
| `--idle-timer-test 5` Idle Deliveries | N/A | **`0 (PASS)`** | **`0 (PASS)`** | **`0 (PASS)`** |
| `--idle-timer-test 5` Total Arms / Deliveries | N/A | `117 / 57` | `119 / 59` | **`22 / 13`** (-81.2% / -77.2%) |
| Displayed FPS / GPU % / Battery mW | `N/A` | `N/A` | `N/A` | `N/A` |

## 5. Unavailable / Blocked Evidence

- `Windows.Graphics.Capture` screenshots for Native and Compositor returned `0x80070005 (E_ACCESSDENIED)` (`overlay capture surface is empty`) in this non-interactive session. No screenshots were fabricated.
- Real displayed FPS, GPU utilization %, and battery draw (mW) remain `N/A` and require interactive hardware verification.
