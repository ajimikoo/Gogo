# R04.3A latency investigation

## Reproduction before refactoring

The independent R04.2 audit saw P50/P95 of 5.511/11.277 ms at 480 transitions and 10.664/22.463 at 1,024. At 100% and 100 Hz on this machine the archived executable reproduced the slope. Its default summary included 960 samples at 6.220/16.190 ms. Filtering to 896 required submissions gives 6.519/16.299. All values here measure application wall time.

The historical loop advances simulated time without draining window messages during the measured scenarios. Running the same scenario sequence with a non-blocking PeekMessage/DispatchMessage drain before fixtures and frames, without sleeping, changed required P50/P95 to 0.283/0.586 ms before optimizing animation definitions. Creation counts stayed almost constant (53,978 vs 53,975). Content animation submission fell from 8,384 to 224 ms. Independent control data also reproduced degradation with a one-second warmup.

The strongest explanation is deferred dispatcher work interacting with repeated WinRT animation calls. This experiment isolates the consequence of message processing, without identifying a particular private Windows queue, DWM stall, COM leak or GPU bottleneck. No synchronous DWM wait, scoped batch or completion handler was found in the transition submit path. R04.2 bound shell expressions once but created easing functions and many keyframes per synchronization. It retargeted layers whose destination had not changed. The real application pumps messages. Neither the historical regression nor the pumped result alone predicts pointer-to-photon latency.

## Profiles and workload

The evidence root is `build/audit-r04-3a`. Directories before, pumped, paced and settled are diagnostic runs of the old animation architecture. The root batch files and the release and verified subfolders are intermediate experiments. The `final/` folder also predates glyph corrections. Use `delivery/scale125/` for 30 runs and `delivery/` for 64 runs and controls. These series used 125% and 60 Hz. Earlier mixed-display 30-run data are excluded. Test binaries have separate renderer.txt selections.

| 64-run profile | Required P50 | P95 | P99 | Max | Mean work |
|---|---:|---:|---:|---:|---:|
| R04.2 accelerated, local | 6.519 | 16.299 | 17.785 | 20.417 | 9.144 |
| R04.2 drain enabled | 0.283 | 0.586 | 1.939 | 5.258 | 0.335 |
| R04.2 accelerated, 125% | 8.094 | 18.322 | 21.446 | 27.877 | 11.053 |
| R04.3A accelerated, three batches | 0.478 | 1.980 | 3.104 | 19.293 | 0.895 |
| Slint accelerated, three batches | 0.418 | 1.301 | 2.086 | 6.444 | 9.995 |

The final three 64-run compositor batches started 9,316, 9,318 and 9,316 animations respectively with zero measured factory calls after warmup. First batch totals include 181 surface creations and 5,224 reuses. No shell rasters or geometry rebuilds occurred. Earlier scene changes also changed the count of visual layers, so the timing delta cannot be assigned solely to template reuse.

| Runs | R04.2 local | R04.3A pooled | Slint pooled |
|---|---:|---:|---:|
| 01–10 | 4.923 | 0.739 | 0.543 |
| 11–20 | 5.624 | 0.614 | 0.544 |
| 21–30 | 7.974 | 0.690 | 0.541 |
| 31–40 | 9.181 | 0.714 | 0.707 |
| 41–50 | 11.705 | 0.861 | 0.641 |
| 51–60 | 13.208 | 0.907 | 0.604 |
| 61–64 | 15.083 | 1.014 | 0.652 |

These are mean required first submissions in ms. Unpumped progression persists. In batch one the ratio of content animation time to all dynamic starts rose from 40.0 to 90.4 µs over the first and last groups. With pumping the same ratio fell from 10.75 to 3.85 µs. This ratio includes setters and track sampling and counts shell starts in the denominator. It is not a direct measurement of a single COM call. See stages.csv for per-scenario deltas after fixture setup and compositor_stats.json for the entire run including fixture setup.

## Reproduction and interpretation

Build in rust with `cargo build --release --locked`. Run each selection with `--motion-benchmark --runs 64 --warmup-secs 1 --report-dir <new-directory>`. Repeat with 30 runs. The three batch orders were Slint first, Compositor first, Slint first. Clear GOGO_BENCH_PACING for the historical accelerated loop. Set it to pump for the drain, paced for wall-clock simulation, or settled for paced frames plus a pumped dwell of roughly 450 ms between scenarios. The warmup is unchanged. M09–M11 exercise interruptions. GOGO_REVERSALS=1 with --record-native separately replaces motion targets at five offsets.

Pacing waits are outside individual frame work. The clock starts before event dispatch, so dispatch-to-submit can include message processing. Instrumentation and fixtures still contribute to whole-process time. Frame total_cpu_us sums use elapsed timers despite the historical column name. Process CPU in results.log comes from TotalProcessorTime. It excludes DWM. Whole-process elapsed includes startup, warmup and report writing. GPU time, energy, displayed FPS and outstanding compositor animation counts were not measured.

The matched reducer joins by batch, scenario and run, requires validity and a submission on both sides, and reports M14 and M16 separately. There were no optional submissions in the final counterbalanced batches. Extra frames of interrupted or multi-frame scenarios contribute to work and presentation totals without adding latency samples. Nearest rank percentiles in matched.csv can differ slightly from summary.txt.

## Matched 125% data

Each renderer attempted 4,512 transitions with zero invalid, 3,948 mandatory pairs and 564 optional cases without submissions. Three batches of 30 runs yielded P50/P95/P99/max of 0.465/1.971/2.844/19.112 for Compositor and 0.421/1.311/1.794/5.327 for Slint. The archived 30-run baseline gave 5.707/11.086/12.692/41.834. Mean mandatory work was 0.890, 10.147 and 7.289 ms respectively. Including optional cases, current mean work was 0.781 vs 8.881 ms at 30 and 0.784 vs 8.749 at 64.

| Profile | Compositor P50/P95/P99/max ms | Slint P50/P95/P99/max ms | Work ms C / S |
|---|---|---|---|
| Pump 64 | .128/.306/1.220/3.051 | .529/1.684/2.159/3.980 | .148 / 12.162 |
| Paced 30 | .357/.893/1.735/3.317 | .837/1.893/2.546/6.847 | .512 / 22.445 |
| Paced with dwell 2 | .469/1.665/2.886/2.886 | 1.139/2.012/2.423/2.423 | 0.766 / 24.648 (28 pairs) |
| Paced with dwell 16 | .418/.987/2.237/18.992 | 1.023/2.284/2.775/3.133 | .550 / 23.998 (224 pairs) |
| Accelerated 128 | .859/3.819/5.462/28.190 | .435/1.415/1.993/4.616 | 1.612 / 10.201 |

Across three 64-run processes elapsed/CPU seconds totaled 10.348/8.531 for Compositor vs 32.292/31.344 for Slint. App presents were 3,264 vs 40,704. At 30 runs the totals were 7.682/6.203 vs 17.286/16.719 seconds and 1,530 vs 19,080 presents. Paced 30 elapsed/CPU seconds were 106.463/4.094 vs 106.200/10.781. Background desktop load was uncontrolled. The first accelerated 64-run batch reduced shell time from 4,643 to 446 ms, content sync from 10,191 to 694 ms and its animation subset from 9,987 to 597 ms vs baseline64. D2D draw rose from 35 to 38 ms. Measured animation creations dropped from 53,904 to zero after warmup. This excludes initial bindings, templates and any internal Windows allocations.

### Tail latency

In each accelerated batch the first M08 Music to Focus transition spent 15.754, 15.751 and 18.234 ms in D2D drawing respectively. Animation calls took just 0.122, 0.145 and 0.239 ms. This cold draw is distinct from progressive cost. The 16-run dwell control also had a separate 18.992 ms Music to Lyrics outlier in run index 1. Its target was ready at 0.019 ms but first geometry arrived at 18.598 ms, with only 0.397 ms of first-frame work. The interval before geometry remains unattributed. Whole-process elapsed/CPU seconds for this control were 182.898/3.641 vs 182.978/8.203.

### 64 runs per batch, milliseconds

| Scenario | Compositor P50/P95/P99/max | Slint P50/P95/P99/max | Mean work C / S |
|---|---|---|---|
| M1 | 1.501/2.744/3.996/3.999 | 0.237/0.537/0.673/4.067 | 1.624 / 21.117 |
| M2 | 0.636/1.6/2.376/2.403 | 0.402/0.875/1.05/1.251 | 0.763 / 4.463 |
| M3 | 1.5/3.104/3.987/4.021 | 0.222/0.495/0.819/0.919 | 1.663 / 20.367 |
| M4 | 0.494/1.155/1.68/1.708 | 0.23/0.45/0.729/0.852 | 0.576 / 3.932 |
| M5 | 0.488/1.143/1.62/1.874 | 1/1.976/2.602/3.032 | 0.545 / 12.556 |
| M6 | 0.393/0.717/1.257/1.41 | 0.698/1.363/2.127/2.365 | 0.424 / 9.560 |
| M7 | 0.304/0.478/0.676/0.734 | 0.857/1.919/3.146/6.444 | 0.318 / 9.015 |
| M8 | 0.322/0.841/16.56/19.293 | 0.938/1.845/2.496/3.924 | 0.640 / 9.403 |
| M9 | 0.342/0.987/2.453/3.988 | 0.81/1.653/2.476/3.765 | 1.501 / 13.078 |
| M10 | 1.243/2.371/3.505/7.363 | 0.253/0.576/0.851/1.119 | 2.043 / 5.829 |
| M11 | 0.979/2.551/3.554/8.667 | 0.258/0.541/0.664/0.745 | 1.251 / 19.360 |
| M12 | 0.242/0.511/1.842/1.866 | 0.27/0.638/0.827/1.301 | 0.292 / 0.301 |
| M13 | 0.361/0.707/1.266/1.309 | 0.749/1.494/2.146/2.243 | 0.410 / 7.402 |
| M14 | optional | optional | 0.016 / 0.036 |
| M15 | 0.387/0.953/2.042/2.255 | 0.222/0.429/0.709/1.163 | 0.477 / 3.548 |
| M16 | optional | optional | 0.009 / 0.010 |
