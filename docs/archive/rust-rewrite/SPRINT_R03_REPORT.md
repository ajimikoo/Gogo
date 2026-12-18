# Sprint R03 report

Native is available for evaluation. Slint remains the default. Do not choose a winner or proceed to R04 until the remaining interaction and timing gaps are resolved.

## Reproduction

See [backend instructions and diagram](RENDERER_BACKENDS.md), [visual tree](NATIVE_RENDERER.md), [lifetime](NATIVE_RESOURCE_LIFETIME.md) and [scheduling](FRAME_PACING.md). Source commit 1f69994 on feat/rust-rewrite. Graphify indexed main 68da5d3. GitHub reported conflicts despite a successful local merge-tree and two merge bases. No merge was attempted.

Windows 11 Pro, Ryzen 5 7430U, integrated Radeon, 12 logical processors, 1920 × 1080, 125% DPI, standard UI scale, approximately 60 Hz. The previous app stayed running. Audit children used simulated data without production services. No system display or power changes.

## Synthetic transitions

Fresh state, settled geometry and known media, grid, timer and lyrics conditions precede each trigger. The recorder checks outcomes and intermediate submissions for resizing, preserves raw invalid attempts, excludes invalid attempts from distributions and leaves missing latency blank. R02 had 118 transitions without submissions. Each lyrics direction now submitted on all 30 repetitions.

| Release measurement | Slint | Native |
|---|---:|---:|
| Valid / attempted | 480 / 480 | 480 / 480 |
| Required / without submission | 420 / 60 | 420 / 60 |
| CPU step P50 / P95 / P99 ms, n=6540 | 0.699 / 1.440 / 1.759 | 0.458 / 1.607 / 3.998 |
| First submit P50 / P95 / P99 ms, n=420 | 0.472 / 1.435 / 1.876 | 1.953 / 5.071 / 6.698 |
| Updates / CPU overruns | 6360 / 1 | 5220 / 0 |
| Executable bytes | 6167552 | 6167552 |

M14 verifies timer completion and M16 verifies idle. Both legitimately submitted zero updates. Native counts successful HWND or visual updates. Native raster time includes property changes and its separate zero present field is unavailable. Synthetic steps drive the region directly and omit production keyframe setup. Expansion and collapse convergence were 374 and 238 synthetic ms. Scheduling lateness, actual completion, GPU execution and displayed misses remain unknown. No usable displayed counter. Native median CPU cost was lower while its tail and first update were slower.

## One 60-second observation per scene

| Submissions | Slint | Native |
|---|---:|---:|
| Idle | 0 | 0 |
| Compact | 164 | 31 |
| Expanded | 60 | 60 |
| Lyrics | 60 | 60 |
| Background stopwatch | 0 | 0 |
| Grid with stopwatch | 1 | 2 |

Compact observations varied across runs and allow pointer input. Exclude them from comparative conclusions. Idle scheduler wakes were zero. Between the first and last samples process CPU time stayed at 31.25 and 93.75 ms respectively, below counter resolution for a rate estimate. Thread counts went from 5 to 5 and 7 to 12. End idle working set / private working set / private commit in MiB were 18.24 / 2.87 / 3.49 and 30.61 / 6.32 / 11.86. Both converted two artwork fixtures. These observations cannot establish battery life, leak freedom or full-service idle CPU.

## Evidence and validation

Local build/audit-r03 contains slint and native CSV/JSON reports, performance CSVs, screenshots, intermediate PNGs and the motion-final window-only recording. Nominal 25/50/75 captures sample fixed times. The recording uses readback outside the timed benchmark. The reversal fix removed the observed rectangular fill, but some early frames are nearly empty. Hardware input verification used WindowFromPoint and messages posted to the selected child. Physical input, mixed monitors, real media and settings interactions need broader validation.

From rust, cargo fmt --all -- --check, cargo check --locked, cargo clippy --all-targets --locked -- -D warnings, cargo test --locked and cargo build --release --locked passed. 137 passed and one hardware test was separately executed and passed. Explicit backend click tests, snapshots, perf audits and 30-run benchmarks passed. The C++ package build, two CTests and click test passed. Original executable hash verified.

Outstanding work includes true cold/warm startup and first usable timing, allocation and GPU traces, high refresh hardware, fault injection, continuous content choreography and finer parity. The current ready_ms starts after app construction. CI status is tracked on [PR 24](https://github.com/ajimikoo/GogoIsland/pull/24).
