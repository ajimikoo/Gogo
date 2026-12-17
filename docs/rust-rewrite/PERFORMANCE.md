# GogoIsland Rust Performance Baseline (Sprint R01)

## 1. Environment & Methodology

- **Machine**: Windows 11 workstation (12 logical CPU cores), branch `feat/rust-rewrite`, Release profile (`cargo build --release --locked`).
- **Binary**: `D:\GogoIsland\rust\target\release\GogoIsland.exe`.
- **Static Render & Cache Audit**: Run via `GogoIsland.exe --perf-audit D:\GogoIsland\build\audit-r01\reports\perf_audit_metrics.txt` (deterministic UI state sequence with `GOGOISLAND_METRICS=1`).
- **Runtime Idle & Compact Sampling**: Launched Release binary directly via PowerShell `Start-Process` with `GOGOISLAND_METRICS=1`. Warmup 8 s (Normal Idle) / 6 s (Simulated Compact), followed by 5-second interval sampling of `TotalProcessorTime`, `WorkingSet64`, `PrivateMemorySize64` (Private Bytes / commit), and OS `Threads.Count`.
- **Measurement Caveat**: `Get-CimInstance Win32_PerfRawData_PerfProc_Process` (`WorkingSetPrivate`) returned `Access to a CIM resource was not available` inside the sandboxed PowerShell session. Therefore, exact `WorkingSet64` (Total Working Set) and `PrivateMemorySize64` (Private Commit Bytes) are reported below; `Private Working Set` is bounded above by `min(WorkingSet64, PrivateMemorySize64)` when not paged out, so `PrivateMemorySize64` provides a tight conservative reference alongside `WorkingSet64`.

## 2. Measured Results vs. Targets

| Metric | Target | Measured (Release) | Status / Notes |
| --- | --- | --- | --- |
| **Executable Size** | ≤ 10 MB | **5.77 MiB** (6,050,816 B / 6.05 MB) | **PASS** |
| **Static Idle Extra Renders** (`--perf-audit`) | `0` | **`0`** (`static_extra_renders=0`) | **PASS** |
| **Static Idle Extra Presents** (`--perf-audit`) | `0` | **`0`** (`static_extra_presents=0`) | **PASS** |
| **Artwork Cache Behavior** (`--perf-audit`) | Reused on repeat | `artwork_conversions=2`, `artwork_cache_hits=1` (4-entry LRU) | **PASS** |
| **Idle CPU (Normal, 61.25 s after 8 s warmup)** | ≤ 0.10% | **0.1084%** total system (1.3011% of 1 core; `0.7969 s` CPU delta) | **MARGINAL (+0.0084%)** — see §3 |
| **Compact Music CPU (`--simulate`, 20.04 s after 6 s warmup)** | Low | **0.0130%** total system (0.1559% of 1 core; `0.0312 s` CPU delta) | **PASS** |
| **Idle Memory (Normal, 61.25 s avg)** | ≤ 25 MB Private WS | **5.07 MB** Private Bytes / **22.77 MB** Total Working Set | **PASS** (even Total WS < 25 MB) |
| **Compact Music Memory (`--simulate`, 20 s avg)** | ≤ 35 MB Private WS | **4.13 MB** Private Bytes / **21.33 MB** Total Working Set | **PASS** |
| **Expanded / Timer Background Memory** | ≤ 50 MB Private WS | Not separately sampled via interactive UI automation in R01 | **UNVERIFIED** (deferred to R02 harness) |
| **OS Thread Count (Process total)** | Minimize | **14.9 avg / 15 max** (3 app workers: GSMTC, Device, Lyrics; ~11–12 OS WinRT/COM/RPC threadpool threads) | **OBSERVED** — see §3 |

Raw audit outputs are archived in:
- `D:\GogoIsland\build\audit-r01\reports\perf_audit_metrics.txt`
- `D:\GogoIsland\build\audit-r01\reports\perf_baseline_release.txt`

## 3. Analysis of Findings

1. **Zero Static Redraw Confirmed**: In `--perf-audit`, 5 distinct state transitions triggered 5 renders and 5 presents, while repeated static ticks produced `0` extra renders and `0` extra presents (`ReusedBuffer` + `UiState` diffing).
2. **Normal Idle CPU (0.1084%) vs. Simulated Compact (0.0130%)**: The ~8× difference between Normal Idle (`0.1084%`) and `--simulate` (`0.0130%`) isolates CPU activity to the live Windows platform bridges (WinRT GSMTC session polling/COM callbacks and/or DDC/CI monitor brightness queries every 10 s when brightness is supported), not the UI renderer or `DeadlineScheduler`.
3. **Thread Count Breakdown**: GogoIsland itself spawns only 3 worker threads (`gsmtc`, `device`, `lyrics`) plus the UI thread. The remaining ~11 threads are Windows WinRT/COM MTA/RPC threadpool threads instantiated by `GlobalSystemMediaTransportControlsSessionManager` and `IMMDeviceEnumerator`.

## 4. Recommendations for Sprint R02

- Profile `platform/device.rs` (`query_brightness` DDC/CI `GetMonitorBrightness` cost) and `platform/gsmtc.rs` idle fallback interval to bring Normal Idle CPU reliably below **0.05%**.
- Add an automated `--bench-states` mode to sample `WorkingSetPrivate` (via Win32 `GetProcessMemoryInfo` / `QueryWorkingSetEx` in-process, avoiding CIM permissions) across Idle, Compact, Expanded, and Timer Background states.
- Consider lazy-initializing the Lyrics worker thread only when lyrics are opened or enabled.
