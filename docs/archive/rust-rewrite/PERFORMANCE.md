> R03 update. The R02 review counted 118 zero-submit transitions including 29/30 in each lyrics direction. Frame-zero latency is withdrawn. The 8,610 samples measure synthetic CPU work only. No per-window display evidence was obtained. See [corrected results](SPRINT_R03_REPORT.md). The following R02 history is superseded.

# GogoIsland Rust Performance Report (Sprint R02)

Measured on Windows 11 x64 (`Microsoft Windows NT 10.0.26300.0`), `AMD Ryzen 5 7430U with Radeon Graphics` (`12` logical cores), primary display `\\.\DISPLAY2 1920x1080` at **`99.998 Hz`** (`period_ms = 10.0002 ms`, `dpi_scale = 1.00`, `DwmGetCompositionTimingInfo` active). Release profile: `opt-level = "z"`, `lto = true`, `codegen-units = 1`, `strip = true`.

## 1. Sprint Progression: R01 → R01.1 → R02

| Metric | Rust R01 | Rust R01.1 (Baseline) | Rust R02 (Optimized) | R01.1 → R02 Delta |
| --- | --- | --- | --- | --- |
| Release binary size (`GogoIsland.exe`) | `5.77 MiB` (`6,050,816` B) | `5.78 MiB` (`6,064,640` B) | **`5.83 MiB`** (`6,111,232` B) | `+45.5 KiB` (`+0.77%`) |
| Live idle CPU — total system (~60 s) | `0.1084%` (`61.25 s`) | `0.0273%` (`61.98 s`) | **`0.0043%`** (`60.11 s`) | **`-84.2%` (6.3× lower)** |
| Live idle CPU — single-core equiv. (~60 s) | `1.3011%` | `0.3277%` | **`0.052%`** (`cpu_delta = 0.0312 s`) | **`-84.1%` (6.3× lower)** |
| Live idle Working Set (avg, ~60 s) | `22.77 MiB` | `21.15 MiB` | **`20.51 MiB`** (`21,509,120` B) | `-0.64 MiB` |
| Live idle Private Commit (avg, ~60 s) | `5.07 MiB` | `4.30 MiB` | **`4.18 MiB`** (`4,378,283` B) | `-0.12 MiB` |
| Native Private Working Set (`--perf-audit`) | *Not separated* | `2.63 MiB` (`2,756,608` B) | **`2.74 MiB`** (`2,871,296` B) | `+0.11 MiB` (well below `25 MiB` budget) |
| Live idle threads (max, ~60 s) | `15` | `15` | `16` | Stable (includes WinRT/COM MTA/RPC pool) |
| Static idle extra renders (`100` calls) | `0` | `0` | **`0`** | Clean `ReusedBuffer` dirty-region skip |
| Static idle extra presents (`100` calls) | `0` | `0` | **`0`** | Zero redundant `UpdateLayeredWindow` |
| 30 s Win32 idle timer test (`--idle-timer-test 30`) | *Failed* | `PASS` (`0` idle deliveries) | **`PASS`** (`0` idle deliveries, `0` empty, `0` renders, `0` presents) | `119` arms, `3` cancels, `60` active deliveries |

## 2. Motion Benchmark: R01.1 Baseline vs. R02 Optimized (`--motion-benchmark --runs 30 --warmup-secs 2`)

Both builds were measured on the same machine and active `99.998 Hz` (`10.0002 ms` frame budget) display across all 16 scripted scenarios (`M01`–`M16`).

### Overall Frame Budget Summary

| Metric | R01.1 Baseline (`n = 11,869`) | R02 Optimized (`n = 8,610`) | Delta | Target |
| --- | --- | --- | --- | --- |
| Fast-morph frames | `0` (`0.0%`) | **`8,040` (`93.4%`)** | Zero-alloc morph path | — |
| CPU frame time `P50` | `0.682 ms` | **`0.548 ms`** | **`-19.6%`** | — |
| CPU frame time `P90` | `1.260 ms` | **`1.011 ms`** | **`-19.8%`** | — |
| CPU frame time `P95` | `1.418 ms` (14.2% of 10 ms) | **`1.175 ms`** (**11.75%** of 10 ms / **16.9%** of 144 Hz) | **`-17.1%`** | `<= 50%` budget |
| CPU frame time `P99` | `1.608 ms` | **`1.451 ms`** (14.5% of 10 ms) | **`-9.8%`** | `<= 80%` budget |
| CPU frame time `mean` | `0.706 ms` | **`0.581 ms`** | **`-17.7%`** | — |
| CPU frame time `max` | `3.254 ms` | `6.536 ms` | Single OS preemption spike (still `< 10 ms`) | — |
| Raster time `P50` / `P95` / `P99` | `0.563` / `1.245` / `1.400 ms` | **`0.461`** / **`1.013`** / **`1.261 ms`** | `-18.1%` / `-18.6%` / `-9.9%` | — |
| Present (`UpdateLayeredWindow`) `P50` / `P95` / `P99` | `0.089` / `0.157` / `0.207 ms` | **`0.081`** / **`0.158`** / **`0.221 ms`** | Flat (`~0.08–0.16 ms`) | — |
| Invalid frame-zero estimate `P50` / `P95` / `P99` | `0.389` / `1.348` / `1.559 ms` | **`0.328`** / **`1.164`** / **`1.448 ms`** | `-15.7%` / `-13.6%` / `-7.1%` | — |
| CPU overruns (`> 10.0 ms`) | `0` (`0.00%`) | **`0` (`0.00%`)** | Pass | `< 1%` |
| Long frames (`> 15.0 ms`) | `0` (`0.00%`) | **`0` (`0.00%`)** | Pass | `0%` |

### Per-Scenario R02 Highlights (`build/audit-r02/optimized-slint/motion-benchmark/summary.txt`)

| Scenario | Frames | Fast Morph | `cpu_p50` | `cpu_p95` | `cpu_p99` | `dur_p50` (R01.1 → R02) |
| --- | --- | --- | --- | --- | --- | --- |
| `M01_idle_notch_to_expanded_music` | `1,110` | `1,080` | `0.780 ms` | `1.205 ms` | `1.462 ms` | `450.0` → **`360.0 ms`** |
| `M02_expanded_music_to_compact` | `750` | `720` | `0.283 ms` | `0.484 ms` | — | `400.0` → **`240.0 ms`** |
| `M03_idle_capsule_to_expanded_music` | `1,110` | `1,080` | `0.750 ms` | `1.232 ms` | — | `450.0` → **`360.0 ms`** |
| `M04_compact_width_adjustment` | `660` | `630` | `0.280 ms` | `0.439 ms` | — | `440.0` → **`210.0 ms`** |
| `M05_music_to_lyrics` | `80` (`22` pres) | — | — | `1.107 ms` | — | Instant switch |
| `M06_lyrics_to_music` | `80` (`22` pres) | — | — | `0.759 ms` | — | Instant switch |
| `M07_music_to_device` | `80` (`51` pres) | — | — | `0.991 ms` | — | Instant switch |
| `M08_music_to_focus` | `660` | `630` | — | `0.943 ms` | — | `300.0` → **`210.0 ms`** |
| `M09_mode_grid_open_close` | `690` (`660` pres) | — | — | `0.915 ms` | — | `220.0 ms` |
| `M10_rapid_hover_reversals` | `840` | `780` | `0.259 ms` | `0.531 ms` | — | `350.0` → **`270.0 ms`** |
| `M11_playback_update_during_animation` | `1,080` | `1,020` | — | `1.450 ms` | `1.667 ms` | `350.0 ms` (was `1.640 ms` P95) |
| `M12_album_cover_replacement` | `60` (`30` pres) | — | — | `0.638 ms` | — | Cached LRU swap |
| `M13_stopwatch_behind_mode_grid` | `570` | `540` | — | `0.930 ms` | — | `180.0 ms` (visual tick suspended) |
| `M14_background_timer_completion` | `60` (`0` pres) | — | — | `0.079 ms` | — | Background trigger preserved |
| `M15_volume_hud_interruption` | `720` | `690` | — | `0.379 ms` | — | `230.0 ms` |
| `M16_idle_after_repeated_cycles` | `60` (`0` pres) | — | — | `0.020 ms` | — | `0` presents, `0` leaked timers |

## 3. Audit Artifacts (`D:\GogoIsland\build\audit-r02\`)

- **Perf Audit (`performance/perf_audit_r02.txt`)**:
  - `static_extra_renders=0`, `static_extra_presents=0`, `artwork_conversions=2`, `artwork_cache_hits=1`, `hover_20_cycles_renders=39`, `hover_20_cycles_presents=39`, `total_render_requests=45`, `total_actual_renders=45`, `total_present_calls=45`
  - `working_set_bytes=18292736` (`17.45 MiB`), `private_working_set_bytes=2871296` (`2.74 MiB`), `private_commit_bytes=3567616` (`3.40 MiB`)
- **30 s Idle Timer Test (`performance/idle_timer_30s.txt`)**:
  - `idle_timer_test=PASS observe_secs=30 idle_deliveries=0 idle_empty=0 idle_renders=0 idle_presents=0 total_arms=119 total_cancels=3 total_deliveries=60 total_empty=0`
- **60 s Live Idle Test (`performance/live_idle_60s.txt`)**:
  - `live_idle_60s_elapsed_s=60.11`, `cpu_delta_s=0.0312`, `cores=12`, `cpu_total_pct=0.0043`, `cpu_1core_pct=0.052`, `working_set_avg_mib=20.51`, `private_commit_avg_mib=4.18`, `threads_max=16`

## 4. Honest Measurement Boundaries

- R02 frame-zero latency estimates are withdrawn.
- **Display refresh rate**: Physical measurements were taken on a `99.998 Hz` panel (`10.0002 ms` period). Projections for `144 Hz` (`6.94 ms` period, where `1.175 ms` P95 is `16.9%` of budget) are arithmetic budget ratios, not physical 144 Hz panel captures.
- **Win32 `SetTimer` pacing**: `FrameClock` aligns logical frame deadlines to the queried display refresh period, while Win32 `SetTimer` wakeups remain subject to OS timer coalescing (~1–15.6 ms depending on system timer resolution). GogoIsland intentionally avoids permanent `timeBeginPeriod(1)`, busy-waiting, `Sleep(1)`, and UI-thread `DwmFlush` to protect student laptop battery life.

## Sprint R04 Three-Way Performance & Memory Update

- **Idle & Startup**: C++ (587.6 ms startup, 45.80 MiB WS, 19.16 MiB Private Commit), Rust Slint (152.3 ms startup, 21.19 MiB WS, 4.26 MiB Private Commit), Rust Native R04 (158.9 ms startup, 32.08 MiB WS, 12.86 MiB Private Commit). All three measured  .00 ms CPU over 10s idle; both Rust renderers passed --idle-timer-test 30 with   idle deliveries.
- **Native R04 vs R03.1 Delta**: First-submit P95 improved -19.1% (6.212 ms -> 5.028 ms) and P99 improved -24.5% (8.000 ms -> 6.044 ms); egion_apply (43.4%) and shell_paint (39.2%) remain structural Windows costs.
- **512-Transition Stress**: Slint 7.83 MiB peak commit / 173 handles vs Native 136.79 MiB peak commit / 3,597 peak handles. GPU % and battery mW are N/A.
