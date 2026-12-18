# Final Motion Validation — Sprint R04.3B

## 1. Motion Architecture Changes in R04.3B
- **Coordinated Collapse Exit Fade (`content.rs`)**: Added a 5th persistent `ExpressionAnimation` channel (`Exit`) inside `Reveals`. Exiting secondary layers fade smoothly over `60–95 ms` with `0` animation object allocations after warmup, recover cleanly if the user reverses mid-collapse, and are hidden deterministically by `ContentScene::finish_exiting` when `ShellTaskId::CompositorSettle` fires.
- **Smooth Mid-Flight Reversal Curve (`shell.rs`)**: Added pre-created `reversal_tween` (`CubicBezier(0.28, 0.05, 0.25, 1.0)`) and analytical mirror `eval_reversal_curve` for direction-reversing retargets (`0` allocations after warmup). Unit-verified by `reversal_curve_is_monotonic_and_softer_at_launch`.

## 2. Compositor Proof (`build\audit-r04-3b\compositor_proof.out`)
- Status: **`compositor_proof=PASS`** (`display=60.000 Hz`, `period=16.667 ms`, `d_missed=0`, `d_dropped=0`).
- `init_compact`: `animation_creations=23`, `shell_raster_ops=2`, `d2d_begin_draw=5 == d2d_end_draw=5`.
- `expand_submit`: `shell_raster_ops=0`, `animation_creations=0`, `set_window_rgn=1`.
- `expand_in_flight`: **all counters `0`** (`app_render_calls=0`, `d2d_begin_draw=0`, `shell_raster_ops=0`, `set_window_rgn=0`).
- `collapse_submit`: `d2d_begin_draw=0`, `shell_raster_ops=0`, `animation_creations=0`, `clip_prevented=1`, `pending_settle_ms=Some(231)`.
- `collapse_settle_and_flight`: `app_render_calls=0`, `d2d_begin_draw=0`, `set_window_rgn=1` (deferred), `settled_applied=true`.
- `mid_flight_reversal`: `d2d_begin_draw=0`, `shell_raster_ops=0`, `animation_creations=0`, `pool_reuses=27`, `reversal_retargets=4`.
- `predicted_reversal` continuity across `24 / 60 / 120 / 180 / 216 ms`: `< 0.16 DIP` delta between pre- and post-reversal predicted bounds.

## 3. Synthetic Motion & Reversal Benchmarks
- **Batch 1 (`30x16`)**: Slint mean `0.717 ms/frame` (`690` presents on M01) vs Compositor mean `0.082 ms/frame` (`30` submits on M01; `0` per-frame raster).
- **Batch 2 (`64x16`)**: Slint mean `0.718 ms/frame` vs Compositor mean `0.095 ms/frame`.
- **Batch 3 (`128x16`)**: Slint mean `0.600 ms/frame` (`P99 1.442 ms`) vs Compositor mean `0.181 ms/frame` (`P99 5.666 ms`, `first_submit P95 8.009 ms` under back-to-back 2,048-transition stress).
- **2-Thread CPU Load (`30x16`)**: Slint mean `0.848 ms/frame` (`M01 cpu_overruns=1`) vs Compositor mean `0.103 ms/frame` (`M01 cpu_overruns=0`), though Compositor's `first_submit P95` rose to `3.773 ms` vs Slint `1.733 ms`.

## 4. Live WGC Displayed-Motion Status (`N/A` in Sandbox)
- `--record-native` (normal & `GOGO_REVERSALS=1`) failed in the sandboxed runner with `WGC CreateForWindow: E_ACCESSDENIED (0x80070005)`.
- **No WGC frame intervals, stalls, or scanout FPS are claimed for R04.3B.**
- Owner interactive desktop verification commands:
  ```powershell
  .\build\rust-compositor\GogoIsland.exe --record-native .\build\audit-r04-3b\motion_normal
  $env:GOGO_REVERSALS='1'; .\build\rust-compositor\GogoIsland.exe --record-native .\build\audit-r04-3b\motion_reversals; Remove-Item Env:GOGO_REVERSALS
  ```
