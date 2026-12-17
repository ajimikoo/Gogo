# GogoIsland Rust Performance Report (Sprint R01.1)

Measured on Windows 11 x64 (`12` logical cores), Release profile (`opt-level = "z"`, `lto = true`, `codegen-units = 1`, `strip = true`).

## 1. Before (R01) vs. After (R01.1) Summary

| Metric | Rust R01 (Before) | Rust R01.1 (After) | Delta / Notes |
| --- | --- | --- | --- |
| Release binary size (`GogoIsland.exe`) | `6,050,816` B (`5.77 MiB`) | `6,064,640` B (`5.78 MiB`) | `+13.8 KiB` (`+0.23%`) |
| Live idle CPU — total system (~60 s) | `0.1084%` (`61.25 s`) | **`0.0273%`** (`61.98 s`) | **`-74.8%` (4.0× lower)** |
| Live idle CPU — single-core equiv. (~60 s) | `1.3011%` | **`0.3277%`** | **`-74.8%` (4.0× lower)** |
| Live idle Working Set (avg / max) | `22.77 MiB` avg | **`21.15 MiB` avg / `21.93 MiB` max** | `-1.62 MiB` |
| Live idle Private Commit (`PrivateMemorySize64`) | `5.07 MiB` avg | **`4.30 MiB` avg** | `-0.77 MiB` |
| Native Private Working Set (`--perf-audit`, `K32QueryWorkingSet`) | *Not measured separately* | **`2.63 MiB`** (`2,756,608` B) | Separated from `WorkingSet` (`16.89 MiB`) & `PrivateCommit` (`3.24 MiB`) |
| Live idle threads (avg / max) | `14.9 avg / 15 max` | `14.6 avg / 15 max` | Stable, zero thread leaks |
| Static idle extra renders (`100` calls) | `0` | **`0`** | Clean `ReusedBuffer` dirty-region skip |
| Static idle extra presents (`100` calls) | `0` | **`0`** | Zero redundant `UpdateLayeredWindow` |
| Artwork cache (`--perf-audit`) | `2` conversions, `1` hit | `2` conversions, `1` hit | 4-entry LRU cache active |
| 20-cycle hover expand/collapse (`--perf-audit`) | *Not measured* | `39` renders, `39` presents | 1:1 deterministic presentation |
| 30 s real Win32 idle timer test (`--idle-timer-test 30`) | *Failed (timer leak)* | **`PASS`: `0` idle `WM_TIMER`, `0` empty, `0` renders, `0` presents** | `169` arms, `3` cancels, `83` active deliveries |

## 2. Native Memory Instrumentation (`win_util::query_process_memory_metrics`)

R01.1 separates the three distinct Windows memory metrics directly via Win32 `kernel32`/`PSAPI` without relying on PDH counters:
1. **Total Working Set** (`PROCESS_MEMORY_COUNTERS_EX.WorkingSetSize` via `K32GetProcessMemoryInfo`): all resident pages (shared OS DLLs + private).
2. **Private Working Set** (`K32QueryWorkingSet` counting pages with `Shared == 0` multiplied by `dwPageSize`): resident pages owned exclusively by `GogoIsland.exe` (`2.63 MiB` in `--perf-audit`).
3. **Private Committed Memory** (`PROCESS_MEMORY_COUNTERS_EX.PrivateUsage`): private commit charge (`3.24 MiB` in `--perf-audit`, `4.30 MiB` avg in 60 s live idle with all WinRT/COM services active).

> Note: In the sandboxed PowerShell harness, external `\Process(GogoIsland)\Working Set - Private` PDH counters are denied by sandbox policy (`-1`), so Private Working Set is verified natively inside the process via `K32QueryWorkingSet` (`process_memory_metrics_distinguish_working_set_private_ws_and_commit` + `--perf-audit`).

## 3. Native Win32 Timer Verification (`--idle-timer-test 30`)

Root cause fixed in `50f0bb6`: `app/input.rs` previously cleared `native_timer_deadline = 0` inside `WM_TIMER` without calling `KillTimer`, causing Windows' recurring `SetTimer` to keep firing indefinitely when the scheduler emptied.

Measured Release output (`D:\GogoIsland\build\audit-r01-1\performance\idle_timer_30s.txt`):
```text
idle_timer_test=PASS observe_secs=30 idle_deliveries=0 idle_empty=0 idle_renders=0 idle_presents=0 total_arms=169 total_cancels=3 total_deliveries=83 total_empty=0
```

## 4. Known Constraints & Honest Boundaries

- **Presentation model**: Slint software renderer + `UpdateLayeredWindow` presents the full layered canvas on dirty frames; static frames skip `UpdateLayeredWindow` completely (`0` extra presents).
- **Timer granularity**: Win32 `SetTimer` provides ~15.6 ms system-tick resolution, not a 60/120 Hz vsync clock.
- **Process thread count (~14–15)**: Includes Windows OS WinRT/COM MTA/RPC threadpool threads spawned automatically by `Windows.Media.Control` (GSMTC) and WASAPI, not per-widget threads.
